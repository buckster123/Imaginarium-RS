<template>
  <div v-if="isTactile" class="tactile-card">
    <div class="tactile-hdr">
      <div>
        <strong class="tactile-title">{{ canvasMeta.title }}</strong>
        <span class="muted mono tactile-hint">{{ canvasMeta.hint }}</span>
      </div>
      <div class="row-gap">
        <span class="mono badge">{{ statusReadout }}</span>
        <button class="btn btn-sm btn-primary" @click="$emit('audition')">⚡ Hear</button>
      </div>
    </div>

    <div class="canvas-wrap">
      <canvas
        ref="canvasRef"
        width="560"
        height="220"
        class="tactile-canvas"
        @pointerdown="onPointerDown"
        @pointermove="onPointerMove"
        @pointerup="onPointerUp"
        @pointerleave="onPointerUp"
      ></canvas>
    </div>

    <!-- Extra quick brush / mode strip for Partial-Flock & Eigen-Mesh -->
    <div v-if="modelId === 'partial_flock'" class="tactile-footer mono">
      <button
        class="btn btn-sm"
        :class="{ 'btn-primary': flockTool === 'well' }"
        @click="flockTool = 'well'"
      >
        ✦ Gravity Well
      </button>
      <button
        class="btn btn-sm"
        :class="{ 'btn-primary': flockTool === 'repulsor' }"
        @click="flockTool = 'repulsor'"
      >
        ⊘ Repulsor Wall
      </button>
      <button class="btn btn-sm" @click="clearFlockTools">Reset Field</button>
      <span class="muted">Drag on starfield (or Shift+Drag for Repulsor)</span>
    </div>

    <div v-else-if="modelId === 'eigen_mesh'" class="tactile-footer mono">
      <button
        class="btn btn-sm"
        :class="{ 'btn-primary': meshTool === 'strike' }"
        @click="meshTool = 'strike'"
      >
        ◎ Strike / Exciter
      </button>
      <button
        class="btn btn-sm"
        :class="{ 'btn-primary': meshTool === 'stiff' }"
        @click="meshTool = 'stiff'"
      >
        ▲ Paint Stiff Pin
      </button>
      <button
        class="btn btn-sm"
        :class="{ 'btn-primary': meshTool === 'soft' }"
        @click="meshTool = 'soft'"
      >
        ▼ Paint Soft Damper
      </button>
      <span class="muted">Click/drag tank to sculpt 2D FDTD matter live</span>
    </div>

    <div v-else-if="modelId === 'chimera_splice'" class="tactile-footer mono">
      <span class="gene-chip g1">Gene 1: Excitation {{ Math.round(param('excitation_mix', 0.35) * 100) }}%</span>
      <span class="gene-chip g2">Gene 2: Pitch {{ Math.round(param('pitch_contour_amt', 0.65) * 100) }}%</span>
      <span class="gene-chip g3">Gene 3: Body {{ param('body_shift_oct', 0).toFixed(2) }} oct</span>
      <span class="gene-chip g4">Gene 4: Rough {{ Math.round(param('harmonic_roughness', 0.2) * 100) }}%</span>
    </div>
  </div>
</template>

<script setup>
import { ref, computed, onMounted, onBeforeUnmount, watch } from 'vue'

const props = defineProps({
  modelId: { type: String, required: true },
  params: { type: Object, default: () => ({}) },
  probes: { type: Object, default: () => ({}) },
})

const emit = defineEmits(['set-params', 'audition'])

const TACTILE_MODELS = ['hyper_matrix', 'partial_flock', 'eigen_mesh', 'airway_vox', 'chimera_splice']
const isTactile = computed(() => TACTILE_MODELS.includes(props.modelId))

const canvasRef = ref(null)
const dragging = ref(false)
const flockTool = ref('well')
const meshTool = ref('strike')
let rafId = 0
let visObserver = null
let tSec = 0
let lastCommitMs = 0
let localXY = { x: 0.5, y: 0.5 }
let ripples = []

