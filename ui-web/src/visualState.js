// Reactive Full-Duplex Multiplayer Visual Forge Mk2 Store (`/ws/visual/{id}`)
import { reactive } from 'vue'
import { api } from './api'
import { toastOk, toastErr } from './toast'

let ws = null
let reconnectTimer = null
let reqSeq = 1
const pendingReqs = new Map()
const paramDebounceTimers = new Map()

export const visualState = reactive({
  projects: [],
  presets: [],
  anatomy: [],
  isf: [],
  projectId: '',
  project: null,
  shaderBundle: null,
  checkpoints: [],
  events: [],
  wsStatus: 'disconnected', // 'connected' | 'connecting' | 'disconnected'
  busy: false,
  busyText: '',
  lastCapture: null,
  lastRender: null,
  lastWgslDiagnostics: [],
  reactivity: 1.45,
  bpm: 128,
})

function sendWs(payload) {
  return new Promise((resolve, reject) => {
    if (!ws || ws.readyState !== WebSocket.OPEN) {
      reject(new Error('Visual WebSocket not connected'))
      return
    }
    const reqId = `vreq_${reqSeq++}`
    payload.req_id = reqId
    const timeout = setTimeout(() => {
      pendingReqs.delete(reqId)
      reject(new Error('WebSocket request timed out'))
    }, 15000)
    pendingReqs.set(reqId, { resolve, reject, timeout })
    ws.send(JSON.stringify(payload))
  })
}

function disconnectWs() {
  if (reconnectTimer) {
    clearTimeout(reconnectTimer)
    reconnectTimer = null
  }
  if (ws) {
    try {
      ws.onclose = null
      ws.close()
    } catch {}
    ws = null
  }
  visualState.wsStatus = 'disconnected'
}

function connectWs(projectId) {
  disconnectWs()
  if (!projectId) return
  visualState.wsStatus = 'connecting'
  const url = api.visualWsUrl(projectId)
  const sock = new WebSocket(url)
  ws = sock

  sock.onopen = () => {
    if (ws !== sock) return
    visualState.wsStatus = 'connected'
  }

  sock.onmessage = (ev) => {
    if (ws !== sock) return
    let msg
    try {
      msg = JSON.parse(ev.data)
    } catch {
      return
    }

    if (msg.req_id && pendingReqs.has(msg.req_id)) {
      const p = pendingReqs.get(msg.req_id)
      clearTimeout(p.timeout)
      pendingReqs.delete(msg.req_id)
      if (msg.type === 'error') {
        p.reject(new Error(msg.error || 'Visual WS error'))
      } else {
        p.resolve(msg)
      }
    }

    if (msg.type === 'snapshot' || msg.type === 'state_delta') {
      if (msg.project) visualState.project = msg.project
      if (Array.isArray(msg.presets)) visualState.presets = msg.presets
      if (Array.isArray(msg.anatomy)) visualState.anatomy = msg.anatomy
      if (Array.isArray(msg.isf)) visualState.isf = msg.isf
      if (Array.isArray(msg.checkpoints)) visualState.checkpoints = msg.checkpoints
      if (Array.isArray(msg.events)) visualState.events = msg.events
      if (msg.shader_bundle) visualState.shaderBundle = msg.shader_bundle
    } else if (msg.type === 'eval_result') {
      if (msg.shader_bundle) visualState.shaderBundle = msg.shader_bundle
      visualState.lastWgslDiagnostics = msg.eval?.diagnostics || []
    }
  }

  sock.onclose = () => {
    if (ws !== sock) return
    visualState.wsStatus = 'disconnected'
    reconnectTimer = setTimeout(() => {
      if (visualState.projectId === projectId) connectWs(projectId)
    }, 1800)
  }

  sock.onerror = () => {
    if (ws !== sock) return
    visualState.wsStatus = 'disconnected'
  }
}

