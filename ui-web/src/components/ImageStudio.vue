<template>
  <div class="grid">
    <section class="card">
      <h2>Image studio</h2>
      <div class="mode-row">
        <button class="tab" :class="{ active: mode === 'gen' }" @click="setMode('gen')">Generate</button>
        <button class="tab" :class="{ active: mode === 'edit' }" @click="setMode('edit')">Edit</button>
        <button class="tab" :class="{ active: mode === 'decompose' }" @click="setMode('decompose')">
          Decompose layers
        </button>
        <button class="tab" :class="{ active: mode === 'upscale' }" @click="setMode('upscale')">
          Upscale 2K–8K
        </button>
      </div>

      <div v-if="continueJobId && (mode === 'gen' || mode === 'edit')" class="pill-bar">
        <span class="badge done">Continuing turn · {{ continueJobId.slice(0, 12) }}…</span>
        <button class="btn btn-sm" type="button" @click="continueJobId = ''">× Clear turn</button>
      </div>

      <div class="field" v-if="mode !== 'upscale'">
        <label>
          {{
            mode === 'decompose'
              ? 'Decomposition hint (optional)'
              : maskSource
                ? 'Prompt (describe what to generate inside the masked area)'
                : 'Prompt'
          }}
        </label>
        <textarea
          ref="promptEl"
          v-model="prompt"
          :placeholder="promptPlaceholder"
          @keydown="onPromptKey"
        />
      </div>

      <div class="row">
        <div class="field">
          <label>Model</label>
          <select v-model="model" :disabled="mode === 'decompose' || mode === 'upscale'">
            <optgroup label="Google Gemini (Nano Banana)">
              <option value="nb3">gemini-nano-banana-3 (NB3 · masks · layers · SVG · 8K)</option>
              <option value="nb-2.1">gemini-nano-banana-2.1 (NB 2.1 · 4K)</option>
              <option value="nb-lite">gemini-3.1-flash-lite-image (Flash Lite · fast)</option>
              <option value="nb-pro">gemini-3-pro-image (Gemini 3 Pro)</option>
            </optgroup>
            <optgroup label="xAI Grok Imagine">
              <option value="2.0">grok-imagine-image-2.0 (5 refs · 1.5K/2K)</option>
              <option value="image">grok-imagine-image (standard)</option>
              <option value="quality">grok-imagine-image-quality</option>
            </optgroup>
          </select>
        </div>

        <div class="field" v-if="(mode === 'gen' || mode === 'edit') && !isGemini">
          <label>n</label>
          <input v-model.number="n" type="number" min="1" max="4" />
        </div>

        <div class="field" v-if="mode === 'gen' || mode === 'edit'">
          <label>Aspect</label>
          <select v-model="aspect">
            <option value="">default</option>
            <option>auto</option>
            <option>1:1</option>
            <option>16:9</option>
            <option>9:16</option>
            <option>4:3</option>
            <option>3:4</option>
            <option>3:2</option>
            <option>2:3</option>
            <option>2:1</option>
            <option>1:2</option>
            <option>21:9</option>
            <option>5:2</option>
            <option v-if="isGemini">1:4</option>
            <option v-if="isGemini">4:1</option>
            <option v-if="isGemini">1:8</option>
            <option v-if="isGemini">8:1</option>
          </select>
        </div>

        <div class="field">
          <label>{{ mode === 'upscale' ? 'Target resolution' : 'Resolution' }}</label>
          <select v-if="mode === 'upscale'" v-model="upscaleRes">
            <option value="2k">2K</option>
            <option value="4k">4K (recommended)</option>
            <option value="8k">8K (NB3 ultra)</option>
          </select>
          <select v-else v-model="resolution">
            <option value="">default</option>
            <option value="1k">1K</option>
            <option v-if="isImage20" value="1.5k">1.5K</option>
            <option value="2k">2K</option>
            <option v-if="isGemini" value="4k">4K</option>
            <option v-if="isNb3 && mode !== 'decompose'" value="8k">8K (NB3)</option>
          </select>
        </div>

        <div class="field" v-if="isImage20 && (mode === 'gen' || mode === 'edit')">
          <label>Quality</label>
          <select v-model="quality">
            <option value="">medium (default)</option>
            <option value="medium">medium</option>
            <option value="low">low</option>
          </select>
        </div>
      </div>

      <!-- Nano Banana 3 / Gemini capabilities -->
      <div v-if="isGemini && mode !== 'upscale'" class="nb3-panel">
        <div class="row">
          <div class="field" v-if="isNb3">
            <label>Thinking</label>
            <select v-model="thinkingLevel">
              <option value="">{{ mode === 'decompose' ? 'high (default)' : 'default' }}</option>
              <option value="minimal">minimal (fast)</option>
              <option value="medium">medium</option>
              <option value="high">high (deep layout/layers)</option>
            </select>
          </div>
          <div class="field" v-if="isNb3 && (mode === 'gen' || mode === 'edit')">
            <label>Output format</label>
            <select v-model="outputFormat">
              <option value="png">Raster PNG</option>
              <option value="svg">Editable Layered SVG (live text)</option>
            </select>
          </div>
        </div>
        <div class="checks" v-if="mode === 'gen' || mode === 'edit'">
          <label class="check" v-if="isNb3">
            <input
              type="checkbox"
              v-model="transparent"
              :disabled="outputFormat === 'svg'"
            />
            Transparent PNG (RGBA alpha)
          </label>
          <label class="check">
            <input
              type="checkbox"
              v-model="googleSearch"
              :disabled="outputFormat === 'svg'"
            />
            Google Search grounding
          </label>
        </div>
      </div>

      <!-- Source image(s) for Edit / Decompose / Upscale -->
      <div v-if="mode !== 'gen'" class="field">
        <div class="field-head">
          <label>
            {{
              mode === 'edit'
                ? `Source image(s) — up to ${maxEditRefs}`
                : 'Source image'
            }}
          </label>
          <button
            v-if="files.length || sourceRefs.length"
            class="btn btn-sm"
            type="button"
            @click="clearSources"
          >
            Clear
          </button>
        </div>
        <div
          class="drop"
          :class="{ drag }"
          @dragover.prevent="drag = true"
          @dragleave="drag = false"
          @drop.prevent="onDrop"
          @click="$refs.file.click()"
        >
          Drop image{{ mode === 'edit' ? '(s)' : '' }} or click to choose
          <div v-if="files.length" class="mono">{{ files.map((f) => f.name).join(', ') }}</div>
          <div v-if="chainNote" class="ok">{{ chainNote }}</div>
        </div>
        <input
          ref="file"
          type="file"
          accept="image/*"
          :multiple="mode === 'edit'"
          hidden
          @change="onPick"
        />
      </div>

      <!-- Hard Binary Mask slot (Edit mode, NB3) -->
      <div v-if="mode === 'edit'" class="field">
        <div class="field-head">
          <label>Hard binary mask (optional · Nano Banana 3 · white = edit, black = keep)</label>
          <button v-if="maskSource" class="btn btn-sm" type="button" @click="clearMask">
            × Remove mask
          </button>
        </div>
        <div v-if="maskSource" class="mask-attached">
          <img v-if="maskPreviewUrl" :src="maskPreviewUrl" class="mask-mini" alt="binary mask" />
          <div>
            <div class="ok mono">{{ maskLabel }}</div>
            <div class="muted" style="font-size: 0.78rem">
              Pixel-locked hard mask active on <span class="mono">gemini-nano-banana-3</span>
            </div>
          </div>
        </div>
        <div v-else class="drop drop-sm" @click="$refs.maskFile.click()">
          Optional: drop/pick binary mask PNG — or paint in <strong>Craft → Export+mask → NB3 fill</strong>
        </div>
        <input ref="maskFile" type="file" accept="image/png" hidden @change="onPickMask" />
      </div>

      <p v-if="estimate" class="muted">
        Est. ≈ ${{ Number(estimate.estimated_usd).toFixed(4) }} · {{ estimate.model }} ·
        {{ estimate.note }}
      </p>
      <p v-if="error" class="err">{{ error }}</p>
      <p v-if="busy" class="muted run-line">{{ busyMsg }}</p>

      <div class="row">
        <button class="btn" :disabled="busy" @click="refreshEstimate">Estimate</button>
        <button class="btn btn-primary" :disabled="busy || !canRun" @click="run">
          {{ runButtonLabel }}
        </button>
      </div>
    </section>

    <section class="card preview" v-if="result">
      <h3>
        Result <span class="badge" :class="badgeClass(result.status)">{{ result.status }}</span>
        <span v-if="result.model" class="badge mono">{{ result.model }}</span>
      </h3>
      <p class="mono muted">
        job {{ result.job_id }}
        <span v-if="(result.assets || []).length > 1">· {{ result.assets.length }} assets</span>
      </p>

      <div class="thumbs" :class="{ multi: (result.assets || []).length > 1 }">
        <div v-for="(a, i) in result.assets || []" :key="i" class="asset-card">
          <div class="asset-meta" v-if="(result.assets || []).length > 1 || isSvg(a)">
            <span class="badge mono">{{ assetLabel(a, i) }}</span>
            <span class="muted mono" style="font-size: 0.72rem">{{ assetExt(a).toUpperCase() }}</span>
          </div>
          <img
            v-if="isRenderableImage(a)"
            class="thumb alpha-bg"
            :src="assetSrc(a, i)"
            :alt="assetLabel(a, i)"
          />
          <a v-else class="mono" :href="assetSrc(a, i)" target="_blank">open asset #{{ i }}</a>

          <div class="asset-actions" v-if="(result.assets || []).length > 1 || isSvg(a)">
            <a class="btn btn-sm" :href="assetSrc(a, i)" target="_blank" rel="noopener">Open</a>
            <a class="btn btn-sm" :href="assetSrc(a, i)" :download="assetDownloadName(a, i)">
              Download
            </a>
            <button
              v-if="!isSvg(a)"
              class="btn btn-sm"
              type="button"
              @click="chainAsset('image-edit', i)"
            >
              → Edit
            </button>
            <button
              v-if="!isSvg(a)"
              class="btn btn-sm"
              type="button"
              @click="chainAsset('craft', i)"
            >
              → Craft
            </button>
            <button
              v-if="!isSvg(a)"
              class="btn btn-sm"
              type="button"
              @click="chainAsset('i2v', i)"
            >
              → I2V
            </button>
            <button
              v-if="!isSvg(a)"
              class="btn btn-sm"
              type="button"
              @click="chainAsset('image-upscale', i)"
            >
              → Upscale
            </button>
          </div>
        </div>
      </div>

      <ChainBar :result="result" @chain="emitChain" @to-jobs="emitJobs" />
    </section>
  </div>