// Deterministic 256 stars for Partial-Flock canvas
const stars = Array.from({ length: 256 }, (_, i) => ({
  x: ((i * 37) % 256) / 256,
  y: ((i * 97 + 13) % 256) / 256,
  vx: (((i * 19) % 100) / 100 - 0.5) * 0.004,
  vy: (((i * 53) % 100) / 100 - 0.5) * 0.004,
  hue: 185 + ((i * 7) % 130),
}))

function param(id, fallback) {
  const v = props.params?.[id]
  return typeof v === 'number' && Number.isFinite(v) ? v : fallback
}

const canvasMeta = computed(() => {
  switch (props.modelId) {
    case 'hyper_matrix':
      return {
        title: 'Topology DNA Map (16×16 Continuous Morph)',
        hint: 'Drag cursor between the 4 circuit islands',
      }
    case 'partial_flock':
      return {
        title: '256-Partial Autonomous Starfield',
        hint: 'Paint Gravity Wells or Zero-EQ Spectral Repulsor Walls',
      }
    case 'eigen_mesh':
      return {
        title: '32×32 2D FDTD Acoustic Ripple Tank',
        hint: 'Click to strike surface or paint stiff/soft material zones',
      }
    case 'airway_vox':
      return {
        title: 'Vocal Tract Vowel Space (F1 / F2)',
        hint: 'Drag tongue position across i · e · a · o · u formants',
      }
    case 'chimera_splice':
      return {
        title: '4-Gene Sub-Acoustic DNA Helix',
        hint: 'Drag X = Body Formant Shift · Y = Overtone Roughness',
      }
    default:
      return { title: '', hint: '' }
  }
})

const statusReadout = computed(() => {
  switch (props.modelId) {
    case 'hyper_matrix':
      return `X=${param('morph_x', 0).toFixed(2)} Y=${param('morph_y', 0).toFixed(2)} · LP=${Math.round(param('polish_lp_hz', 6800))}Hz`
    case 'partial_flock': {
      const rep = param('repulsor_hz', 0)
      return rep > 30
        ? `Well=(${param('well_x', 0.5).toFixed(2)},${param('well_y', 0.5).toFixed(2)}) · Wall=${Math.round(rep)}Hz`
        : `Well=(${param('well_x', 0.5).toFixed(2)},${param('well_y', 0.5).toFixed(2)}) · Pull=${param('well_strength', 0).toFixed(2)}`
    }
    case 'eigen_mesh':
      return `Strike=(${param('strike_x', 0.38).toFixed(2)},${param('strike_y', 0.42).toFixed(2)}) · Brush=${param('stiff_brush', 0).toFixed(2)}`
    case 'airway_vox':
      return `Tongue=(${param('tongue_x', 0.5).toFixed(2)}, ${param('tongue_y', 0.5).toFixed(2)})`
    case 'chimera_splice':
      return `Body=${param('body_shift_oct', 0).toFixed(2)}oct · Rough=${param('harmonic_roughness', 0.2).toFixed(2)}`
    default:
      return ''
  }
})

function pointerNorm(ev) {
  const el = canvasRef.value
  if (!el) return { x: 0.5, y: 0.5 }
  const rect = el.getBoundingClientRect()
  const x = Math.max(0.02, Math.min(0.98, (ev.clientX - rect.left) / rect.width))
  const y = Math.max(0.02, Math.min(0.98, (ev.clientY - rect.top) / rect.height))
  return { x, y }
}

