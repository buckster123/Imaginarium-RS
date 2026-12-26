<template>
  <div class="craft">
    <aside class="rail">
      <div class="rail-scroll">
        <div class="tool-grid">
          <button
            v-for="t in toolList"
            :key="t.id"
            class="seg-btn"
            :class="{ active: tool === t.id }"
            @click="tool = t.id"
          >
            {{ t.label }}
          </button>
        </div>

        <div class="field">
          <label>Source</label>
          <div class="row">
            <button class="btn btn-sm" @click="$refs.file.click()">Open File…</button>
            <button class="btn btn-sm" :disabled="!lastJobId" @click="loadJob(lastJobId)">
              Reload job
            </button>
          </div>
          <input ref="file" type="file" accept="image/*" hidden @change="onFile" />
        </div>

        <template v-if="tool === 'adjust'">
          <div class="field"><label>Exposure {{ exposure.toFixed(2) }}</label>
            <input type="range" min="-1" max="1" step="0.01" v-model.number="exposure" @input="render" /></div>
          <div class="field"><label>Contrast {{ contrast.toFixed(2) }}</label>
            <input type="range" min="-1" max="1" step="0.01" v-model.number="contrast" @input="render" /></div>
          <div class="field"><label>Saturation {{ saturation.toFixed(2) }}</label>
            <input type="range" min="-1" max="1" step="0.01" v-model.number="saturation" @input="render" /></div>
          <button class="btn btn-sm" @click="resetAdjust">Reset adjust</button>
        </template>

        <template v-if="tool === 'paint' || tool === 'eraser' || tool === 'mask'">
          <div class="field"><label>Brush size {{ brushSize }}px</label>
            <input type="range" min="2" max="120" v-model.number="brushSize" /></div>
          <div class="field" v-if="tool === 'paint'">
            <label>Color</label>
            <input type="color" v-model="brushColor" />
          </div>
          <div class="field" v-if="tool !== 'mask'"><label>Hardness {{ hardness.toFixed(2) }}</label>
            <input type="range" min="0.1" max="1" step="0.05" v-model.number="hardness" /></div>
          <div v-if="tool === 'mask'" class="mask-callout">
            <p class="muted tip">
              Paint red over pixels to <strong>EDIT</strong> (<span class="kbd">Shift</span> = unpaint).
              Exports a strict lossless binary PNG mask for Nano Banana 3 pixel-locked fill.
            </p>
            <button class="btn btn-sm" type="button" :disabled="!hasImage" @click="clearMask">
              Clear mask
            </button>
          </div>
        </template>

        <template v-if="tool === 'text'">
          <div class="field"><label>Text</label><input v-model="textValue" /></div>
          <div class="field"><label>Size {{ textSize }}px</label>
            <input type="range" min="12" max="120" v-model.number="textSize" /></div>
          <div class="field"><label>Color</label><input type="color" v-model="textColor" /></div>
          <p class="muted tip">Click canvas to place text</p>
        </template>

        <template v-if="tool === 'crop'">
          <p class="muted tip">Drag on canvas to set crop rect, then Apply crop</p>
          <div class="row">
            <button class="btn btn-sm btn-primary" :disabled="!cropRect" @click="applyCrop">Apply crop</button>
            <button class="btn btn-sm" @click="cropRect = null; render()">Clear</button>
          </div>
          <div class="row" style="margin-top: 0.4rem">
            <button class="btn btn-sm" @click="setAspectCrop(1)">1:1</button>
            <button class="btn btn-sm" @click="setAspectCrop(16/9)">16:9</button>
            <button class="btn btn-sm" @click="setAspectCrop(9/16)">9:16</button>
            <button class="btn btn-sm" @click="setAspectCrop(21/9)">21:9</button>
          </div>
        </template>

        <div class="row transforms">
          <button class="btn btn-sm" :disabled="!canUndo" @click="undo" title="Ctrl+Z">↶ Undo</button>
          <button class="btn btn-sm" :disabled="!canRedo" @click="redo" title="Ctrl+Shift+Z">↷ Redo</button>
          <button class="btn btn-sm" @click="rotate90">↻ 90°</button>
          <button class="btn btn-sm" @click="flipH">⇄ H</button>
          <button class="btn btn-sm" @click="flipV">⇅ V</button>
        </div>

        <div class="grid-2">
          <div class="field">
            <label>Format</label>
            <select v-model="exportFmt">
              <option value="image/png">PNG</option>
              <option value="image/jpeg">JPEG</option>
              <option value="image/webp">WebP</option>
            </select>
          </div>
          <div class="field" v-if="exportFmt !== 'image/png'">
            <label>Quality {{ Math.round(exportQ * 100) }}%</label>
            <input type="range" min="0.5" max="1" step="0.05" v-model.number="exportQ" />
          </div>
        </div>
      </div>

      <div class="rail-footer">
        <p v-if="error" class="err" style="margin: 0">{{ error }}</p>
        <p v-if="lastExportId" class="ok mono" style="margin: 0; font-size: 0.76rem">
          Saved {{ lastExportId }}
        </p>
        <button
          class="btn btn-primary"
          style="width: 100%"
          :disabled="!hasImage || busy"
          @click="exportThen('image-edit-mask')"
        >
          ✦ Export + Mask → NB3 Fill
        </button>
        <div class="row">
          <button class="btn btn-sm grow" :disabled="!hasImage || busy" @click="exportLibrary()">
            {{ busy ? 'Saving…' : 'Save → Library' }}
          </button>
          <button class="btn btn-sm" :disabled="!hasImage || busy" @click="exportMask">Mask PNG</button>
        </div>
        <div class="row">
          <button class="btn btn-sm grow" :disabled="!hasImage || busy" @click="exportThen('image-edit')">
            → AI Edit
          </button>
          <button class="btn btn-sm grow" :disabled="!hasImage || busy" @click="exportThen('i2v')">
            ▶ Animate I2V
          </button>
        </div>
      </div>
    </aside>

    <section class="stage-pane">
      <div class="stage-bar">
        <div class="stage-meta">
          <span class="badge gold">{{ tool.toUpperCase() }}</span>
          <span v-if="hasImage" class="mono muted">{{ imgDims }}</span>
          <span v-else class="muted">No image loaded</span>
        </div>
        <div class="seg" v-if="hasImage">
          <button class="seg-btn" :class="{ active: zoomMode === 'fit' }" @click="setZoom('fit')">Fit</button>
          <button class="seg-btn" :class="{ active: zoomMode === 0.5 }" @click="setZoom(0.5)">50%</button>
          <button class="seg-btn" :class="{ active: zoomMode === 1 }" @click="setZoom(1)">100%</button>
          <button class="seg-btn" :class="{ active: zoomMode === 1.5 }" @click="setZoom(1.5)">150%</button>
        </div>
      </div>

      <div ref="stageEl" class="stage-canvas">
        <div v-if="!hasImage" class="empty muted">
          <div class="empty-icon">✎</div>
          <h3>Image Craft &amp; Hard-Mask Canvas</h3>
          <p>
            Open a local file on the left, or click <strong>✎ Craft / Mask</strong> from any Image
            Studio or Library render.
          </p>
        </div>
        <canvas
          v-show="hasImage"
          ref="canvas"
          class="board alpha-bg"
          :class="{ drawing: isDrawingTool }"
          @pointerdown="onDown"
          @pointermove="onMove"
          @pointerup="onUp"
          @pointerleave="onUp"
        />
      </div>

      <ChainBar
        v-if="lastResult"
        :result="lastResult"
        @chain="emitChain"
        @to-jobs="emitJobs"
      />
    </section>
  </div>