</template>

<script setup>
import { ref, computed, watch, onMounted } from 'vue'
import { api, authedContentUrl, fileToDataUrl } from '../api'
import { toastOk, toastErr } from '../toast'
import ChainBar from './ChainBar.vue'

const props = defineProps({
  chainPayload: { type: Object, default: null },
})
const emit = defineEmits(['done', 'busy', 'chain-consumed'])

const PREF = 'imaginarium_image_prefs'

const mode = ref('gen')
const prompt = ref('')
const model = ref('nb3')
const n = ref(1)
const aspect = ref('16:9')
const resolution = ref('1k')
const upscaleRes = ref('4k')
const quality = ref('')
const transparent = ref(false)
const thinkingLevel = ref('')
const googleSearch = ref(false)
const outputFormat = ref('png')
const continueJobId = ref('')

const files = ref([])
const sourceRefs = ref([]) // library:{id}#idx or data URLs loaded via chain
const chainNote = ref('')
const maskFile = ref(null)
const maskRef = ref('') // library:{id} when chained from ImageCraft
const maskPreviewUrl = ref('')
const maskLabel = ref('')

const drag = ref(false)
const busy = ref(false)
const busyMsg = ref('')
const error = ref('')
const result = ref(null)
const estimate = ref(null)
const promptEl = ref(null)
const startedAt = ref(0)
let tickTimer = null