function applyGesture(ev, forceCommit) {
  const { x, y } = pointerNorm(ev)
  localXY = { x, y }
  const now = performance.now()
  if (!forceCommit && now - lastCommitMs < 95) return
  lastCommitMs = now

  if (props.modelId === 'hyper_matrix') {
    emit('set-params', { morph_x: Number(x.toFixed(3)), morph_y: Number(y.toFixed(3)) })
  } else if (props.modelId === 'partial_flock') {
    const useRep = ev.shiftKey || flockTool.value === 'repulsor'
    if (useRep) {
      const hz = Math.round(80 * Math.pow(100, x))
      emit('set-params', { repulsor_hz: hz, repulsor_strength: Number((1.4 - y * 0.9).toFixed(2)) })
    } else {
      emit('set-params', {
        well_x: Number(x.toFixed(3)),
        well_y: Number(y.toFixed(3)),
        well_strength: 0.95,
      })
    }
  } else if (props.modelId === 'eigen_mesh') {
    if (ev.shiftKey || meshTool.value === 'stiff' || meshTool.value === 'soft') {
      const brush = meshTool.value === 'soft' ? -0.85 : 0.85
      emit('set-params', {
        stiff_x: Number(x.toFixed(3)),
        stiff_y: Number(y.toFixed(3)),
        stiff_brush: brush,
      })
    } else {
      ripples.push({ x, y, r: 0.02, alpha: 1.0 })
      emit('set-params', {
        strike_x: Number(Math.max(0.08, Math.min(0.92, x)).toFixed(3)),
        strike_y: Number(Math.max(0.08, Math.min(0.92, y)).toFixed(3)),
      })
    }
  } else if (props.modelId === 'airway_vox') {
    emit('set-params', { tongue_x: Number(x.toFixed(3)), tongue_y: Number((1 - y).toFixed(3)) })
  } else if (props.modelId === 'chimera_splice') {
    const shift = Number(((x - 0.5) * 3.0).toFixed(2))
    const rough = Number((1 - y).toFixed(3))
    emit('set-params', { body_shift_oct: shift, harmonic_roughness: rough })
  }
}

function clearFlockTools() {
  emit('set-params', { well_strength: 0.0, repulsor_hz: 0.0 })
}

function onPointerDown(ev) {
  dragging.value = true
  ev.target.setPointerCapture?.(ev.pointerId)
  applyGesture(ev, true)
}

function onPointerMove(ev) {
  if (!dragging.value) return
  applyGesture(ev, false)
}

function onPointerUp(ev) {
  if (!dragging.value) return
  dragging.value = false
  applyGesture(ev, true)
}

function shouldAnimate() {
  const el = canvasRef.value
  return Boolean(el && isTactile.value && !document.hidden && el.offsetParent !== null)
}

function ensureAnimLoop() {
  if (!rafId && shouldAnimate()) {
    rafId = requestAnimationFrame(drawFrame)
  }
}

function drawFrame() {
  rafId = 0
  const el = canvasRef.value
  if (!el || !isTactile.value || document.hidden || el.offsetParent === null) {
    return
  }
  const ctx = el.getContext('2d')
  const w = el.width
  const h = el.height
  tSec += 0.016

  ctx.fillStyle = '#090d14'
  ctx.fillRect(0, 0, w, h)

  if (props.modelId === 'hyper_matrix') {
    drawHyperMatrix(ctx, w, h)
  } else if (props.modelId === 'partial_flock') {
    drawPartialFlock(ctx, w, h)
  } else if (props.modelId === 'eigen_mesh') {
    drawEigenMesh(ctx, w, h)
  } else if (props.modelId === 'airway_vox') {
    drawAirwayVox(ctx, w, h)
  } else if (props.modelId === 'chimera_splice') {
    drawChimeraHelix(ctx, w, h)
  }
  rafId = requestAnimationFrame(drawFrame)
}

