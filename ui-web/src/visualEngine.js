// Imaginarium Visual Forge Mk2 — 60 fps Dual-Backend Browser GPU Stage
// Automatically runs Native WebGPU (raw WGSL) when available (localhost/HTTPS)
// and falls back seamlessly to WebGL2 (`naga 30` GLSL ES 3.00) on plain-HTTP LAN devices!

const UNIFORM_FLOATS = 40 // 160 bytes = 10 * vec4<f32>, bit-identical to Rust `FrameUniforms` (incl. probes[2])
const MAX_STAGE_PIXELS = 1920 * 1080 // Cap stage FBO area at 1080p so 4K TVs & Pi-5 hold locked 60fps

// Browser-side ITU-R BT.1702 / WCAG 2.3.1 Photosensitivity Governor matching `visual-core::safety`.
class BrowserPhotosensitivityGovernor {
  constructor() {
    this.nowS = 0
    this.anchor = null
    this.extremum = 0
    this.dir = 0
    this.flashTimes = []
    this.exposureGain = 1.0
    this.clamped = false
  }

  step(energyProxy, policy, dtMs) {
    const val = Number.isFinite(energyProxy) ? Math.max(0, Math.min(1, energyProxy)) : 0
    const dtS = Number.isFinite(dtMs) ? Math.max(1 / 240, Math.min(1.0, dtMs * 0.001)) : 1 / 60
    const maxFlashes = Math.max(1, Math.min(2, policy?.max_flashes_per_sec ?? 2))
    const threshold = Math.max(0.05, Math.min(0.10, policy?.min_luma_flash_delta ?? 0.10))
    const floorGain = Math.max(0.15, Math.min(0.65, policy?.clamp_floor_gain ?? 0.35))

    this.nowS += dtS
    const cutoff = this.nowS - 1.0
    while (this.flashTimes.length > 0 && this.flashTimes[0] < cutoff) {
      this.flashTimes.shift()
    }

    let flashed = false
    if (this.anchor === null) {
      this.anchor = val
      this.extremum = val
    } else if (this.dir === 0) {
      const delta = val - this.anchor
      if (Math.abs(delta) >= threshold && Math.min(val, this.anchor) < 0.80) {
        this.dir = delta > 0 ? 1 : -1
        this.extremum = val
      }
    } else if (this.dir > 0) {
      if (val > this.extremum) {
        this.extremum = val
      } else if (this.extremum - val >= threshold && val < 0.80) {
        this.dir = -1
        this.anchor = this.extremum
        this.extremum = val
        flashed = true
      }
    } else if (val < this.extremum) {
      this.extremum = val
    } else if (val - this.extremum >= threshold && this.extremum < 0.80) {
      this.dir = 1
      this.anchor = this.extremum
      this.extremum = val
      flashed = true
    }

    if (flashed) this.flashTimes.push(this.nowS)
    const over = this.flashTimes.length > maxFlashes
    this.clamped = over
    if (over) {
      this.exposureGain = Math.max(floorGain, this.exposureGain * 0.65)
    } else {
      const alpha = Math.max(0, Math.min(1, dtS / 0.6))
      this.exposureGain = Math.min(1.0, this.exposureGain + (1.0 - this.exposureGain) * alpha)
    }
    return this.exposureGain
  }
}

// 7 perceptual audio band edges (Hz), matching `audio-analyze`
const BAND_EDGES = [
  [20, 60],     // sub
  [60, 250],    // bass
  [250, 500],   // low_mid
  [500, 2000],  // mid
  [2000, 4000], // upper_mid
  [4000, 8000], // presence
  [8000, 18000],// air
]

export class LiveAudioTelemetry {
  constructor() {
    this.ctx = null
    this.analyser = null
    this.freqData = null
    this.audioEl = null
    this.mediaSource = null
    this.micStream = null
    this.micSource = null
    this.mode = 'synthetic' // 'track' | 'mic' | 'synthetic'
    this.bpm = 128
    this.reactivity = 1.45
    this.bands = new Float32Array(7)
    this.rawPrev = new Float32Array(7)
    this.bandFloor = new Float32Array(7).fill(0.12)
    this.bandCeil = new Float32Array(7).fill(0.85)
    this.peak = 0.0
    this.beatPos = 0.0
    this.dropUrgency = 0.0
    this.energyDelta = 0.0
    this._connectedAudioEl = null
  }