const isImage20 = computed(() =>
  ['2.0', 'image-2.0', 'image-2', 'imagine-2', 'grok-imagine-image-2.0'].includes(model.value)
)
const isNb3 = computed(() =>
  ['nb3', 'nb-3', 'nano-banana', 'nano-banana-3', 'gemini-nano-banana-3'].includes(model.value)
)
const isGemini = computed(() =>
  ['nb3', 'nb-2.1', 'nb-lite', 'nb-pro'].includes(model.value) ||
  String(model.value || '').startsWith('gemini-')
)
const maxEditRefs = computed(() => (isGemini.value ? 14 : isImage20.value ? 5 : 3))
const maskSource = computed(() => !!maskRef.value || !!maskFile.value)

const promptPlaceholder = computed(() => {
  if (mode.value === 'decompose') {
    return 'Optional: e.g. Separate into clean background, atmospheric mist, foreground subject (Ctrl+Enter)'
  }
  if (maskSource.value) {
    return 'Describe what to generate inside the masked region — outside pixels stay locked (Ctrl+Enter)'
  }
  if (outputFormat.value === 'svg' && isNb3.value) {
    return 'Clean geometric logo / poster with live editable <text> layers… (Ctrl+Enter)'
  }
  return 'Marble amphitheater at golden hour… (Ctrl+Enter to run)'
})