function drawHyperMatrix(ctx, w, h) {
  const islands = [
    { x: 0.14, y: 0.18, color: '#38bdf8', label: 'FM Marimba' },
    { x: 0.86, y: 0.18, color: '#a78bfa', label: 'Bowed Cello' },
    { x: 0.14, y: 0.82, color: '#34d399', label: 'Alien Hive' },
    { x: 0.86, y: 0.82, color: '#fb923c', label: 'Sub Reactor' },
  ]
  for (const isl of islands) {
    const gx = isl.x * w
    const gy = isl.y * h
    const grad = ctx.createRadialGradient(gx, gy, 4, gx, gy, 110)
    grad.addColorStop(0, isl.color + '88')
    grad.addColorStop(1, 'transparent')
    ctx.fillStyle = grad
    ctx.fillRect(0, 0, w, h)
    ctx.fillStyle = isl.color
    ctx.beginPath()
    ctx.arc(gx, gy, 5, 0, Math.PI * 2)
    ctx.fill()
    ctx.font = '11px ui-monospace, monospace'
    ctx.fillText(isl.label, gx + (isl.x > 0.5 ? -84 : 10), gy + 4)
  }

  const mx = param('morph_x', localXY.x) * w
  const my = param('morph_y', localXY.y) * h
  // Plasma cross-cables to the 4 islands
  for (const isl of islands) {
    ctx.strokeStyle = isl.color + '55'
    ctx.lineWidth = 1.2
    ctx.beginPath()
    ctx.moveTo(isl.x * w, isl.y * h)
    ctx.lineTo(mx, my)
    ctx.stroke()
  }
  // Pulsing morph cursor
  ctx.strokeStyle = '#ffffff'
  ctx.lineWidth = 2
  ctx.beginPath()
  ctx.arc(mx, my, 9 + Math.sin(tSec * 5) * 1.5, 0, Math.PI * 2)
  ctx.stroke()
  ctx.fillStyle = '#38bdf8'
  ctx.beginPath()
  ctx.arc(mx, my, 4, 0, Math.PI * 2)
  ctx.fill()
}

function drawPartialFlock(ctx, w, h) {
  const wx = param('well_x', 0.5)
  const wy = param('well_y', 0.5)
  const ws = param('well_strength', 0.0)
  const repHz = param('repulsor_hz', 0.0)
  const repX = repHz > 30 ? Math.log(repHz / 80) / Math.log(100) : -1
  const pull = param('lattice_pull', 0.72)

  // Subtle log-frequency grid
  ctx.strokeStyle = 'rgba(148,163,184,0.12)'
  ctx.lineWidth = 1
  for (let i = 1; i < 6; i++) {
    const gx = (i / 6) * w
    ctx.beginPath()
    ctx.moveTo(gx, 0)
    ctx.lineTo(gx, h)
    ctx.stroke()
  }

  // Draw Repulsor Wall if active
  if (repX >= 0 && repX <= 1) {
    const rx = repX * w
    const rg = ctx.createLinearGradient(rx - 28, 0, rx + 28, 0)
    rg.addColorStop(0, 'transparent')
    rg.addColorStop(0.5, 'rgba(248,113,113,0.45)')
    rg.addColorStop(1, 'transparent')
    ctx.fillStyle = rg
    ctx.fillRect(rx - 28, 0, 56, h)
    ctx.strokeStyle = '#f87171'
    ctx.beginPath()
    ctx.moveTo(rx, 0)
    ctx.lineTo(rx, h)
    ctx.stroke()
  }

  // Draw Gravity Well if active
  if (ws > 0.05) {
    const grad = ctx.createRadialGradient(wx * w, wy * h, 2, wx * w, wy * h, 65)
    grad.addColorStop(0, 'rgba(56,189,248,0.55)')
    grad.addColorStop(1, 'transparent')
    ctx.fillStyle = grad
    ctx.fillRect(0, 0, w, h)
  }

  // Step & render 256 autonomous Boid stars
  for (let i = 0; i < stars.length; i++) {
    const s = stars[i]
    const latticeX = ((i % 16) + 0.5) / 16
    s.vx += (latticeX - s.x) * 0.002 * pull
    s.vy += (0.5 + 0.28 * Math.sin(tSec * 0.8 + i * 0.13) - s.y) * 0.002
    if (ws > 0.05) {
      s.vx += (wx - s.x) * 0.006 * ws
      s.vy += (wy - s.y) * 0.006 * ws
    }
    if (repX >= 0) {
      const dx = s.x - repX
      if (Math.abs(dx) < 0.12) {
        s.vx += (dx >= 0 ? 1 : -1) * 0.008
      }
    }
    s.vx *= 0.93
    s.vy *= 0.93
    s.x = (s.x + s.vx + 1) % 1
    s.y = Math.max(0.04, Math.min(0.96, s.y + s.vy))

    ctx.fillStyle = `hsla(${s.hue}, 88%, 70%, 0.82)`
    ctx.fillRect(s.x * w, s.y * h, 2.2, 2.2)
  }
}