</template>

<script setup>
import { ref, computed, watch, onMounted, onUnmounted, nextTick } from 'vue'
import { api, authedContentUrl } from '../api'
import { toastOk, toastErr } from '../toast'
import ChainBar from './ChainBar.vue'

const props = defineProps({
  chainPayload: { type: Object, default: null },
})
const emit = defineEmits(['done', 'chain-consumed', 'busy'])

const toolList = [
  { id: 'pan', label: 'View' },
  { id: 'crop', label: 'Crop' },
  { id: 'adjust', label: 'Adjust' },
  { id: 'paint', label: 'Paint' },
  { id: 'eraser', label: 'Eraser' },
  { id: 'mask', label: 'Mask' },
  { id: 'text', label: 'Text' },
]

const tool = ref('mask')
const canvas = ref(null)
const stageEl = ref(null)
const zoomMode = ref('fit')
const imgDims = ref('')
const exposure = ref(0)
const contrast = ref(0)
const saturation = ref(0)
const brushSize = ref(18)
const brushColor = ref('#d4a84b')
const hardness = ref(0.85)
const textValue = ref('frenship')
const textSize = ref(36)
const textColor = ref('#ffffff')
const exportFmt = ref('image/png')
const exportQ = ref(0.92)
const busy = ref(false)
const error = ref('')
const lastExportId = ref('')
const lastResult = ref(null)
const lastJobId = ref('')
const sourceJobId = ref(null)
const hasImage = ref(false)
const cropRect = ref(null)
const canUndo = ref(false)
const canRedo = ref(false)