const canRun = computed(() => {
  const hasSrc = files.value.length > 0 || sourceRefs.value.length > 0
  if (mode.value === 'upscale') return hasSrc
  if (mode.value === 'decompose') return hasSrc
  if (mode.value === 'edit') return hasSrc && !!prompt.value.trim()
  return !!prompt.value.trim()
})

const runButtonLabel = computed(() => {
  if (busy.value) return 'Working…'
  if (mode.value === 'decompose') return 'Decompose layers'
  if (mode.value === 'upscale') return `Upscale → ${upscaleRes.value.toUpperCase()}`
  if (mode.value === 'edit') return maskSource.value ? 'NB3 Hard-Mask Fill' : 'Edit'
  return outputFormat.value === 'svg' && isNb3.value ? 'Generate SVG' : 'Generate'
})

function setMode(next) {
  mode.value = next
  if (next === 'decompose' || next === 'upscale') {
    model.value = 'nb3'
  }
}

watch(outputFormat, (fmt) => {
  if (fmt === 'svg') {
    transparent.value = false
    googleSearch.value = false
  }
})

watch([mode, model, n, aspect, resolution, upscaleRes, quality, transparent, outputFormat], () => {
  if (!isNb3.value && resolution.value === '8k') resolution.value = isGemini.value ? '4k' : '2k'
  if (!isGemini.value && resolution.value === '4k') resolution.value = '2k'
  if (!isImage20.value && resolution.value === '1.5k') resolution.value = '1k'
  savePrefs()
  refreshEstimate()
})

watch(
  () => props.chainPayload,
  async (p) => {
    if (!p) return
    if (p.action === 'image-edit') {
      mode.value = 'edit'
      await loadChainSources(p.result, p.assetIndex || 0, p.maskResult, p.hint)
    } else if (p.action === 'image-decompose') {
      setMode('decompose')
      await loadChainSources(p.result, p.assetIndex || 0, null, null)
    } else if (p.action === 'image-upscale') {
      setMode('upscale')
      await loadChainSources(p.result, p.assetIndex || 0, null, null)
    } else if (p.action === 'image-continue') {
      mode.value = 'gen'
      if (!isGemini.value) model.value = 'nb3'
      continueJobId.value = p.result?.job_id || ''
      promptEl.value?.focus()
    }
    emit('chain-consumed')
  }
)

function savePrefs() {
  sessionStorage.setItem(
    PREF,
    JSON.stringify({
      model: model.value,
      n: n.value,
      aspect: aspect.value,
      resolution: resolution.value,
      upscaleRes: upscaleRes.value,
      quality: quality.value,
      transparent: transparent.value,
      thinkingLevel: thinkingLevel.value,
      googleSearch: googleSearch.value,
      outputFormat: outputFormat.value,
    })
  )
}