function drawEigenMesh(ctx, w, h) {
  // Background 8x8 probe heatmap if live telemetry exists
  const grid = Object.entries(props.probes || {}).find(([k]) => k.endsWith('mesh_grid_8x8'))?.[1]
  const cellW = w / 8
  const cellH = h / 8
  for (let gy = 0; gy < 8; gy++) {
    for (let gx = 0; gx < 8; gx++) {
      const val = Array.isArray(grid) && grid.length === 64
        ? grid[gy * 8 + gx]
        : 0.18 * Math.sin(tSec * 3.1 + gx * 0.7) * Math.cos(tSec * 2.4 + gy * 0.8)
      const mag = Math.min(1, Math.abs(val) * 2.5)
      const hue = val >= 0 ? 195 : 285
      ctx.fillStyle = `hsla(${hue}, 80%, ${14 + mag * 42}%, 0.75)`
      ctx.fillRect(gx * cellW, gy * cellH, cellW - 1, cellH - 1)
    }
  }

  // Animated ripples from user strikes
  ripples = ripples.filter((rp) => rp.alpha > 0.03)
  for (const rp of ripples) {
    rp.r += 0.012
    rp.alpha *= 0.95
    ctx.strokeStyle = `rgba(125,211,252,${rp.alpha})`
    ctx.lineWidth = 2
    ctx.beginPath()
    ctx.arc(rp.x * w, rp.y * h, rp.r * w * 0.45, 0, Math.PI * 2)
    ctx.stroke()
  }

  // Stiff/soft brush marker
  const brush = param('stiff_brush', 0)
  if (Math.abs(brush) > 0.05) {
    const bx = param('stiff_x', 0.5) * w
    const by = param('stiff_y', 0.5) * h
    ctx.strokeStyle = brush > 0 ? '#fbbf24' : '#34d399'
    ctx.lineWidth = 2
    ctx.beginPath()
    ctx.arc(bx, by, 22, 0, Math.PI * 2)
    ctx.stroke()
  }

  // Strike point & orbiting L/R Doppler pickups
  const sx = param('strike_x', 0.38) * w
  const sy = param('strike_y', 0.42) * h
  ctx.fillStyle = '#ffffff'
  ctx.beginPath()
  ctx.arc(sx, sy, 5, 0, Math.PI * 2)
  ctx.fill()

  const orbitHz = param('pickup_orbit_hz', 0.65)
  const rad = param('pickup_radius', 0.26)
  const ang = tSec * orbitHz * Math.PI * 2
  const lx = (0.5 + rad * Math.cos(ang)) * w
  const ly = (0.5 + rad * Math.sin(ang)) * h
  const rx = (0.5 - rad * Math.cos(ang)) * w
  const ry = (0.5 - rad * Math.sin(ang)) * h
  ctx.fillStyle = '#38bdf8'
  ctx.beginPath()
  ctx.arc(lx, ly, 4.5, 0, Math.PI * 2)
  ctx.fill()
  ctx.fillStyle = '#f472b6'
  ctx.beginPath()
  ctx.arc(rx, ry, 4.5, 0, Math.PI * 2)
  ctx.fill()
}

function drawAirwayVox(ctx, w, h) {
  const vowels = [
    { x: 0.16, y: 0.18, lbl: '/i/ heed' },
    { x: 0.22, y: 0.52, lbl: '/e/ head' },
    { x: 0.52, y: 0.84, lbl: '/a/ father' },
    { x: 0.82, y: 0.50, lbl: '/o/ awe' },
    { x: 0.84, y: 0.20, lbl: '/u/ who' },
  ]
  ctx.strokeStyle = 'rgba(148,163,184,0.22)'
  ctx.beginPath()
  vowels.forEach((v, i) => (i === 0 ? ctx.moveTo(v.x * w, v.y * h) : ctx.lineTo(v.x * w, v.y * h)))
  ctx.closePath()
  ctx.stroke()

  ctx.font = '12px ui-monospace, monospace'
  for (const v of vowels) {
    ctx.fillStyle = '#94a3b8'
    ctx.fillText(v.lbl, v.x * w - 24, v.y * h - 8)
    ctx.fillStyle = '#38bdf8'
    ctx.beginPath()
    ctx.arc(v.x * w, v.y * h, 4, 0, Math.PI * 2)
    ctx.fill()
  }
  const tx = param('tongue_x', 0.5) * w
  const ty = (1 - param('tongue_y', 0.5)) * h
  ctx.strokeStyle = '#f472b6'
  ctx.lineWidth = 2
  ctx.beginPath()
  ctx.arc(tx, ty, 10, 0, Math.PI * 2)
  ctx.stroke()
  ctx.fillStyle = '#f472b6'
  ctx.beginPath()
  ctx.arc(tx, ty, 4, 0, Math.PI * 2)
  ctx.fill()
}