export const visual = {
  async refreshCatalog(selectId = '') {
    try {
      const [pRes, prRes] = await Promise.all([api.visualProjects(), api.visualPresets()])
      visualState.projects = pRes.projects || []
      visualState.presets = prRes.presets || []
      visualState.anatomy = prRes.anatomy || []
      visualState.isf = prRes.isf || []
      const target =
        selectId ||
        visualState.projectId ||
        (visualState.projects[0] ? visualState.projects[0].id : '')
      if (target) {
        await visual.selectProject(target)
      }
    } catch (e) {
      toastErr(`Visual Forge load failed: ${e.message}`)
    }
  },

  async selectProject(id) {
    if (!id) return
    visualState.projectId = id
    visualState.lastWgslDiagnostics = []
    try {
      const [pRes, bRes, cRes, eRes] = await Promise.all([
        api.visualGetProject(id),
        api.visualShaderBundle(id).catch(() => ({})),
        api.visualCheckpoints(id).catch(() => ({})),
        api.visualEvents(id, false, false).catch(() => ({})),
      ])
      visualState.project = pRes.project
      if (bRes.shader_bundle) visualState.shaderBundle = bRes.shader_bundle
      visualState.checkpoints = cRes.checkpoints || []
      visualState.events = (eRes.events || []).slice().reverse().slice(0, 40)
      connectWs(id)
    } catch (e) {
      toastErr(`Failed to open visual project: ${e.message}`)
    }
  },

  async createProject(opts) {
    visualState.busy = true
    visualState.busyText = 'Creating visual project…'
    try {
      const res = await api.visualCreateProject(opts)
      const proj = res.project
      await visual.refreshCatalog(proj.id)
      toastOk(`Created "${proj.name}"`)
      return proj
    } catch (e) {
      toastErr(e.message)
      return null
    } finally {
      visualState.busy = false
      visualState.busyText = ''
    }
  },

  async sendCommands(commands, actor = 'human') {
    if (!visualState.projectId) return null
    try {
      if (ws && ws.readyState === WebSocket.OPEN) {
        return await sendWs({ type: 'command', actor, commands })
      }
      const res = await api.visualCommands(visualState.projectId, { actor, commands })
      if (res.result?.project) visualState.project = res.result.project
      const bRes = await api.visualShaderBundle(visualState.projectId).catch(() => ({}))
      if (bRes.shader_bundle) visualState.shaderBundle = bRes.shader_bundle
      return res
    } catch (e) {
      toastErr(`Command failed: ${e.message}`)
      return null
    }
  },

  // Throttled human knob drag -> sends VisualCommand::SetParam -> emits DuplexEvent::HumanGesture!
  setParamLive(layerId, paramName, value) {
    const path = `scene.layer.${layerId}.uniform.${paramName}`
    if (paramDebounceTimers.has(path)) {
      clearTimeout(paramDebounceTimers.get(path))
    }
    paramDebounceTimers.set(
      path,
      setTimeout(() => {
        paramDebounceTimers.delete(path)
        visual.sendCommands([{ op: 'set_param', path, value: Number(value) }], 'human')
      }, 65)
    )
  },

  async switchPreset(presetId) {
    const p = visualState.presets.find((x) => x.id === presetId)
    const activeLayer =
      visualState.project?.layers?.find((l) => l.source?.kind !== 'vector_overlay') ||
      visualState.project?.layers?.[0]
    const layerId = activeLayer?.id || 'bg'
    return visual.sendCommands(
      [
        {
          op: 'upsert_layer',
          layer: {
            id: layerId,
            name: p?.name || presetId,
            enabled: true,
            opacity: 1.0,
            blend_mode: 'normal',
            source: { kind: 'builtin_preset', preset_id: presetId, uniforms: {} },
            manifest: p?.manifest || { params: [] },
          },
        },
      ],
      'human'
    )
  },

  async switchAnatomy(mode) {
    const a = visualState.anatomy.find((x) => x.mode === mode || x.id === mode)
    const activeLayer =
      visualState.project?.layers?.find((l) => l.source?.kind !== 'vector_overlay') ||
      visualState.project?.layers?.[0]
    const layerId = activeLayer?.id || 'bg'
    return visual.sendCommands(
      [
        {
          op: 'upsert_layer',
          layer: {
            id: layerId,
            name: a?.name || mode,
            enabled: true,
            opacity: 1.0,
            blend_mode: 'normal',
            source: {
              kind: 'synth_anatomy',
              mode,
              source_track: '',
              palette: ['#070A11', '#EEBA58', '#F27A3E', '#48DAF4'],
            },
            manifest: a?.manifest || { params: [] },
          },
        },
      ],
      'human'
    )
  },

  async loadIsf(source) {
    if (!visualState.projectId) return null
    const activeLayer =
      visualState.project?.layers?.find((l) => l.source?.kind !== 'vector_overlay') ||
      visualState.project?.layers?.[0]
    const layerId = activeLayer?.id || 'bg'
    try {
      const res = await api.visualLoadIsf(visualState.projectId, {
        source,
        layer_id: layerId,
        actor: 'human',
      })
      toastOk(`Loaded ISF shader (${res.isf?.manifest?.params?.length || 0} inputs)`)
      return res
    } catch (e) {
      toastErr(`ISF load failed: ${e.message}`)
      return null
    }
  },

  async toggleVectorHud(enabled, bannerText = 'IMAGINARIUM LIVE') {
    if (!enabled) {
      return visual.sendCommands([{ op: 'remove_layer', layer_id: 'vello_hud' }], 'human')
    }
    return visual.sendCommands(
      [
        {
          op: 'upsert_layer',
          layer: {
            id: 'vello_hud',
            name: 'Vello 2D Telemetry HUD',
            enabled: true,
            opacity: 0.94,
            blend_mode: 'normal',
            source: {
              kind: 'vector_overlay',
              elements: [
                {
                  shape: 'oscilloscope',
                  source_signal: 'audio.band.sub',
                  color_hex: '#48DAF4',
                  y_norm: 0.85,
                  height_norm: 0.14,
                  stroke_px: 2.5,
                },
                {
                  shape: 'spectrum_bars',
                  color_low: '#E0B251',
                  color_high: '#48DAF4',
                  y_norm: 0.95,
                  height_norm: 0.13,
                },
                {
                  shape: 'ring_pulse',
                  source_signal: 'audio.band.bass',
                  cx_norm: 0.5,
                  cy_norm: 0.5,
                  radius_norm: 0.24,
                  color_hex: '#E0B251',
                },
                {
                  shape: 'text_banner',
                  text: bannerText,
                  x_norm: 0.04,
                  y_norm: 0.055,
                  size_px: 22,
                  color_hex: '#E0B251',
                },
              ],
            },
            manifest: { params: [] },
          },
        },
      ],
      'human'
    )
  },

  async toggleLock(path, mode) {
    return visual.sendCommands([{ op: 'toggle_lock', path, mode }], 'human')
  },

  async evalWgsl(code, layerId = 'bg', feedbackTaps = 1) {
    if (!visualState.projectId) return null
    try {
      let res
      if (ws && ws.readyState === WebSocket.OPEN) {
        res = await sendWs({
          type: 'eval_wgsl',
          layer_id: layerId,
          code,
          entry_point: 'fs_main',
          feedback_taps: feedbackTaps,
          actor: 'human',
        })
      } else {
        res = await api.visualEvalWgsl(visualState.projectId, {
          layer_id: layerId,
          code,
          entry_point: 'fs_main',
          feedback_taps: feedbackTaps,
          actor: 'human',
        })
        if (res.ok) {
          const bRes = await api.visualShaderBundle(visualState.projectId).catch(() => ({}))
          if (bRes.shader_bundle) visualState.shaderBundle = bRes.shader_bundle
        }
      }
      visualState.lastWgslDiagnostics = res.eval?.diagnostics || []
      if (res.ok) {
        toastOk(`WGSL compiled & hot-swapped (${res.eval?.manifest?.params?.length || 0} knobs)`)
      } else {
        toastErr(`WGSL error: ${res.eval?.summary || 'compile failed'}`)
      }
      return res
    } catch (e) {
      toastErr(`WGSL eval failed: ${e.message}`)
      return null
    }
  },

  async saveCheckpoint(label = 'vj snapshot') {
    if (!visualState.projectId) return
    try {
      if (ws && ws.readyState === WebSocket.OPEN) {
        await sendWs({ type: 'checkpoint', label })
      } else {
        await api.visualCreateCheckpoint(visualState.projectId, label)
      }
      toastOk(`Checkpoint saved: ${label}`)
    } catch (e) {
      toastErr(e.message)
    }
  },

  async rollback(checkpointId) {
    if (!visualState.projectId) return
    try {
      if (ws && ws.readyState === WebSocket.OPEN) {
        await sendWs({ type: 'rollback', checkpoint_id: checkpointId })
      } else {
        await api.visualRollbackCheckpoint(visualState.projectId, checkpointId)
      }
      toastOk('Rolled back visual checkpoint')
    } catch (e) {
      toastErr(e.message)
    }
  },

  async captureFrame(timeSec = 2.0) {
    if (!visualState.projectId) return null
    visualState.busy = true
    visualState.busyText = 'Capturing headless GPU frame + Vision Telemetry…'
    try {
      const res = await api.visualCapture(visualState.projectId, {
        time_sec: timeSec,
        width: 1280,
        height: 720,
        bpm: visualState.bpm,
      })
      visualState.lastCapture = res.capture
      toastOk(`Captured ${res.capture.library_ref} (${res.capture.telemetry.gpu_frame_ms.toFixed(1)}ms GPU)`)
      return res.capture
    } catch (e) {
      toastErr(e.message)
      return null
    } finally {
      visualState.busy = false
      visualState.busyText = ''
    }
  },

  async renderClip(opts = {}) {
    if (!visualState.projectId) return null
    visualState.busy = true
    visualState.busyText = 'Rendering 1080p 60fps audio-reactive Vulkan MP4…'
    try {
      const res = await api.visualRender(visualState.projectId, {
        start_s: opts.start_s ?? 0,
        duration_s: opts.duration_s ?? 12,
        fps: opts.fps ?? 60,
        bpm: visualState.bpm,
        ...opts,
      })
      visualState.lastRender = res.render
      const s = res.render.stats
      toastOk(
        `Rendered [${res.render.pass}] ${res.render.library_ref} (${s.frames_rendered}f in ${s.wall_time_s}s, ${s.avg_gpu_frame_ms}ms GPU)`
      )
      return res.render
    } catch (e) {
      toastErr(e.message)
      return null
    } finally {
      visualState.busy = false
      visualState.busyText = ''
    }
  },

  async evolveLook(opts = {}) {
    if (!visualState.projectId) return null
    visualState.busy = true
    visualState.busyText = 'Breeding mutant shader looks on GPU…'
    try {
      const res = await api.visualEvolve(visualState.projectId, {
        generations: opts.generations ?? 8,
        population: opts.population ?? 10,
        return_top_k: opts.return_top_k ?? 3,
        seed: opts.seed ?? Math.floor(Math.random() * 1_000_000_000),
        mount_winner: true,
      })
      const top = res.evolve?.candidates?.[0]
      toastOk(
        `Evolved ${res.evolve?.total_evaluated} looks in ${Math.round(res.evolve?.elapsed_ms || 0)}ms — mounted #1 (fit=${top?.fitness?.toFixed(3) ?? '?'})`
      )
      return res.evolve
    } catch (e) {
      toastErr(`Evolve failed: ${e.message}`)
      return null
    } finally {
      visualState.busy = false
      visualState.busyText = ''
    }
  },

  disconnect: disconnectWs,
}