function loadPrefs() {
  try {
    const j = JSON.parse(sessionStorage.getItem(PREF) || '{}')
    if (j.model) model.value = j.model
    if (j.n) n.value = j.n
    if (j.aspect != null) aspect.value = j.aspect
    if (j.resolution != null) resolution.value = j.resolution
    if (j.upscaleRes) upscaleRes.value = j.upscaleRes
    if (j.quality != null) quality.value = j.quality
    if (j.transparent != null) transparent.value = j.transparent
    if (j.thinkingLevel != null) thinkingLevel.value = j.thinkingLevel
    if (j.googleSearch != null) googleSearch.value = j.googleSearch
    if (j.outputFormat) outputFormat.value = j.outputFormat
  } catch {
    /* ignore */
  }
}

async function loadChainSources(job, assetIndex = 0, maskJob = null, hint = null) {
  chainNote.value = ''
  sourceRefs.value = []
  files.value = []
  clearMask()
  if (!job?.job_id) return

  const refStr = assetIndex > 0 ? `library:${job.job_id}#${assetIndex}` : `library:${job.job_id}`
  sourceRefs.value = [refStr]
  const idxTag = assetIndex > 0 ? `#${assetIndex}` : ''
  const parts = [`Loaded ${job.job_id.slice(0, 12)}…${idxTag}`]

  if (maskJob?.job_id) {
    maskRef.value = `library:${maskJob.job_id}`
    maskPreviewUrl.value = authedContentUrl(maskJob.job_id, 0)
    maskLabel.value = `Binary mask ${maskJob.job_id.slice(0, 12)}…`
    model.value = 'nb3'
    parts.push(`+ hard mask ${maskJob.job_id.slice(0, 10)}…`)
  }
  if (hint) parts.push(hint)
  chainNote.value = parts.join(' · ')
  promptEl.value?.focus()
}

function clearSources() {
  files.value = []
  sourceRefs.value = []
  chainNote.value = ''
}

function clearMask() {
  if (maskPreviewUrl.value && maskPreviewUrl.value.startsWith('blob:')) {
    URL.revokeObjectURL(maskPreviewUrl.value)
  }
  maskFile.value = null
  maskRef.value = ''
  maskPreviewUrl.value = ''
  maskLabel.value = ''
}

async function refreshEstimate() {
  try {
    const m = mode.value === 'decompose' || mode.value === 'upscale' ? 'nb3' : model.value
    const res = mode.value === 'upscale' ? upscaleRes.value : resolution.value || undefined
    const count = mode.value === 'decompose' ? 4 : isGemini.value ? 1 : n.value
    estimate.value = await api.estimate({
      kind: 'image',
      model: m,
      n: count,
      resolution: res,
    })
  } catch {
    estimate.value = null
  }
}

function onPick(e) {
  const cap = mode.value === 'edit' ? maxEditRefs.value : 1
  files.value = [...(e.target.files || [])].slice(0, cap)
  sourceRefs.value = []
  chainNote.value = ''
}

function onDrop(e) {
  drag.value = false
  const cap = mode.value === 'edit' ? maxEditRefs.value : 1
  files.value = [...(e.dataTransfer.files || [])]
    .filter((f) => f.type.startsWith('image/'))
    .slice(0, cap)
  sourceRefs.value = []
  chainNote.value = ''
}

function onPickMask(e) {
  const f = e.target.files?.[0]
  if (!f) return
  clearMask()
  maskFile.value = f
  maskPreviewUrl.value = URL.createObjectURL(f)
  maskLabel.value = f.name
  model.value = 'nb3'
}

function isSvg(a) {
  const p = String(a?.local_path || a?.url || a?.mime_type || '').toLowerCase()
  return p.endsWith('.svg') || p.includes('image/svg')
}

function isRenderableImage(a) {
  const p = String(a?.local_path || a?.url || a?.mime_type || '').toLowerCase()
  return /\.(png|jpe?g|webp|gif|svg)$/i.test(p) || a?.kind === 'image'
}