// layers
let baseCanvas = null // offscreen original+adjust
let paintCanvas = null
let maskCanvas = null
let imgNatural = { w: 0, h: 0 }
let drawing = false
let lastPt = null
let cropStart = null
let strokeDirty = false

/** @type {Array<object>} */
let history = []
let historyIndex = -1
const HISTORY_MAX = 40
let suppressHistory = false

const isDrawingTool = computed(() => ['paint', 'eraser', 'mask', 'crop'].includes(tool.value))

function syncHistoryButtons() {
  canUndo.value = historyIndex > 0
  canRedo.value = historyIndex >= 0 && historyIndex < history.length - 1
}

function snapshotLayers() {
  if (!baseCanvas || !paintCanvas || !maskCanvas) return null
  return {
    w: imgNatural.w,
    h: imgNatural.h,
    base: baseCanvas.toDataURL('image/png'),
    paint: paintCanvas.toDataURL('image/png'),
    mask: maskCanvas.toDataURL('image/png'),
    exposure: exposure.value,
    contrast: contrast.value,
    saturation: saturation.value,
  }
}

async function loadDataUrlOnto(canvasEl, dataUrl) {
  const img = await loadImageBitmap(dataUrl)
  const ctx = canvasEl.getContext('2d')
  ctx.clearRect(0, 0, canvasEl.width, canvasEl.height)
  ctx.drawImage(img, 0, 0)
}

async function restoreSnapshot(snap) {
  if (!snap) return
  suppressHistory = true
  ensureLayers(snap.w, snap.h)
  imgNatural = { w: snap.w, h: snap.h }
  exposure.value = snap.exposure
  contrast.value = snap.contrast
  saturation.value = snap.saturation
  await Promise.all([
    loadDataUrlOnto(baseCanvas, snap.base),
    loadDataUrlOnto(paintCanvas, snap.paint),
    loadDataUrlOnto(maskCanvas, snap.mask),
  ])
  hasImage.value = true
  cropRect.value = null
  await nextTick()
  fitCanvas()
  render()
  suppressHistory = false
  syncHistoryButtons()
}

function pushHistory(label = '') {
  if (suppressHistory || !hasImage.value || !baseCanvas) return
  const snap = snapshotLayers()
  if (!snap) return
  // drop redo branch
  if (historyIndex < history.length - 1) {
    history = history.slice(0, historyIndex + 1)
  }
  history.push({ ...snap, label })
  if (history.length > HISTORY_MAX) {
    history.shift()
  }
  historyIndex = history.length - 1
  syncHistoryButtons()
}

async function undo() {
  if (historyIndex <= 0) return
  historyIndex -= 1
  await restoreSnapshot(history[historyIndex])
  toastOk('Undo')
}

async function redo() {
  if (historyIndex >= history.length - 1) return
  historyIndex += 1
  await restoreSnapshot(history[historyIndex])
  toastOk('Redo')
}

function onKeyHistory(e) {
  const mod = e.ctrlKey || e.metaKey
  if (!mod || !hasImage.value) return
  const key = e.key.toLowerCase()
  if (key === 'z' && !e.shiftKey) {
    e.preventDefault()
    undo()
  } else if ((key === 'z' && e.shiftKey) || key === 'y') {
    e.preventDefault()
    redo()
  }
}

watch(
  () => props.chainPayload,
  async (p) => {
    if (!p) return
    if (p.action === 'craft' || p.action === 'image-craft') {
      await loadJob(p.result?.job_id, p.assetIndex || 0)
      emit('chain-consumed')
    }
  }
)

function ensureLayers(w, h) {
  if (!baseCanvas) baseCanvas = document.createElement('canvas')
  if (!paintCanvas) paintCanvas = document.createElement('canvas')
  if (!maskCanvas) maskCanvas = document.createElement('canvas')
  for (const c of [baseCanvas, paintCanvas, maskCanvas]) {
    c.width = w
    c.height = h
  }
  // mask default white (keep all)
  const mctx = maskCanvas.getContext('2d')
  mctx.fillStyle = '#ffffff'
  mctx.fillRect(0, 0, w, h)
}