  ensureContext() {
    if (!this.ctx) {
      const AC = window.AudioContext || window.webkitAudioContext
      this.ctx = new AC()
      this.analyser = this.ctx.createAnalyser()
      this.analyser.fftSize = 2048
      this.analyser.smoothingTimeConstant = 0.45
      this.freqData = new Uint8Array(this.analyser.frequencyBinCount)
    }
    if (this.ctx.state === 'suspended') {
      this.ctx.resume().catch(() => {})
    }
  }

  attachAudioElement(audioEl) {
    if (!audioEl) return
    this.audioEl = audioEl
    this.ensureContext()
    if (this._connectedAudioEl !== audioEl) {
      try {
        this.mediaSource = this.ctx.createMediaElementSource(audioEl)
        this.mediaSource.connect(this.analyser)
        this.analyser.connect(this.ctx.destination)
        this._connectedAudioEl = audioEl
      } catch {
        // Already connected on hot reload
      }
    }
    this.mode = 'track'
  }

  async enableMic() {
    this.ensureContext()
    if (this.micStream) {
      this.mode = 'mic'
      return true
    }
    const stream = await navigator.mediaDevices.getUserMedia({ audio: true })
    this.micStream = stream
    this.micSource = this.ctx.createMediaStreamSource(stream)
    this.micSource.connect(this.analyser)
    this.mode = 'mic'
    return true
  }

  disableMic() {
    if (this.micSource) {
      try { this.micSource.disconnect() } catch {}
      this.micSource = null
    }
    if (this.micStream) {
      this.micStream.getTracks().forEach((t) => t.stop())
      this.micStream = null
    }
    if (this.mode === 'mic') this.mode = 'synthetic'
  }

  setMode(mode) {
    if (mode !== 'mic') this.disableMic()
    this.mode = mode
  }

  destroy() {
    this.disableMic()
    if (this.mediaSource) {
      try { this.mediaSource.disconnect() } catch {}
      this.mediaSource = null
    }
    this._connectedAudioEl = null
    if (this.ctx) {
      try { this.ctx.close() } catch {}
      this.ctx = null
      this.analyser = null
    }
  }