function assetExt(a) {
  const p = String(a?.local_path || a?.url || '')
  const m = p.match(/\.([a-z0-9]+)$/i)
  return m ? m[1] : isSvg(a) ? 'svg' : 'png'
}

function assetLabel(a, i) {
  if (isSvg(a)) return 'Editable SVG'
  const assets = result.value?.assets || []
  if (assets.some((x) => isSvg(x))) return 'Preview PNG'
  const m = String(result.value?.mode || '').toLowerCase()
  if (m.includes('decompose')) return i === 0 ? 'Layer 0 (BG)' : `Layer ${i} (RGBA)`
  return `Asset #${i + 1}`
}

function assetDownloadName(a, i) {
  const id = result.value?.job_id || 'image'
  const ext = assetExt(a)
  const suffix = (result.value?.assets || []).length > 1 ? `_layer${i}` : ''
  return `${id}${suffix}.${ext}`
}

function assetSrc(a, i = 0) {
  if (result.value?.job_id) {
    return authedContentUrl(result.value.job_id, i)
  }
  return a.url || a.public_url || ''
}

function badgeClass(s) {
  if (s === 'completed' || s === 'done') return 'done'
  if (s === 'failed' || s === 'error') return 'fail'
  return 'run'
}

function onPromptKey(e) {
  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
    e.preventDefault()
    run()
  }
}

function setBusy(v, msg) {
  busy.value = v
  busyMsg.value = msg || ''
  emit('busy', { busy: v, label: msg || 'image' })
  if (v) {
    startedAt.value = Date.now()
    clearInterval(tickTimer)
    tickTimer = setInterval(() => {
      const s = Math.round((Date.now() - startedAt.value) / 1000)
      busyMsg.value = `Working… ${s}s`
      emit('busy', { busy: true, label: `${s}s` })
    }, 500)
  } else {
    clearInterval(tickTimer)
    tickTimer = null
  }
}

function emitChain(payload) {
  window.dispatchEvent(new CustomEvent('imaginarium-chain', { detail: payload }))
}

function chainAsset(action, assetIndex) {
  if (!result.value) return
  emitChain({ action, result: result.value, assetIndex })
}

function emitJobs(job) {
  window.dispatchEvent(new CustomEvent('imaginarium-to-jobs', { detail: job }))
  emit('done', job)
}

async function resolveFirstSource() {
  if (sourceRefs.value.length) return sourceRefs.value[0]
  if (files.value.length) return fileToDataUrl(files.value[0])
  throw new Error('source image required')
}

async function run() {
  error.value = ''
  if (!canRun.value) return
  setBusy(true, 'Working…')
  result.value = null
  try {
    if (mode.value === 'gen') {
      result.value = await api.imageGen({
        prompt: prompt.value,
        model: model.value,
        n: isGemini.value ? 1 : n.value,
        aspect_ratio: aspect.value || undefined,
        resolution: resolution.value || undefined,
        quality: isImage20.value && quality.value ? quality.value : undefined,
        background: isNb3.value && transparent.value && outputFormat.value !== 'svg' ? 'transparent' : undefined,
        thinking_level: isNb3.value && thinkingLevel.value ? thinkingLevel.value : undefined,
        google_search: isGemini.value && googleSearch.value && outputFormat.value !== 'svg' ? true : undefined,
        output_format: isNb3.value && outputFormat.value === 'svg' ? 'svg' : undefined,
        continue_job: isGemini.value && continueJobId.value ? continueJobId.value : undefined,
      })
    } else if (mode.value === 'edit') {
      const images = [...sourceRefs.value]
      for (const f of files.value) images.push(await fileToDataUrl(f))
      let mask = undefined
      if (maskRef.value) mask = maskRef.value
      else if (maskFile.value) mask = await fileToDataUrl(maskFile.value)

      result.value = await api.imageEdit({
        prompt: prompt.value,
        images,
        mask,
        model: mask ? 'nb3' : model.value,
        n: isGemini.value || mask ? 1 : n.value,
        aspect_ratio: aspect.value || undefined,
        resolution: resolution.value || undefined,
        quality: isImage20.value && quality.value ? quality.value : undefined,
        background: isNb3.value && transparent.value && outputFormat.value !== 'svg' ? 'transparent' : undefined,
        thinking_level: isNb3.value && thinkingLevel.value ? thinkingLevel.value : undefined,
        google_search: isGemini.value && googleSearch.value && outputFormat.value !== 'svg' ? true : undefined,
        output_format: isNb3.value && outputFormat.value === 'svg' ? 'svg' : undefined,
        continue_job: isGemini.value && continueJobId.value ? continueJobId.value : undefined,
      })
    } else if (mode.value === 'decompose') {
      const image = await resolveFirstSource()
      result.value = await api.imageDecompose({
        image,
        prompt: prompt.value.trim() || undefined,
        model: 'nb3',
        resolution: resolution.value || undefined,
        thinking_level: thinkingLevel.value || undefined,
      })
    } else if (mode.value === 'upscale') {
      const image = await resolveFirstSource()
      result.value = await api.imageUpscale({
        image,
        model: 'nb3',
        resolution: upscaleRes.value,
      })
    }
    toastOk(`Image ${result.value.status || 'done'}`)
    emit('done', result.value)
  } catch (e) {
    error.value = e.message || String(e)
    toastErr(error.value)
  } finally {
    setBusy(false)
  }
}