async function loadImageBitmap(src) {
  const img = new Image()
  img.crossOrigin = 'anonymous'
  await new Promise((res, rej) => {
    img.onload = res
    img.onerror = rej
    img.src = src
  })
  return img
}

async function loadFromDataUrl(dataUrl, jobId) {
  error.value = ''
  const img = await loadImageBitmap(dataUrl)
  imgNatural = { w: img.naturalWidth || img.width, h: img.naturalHeight || img.height }
  ensureLayers(imgNatural.w, imgNatural.h)
  const bctx = baseCanvas.getContext('2d')
  bctx.clearRect(0, 0, imgNatural.w, imgNatural.h)
  bctx.drawImage(img, 0, 0)
  paintCanvas.getContext('2d').clearRect(0, 0, imgNatural.w, imgNatural.h)
  const mctx = maskCanvas.getContext('2d')
  mctx.fillStyle = '#ffffff'
  mctx.fillRect(0, 0, imgNatural.w, imgNatural.h)
  hasImage.value = true
  sourceJobId.value = jobId || null
  lastJobId.value = jobId || lastJobId.value
  exposure.value = 0
  contrast.value = 0
  saturation.value = 0
  await nextTick()
  fitCanvas()
  render()
  history = []
  historyIndex = -1
  pushHistory('open')
}

async function onFile(e) {
  const f = e.target.files?.[0]
  if (!f) return
  const url = URL.createObjectURL(f)
  try {
    await loadFromDataUrl(url, null)
    toastOk('Image opened')
  } catch (err) {
    toastErr(err.message || String(err))
  } finally {
    URL.revokeObjectURL(url)
  }
}