  sample(timeSec) {
    const react = Math.max(0.2, Math.min(3.0, this.reactivity))
    const usingLiveAudio =
      (this.mode === 'track' && this.audioEl && !this.audioEl.paused && this.analyser) ||
      (this.mode === 'mic' && this.micStream && this.analyser)

    if (usingLiveAudio) {
      this.analyser.getByteFrequencyData(this.freqData)
      const sr = this.ctx.sampleRate || 48000
      const binHz = sr / this.analyser.fftSize
      let peakSum = 0

      for (let b = 0; b < 7; b++) {
        const lo = Math.max(1, Math.floor(BAND_EDGES[b][0] / binHz))
        const hi = Math.min(this.freqData.length - 1, Math.ceil(BAND_EDGES[b][1] / binHz))
        let acc = 0
        let cnt = 0
        for (let i = lo; i <= hi; i++) {
          acc += this.freqData[i] / 255.0
          cnt++
        }
        const raw = cnt > 0 ? acc / cnt : 0
        // Adaptive sliding floor/ceiling so loud mastered dubstep pumps 0.05 -> 1.0!
        this.bandFloor[b] = this.bandFloor[b] * 0.992 + Math.min(raw, this.bandFloor[b] + 0.02) * 0.008
        this.bandCeil[b] = Math.max(
          this.bandFloor[b] + 0.16,
          this.bandCeil[b] * 0.995 + Math.max(raw, this.bandCeil[b] - 0.01) * 0.005
        )
        const adap = Math.max(0, Math.min(1, (raw - this.bandFloor[b]) / (this.bandCeil[b] - this.bandFloor[b])))
        const blended = 0.72 * adap + 0.28 * raw
        const transient = Math.max(0, blended - this.rawPrev[b]) * 1.6
        this.rawPrev[b] = blended
        const target = Math.min(1.0, (Math.pow(blended, 1.25) + transient) * react)
        const alpha = target > this.bands[b] ? 0.85 : 0.24
        this.bands[b] = this.bands[b] + (target - this.bands[b]) * alpha
        peakSum = Math.max(peakSum, this.bands[b])
      }
      this.peak = peakSum
      const tAudio = this.mode === 'track' && this.audioEl ? this.audioEl.currentTime : timeSec
      this.beatPos = tAudio * (this.bpm / 60.0)
      const barRem = 16.0 - (this.beatPos % 16.0)
      this.dropUrgency = barRem < 4.0 ? Math.pow(1.0 - barRem / 4.0, 2.0) * 0.75 : 0.0
      this.energyDelta = this.bands[0] - 0.45
    } else {
      // Lively rhythmic synthetic beat clock so the stage pops immediately even without audio!
      const beat = timeSec * (this.bpm / 60.0)
      this.beatPos = beat
      const bf = beat - Math.floor(beat)
      const kick = Math.exp(-bf * 5.2)
      const hat = Math.exp(-((beat * 2.0) % 1.0) * 6.5)
      const synthBands = [
        Math.min(1, (0.12 + 0.88 * kick) * react),
        Math.min(1, (0.18 + 0.75 * kick + 0.12 * Math.sin(timeSec * 2.1)) * react),
        Math.min(1, (0.20 + 0.45 * Math.sin(timeSec * 1.7) * 0.5 + 0.35 * kick) * react),
        Math.min(1, (0.22 + 0.48 * (0.5 + 0.5 * Math.sin(timeSec * 3.1))) * react),
        Math.min(1, (0.18 + 0.45 * (0.5 + 0.5 * Math.cos(timeSec * 2.4))) * react),
        Math.min(1, (0.14 + 0.72 * hat) * react),
        Math.min(1, (0.10 + 0.65 * hat) * react),
      ]
      for (let b = 0; b < 7; b++) {
        this.bands[b] = synthBands[b]
      }
      this.peak = Math.max(this.bands[0], this.bands[5])
      const barRem = 16.0 - (beat % 16.0)
      this.dropUrgency = barRem < 4.0 ? Math.pow(1.0 - barRem / 4.0, 2.0) : 0.0
      this.energyDelta = kick - 0.4
    }
  }
}

function readSignal(tel, sig) {
  switch (sig) {
    case 'audio.band.sub': return tel.bands[0]
    case 'audio.band.bass': return tel.bands[1]
    case 'audio.band.low_mid': return tel.bands[2]
    case 'audio.band.mid': return tel.bands[3]
    case 'audio.band.upper_mid': return tel.bands[4]
    case 'audio.band.presence': return tel.bands[5]
    case 'audio.band.air': return tel.bands[6]
    case 'audio.master.peak_l':
    case 'audio.master.peak_r': return tel.peak
    case 'audio.beat_frac': return tel.beatPos - Math.floor(tel.beatPos)
    case 'lookahead.drop_urgency': return tel.dropUrgency
    default: return 0
  }
}

export class BrowserVisualStage {
  constructor(canvas, audioTelemetry) {
    this.canvas = canvas
    this.audio = audioTelemetry || new LiveAudioTelemetry()
    this.backend = 'initializing' // 'webgpu' | 'webgl2' | 'error'
    this.error = null
    this.project = null
    this.shaderBundle = null
    this.localUniformOverrides = new Map() // instant 0ms UI slider responsiveness
    this.bindingSmoothed = new Map()
    this.running = false
    this.rafId = 0
    this.startTimeMs = performance.now()
    this.lastFrameMs = performance.now()
    this.fps = 60
    this.frameCount = 0
    this.fpsTickMs = performance.now()
    this.uniformData = new Float32Array(UNIFORM_FLOATS)
    this.blitGainData = new Float32Array([1.0, 0.0, 0.0, 0.0])
    this.governor = new BrowserPhotosensitivityGovernor()
    this.exposureGain = 1.0

    // Backend handles
    this.gpu = null
    this.gl = null
    this.curDst = 0
  }

