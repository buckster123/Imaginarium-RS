// Zero-dep reactive multiplayer state & Web Audio playback engine for Imaginarium Audio Forge (Phase 6).
import { reactive } from 'vue'
import { api, authedContentUrl } from './api'
import { toastOk, toastErr } from './toast'

const BAND_EDGES_HZ = [20, 60, 250, 500, 2000, 6000, 12000, 20000]

export function libraryRefToJobId(refStr) {
  if (!refStr || typeof refStr !== 'string') return ''
  const m = refStr.match(/^library:([A-Za-z0-9_-]+)/)
  return m ? m[1] : refStr
}

export function createForgeState() {
  const state = reactive({
    projects: [],
    projectId: '',
    project: null,
    checkpoints: [],
    events: [],
    models: [],
    manifests: {},
    presets: {},
    clapScan: null,

    selectedTrackId: '',
    selectedPatternId: '',
    selectedSampleId: '',

    wsStatus: 'disconnected', // 'connected' | 'connecting' | 'reconnecting' | 'disconnected'
    lastActor: '',
    lastDeltaAt: 0,

    busy: false,
    busyText: '',

    // Latest master render + MIR analysis
    lastRender: null,
    lastAnalysis: null,
    lastAudition: null,
    liveProbes: {},

    // Web Audio real-time playback & 7-band FFT meter bridge
    playing: false,
    playLabel: '',
    playProgress: 0,
    playDuration: 0,
    liveBands7: [0, 0, 0, 0, 0, 0, 0],
    livePeakDb: [-60, -60],
  })

  let ws = null
  let reconnectTimer = null
  let pingTimer = null
  let reqSeq = 1
  const pendingReqs = new Map()

  // Web Audio playback nodes
  let audioCtx = null
  let activeSource = null
  let analyser = null
  let rafId = null
  let playStartedAt = 0
  let playTotalSec = 0

  function ensureAudioCtx() {
    if (!audioCtx) {
      const Ctx = window.AudioContext || window.webkitAudioContext
      audioCtx = new Ctx()
      analyser = audioCtx.createAnalyser()
      analyser.fftSize = 2048
      analyser.smoothingTimeConstant = 0.72
      analyser.connect(audioCtx.destination)
    }
    if (audioCtx.state === 'suspended') {
      audioCtx.resume().catch(() => {})
    }
    return audioCtx
  }

  function stopPlayback() {
    if (activeSource) {
      try {
        activeSource.onended = null
        activeSource.stop()
      } catch {}
      try {
        activeSource.disconnect()
      } catch {}
      activeSource = null
    }
    if (rafId) {
      cancelAnimationFrame(rafId)
      rafId = null
    }
    state.playing = false
    state.playProgress = 0
    state.liveBands7 = [0, 0, 0, 0, 0, 0, 0]
    state.livePeakDb = [-60, -60]
  }

  function startMeterLoop() {
    if (!analyser || !audioCtx) return
    const freqData = new Uint8Array(analyser.frequencyBinCount)
    const timeData = new Float32Array(analyser.fftSize)
    const binHz = audioCtx.sampleRate / analyser.fftSize

    const step = () => {
      if (!state.playing) return
      analyser.getByteFrequencyData(freqData)
      analyser.getFloatTimeDomainData(timeData)

      const bands = [0, 0, 0, 0, 0, 0, 0]
      for (let b = 0; b < 7; b++) {
        const lo = Math.max(1, Math.floor(BAND_EDGES_HZ[b] / binHz))
        const hi = Math.min(freqData.length - 1, Math.ceil(BAND_EDGES_HZ[b + 1] / binHz))
        let sum = 0
        let count = 0
        for (let k = lo; k <= hi; k++) {
          sum += freqData[k] / 255
          count++
        }
        bands[b] = count > 0 ? Math.min(1, sum / count) : 0
      }
      let peak = 0
      for (let i = 0; i < timeData.length; i++) {
        const a = Math.abs(timeData[i])
        if (a > peak) peak = a
      }
      const pkDb = peak > 1e-6 ? 20 * Math.log10(peak) : -60
      state.liveBands7 = bands
      state.livePeakDb = [pkDb, pkDb]

      if (playTotalSec > 0) {
        const elapsed = audioCtx.currentTime - playStartedAt
        state.playProgress = Math.max(0, Math.min(1, elapsed / playTotalSec))
      }
      rafId = requestAnimationFrame(step)
    }
    rafId = requestAnimationFrame(step)
  }

  async function playUrl(url, label = 'Audio') {
    stopPlayback()
    const ctx = ensureAudioCtx()
    try {
      const res = await fetch(url)
      if (!res.ok) throw new Error(`HTTP ${res.status}`)
      const arr = await res.arrayBuffer()
      const decoded = await ctx.decodeAudioData(arr)
      const src = ctx.createBufferSource()
      src.buffer = decoded
      src.connect(analyser)
      activeSource = src
      playStartedAt = ctx.currentTime
      playTotalSec = decoded.duration
      state.playDuration = decoded.duration
      state.playLabel = label
      state.playing = true
      src.onended = () => {
        if (activeSource === src) {
          stopPlayback()
        }
      }
      src.start(0)
      startMeterLoop()
    } catch (e) {
      toastErr(`Playback failed: ${e.message}`)
      stopPlayback()
    }
  }

  async function playLibraryRef(refStr, label = 'Master') {
    const jobId = libraryRefToJobId(refStr)
    if (!jobId) return
    await playUrl(authedContentUrl(jobId, 0), label)
  }

  function disconnectWs() {
    if (reconnectTimer) {
      clearTimeout(reconnectTimer)
      reconnectTimer = null
    }
    if (pingTimer) {
      clearInterval(pingTimer)
      pingTimer = null
    }
    if (ws) {
      try {
        ws.onclose = null
        ws.close()
      } catch {}
      ws = null
    }
    state.wsStatus = 'disconnected'
  }

  function syncSelectionDefaults() {
    if (!state.project) return
    const tids = Object.keys(state.project.tracks || {})
    if (!tids.includes(state.selectedTrackId)) {
      state.selectedTrackId = tids[0] || ''
    }
    const pids = Object.keys(state.project.patterns || {})
    if (!pids.includes(state.selectedPatternId)) {
      state.selectedPatternId = pids[0] || ''
    }
    const sids = Object.keys(state.project.sample_vault || {})
    if (!sids.includes(state.selectedSampleId)) {
      state.selectedSampleId = sids[0] || ''
    }
  }

  function connectWs(projectId) {
    disconnectWs()
    if (!projectId) return
    state.wsStatus = 'connecting'
    const url = api.forgeWsUrl(projectId)
    const sock = new WebSocket(url)
    ws = sock

    sock.onopen = () => {
      if (ws !== sock) return
      state.wsStatus = 'connected'
      pingTimer = setInterval(() => {
        if (ws && ws.readyState === WebSocket.OPEN) {
          ws.send(JSON.stringify({ type: 'ping' }))
        }
      }, 20000)
    }

    sock.onmessage = (ev) => {
      if (ws !== sock) return
      let msg
      try {
        msg = JSON.parse(ev.data)
      } catch {
        return
      }
      if (msg.type === 'snapshot') {
        state.project = msg.project
        state.checkpoints = msg.checkpoints || []
        state.events = msg.events || []
        syncSelectionDefaults()
      } else if (msg.type === 'state_delta') {
        state.project = msg.project
        if (msg.checkpoints) state.checkpoints = msg.checkpoints
        if (msg.events) state.events = msg.events
        state.lastActor = msg.actor || ''
        state.lastDeltaAt = Date.now()
        syncSelectionDefaults()
      } else if (msg.type === 'telemetry') {
        if (msg.render) state.lastRender = msg.render
        if (msg.render?.analysis) state.lastAnalysis = msg.render.analysis
        if (msg.telemetry?.synth_probes) state.liveProbes = msg.telemetry.synth_probes
        if (msg.render?.analysis?.master?.bands_7_norm && !state.playing) {
          state.liveBands7 = msg.render.analysis.master.bands_7_norm
        }
      } else if (msg.type === 'ack') {
        if (msg.project) {
          state.project = msg.project
          syncSelectionDefaults()
        }
        const entry = msg.req_id ? pendingReqs.get(msg.req_id) : null
        if (entry) {
          pendingReqs.delete(msg.req_id)
          entry.resolve(msg)
        }
      } else if (msg.type === 'audition_result') {
        state.lastAudition = msg.audition
        if (msg.audition?.probes) state.liveProbes = msg.audition.probes
        const entry = msg.req_id ? pendingReqs.get(msg.req_id) : null
        if (entry) {
          pendingReqs.delete(msg.req_id)
          entry.resolve(msg.audition)
        }
      } else if (msg.type === 'error') {
        const entry = msg.req_id ? pendingReqs.get(msg.req_id) : null
        if (entry) {
          pendingReqs.delete(msg.req_id)
          entry.reject(new Error(msg.error || 'WS error'))
        } else {
          toastErr(msg.error || 'Audio Forge WS error')
        }
      }
    }

    sock.onclose = () => {
      if (ws !== sock) return
      if (pingTimer) {
        clearInterval(pingTimer)
        pingTimer = null
      }
      state.wsStatus = 'reconnecting'
      reconnectTimer = setTimeout(() => {
        if (state.projectId === projectId) connectWs(projectId)
      }, 1500)
    }

    sock.onerror = () => {
      // onclose handles reconnect
    }
  }

  async function loadCatalog() {
    try {
      const [projs, synths] = await Promise.all([api.forgeProjects(), api.forgeSynths()])
      state.projects = projs?.projects || []
      state.models = synths?.models || []
      if (!state.projectId && state.projects.length > 0) {
        await selectProject(state.projects[0].id)
      }
    } catch (e) {
      toastErr(`Failed to load Audio Forge: ${e.message}`)
    }
  }

  async function selectProject(id) {
    if (!id) return
    state.projectId = id
    state.lastRender = null
    state.lastAnalysis = null
    state.lastAudition = null
    try {
      const [pRes, cRes, eRes] = await Promise.all([
        api.forgeProject(id),
        api.forgeCheckpoints(id),
        api.forgeEvents(id, false, false),
      ])
      state.project = pRes.project
      state.checkpoints = cRes.checkpoints || []
      state.events = (eRes.events || []).slice(-40).reverse()
      syncSelectionDefaults()
      connectWs(id)
    } catch (e) {
      toastErr(`Open project failed: ${e.message}`)
    }
  }

  async function createProject(name, bpm = 128, keyHint = 'C minor') {
    const res = await api.forgeCreateProject({ name, bpm: Number(bpm) || 128, key_hint: keyHint })
    await loadCatalog()
    if (res?.project?.id) {
      await selectProject(res.project.id)
      toastOk(`Created "${res.project.name}"`)
    }
    return res?.project
  }

  async function sendCommands(commands, actor = 'human') {
    if (!state.projectId || !commands?.length) return null
    if (ws && ws.readyState === WebSocket.OPEN) {
      const reqId = `r${reqSeq++}`
      return new Promise((resolve, reject) => {
        const timer = setTimeout(() => {
          pendingReqs.delete(reqId)
          reject(new Error('WS command timed out'))
        }, 8000)
        pendingReqs.set(reqId, {
          resolve: (v) => {
            clearTimeout(timer)
            resolve(v)
          },
          reject: (e) => {
            clearTimeout(timer)
            reject(e)
          },
        })
        ws.send(JSON.stringify({ type: 'command', actor, commands, req_id: reqId }))
      })
    }
    const res = await api.forgeCommands(state.projectId, { actor, commands })
    if (res?.project) {
      state.project = res.project
      syncSelectionDefaults()
    }
    return res
  }

  async function ensureManifest(modelId) {
    if (!modelId) return null
    if (state.manifests[modelId]) return state.manifests[modelId]
    try {
      const res = await api.forgeSynthManifest(modelId)
      if (res?.manifest) {
        state.manifests[modelId] = res.manifest
        return res.manifest
      }
    } catch {}
    return null
  }

  async function ensurePresets(modelId) {
    if (!modelId) return []
    if (state.presets[modelId]) return state.presets[modelId]
    try {
      const res = await api.forgeSynthPresets(modelId)
      const list = res?.presets || res?.engines || []
      state.presets[modelId] = list
      return list
    } catch {
      return []
    }
  }

  async function auditionTrack(trackId, phrase = 'bass_riff_c2', paramOverrides = {}, autoPlay = true) {
    if (!state.projectId || !trackId) return null
    let aud
    if (ws && ws.readyState === WebSocket.OPEN) {
      const reqId = `a${reqSeq++}`
      aud = await new Promise((resolve, reject) => {
        const timer = setTimeout(() => {
          pendingReqs.delete(reqId)
          reject(new Error('Audition timed out'))
        }, 10000)
        pendingReqs.set(reqId, {
          resolve: (v) => {
            clearTimeout(timer)
            resolve(v)
          },
          reject: (e) => {
            clearTimeout(timer)
            reject(e)
          },
        })
        ws.send(
          JSON.stringify({
            type: 'audition',
            track_id: trackId,
            phrase,
            param_overrides: paramOverrides,
            save_to_library: true,
            req_id: reqId,
          })
        )
      })
    } else {
      const res = await api.forgeAudition(state.projectId, {
        track_id: trackId,
        phrase,
        param_overrides: paramOverrides,
        save_to_library: true,
      })
      aud = res?.audition
      state.lastAudition = aud
    }
    if (autoPlay && aud?.audio_library_ref) {
      await playLibraryRef(aud.audio_library_ref, `Audition: ${trackId}`)
    }
    return aud
  }

  async function renderMaster(startBeat = 0, endBeat = null, autoPlay = true) {
    if (!state.projectId || !state.project) return null
    const end = endBeat || computeProjectEndBeat(state.project)
    state.busy = true
    state.busyText = `Rendering ${end} beats…`
    try {
      const res = await api.forgeRender(state.projectId, {
        start_beat: startBeat,
        end_beat: end,
        render_stems: false,
        analyze: true,
        spectrogram: true,
      })
      state.lastRender = res.render
      if (res.render?.analysis) {
        state.lastAnalysis = res.render.analysis
        if (res.render.analysis.master?.bands_7_norm) {
          state.liveBands7 = res.render.analysis.master.bands_7_norm
        }
      }
      toastOk(`Rendered ${res.render.duration_s.toFixed(1)}s master`)
      if (autoPlay && res.render?.master_library_ref) {
        await playLibraryRef(res.render.master_library_ref, state.project.name)
      }
      return res.render
    } catch (e) {
      toastErr(`Render failed: ${e.message}`)
      return null
    } finally {
      state.busy = false
      state.busyText = ''
    }
  }

  async function analyzeMaster(startBeat = 0, endBeat = null) {
    if (!state.projectId || !state.project) return null
    const end = endBeat || computeProjectEndBeat(state.project)
    state.busy = true
    state.busyText = 'Analyzing MIR & spectrogram…'
    try {
      const res = await api.forgeAnalyze(state.projectId, {
        start_beat: startBeat,
        end_beat: end,
        spectrogram: true,
      })
      state.lastAnalysis = res.analysis
      if (res.analysis?.master?.bands_7_norm && !state.playing) {
        state.liveBands7 = res.analysis.master.bands_7_norm
      }
      toastOk('MIR analysis updated')
      return res.analysis
    } catch (e) {
      toastErr(`Analyze failed: ${e.message}`)
      return null
    } finally {
      state.busy = false
      state.busyText = ''
    }
  }

  async function saveCheckpoint(label) {
    if (!state.projectId) return
    const res = await api.forgeCreateCheckpoint(state.projectId, label || 'manual snapshot')
    const cRes = await api.forgeCheckpoints(state.projectId)
    state.checkpoints = cRes.checkpoints || []
    toastOk(`Checkpoint saved: ${res.checkpoint?.label || label}`)
  }

  async function rollbackCheckpoint(chkId) {
    if (!state.projectId) return
    const res = await api.forgeRollbackCheckpoint(state.projectId, chkId)
    if (res?.project) {
      state.project = res.project
      syncSelectionDefaults()
      toastOk('Rolled back to checkpoint')
    }
  }

  async function cycleLock(path) {
    if (!state.project) return
    const cur = state.project.locks?.[path] || 'unlocked'
    const next = cur === 'unlocked' ? 'soft_guard' : cur === 'soft_guard' ? 'hard_lock' : 'unlocked'
    await sendCommands([{ op: 'set_lock', path, mode: next }], 'human')
    const label = next === 'hard_lock' ? '🔒 HardLock' : next === 'soft_guard' ? '🛡 SoftGuard' : '🔓 Unlocked'
    toastOk(`${path} → ${label}`)
  }

  function computeProjectEndBeat(proj) {
    let maxBeat = 16
    for (const tr of Object.values(proj?.tracks || {})) {
      for (const cl of tr.clips || []) {
        const pat = proj.patterns?.[cl.pattern_id]
        const len = pat?.length_beats || 4
        const end = (cl.start_beat || 0) + len * Math.max(1, cl.repeats || 1)
        if (end > maxBeat) maxBeat = end
      }
    }
    return Math.min(256, Math.max(4, maxBeat))
  }

  function destroy() {
    disconnectWs()
    stopPlayback()
    for (const entry of pendingReqs.values()) {
      try {
        entry.reject(new Error('Audio Forge closed'))
      } catch {}
    }
    pendingReqs.clear()
    if (audioCtx) {
      try {
        audioCtx.close()
      } catch {}
      audioCtx = null
      analyser = null
    }
  }

  return {
    state,
    loadCatalog,
    selectProject,
    createProject,
    sendCommands,
    ensureManifest,
    ensurePresets,
    auditionTrack,
    renderMaster,
    analyzeMaster,
    saveCheckpoint,
    rollbackCheckpoint,
    cycleLock,
    playUrl,
    playLibraryRef,
    stopPlayback,
    computeProjectEndBeat,
    destroy,
  }
}