onMounted(() => {
  loadPrefs()
  refreshEstimate()
})
</script>

<style scoped>
.grid {
  display: grid;
  gap: 1rem;
  grid-template-columns: 1.2fr 1fr;
}
@media (max-width: 900px) {
  .grid {
    grid-template-columns: 1fr;
  }
}
h2,
h3 {
  margin: 0 0 0.75rem;
  display: flex;
  align-items: center;
  gap: 0.45rem;
  flex-wrap: wrap;
}
.mode-row {
  display: flex;
  gap: 0.35rem;
  margin-bottom: 1rem;
  flex-wrap: wrap;
}
.tab {
  background: transparent;
  border: 1px solid var(--border);
  color: var(--muted);
  border-radius: 999px;
  padding: 0.35rem 0.85rem;
  cursor: pointer;
}
.tab.active {
  color: var(--gold);
  border-color: var(--gold-dim);
  background: rgba(212, 168, 75, 0.08);
}
.pill-bar {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  margin-bottom: 0.75rem;
}
.nb3-panel {
  border: 1px solid var(--border);
  border-radius: 10px;
  padding: 0.7rem 0.8rem 0.45rem;
  margin-bottom: 0.85rem;
  background: rgba(212, 168, 75, 0.04);
}
.checks {
  display: flex;
  flex-wrap: wrap;
  gap: 1rem;
  margin-bottom: 0.35rem;
}
.check {
  display: flex;
  gap: 0.45rem;
  align-items: center;
  color: var(--text);
  font-size: 0.86rem;
  cursor: pointer;
}
.field-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 0.5rem;
}
.btn-sm {
  padding: 0.25rem 0.55rem;
  font-size: 0.78rem;
  border-radius: 8px;
}
.drop-sm {
  padding: 0.65rem;
  font-size: 0.84rem;
}
.mask-attached {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  padding: 0.55rem 0.75rem;
  border: 1px solid var(--gold-dim);
  border-radius: 10px;
  background: rgba(212, 168, 75, 0.06);
}
.mask-mini {
  width: 56px;
  height: 56px;
  object-fit: contain;
  border-radius: 6px;
  border: 1px solid var(--border);
  background: #000;
}
.thumbs {
  display: grid;
  gap: 0.75rem;
  margin: 0.75rem 0;
}
.thumbs.multi {
  grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
}
.asset-card {
  border: 1px solid var(--border);
  border-radius: 10px;
  padding: 0.5rem;
  background: var(--bg);
}
.asset-meta {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-bottom: 0.35rem;
}
.asset-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.3rem;
  margin-top: 0.45rem;
}
.preview {
  align-self: start;
}
.run-line {
  color: var(--warn);
}
</style>