  async init() {
    // Prefer native WebGPU when available (secure context: localhost / HTTPS)
    if (typeof navigator !== 'undefined' && navigator.gpu) {
      try {
        const adapter = await navigator.gpu.requestAdapter({ powerPreference: 'high-performance' })
        if (adapter) {
          const device = await adapter.requestDevice()
          const context = this.canvas.getContext('webgpu')
          if (context) {
            const format = navigator.gpu.getPreferredCanvasFormat()
            context.configure({ device, format, alphaMode: 'opaque' })
            this.gpu = {
              device,
              context,
              format,
              pipeline: null,
              blitPipeline: null,
              bgl: null,
              uniformBuf: device.createBuffer({
                size: UNIFORM_FLOATS * 4,
                usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST,
              }),
              blitGainBuf: device.createBuffer({
                size: 16,
                usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST,
              }),
              sampler: device.createSampler({ magFilter: 'linear', minFilter: 'linear' }),
              textures: null,
              views: null,
              bindGroups: null,
              blitBindGroups: null,
              w: 0,
              h: 0,
            }
            this._buildWebGpuBlitPipeline()
            this.backend = 'webgpu'
            return 'webgpu'
          }
        }
      } catch (e) {
        console.warn('WebGPU init skipped, falling back to WebGL2:', e)
      }
    }

    // Automatic WebGL2 fallback — works on EVERY plain-HTTP 192.168.0.x LAN device (Pi-5, TV, phones)!
    const gl = this.canvas.getContext('webgl2', {
      antialias: false,
      depth: false,
      stencil: false,
      preserveDrawingBuffer: false,
      powerPreference: 'high-performance',
    })
    if (!gl) {
      this.backend = 'error'
      this.error = 'Neither WebGPU nor WebGL2 is available in this browser.'
      return 'error'
    }
    const ubo = gl.createBuffer()
    gl.bindBuffer(gl.UNIFORM_BUFFER, ubo)
    gl.bufferData(gl.UNIFORM_BUFFER, UNIFORM_FLOATS * 4, gl.DYNAMIC_DRAW)
    const vao = gl.createVertexArray()
    this.gl = {
      gl,
      ubo,
      vao,
      program: null,
      samplerLoc: null,
      fbos: null,
      textures: null,
      w: 0,
      h: 0,
    }
    this.backend = 'webgl2'
    return 'webgl2'
  }

  _buildWebGpuBlitPipeline() {
    const { device, format } = this.gpu
    const blitWgsl = `
struct Out { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
struct BlitGain { gain_pad: vec4<f32> };
@vertex fn vs(@builtin(vertex_index) vid: u32) -> Out {
  var pos = array<vec2<f32>, 3>(vec2(-1.0, -3.0), vec2(-1.0, 1.0), vec2(3.0, 1.0));
  var o: Out;
  let p = pos[vid];
  o.pos = vec4<f32>(p, 0.0, 1.0);
  o.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
  return o;
}
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> bg: BlitGain;
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
  let c = textureSample(tex, samp, in.uv);
  let g = clamp(bg.gain_pad.x, 0.15, 1.0);
  return vec4<f32>(c.rgb * g, c.a);
}
`
    const mod = device.createShaderModule({ code: blitWgsl })
    this.gpu.blitPipeline = device.createRenderPipeline({
      layout: 'auto',
      vertex: { module: mod, entryPoint: 'vs' },
      fragment: { module: mod, entryPoint: 'fs', targets: [{ format }] },
    })
  }