async function loadJob(jobId, assetIndex = 0) {
  if (!jobId) return
  try {
    const url = authedContentUrl(jobId, assetIndex)
    const res = await fetch(url)
    if (!res.ok) throw new Error(`HTTP ${res.status}`)
    const blob = await res.blob()
    const dataUrl = await new Promise((resolve, reject) => {
      const r = new FileReader()
      r.onload = () => resolve(r.result)
      r.onerror = reject
      r.readAsDataURL(blob)
    })
    await loadFromDataUrl(dataUrl, jobId)
    toastOk(`Loaded ${jobId.slice(0, 10)}…${assetIndex > 0 ? `#${assetIndex}` : ''}`)
  } catch (e) {
    error.value = e.message
    toastErr(e.message)
  }
}

function setZoom(z) {
  zoomMode.value = z
  fitCanvas()
}

function fitCanvas() {
  const c = canvas.value
  if (!c || !imgNatural.w) return
  imgDims.value = `${imgNatural.w} × ${imgNatural.h} px`
  let scale = 1
  if (zoomMode.value === 'fit') {
    const availW = Math.max(320, (stageEl.value?.clientWidth || window.innerWidth - 380) - 40)
    const availH = Math.max(320, (stageEl.value?.clientHeight || window.innerHeight - 180) - 40)
    scale = Math.min(1, availW / imgNatural.w, availH / imgNatural.h)
  } else {
    scale = Number(zoomMode.value) || 1
  }
  c.width = imgNatural.w
  c.height = imgNatural.h
  c.style.width = `${Math.max(1, Math.round(imgNatural.w * scale))}px`
  c.style.height = `${Math.max(1, Math.round(imgNatural.h * scale))}px`
}

function applyAdjustToImageData(id) {
  const d = id.data
  const exp = Math.pow(2, exposure.value)
  const con = contrast.value
  const sat = saturation.value
  const cf = (1 + con) * (con < 0 ? 1 : 1)
  for (let i = 0; i < d.length; i += 4) {
    let r = d[i] / 255
    let g = d[i + 1] / 255
    let b = d[i + 2] / 255
    // exposure
    r *= exp
    g *= exp
    b *= exp
    // contrast around 0.5
    r = (r - 0.5) * (1 + con * 1.5) + 0.5
    g = (g - 0.5) * (1 + con * 1.5) + 0.5
    b = (b - 0.5) * (1 + con * 1.5) + 0.5
    // saturation
    const gray = 0.2126 * r + 0.7152 * g + 0.0722 * b
    r = gray + (r - gray) * (1 + sat)
    g = gray + (g - gray) * (1 + sat)
    b = gray + (b - gray) * (1 + sat)
    d[i] = Math.max(0, Math.min(255, r * 255))
    d[i + 1] = Math.max(0, Math.min(255, g * 255))
    d[i + 2] = Math.max(0, Math.min(255, b * 255))
  }
  void cf
}

function render() {
  const c = canvas.value
  if (!c || !baseCanvas || !hasImage.value) return
  const ctx = c.getContext('2d')
  const w = imgNatural.w
  const h = imgNatural.h
  // adjusted base
  const tmp = document.createElement('canvas')
  tmp.width = w
  tmp.height = h
  const tctx = tmp.getContext('2d')
  tctx.drawImage(baseCanvas, 0, 0)
  if (exposure.value || contrast.value || saturation.value) {
    const id = tctx.getImageData(0, 0, w, h)
    applyAdjustToImageData(id)
    tctx.putImageData(id, 0, 0)
  }
  ctx.clearRect(0, 0, w, h)
  ctx.drawImage(tmp, 0, 0)
  ctx.drawImage(paintCanvas, 0, 0)
  // mask overlay (semi-transparent red where mask is dark)
  if (tool.value === 'mask') {
    ctx.save()
    ctx.globalAlpha = 0.35
    // show inverse: paint red where mask < 200
    const mid = maskCanvas.getContext('2d').getImageData(0, 0, w, h)
    const ov = ctx.createImageData(w, h)
    for (let i = 0; i < mid.data.length; i += 4) {
      const v = mid.data[i]
      if (v < 200) {
        ov.data[i] = 220
        ov.data[i + 1] = 40
        ov.data[i + 2] = 40
        ov.data[i + 3] = 180
      }
    }
    const ovc = document.createElement('canvas')
    ovc.width = w
    ovc.height = h
    ovc.getContext('2d').putImageData(ov, 0, 0)
    ctx.drawImage(ovc, 0, 0)
    ctx.restore()
  }
  if (cropRect.value) {
    const r = cropRect.value
    ctx.save()
    ctx.fillStyle = 'rgba(0,0,0,0.45)'
    ctx.fillRect(0, 0, w, h)
    ctx.clearRect(r.x, r.y, r.w, r.h)
    ctx.strokeStyle = '#d4a84b'
    ctx.lineWidth = 2
    ctx.strokeRect(r.x, r.y, r.w, r.h)
    ctx.restore()
  }
}

function canvasPt(e) {
  const c = canvas.value
  const rect = c.getBoundingClientRect()
  const x = ((e.clientX - rect.left) / rect.width) * c.width
  const y = ((e.clientY - rect.top) / rect.height) * c.height
  return { x, y }
}

function brushStroke(ctx, x0, y0, x1, y1, color, erase = false, alphaOverride = null) {
  ctx.lineCap = 'round'
  ctx.lineJoin = 'round'
  ctx.lineWidth = brushSize.value
  ctx.strokeStyle = color
  ctx.globalAlpha = alphaOverride ?? hardness.value
  if (erase) {
    ctx.globalCompositeOperation = 'destination-out'
    ctx.strokeStyle = 'rgba(0,0,0,1)'
  } else {
    ctx.globalCompositeOperation = 'source-over'
  }
  ctx.beginPath()
  ctx.moveTo(x0, y0)
  ctx.lineTo(x1, y1)
  ctx.stroke()
  ctx.globalCompositeOperation = 'source-over'
  ctx.globalAlpha = 1
}

function onDown(e) {
  if (!hasImage.value) return
  const p = canvasPt(e)
  drawing = true
  lastPt = p
  canvas.value.setPointerCapture?.(e.pointerId)
  if (tool.value === 'text') {
    const ctx = paintCanvas.getContext('2d')
    ctx.font = `bold ${textSize.value}px "IBM Plex Sans", sans-serif`
    ctx.fillStyle = textColor.value
    ctx.textBaseline = 'top'
    ctx.fillText(textValue.value || ' ', p.x, p.y)
    drawing = false
    render()
    pushHistory('text')
    return
  }
  if (tool.value === 'crop') {
    cropStart = p
    cropRect.value = { x: p.x, y: p.y, w: 0, h: 0 }
    return
  }
  if (tool.value === 'paint' || tool.value === 'eraser' || tool.value === 'mask') {
    strokeDirty = true
    const isMask = tool.value === 'mask'
    const ctx = isMask ? maskCanvas.getContext('2d') : paintCanvas.getContext('2d')
    // Mask canvas stores opaque white (#ffffff = preserve) and black (#000000 = edit);
    // never use destination-out on maskCanvas or alpha=0 reads as R=0 (<200 = edit!).
    const col = isMask ? (e.shiftKey ? '#ffffff' : '#000000') : brushColor.value
    brushStroke(ctx, p.x, p.y, p.x + 0.01, p.y + 0.01, col, tool.value === 'eraser', isMask ? 1 : null)
    render()
  }
}

function onMove(e) {
  if (!drawing || !lastPt) return
  const p = canvasPt(e)
  if (tool.value === 'crop' && cropStart) {
    cropRect.value = {
      x: Math.min(cropStart.x, p.x),
      y: Math.min(cropStart.y, p.y),
      w: Math.abs(p.x - cropStart.x),
      h: Math.abs(p.y - cropStart.y),
    }
    render()
    lastPt = p
    return
  }
  if (tool.value === 'paint' || tool.value === 'eraser' || tool.value === 'mask') {
    const isMask = tool.value === 'mask'
    const ctx = isMask ? maskCanvas.getContext('2d') : paintCanvas.getContext('2d')
    const col = isMask ? (e.shiftKey ? '#ffffff' : '#000000') : brushColor.value
    brushStroke(ctx, lastPt.x, lastPt.y, p.x, p.y, col, tool.value === 'eraser', isMask ? 1 : null)
    render()
  }
  lastPt = p
}

function onUp() {
  if (strokeDirty) {
    pushHistory('stroke')
    strokeDirty = false
  }
  drawing = false
  lastPt = null
  cropStart = null
}

function clearMask() {
  if (!maskCanvas || !hasImage.value) return
  const mctx = maskCanvas.getContext('2d')
  mctx.fillStyle = '#ffffff'
  mctx.fillRect(0, 0, imgNatural.w, imgNatural.h)
  render()
  pushHistory('clear-mask')
  toastOk('Mask cleared')
}

function resetAdjust() {
  if (exposure.value || contrast.value || saturation.value) pushHistory('adjust-before-reset')
  exposure.value = 0
  contrast.value = 0
  saturation.value = 0
  render()
}

function rotate90() {
  if (!hasImage.value) return
  const w = imgNatural.w
  const h = imgNatural.h
  const rot = (src) => {
    const out = document.createElement('canvas')
    out.width = h
    out.height = w
    const ctx = out.getContext('2d')
    ctx.translate(h, 0)
    ctx.rotate(Math.PI / 2)
    ctx.drawImage(src, 0, 0)
    return out
  }
  baseCanvas = rot(baseCanvas)
  paintCanvas = rot(paintCanvas)
  maskCanvas = rot(maskCanvas)
  imgNatural = { w: h, h: w }
  fitCanvas()
  render()
  pushHistory('rotate')
}

function flipH() {
  flip(-1, 1)
}
function flipV() {
  flip(1, -1)
}
function flip(sx, sy) {
  if (!hasImage.value) return
  const w = imgNatural.w
  const h = imgNatural.h
  const doFlip = (src) => {
    const out = document.createElement('canvas')
    out.width = w
    out.height = h
    const ctx = out.getContext('2d')
    ctx.translate(sx < 0 ? w : 0, sy < 0 ? h : 0)
    ctx.scale(sx, sy)
    ctx.drawImage(src, 0, 0)
    return out
  }
  baseCanvas = doFlip(baseCanvas)
  paintCanvas = doFlip(paintCanvas)
  maskCanvas = doFlip(maskCanvas)
  render()
  pushHistory('flip')
}

function setAspectCrop(ratio) {
  if (!hasImage.value) return
  const w = imgNatural.w
  const h = imgNatural.h
  let cw = w
  let ch = w / ratio
  if (ch > h) {
    ch = h
    cw = h * ratio
  }
  cropRect.value = {
    x: (w - cw) / 2,
    y: (h - ch) / 2,
    w: cw,
    h: ch,
  }
  render()
}

function applyCrop() {
  const r = cropRect.value
  if (!r || r.w < 2 || r.h < 2) return
  const x = Math.max(0, Math.floor(r.x))
  const y = Math.max(0, Math.floor(r.y))
  const w = Math.min(imgNatural.w - x, Math.floor(r.w))
  const h = Math.min(imgNatural.h - y, Math.floor(r.h))
  const cropLayer = (src) => {
    const out = document.createElement('canvas')
    out.width = w
    out.height = h
    out.getContext('2d').drawImage(src, x, y, w, h, 0, 0, w, h)
    return out
  }
  baseCanvas = cropLayer(baseCanvas)
  paintCanvas = cropLayer(paintCanvas)
  maskCanvas = cropLayer(maskCanvas)
  imgNatural = { w, h }
  cropRect.value = null
  fitCanvas()
  render()
  pushHistory('crop')
  toastOk('Crop applied')
}

function compositeExport(includeMaskFade = false) {
  const w = imgNatural.w
  const h = imgNatural.h
  const out = document.createElement('canvas')
  out.width = w
  out.height = h
  const ctx = out.getContext('2d')
  const tmp = document.createElement('canvas')
  tmp.width = w
  tmp.height = h
  const tctx = tmp.getContext('2d')
  tctx.drawImage(baseCanvas, 0, 0)
  if (exposure.value || contrast.value || saturation.value) {
    const id = tctx.getImageData(0, 0, w, h)
    applyAdjustToImageData(id)
    tctx.putImageData(id, 0, 0)
  }
  ctx.drawImage(tmp, 0, 0)
  ctx.drawImage(paintCanvas, 0, 0)
  if (includeMaskFade) {
    // multiply by mask luminance
    const img = ctx.getImageData(0, 0, w, h)
    const mask = maskCanvas.getContext('2d').getImageData(0, 0, w, h)
    for (let i = 0; i < img.data.length; i += 4) {
      const m = mask.data[i] / 255
      img.data[i + 3] = Math.round(img.data[i + 3] * m)
    }
    ctx.putImageData(img, 0, 0)
  }
  return out
}

async function exportLibrary(opts = {}) {
  if (!hasImage.value) return null
  busy.value = true
  error.value = ''
  emit('busy', { busy: true, label: 'export' })
  try {
    const out = compositeExport(false)
    // Nano Banana 3 hard binary masking requires an opaque RGB base image;
    // JPEG q=0.98 guarantees 3-channel RGB (no alpha channel) at exact w x h.
    const fmt = opts.forceOpaqueJpeg ? 'image/jpeg' : exportFmt.value
    const q = opts.forceOpaqueJpeg ? 0.98 : exportQ.value
    const dataUrl = out.toDataURL(fmt, q)
    const ext = fmt === 'image/png' ? 'png' : fmt === 'image/webp' ? 'webp' : 'jpg'
    const result = await api.libraryImport({
      data: dataUrl,
      filename: `craft.${ext}`,
      note: opts.forceOpaqueJpeg ? 'image craft opaque base for hard mask' : 'image craft export',
      source_job_id: sourceJobId.value || undefined,
    })
    lastExportId.value = result.job_id
    lastJobId.value = result.job_id
    lastResult.value = result
    toastOk(`Exported ${result.job_id.slice(0, 12)}…`)
    emit('done', result)
    return result
  } catch (e) {
    error.value = e.message
    toastErr(e.message)
    return null
  } finally {
    busy.value = false
    emit('busy', { busy: false })
  }
}

/**
 * Build a strict lossless binary PNG mask matching exact base image dimensions
 * for Nano Banana 3 hard masking:
 *   - White (#FFFFFF) = edited area (where user painted red strokes, maskCanvas < 200)
 *   - Black (#000000) = preserved area (untouched pixels)
 */
function buildBinaryMaskDataUrl() {
  const w = imgNatural.w
  const h = imgNatural.h
  const src = maskCanvas.getContext('2d').getImageData(0, 0, w, h)
  const binCanvas = document.createElement('canvas')
  binCanvas.width = w
  binCanvas.height = h
  const bctx = binCanvas.getContext('2d')
  const out = bctx.createImageData(w, h)
  for (let i = 0; i < src.data.length; i += 4) {
    const edit = src.data[i] < 200 ? 255 : 0
    out.data[i] = edit
    out.data[i + 1] = edit
    out.data[i + 2] = edit
    out.data[i + 3] = 255
  }
  bctx.putImageData(out, 0, 0)
  return binCanvas.toDataURL('image/png')
}

async function exportMask() {
  if (!hasImage.value) return null
  busy.value = true
  try {
    const dataUrl = buildBinaryMaskDataUrl()
    const result = await api.libraryImport({
      data: dataUrl,
      filename: 'mask.png',
      note: 'NB3 binary hard mask (white=edit, black=keep)',
      source_job_id: sourceJobId.value || undefined,
    })
    toastOk(`Binary mask saved ${result.job_id.slice(0, 12)}…`)
    emit('done', result)
    return result
  } catch (e) {
    toastErr(e.message)
    return null
  } finally {
    busy.value = false
  }
}

/** 5.4 one-click: export then hand off to AI / I2V */
async function exportThen(action) {
  if (action === 'image-edit-mask') {
    const exported = await exportLibrary({ forceOpaqueJpeg: true })
    if (!exported) return
    const mask = await exportMask()
    window.dispatchEvent(
      new CustomEvent('imaginarium-chain', {
        detail: {
          action: 'image-edit',
          result: exported,
          maskResult: mask || undefined,
          hint: 'Hard binary mask attached (white = edit, black = pixel-locked preserve) → Nano Banana 3.',
        },
      })
    )
    toastOk('Craft + binary mask → NB3 fill')
    return
  }
  const exported = await exportLibrary()
  if (!exported) return
  window.dispatchEvent(
    new CustomEvent('imaginarium-chain', {
      detail: { action, result: exported },
    })
  )
}

function emitChain(payload) {
  window.dispatchEvent(new CustomEvent('imaginarium-chain', { detail: payload }))
}
function emitJobs(job) {
  window.dispatchEvent(new CustomEvent('imaginarium-to-jobs', { detail: job }))
  emit('done', job)
}

function onWindowResize() {
  fitCanvas()
  render()
}

onMounted(() => {
  window.addEventListener('resize', onWindowResize)
  window.addEventListener('keydown', onKeyHistory)
})

onUnmounted(() => {
  window.removeEventListener('resize', onWindowResize)
  window.removeEventListener('keydown', onKeyHistory)
  clearTimeout(adjustTimer)
})

// Debounced history for adjust sliders (one step after you stop dragging)
let adjustTimer = null
watch([exposure, contrast, saturation], () => {
  if (suppressHistory || !hasImage.value) return
  clearTimeout(adjustTimer)
  adjustTimer = setTimeout(() => pushHistory('adjust'), 350)
})

defineExpose({ loadJob })
</script>

<style scoped>
.craft {
  display: grid;
  grid-template-columns: 340px minmax(0, 1fr);
  flex: 1;
  min-height: 0;
  overflow: hidden;
}
@media (max-width: 1024px) {
  .craft {
    grid-template-columns: 1fr;
    overflow: visible;
  }
}
.tool-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 3px;
  padding: 3px;
  background: var(--bg-input);
  border: 1px solid var(--border);
  border-radius: 10px;
  margin-bottom: 0.85rem;
}
.tool-grid .seg-btn {
  padding: 0.35rem 0.25rem;
  font-size: 0.78rem;
  text-align: center;
}
.mask-callout {
  border: 1px solid rgba(224, 178, 81, 0.28);
  background: rgba(224, 178, 81, 0.05);
  border-radius: 8px;
  padding: 0.6rem 0.7rem;
  margin-bottom: 0.75rem;
}
.tip {
  margin: 0 0 0.5rem;
  font-size: 0.78rem;
}
.transforms {
  margin: 0.65rem 0 0.85rem;
}
.grow {
  flex: 1;
}
.stage-meta {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}
.board {
  border-radius: 8px;
  box-shadow: 0 18px 50px rgba(0, 0, 0, 0.55);
  border: 1px solid var(--border-strong);
  touch-action: none;
  display: block;
}
.board.drawing {
  cursor: crosshair;
}
.empty {
  max-width: 420px;
  text-align: center;
  padding: 2rem;
}
.empty-icon {
  width: 52px;
  height: 52px;
  margin: 0 auto 0.85rem;
  border-radius: 14px;
  background: var(--gold-soft);
  border: 1px solid rgba(224, 178, 81, 0.28);
  color: var(--gold);
  font-size: 1.35rem;
  display: flex;
  align-items: center;
  justify-content: center;
}
.empty h3 {
  margin: 0 0 0.4rem;
  color: var(--text);
}
input[type='range'] {
  width: 100%;
}
input[type='color'] {
  width: 100%;
  height: 2rem;
  border: 1px solid var(--border-strong);
  border-radius: 6px;
  background: var(--bg-input);
}
</style>