function drawChimeraHelix(ctx, w, h) {
  const ex = param('excitation_mix', 0.35)
  const pi = param('pitch_contour_amt', 0.65)
  const bo = param('body_shift_oct', 0.0)
  const ro = param('harmonic_roughness', 0.22)
  const strands = [
    { color: '#38bdf8', amp: 24 + ex * 44, freq: 0.022, ph: 0 },
    { color: '#a78bfa', amp: 20 + pi * 36, freq: 0.028, ph: 1.5 },
    { color: '#34d399', amp: 28 + Math.abs(bo) * 24, freq: 0.018 + bo * 0.004, ph: 3.1 },
    { color: '#fb923c', amp: 22 + ro * 48, freq: 0.034 + ro * 0.018, ph: 4.7 },
  ]
  for (const st of strands) {
    ctx.strokeStyle = st.color
    ctx.lineWidth = 2
    ctx.beginPath()
    for (let x = 0; x < w; x += 4) {
      const y = h * 0.5 + Math.sin(x * st.freq + tSec * 2.2 + st.ph) * st.amp
      if (x === 0) ctx.moveTo(x, y)
      else ctx.lineTo(x, y)
    }
    ctx.stroke()
  }
}

watch(
  () => props.modelId,
  () => {
    ripples = []
    ensureAnimLoop()
  }
)

watch(isTactile, () => {
  ensureAnimLoop()
})

onMounted(() => {
  document.addEventListener('visibilitychange', ensureAnimLoop)
  if (typeof IntersectionObserver !== 'undefined') {
    visObserver = new IntersectionObserver(() => ensureAnimLoop())
    if (canvasRef.value) visObserver.observe(canvasRef.value)
  }
  ensureAnimLoop()
})

onBeforeUnmount(() => {
  document.removeEventListener('visibilitychange', ensureAnimLoop)
  visObserver?.disconnect()
  visObserver = null
  if (rafId) {
    cancelAnimationFrame(rafId)
    rafId = 0
  }
})
</script>

<style scoped>
.tactile-card {
  margin-bottom: 14px;
  border: 1px solid rgba(56, 189, 248, 0.28);
  background: rgba(15, 23, 42, 0.72);
  border-radius: 10px;
  padding: 10px 12px;
}
.tactile-hdr {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  margin-bottom: 8px;
}
.tactile-title {
  display: block;
  font-size: 0.92rem;
}
.tactile-hint {
  font-size: 0.75rem;
}
.canvas-wrap {
  width: 100%;
  overflow: hidden;
  border-radius: 8px;
  border: 1px solid rgba(148, 163, 184, 0.22);
}
.tactile-canvas {
  display: block;
  width: 100%;
  height: 200px;
  cursor: crosshair;
  touch-action: none;
}
.tactile-footer {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin-top: 8px;
  font-size: 0.76rem;
}
.gene-chip {
  padding: 2px 7px;
  border-radius: 999px;
  border: 1px solid rgba(148, 163, 184, 0.28);
}
.g1 { border-color: #38bdf8; color: #7dd3fc; }
.g2 { border-color: #a78bfa; color: #c4b5fd; }
.g3 { border-color: #34d399; color: #6ee7b7; }
.g4 { border-color: #fb923c; color: #fdba74; }
</style>