  _ensureTargets(w, h) {
    if (this.backend === 'webgpu' && this.gpu) {
      if (this.gpu.w === w && this.gpu.h === h && this.gpu.textures) return
      if (this.gpu.textures) this.gpu.textures.forEach((t) => t.destroy())
      const { device, sampler, uniformBuf, bgl, blitPipeline } = this.gpu
      const makeTex = () =>
        device.createTexture({
          size: [w, h, 1],
          format: 'rgba8unorm',
          usage:
            GPUTextureUsage.RENDER_ATTACHMENT |
            GPUTextureUsage.TEXTURE_BINDING |
            GPUTextureUsage.COPY_SRC,
        })
      const t0 = makeTex()
      const t1 = makeTex()
      const v0 = t0.createView()
      const v1 = t1.createView()
      this.gpu.textures = [t0, t1]
      this.gpu.views = [v0, v1]
      this.gpu.w = w
      this.gpu.h = h
      if (bgl) {
        this.gpu.bindGroups = [
          device.createBindGroup({
            layout: bgl,
            entries: [
              { binding: 0, resource: { buffer: uniformBuf } },
              { binding: 1, resource: v1 },
              { binding: 2, resource: sampler },
            ],
          }),
          device.createBindGroup({
            layout: bgl,
            entries: [
              { binding: 0, resource: { buffer: uniformBuf } },
              { binding: 1, resource: v0 },
              { binding: 2, resource: sampler },
            ],
          }),
        ]
      }
      const blitLayout = blitPipeline.getBindGroupLayout(0)
      const { blitGainBuf } = this.gpu
      this.gpu.blitBindGroups = [
        device.createBindGroup({
          layout: blitLayout,
          entries: [
            { binding: 0, resource: v0 },
            { binding: 1, resource: sampler },
            { binding: 2, resource: { buffer: blitGainBuf } },
          ],
        }),
        device.createBindGroup({
          layout: blitLayout,
          entries: [
            { binding: 0, resource: v1 },
            { binding: 1, resource: sampler },
            { binding: 2, resource: { buffer: blitGainBuf } },
          ],
        }),
      ]
    } else if (this.backend === 'webgl2' && this.gl) {
      if (this.gl.w === w && this.gl.h === h && this.gl.fbos) return
      const { gl } = this.gl
      if (this.gl.fbos) this.gl.fbos.forEach((f) => gl.deleteFramebuffer(f))
      if (this.gl.textures) this.gl.textures.forEach((t) => gl.deleteTexture(t))
      const makePair = () => {
        const tex = gl.createTexture()
        gl.bindTexture(gl.TEXTURE_2D, tex)
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR)
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR)
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null)
        const fbo = gl.createFramebuffer()
        gl.bindFramebuffer(gl.FRAMEBUFFER, fbo)
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0)
        gl.clearColor(0, 0, 0, 1)
        gl.clear(gl.COLOR_BUFFER_BIT)
        return { tex, fbo }
      }
      const p0 = makePair()
      const p1 = makePair()
      gl.bindFramebuffer(gl.FRAMEBUFFER, null)
      this.gl.textures = [p0.tex, p1.tex]
      this.gl.fbos = [p0.fbo, p1.fbo]
      this.gl.w = w
      this.gl.h = h
    }
  }

  setProject(project) {
    this.project = project
  }

  setLocalUniform(name, value) {
    this.localUniformOverrides.set(name, Number(value))
  }

  clearLocalUniforms() {
    this.localUniformOverrides.clear()
  }

  setShaderBundle(shaderBundle) {
    if (!shaderBundle || !shaderBundle.bundle) return
    const key = `${shaderBundle.entry_point}|${shaderBundle.bundle.wgsl}`
    if (this._lastShaderKey === key) return
    this._lastShaderKey = key
    this.shaderBundle = shaderBundle
    this.error = null

    if (this.backend === 'webgpu' && this.gpu) {
      try {
        const { device } = this.gpu
        const bgl = device.createBindGroupLayout({
          entries: [
            { binding: 0, visibility: GPUShaderStage.VERTEX | GPUShaderStage.FRAGMENT, buffer: { type: 'uniform' } },
            { binding: 1, visibility: GPUShaderStage.FRAGMENT, texture: { sampleType: 'float' } },
            { binding: 2, visibility: GPUShaderStage.FRAGMENT, sampler: { type: 'filtering' } },
          ],
        })
        const mod = device.createShaderModule({ code: shaderBundle.bundle.wgsl })
        const pipeline = device.createRenderPipeline({
          layout: device.createPipelineLayout({ bindGroupLayouts: [bgl] }),
          vertex: { module: mod, entryPoint: 'vs_main' },
          fragment: {
            module: mod,
            entryPoint: shaderBundle.bundle.entry_point || 'fs_main',
            targets: [{ format: 'rgba8unorm' }],
          },
        })
        this.gpu.bgl = bgl
        this.gpu.pipeline = pipeline
        this.gpu.w = 0 // force bind-group refresh
      } catch (e) {
        this.error = `WebGPU pipeline error: ${e.message || e}`
      }
    } else if (this.backend === 'webgl2' && this.gl) {
      try {
        const { gl } = this.gl
        const compile = (type, src) => {
          const s = gl.createShader(type)
          gl.shaderSource(s, src)
          gl.compileShader(s)
          if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
            const log = gl.getShaderInfoLog(s)
            gl.deleteShader(s)
            throw new Error(log || 'GLSL compile failed')
          }
          return s
        }
        const vs = compile(gl.VERTEX_SHADER, shaderBundle.bundle.glsl_vs)
        const fs = compile(gl.FRAGMENT_SHADER, shaderBundle.bundle.glsl_fs)
        const prog = gl.createProgram()
        gl.attachShader(prog, vs)
        gl.attachShader(prog, fs)
        gl.linkProgram(prog)
        gl.deleteShader(vs)
        gl.deleteShader(fs)
        if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
          const log = gl.getProgramInfoLog(prog)
          gl.deleteProgram(prog)
          throw new Error(log || 'GLSL link failed')
        }
        const blockIdx = gl.getUniformBlockIndex(prog, shaderBundle.bundle.uniform_block_name)
        if (blockIdx !== gl.INVALID_INDEX) {
          gl.uniformBlockBinding(prog, blockIdx, 0)
        }
        const samplerLoc = gl.getUniformLocation(prog, shaderBundle.bundle.sampler_name)
        if (this.gl.program) gl.deleteProgram(this.gl.program)
        this.gl.program = prog
        this.gl.samplerLoc = samplerLoc
      } catch (e) {
        this.error = `WebGL2 shader error: ${e.message || e}`
      }
    }
  }

  _fillUniforms(timeSec, dtMs, w, h) {
    this.audio.sample(timeSec)
    // Evaluate live browser ITU-R BT.1702 photosensitivity governor on rapid audio-driven energy swings
    const flashProxy = Math.max(
      this.audio.peak,
      0.5 * (this.audio.bands[0] + this.audio.bands[5])
    )
    this.exposureGain = this.governor.step(flashProxy, this.project?.safety, dtMs)
    this.blitGainData[0] = this.exposureGain

    const u = this.uniformData
    u[0] = timeSec
    u[1] = this.audio.beatPos
    u[2] = this.audio.bpm
    // Keep shader `u_gain()` at 1.0 and apply post-compositor `exposureGain` in blit/canvas
    // so rogue shaders ignoring `u_gain()` are clamped without double-darkening honest shaders.
    u[3] = 1.0

    u[4] = w
    u[5] = h
    u[6] = this.audio.dropUrgency
    u[7] = this.audio.energyDelta

    u[8] = this.audio.bands[0]
    u[9] = this.audio.bands[1]
    u[10] = this.audio.bands[2]
    u[11] = this.audio.bands[3]

    u[12] = this.audio.bands[4]
    u[13] = this.audio.bands[5]
    u[14] = this.audio.bands[6]
    u[15] = this.audio.peak

    // 8 Post-Human synth_probes channels (2 x vec4) — filled from live 7-band + peak physics proxies
    u[16] = this.audio.bands[0]
    u[17] = this.audio.bands[1]
    u[18] = this.audio.bands[2]
    u[19] = this.audio.bands[3]
    u[20] = this.audio.bands[4]
    u[21] = this.audio.bands[5]
    u[22] = this.audio.bands[6]
    u[23] = this.audio.peak

    // Evaluate active layer params + SignalBindings
    const bound = new Map()
    const bindings = this.project?.bindings || []
    const dt = Math.max(1.0, dtMs)
    for (const b of bindings) {
      if (!b.enabled) continue
      const raw = Math.max(0, Math.min(1, readSignal(this.audio, b.source_signal)))
      let shaped = raw
      const curve = b.curve || { kind: 'linear' }
      if (curve.kind === 'exp') {
        shaped = Math.pow(raw, Math.max(0.1, Math.min(8.0, curve.power ?? 2.0)))
      } else if (curve.kind === 'smoothstep') {
        shaped = raw * raw * (3.0 - 2.0 * raw)
      } else if (curve.kind === 'attack_release') {
        const prev = this.bindingSmoothed.has(b.id) ? this.bindingSmoothed.get(b.id) : raw
        const tau = raw > prev ? Math.max(1, curve.attack_ms ?? 15) : Math.max(1, curve.release_ms ?? 140)
        const coeff = 1.0 - Math.exp(-dt / tau)
        shaped = prev + (raw - prev) * coeff
        this.bindingSmoothed.set(b.id, shaped)
      }
      const lo = Array.isArray(b.range) ? b.range[0] : 0
      const hi = Array.isArray(b.range) ? b.range[1] : 1
      bound.set(b.target_path, lo + (hi - lo) * shaped)
    }

    const activeLayer =
      this.project?.layers?.find((l) => l.enabled && l.source?.kind !== 'vector_overlay') ||
      this.project?.layers?.[0] ||
      null
    const params =
      this.shaderBundle?.bundle?.manifest?.params || activeLayer?.manifest?.params || []
    const storedUniforms = activeLayer?.source?.uniforms || activeLayer?.source?.inputs || {}
    const layerId = activeLayer?.id || 'bg'

    for (let i = 0; i < 16; i++) {
      const spec = params[i]
      if (!spec) {
        u[24 + i] = 0
        continue
      }
      const path = `scene.layer.${layerId}.uniform.${spec.name}`
      let val = spec.default ?? 0
      if (bound.has(path)) {
        val = bound.get(path)
      } else if (this.localUniformOverrides.has(spec.name)) {
        val = this.localUniformOverrides.get(spec.name)
      } else if (typeof storedUniforms[spec.name] === 'number') {
        val = storedUniforms[spec.name]
      }
      u[24 + i] = val
    }
  }

  _stepFrame(nowMs) {
    const dtMs = nowMs - this.lastFrameMs
    this.lastFrameMs = nowMs
    const timeSec = (nowMs - this.startTimeMs) * 0.001

    this.frameCount++
    if (nowMs - this.fpsTickMs >= 500) {
      this.fps = Math.round((this.frameCount * 1000) / (nowMs - this.fpsTickMs))
      this.frameCount = 0
      this.fpsTickMs = nowMs
    }

    const dpr = Math.min(window.devicePixelRatio || 1, 1.5)
    const rect = this.canvas.getBoundingClientRect()
    let rawW = Math.max(160, rect.width * dpr)
    let rawH = Math.max(90, rect.height * dpr)
    const pxArea = rawW * rawH
    if (pxArea > MAX_STAGE_PIXELS) {
      const scale = Math.sqrt(MAX_STAGE_PIXELS / pxArea)
      rawW *= scale
      rawH *= scale
    }
    const w = Math.max(160, Math.floor(rawW) & ~1)
    const h = Math.max(90, Math.floor(rawH) & ~1)
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w
      this.canvas.height = h
    }

    this._fillUniforms(timeSec, dtMs, w, h)

    if (this.backend === 'webgpu' && this.gpu && this.gpu.pipeline) {
      this._ensureTargets(w, h)
      const { device, context, pipeline, blitPipeline, uniformBuf, blitGainBuf, views, bindGroups, blitBindGroups } = this.gpu
      device.queue.writeBuffer(uniformBuf, 0, this.uniformData)
      device.queue.writeBuffer(blitGainBuf, 0, this.blitGainData)
      const dst = this.curDst
      const enc = device.createCommandEncoder()
      {
        const pass = enc.beginRenderPass({
          colorAttachments: [{
            view: views[dst],
            loadOp: 'clear',
            storeOp: 'store',
            clearValue: { r: 0, g: 0, b: 0, a: 1 },
          }],
        })
        pass.setPipeline(pipeline)
        pass.setBindGroup(0, bindGroups[dst])
        pass.draw(3)
        pass.end()
      }
      {
        const swapView = context.getCurrentTexture().createView()
        const pass = enc.beginRenderPass({
          colorAttachments: [{
            view: swapView,
            loadOp: 'clear',
            storeOp: 'store',
            clearValue: { r: 0, g: 0, b: 0, a: 1 },
          }],
        })
        pass.setPipeline(blitPipeline)
        pass.setBindGroup(0, blitBindGroups[dst])
        pass.draw(3)
        pass.end()
      }
      device.queue.submit([enc.finish()])
      this.curDst = 1 - dst
    } else if (this.backend === 'webgl2' && this.gl && this.gl.program) {
      this._ensureTargets(w, h)
      const { gl, ubo, vao, program, samplerLoc, fbos, textures } = this.gl
      const dst = this.curDst
      const src = 1 - dst

      gl.bindBuffer(gl.UNIFORM_BUFFER, ubo)
      gl.bufferSubData(gl.UNIFORM_BUFFER, 0, this.uniformData)
      gl.bindBufferBase(gl.UNIFORM_BUFFER, 0, ubo)

      gl.bindFramebuffer(gl.FRAMEBUFFER, fbos[dst])
      gl.viewport(0, 0, w, h)
      gl.useProgram(program)
      gl.bindVertexArray(vao)

      gl.activeTexture(gl.TEXTURE0)
      gl.bindTexture(gl.TEXTURE_2D, textures[src])
      if (samplerLoc !== null) gl.uniform1i(samplerLoc, 0)

      gl.drawArrays(gl.TRIANGLES, 0, 3)

      // Blit ping-pong FBO straight to screen canvas + apply post-compositor BT.1702 damping!
      gl.bindFramebuffer(gl.READ_FRAMEBUFFER, fbos[dst])
      gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, null)
      gl.blitFramebuffer(0, 0, w, h, 0, 0, w, h, gl.COLOR_BUFFER_BIT, gl.NEAREST)
      gl.bindFramebuffer(gl.FRAMEBUFFER, null)
      const nextFilter = this.exposureGain < 0.995 ? `brightness(${this.exposureGain.toFixed(3)})` : ''
      if (this.canvas.style.filter !== nextFilter) {
        this.canvas.style.filter = nextFilter
      }
      this.curDst = 1 - dst
    }
  }

  start() {
    if (this.running) return
    this.running = true
    const tick = (now) => {
      if (!this.running) return
      this._stepFrame(now)
      this.rafId = requestAnimationFrame(tick)
    }
    this.rafId = requestAnimationFrame(tick)
  }

  stop() {
    this.running = false
    if (this.rafId) cancelAnimationFrame(this.rafId)
    this.rafId = 0
  }

  destroy() {
    this.stop()
    if (this.canvas?.style) this.canvas.style.filter = ''
    if (this.gpu?.textures) this.gpu.textures.forEach((t) => t.destroy())
    if (this.gpu?.uniformBuf) this.gpu.uniformBuf.destroy()
    if (this.gpu?.blitGainBuf) this.gpu.blitGainBuf.destroy()
    if (this.gl) {
      const { gl, fbos, textures, program, ubo, vao } = this.gl
      if (fbos) fbos.forEach((f) => gl.deleteFramebuffer(f))
      if (textures) textures.forEach((t) => gl.deleteTexture(t))
      if (program) gl.deleteProgram(program)
      if (ubo) gl.deleteBuffer(ubo)
      if (vao) gl.deleteVertexArray(vao)
    }
  }
}
