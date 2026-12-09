<template>
  <div class="workstation">
    <!-- Left Control Rail -->
    <aside class="rail">
      <div class="rail-scroll">
        <div class="seg mode-seg">
          <button class="seg-btn" :class="{ active: mode === 'gen' }" @click="setMode('gen')">
            Generate
          </button>
          <button class="seg-btn" :class="{ active: mode === 'edit' }" @click="setMode('edit')">
            Edit
          </button>
          <button
            class="seg-btn"
            :class="{ active: mode === 'decompose' }"
            @click="setMode('decompose')"
          >
            Decompose
          </button>
          <button
            class="seg-btn"
            :class="{ active: mode === 'upscale' }"
            @click="setMode('upscale')"
          >
            Upscale
          </button>
        </div>

        <div v-if="continueJobId && (mode === 'gen' || mode === 'edit')" class="pill-bar">
          <span class="badge done">↻ Turn · {{ continueJobId.slice(0, 12) }}…</span>
          <button class="btn btn-sm btn-ghost" type="button" @click="continueJobId = ''">×</button>
        </div>

        <div class="field" v-if="mode !== 'upscale'">
          <div class="field-head">
            <label>
              {{
                mode === 'decompose'
                  ? 'Decomposition hint (optional)'
                  : maskSource
                    ? 'Fill prompt (inside masked region)'
                    : 'Prompt'
              }}
            </label>
            <span class="kbd">Ctrl+↵</span>
          </div>
          <textarea
            ref="promptEl"
            v-model="prompt"
            :placeholder="promptPlaceholder"
            @keydown="onPromptKey"
          />
        </div>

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

        <div class="grid-2">
          <div class="field" v-if="mode === 'gen' || mode === 'edit'">
            <label>Aspect Ratio</label>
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
            <label>{{ mode === 'upscale' ? 'Target Resolution' : 'Resolution' }}</label>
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

          <div class="field" v-if="(mode === 'gen' || mode === 'edit') && !isGemini">
            <label>Count (n)</label>
            <input v-model.number="n" type="number" min="1" max="4" />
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
          <div class="nb3-title">
            <span class="gold">✦</span> Nano Banana Options
          </div>
          <div class="grid-2">
            <div class="field" v-if="isNb3">
              <label>Thinking</label>
              <select v-model="thinkingLevel">
                <option value="">{{ mode === 'decompose' ? 'high (default)' : 'default' }}</option>
                <option value="minimal">minimal (fast)</option>
                <option value="medium">medium</option>
                <option value="high">high (deep)</option>
              </select>
            </div>
            <div class="field" v-if="isNb3 && (mode === 'gen' || mode === 'edit')">
              <label>Output</label>
              <select v-model="outputFormat">
                <option value="png">Raster PNG</option>
                <option value="svg">Layered SVG</option>
              </select>
            </div>
          </div>
          <div class="checks" v-if="mode === 'gen' || mode === 'edit'">
            <label class="check" v-if="isNb3">
              <input type="checkbox" v-model="transparent" :disabled="outputFormat === 'svg'" />
              Transparent RGBA PNG
            </label>
            <label class="check">
              <input type="checkbox" v-model="googleSearch" :disabled="outputFormat === 'svg'" />
              Google Search grounding
            </label>
          </div>
        </div>

        <!-- Source image(s) for Edit / Decompose / Upscale -->
        <div v-if="mode !== 'gen'" class="field">
          <div class="field-head">
            <label>
              {{ mode === 'edit' ? `Source image(s) · max ${maxEditRefs}` : 'Source image' }}
            </label>
            <button
              v-if="files.length || sourceRefs.length"
              class="btn btn-sm btn-ghost"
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
            <div v-if="sourcePreviews.length" class="src-thumbs">
              <img
                v-for="(u, idx) in sourcePreviews"
                :key="idx"
                :src="u"
                class="src-mini alpha-bg"
                alt="source"
              />
            </div>
            <div v-if="files.length" class="mono src-names">
              {{ files.map((f) => f.name).join(', ') }}
            </div>
            <div v-else-if="chainNote" class="ok src-names">{{ chainNote }}</div>
            <div v-else>Drop image{{ mode === 'edit' ? '(s)' : '' }} or click to choose</div>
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
            <label>Hard binary mask (NB3 · white = edit)</label>
            <button
              v-if="maskSource"
              class="btn btn-sm btn-ghost"
              type="button"
              @click="clearMask"
            >
              × Remove
            </button>
          </div>
          <div v-if="maskSource" class="mask-attached">
            <img v-if="maskPreviewUrl" :src="maskPreviewUrl" class="mask-mini" alt="binary mask" />
            <div class="mask-info">
              <div class="ok mono">{{ maskLabel }}</div>
              <div class="muted">Pixel-locked fill on <span class="mono">nb3</span></div>
            </div>
          </div>
          <div v-else class="drop drop-sm" @click="$refs.maskFile.click()">
            Optional: pick mask PNG — or paint in <strong>Craft → Export+mask</strong>
          </div>
          <input ref="maskFile" type="file" accept="image/png" hidden @change="onPickMask" />
        </div>
      </div>

      <!-- Sticky Footer Action Bar -->
      <div class="rail-footer">
        <p v-if="error" class="err foot-msg">{{ error }}</p>
        <div class="est-row">
          <span v-if="estimate" class="muted mono est-text">
            ≈ ${{ Number(estimate.estimated_usd).toFixed(4) }} · {{ estimate.model }}
          </span>
          <span v-else class="muted est-text">Ready</span>
          <span v-if="busy" class="badge run">{{ busyMsg }}</span>
        </div>
        <button class="btn btn-primary run-btn" :disabled="busy || !canRun" @click="run">
          {{ runButtonLabel }}
        </button>
      </div>
    </aside>

    <!-- Right Visual Stage -->
    <section class="stage-pane">
      <div class="stage-bar">
        <div class="stage-meta">
          <template v-if="result">
            <span class="badge" :class="badgeClass(result.status)">{{ result.status }}</span>
            <span v-if="result.model" class="badge mono">{{ result.model }}</span>
            <span class="mono muted job-id">{{ result.job_id }}</span>
            <span v-if="assets.length > 1" class="badge gold">
              {{ assetLabel(activeAsset, activeAssetIdx) }} ({{ activeAssetIdx + 1 }}/{{ assets.length }})
            </span>
          </template>
          <span v-else class="muted">Image Viewport</span>
        </div>

        <div class="stage-tools">
          <button
            class="btn btn-sm"
            :class="{ 'btn-active': showChecker }"
            type="button"
            @click="showChecker = !showChecker"
            title="Toggle transparency checkerboard backdrop"
          >
            ▦ Alpha Grid
          </button>
          <button
            v-if="result && activeAsset && isRenderableImage(activeAsset)"
            class="btn btn-sm"
            type="button"
            @click="lightboxOpen = true"
            title="Inspect fullscreen"
          >
            ⤢ Zoom
          </button>
        </div>
      </div>

      <!-- Main Hero Canvas -->
      <div class="stage-canvas">
        <div v-if="busy && !result" class="empty-stage">
          <div class="spinner"></div>
          <p class="gold">{{ busyMsg || 'Generating…' }}</p>
          <p class="muted">Assets save automatically to your local library</p>
        </div>

        <div v-else-if="!result" class="empty-stage">
          <div class="empty-icon">✦</div>
          <h3>Ready to create</h3>
          <p class="muted">
            Write a prompt on the left and hit <span class="kbd">Ctrl+↵</span> — or pick any recent
            render from the filmstrip below to inspect, mask, decompose, or upscale.
          </p>
        </div>

        <div v-else class="hero-wrap">
          <img
            v-if="activeAsset && isRenderableImage(activeAsset)"
            class="hero-img"
            :class="{ 'alpha-bg': showChecker }"
            :src="assetSrc(activeAsset, activeAssetIdx)"
            :alt="assetLabel(activeAsset, activeAssetIdx)"
            @click="lightboxOpen = true"
          />
          <a
            v-else-if="activeAsset"
            class="btn"
            :href="assetSrc(activeAsset, activeAssetIdx)"
            target="_blank"
            rel="noopener"
          >
            Open asset #{{ activeAssetIdx }}
          </a>
        </div>
      </div>

      <!-- Multi-asset Layer / SVG Strip -->
      <div v-if="result && assets.length > 1" class="layer-strip">
        <button
          v-for="(a, i) in assets"
          :key="i"
          class="layer-tile"
          :class="{ active: activeAssetIdx === i }"
          type="button"
          @click="activeAssetIdx = i"
        >
          <img
            v-if="isRenderableImage(a)"
            :src="assetSrc(a, i)"
            class="layer-thumb alpha-bg"
            :alt="assetLabel(a, i)"
          />
          <div class="layer-meta">
            <span class="layer-name">{{ assetLabel(a, i) }}</span>
            <span class="mono muted">{{ assetExt(a).toUpperCase() }}</span>
          </div>
        </button>
      </div>

      <!-- Docked Chain Toolbar (operates on the currently active asset/layer!) -->
      <ChainBar
        v-if="result"
        :result="result"
        :asset-index="activeAssetIdx"
        @chain="emitChain"
        @to-jobs="emitJobs"
      />

      <!-- Bottom Recent Image Filmstrip -->
      <div class="filmstrip" v-if="recentJobs.length">
        <span class="film-label muted">Recent</span>
        <div class="film-scroll">
          <button
            v-for="j in recentJobs"
            :key="j.job_id"
            class="film-item"
            :class="{ active: result?.job_id === j.job_id }"
            type="button"
            :title="`${j.model || j.mode} · ${j.job_id}`"
            @click="inspectJob(j)"
          >
            <img :src="thumbSrc(j.job_id)" class="alpha-bg" loading="lazy" alt="" />
          </button>
        </div>
      </div>
    </section>

    <!-- Fullscreen Lightbox -->
    <div
      v-if="lightboxOpen && result && activeAsset"
      class="lightbox"
      @click.self="lightboxOpen = false"
    >
      <img
        :src="assetSrc(activeAsset, activeAssetIdx)"
        :class="{ 'alpha-bg': showChecker }"
        :alt="assetLabel(activeAsset, activeAssetIdx)"
      />
      <div class="lightbox-bar">
        <span class="badge mono">{{ result.job_id }}</span>
        <span class="badge gold">{{ assetLabel(activeAsset, activeAssetIdx) }}</span>
        <a
          class="btn btn-sm"
          :href="assetSrc(activeAsset, activeAssetIdx)"
          :download="assetDownloadName(activeAsset, activeAssetIdx)"
        >
          Download
        </a>
        <button class="btn btn-sm" type="button" @click="lightboxOpen = false">Close (Esc)</button>
      </div>
    </div>
  </div>
</template>

<script setup>
import { ref, computed, watch, onMounted, onUnmounted } from 'vue'
import { api, authedContentUrl, authedThumbUrl, fileToDataUrl } from '../api'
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
const filePreviewUrls = ref([])
const sourceRefs = ref([])
const chainPreviewUrls = ref([])
const chainNote = ref('')
const maskFile = ref(null)
const maskRef = ref('')
const maskPreviewUrl = ref('')
const maskLabel = ref('')

const drag = ref(false)
const busy = ref(false)
const busyMsg = ref('')
const error = ref('')
const result = ref(null)
const activeAssetIdx = ref(0)
const showChecker = ref(true)
const lightboxOpen = ref(false)
const recentJobs = ref([])
const estimate = ref(null)
const promptEl = ref(null)
const startedAt = ref(0)
let tickTimer = null

const assets = computed(() => result.value?.assets || [])
const activeAsset = computed(() => assets.value[activeAssetIdx.value] || assets.value[0] || null)
const sourcePreviews = computed(() => [...chainPreviewUrls.value, ...filePreviewUrls.value])

const isImage20 = computed(() =>
  ['2.0', 'image-2.0', 'image-2', 'imagine-2', 'grok-imagine-image-2.0'].includes(model.value)
)
const isNb3 = computed(() =>
  ['nb3', 'nb-3', 'nano-banana', 'nano-banana-3', 'gemini-nano-banana-3'].includes(model.value)
)
const isGemini = computed(
  () =>
    ['nb3', 'nb-2.1', 'nb-lite', 'nb-pro'].includes(model.value) ||
    String(model.value || '').startsWith('gemini-')
)
const maxEditRefs = computed(() => (isGemini.value ? 14 : isImage20.value ? 5 : 3))
const maskSource = computed(() => !!maskRef.value || !!maskFile.value)

const promptPlaceholder = computed(() => {
  if (mode.value === 'decompose') {
    return 'Optional: e.g. Separate clean background, atmospheric mist, foreground subject…'
  }
  if (maskSource.value) {
    return 'Describe what to generate inside the masked region — outside pixels stay locked…'
  }
  if (outputFormat.value === 'svg' && isNb3.value) {
    return 'Clean geometric logo / poster with live editable <text> layers…'
  }
  return 'Cinematic portrait in warm tungsten and midnight obsidian…'
})

const canRun = computed(() => {
  const hasSrc = files.value.length > 0 || sourceRefs.value.length > 0
  if (mode.value === 'upscale' || mode.value === 'decompose') return hasSrc
  if (mode.value === 'edit') return hasSrc && !!prompt.value.trim()
  return !!prompt.value.trim()
})

const runButtonLabel = computed(() => {
  if (busy.value) return busyMsg.value || 'Working…'
  if (mode.value === 'decompose') return 'Decompose Layers'
  if (mode.value === 'upscale') return `Upscale → ${upscaleRes.value.toUpperCase()}`
  if (mode.value === 'edit') return maskSource.value ? 'NB3 Hard-Mask Fill' : 'Run Edit'
  return outputFormat.value === 'svg' && isNb3.value ? 'Generate Layered SVG' : 'Generate Image'
})

function setMode(next) {
  mode.value = next
  if (next === 'decompose' || next === 'upscale') model.value = 'nb3'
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

function revokeFilePreviews() {
  for (const u of filePreviewUrls.value) URL.revokeObjectURL(u)
  filePreviewUrls.value = []
}

async function loadChainSources(job, assetIndex = 0, maskJob = null, hint = null) {
  clearSources()
  clearMask()
  if (!job?.job_id) return

  const refStr = assetIndex > 0 ? `library:${job.job_id}#${assetIndex}` : `library:${job.job_id}`
  sourceRefs.value = [refStr]
  chainPreviewUrls.value = [authedContentUrl(job.job_id, assetIndex)]
  const idxTag = assetIndex > 0 ? `#${assetIndex}` : ''
  const parts = [`${job.job_id.slice(0, 12)}…${idxTag}`]

  if (maskJob?.job_id) {
    maskRef.value = `library:${maskJob.job_id}`
    maskPreviewUrl.value = authedContentUrl(maskJob.job_id, 0)
    maskLabel.value = `Binary mask ${maskJob.job_id.slice(0, 12)}…`
    model.value = 'nb3'
    parts.push('+ hard mask')
  }
  if (hint) parts.push(hint)
  chainNote.value = parts.join(' · ')
  promptEl.value?.focus()
}

function clearSources() {
  revokeFilePreviews()
  files.value = []
  sourceRefs.value = []
  chainPreviewUrls.value = []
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

async function loadRecent() {
  try {
    const data = await api.jobs(30)
    const list = Array.isArray(data) ? data : data.jobs || []
    recentJobs.value = list
      .filter((j) => {
        const m = String(j.mode || '').toLowerCase()
        const st = String(j.status || '').toLowerCase()
        return (
          (st === 'done' || st === 'completed') &&
          !m.includes('video') &&
          !m.includes('t2v') &&
          !m.includes('i2v') &&
          !m.includes('extend') &&
          m !== 'craft' &&
          !m.includes('audio')
        )
      })
      .slice(0, 18)
  } catch {
    /* ignore */
  }
}

async function inspectJob(j) {
  try {
    const full = await api.job(j.job_id)
    result.value = full
    activeAssetIdx.value = 0
  } catch (e) {
    toastErr(e.message || String(e))
  }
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

function setPickedFiles(list) {
  revokeFilePreviews()
  const cap = mode.value === 'edit' ? maxEditRefs.value : 1
  files.value = list.slice(0, cap)
  filePreviewUrls.value = files.value.map((f) => URL.createObjectURL(f))
  sourceRefs.value = []
  chainPreviewUrls.value = []
  chainNote.value = ''
}

function onPick(e) {
  setPickedFiles([...(e.target.files || [])])
}

function onDrop(e) {
  drag.value = false
  setPickedFiles([...(e.dataTransfer.files || [])].filter((f) => f.type.startsWith('image/')))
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

function thumbSrc(id) {
  return authedThumbUrl(id)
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
  if (!a) return 'Asset'
  if (isSvg(a)) return 'Editable SVG'
  if (assets.value.some((x) => isSvg(x))) return 'Preview PNG'
  const m = String(result.value?.mode || '').toLowerCase()
  if (m.includes('decompose')) return i === 0 ? 'Layer 0 (BG)' : `Layer ${i} (RGBA)`
  return assets.value.length > 1 ? `Variant #${i + 1}` : 'Output'
}

function assetDownloadName(a, i) {
  const id = result.value?.job_id || 'image'
  const ext = assetExt(a)
  const suffix = assets.value.length > 1 ? `_layer${i}` : ''
  return `${id}${suffix}.${ext}`
}

function assetSrc(a, i = 0) {
  if (result.value?.job_id) return authedContentUrl(result.value.job_id, i)
  return a?.url || a?.public_url || ''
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

function onGlobalKey(e) {
  if (e.key === 'Escape' && lightboxOpen.value) lightboxOpen.value = false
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
  setBusy(true, 'Generating…')
  try {
    let out
    if (mode.value === 'gen') {
      out = await api.imageGen({
        prompt: prompt.value,
        model: model.value,
        n: isGemini.value ? 1 : n.value,
        aspect_ratio: aspect.value || undefined,
        resolution: resolution.value || undefined,
        quality: isImage20.value && quality.value ? quality.value : undefined,
        background:
          isNb3.value && transparent.value && outputFormat.value !== 'svg'
            ? 'transparent'
            : undefined,
        thinking_level: isNb3.value && thinkingLevel.value ? thinkingLevel.value : undefined,
        google_search:
          isGemini.value && googleSearch.value && outputFormat.value !== 'svg' ? true : undefined,
        output_format: isNb3.value && outputFormat.value === 'svg' ? 'svg' : undefined,
        continue_job: isGemini.value && continueJobId.value ? continueJobId.value : undefined,
      })
    } else if (mode.value === 'edit') {
      const images = [...sourceRefs.value]
      for (const f of files.value) images.push(await fileToDataUrl(f))
      let mask = undefined
      if (maskRef.value) mask = maskRef.value
      else if (maskFile.value) mask = await fileToDataUrl(maskFile.value)

      out = await api.imageEdit({
        prompt: prompt.value,
        images,
        mask,
        model: mask ? 'nb3' : model.value,
        n: isGemini.value || mask ? 1 : n.value,
        aspect_ratio: aspect.value || undefined,
        resolution: resolution.value || undefined,
        quality: isImage20.value && quality.value ? quality.value : undefined,
        background:
          isNb3.value && transparent.value && outputFormat.value !== 'svg'
            ? 'transparent'
            : undefined,
        thinking_level: isNb3.value && thinkingLevel.value ? thinkingLevel.value : undefined,
        google_search:
          isGemini.value && googleSearch.value && outputFormat.value !== 'svg' ? true : undefined,
        output_format: isNb3.value && outputFormat.value === 'svg' ? 'svg' : undefined,
        continue_job: isGemini.value && continueJobId.value ? continueJobId.value : undefined,
      })
    } else if (mode.value === 'decompose') {
      const image = await resolveFirstSource()
      out = await api.imageDecompose({
        image,
        prompt: prompt.value.trim() || undefined,
        model: 'nb3',
        resolution: resolution.value || undefined,
        thinking_level: thinkingLevel.value || undefined,
      })
    } else if (mode.value === 'upscale') {
      const image = await resolveFirstSource()
      out = await api.imageUpscale({
        image,
        model: 'nb3',
        resolution: upscaleRes.value,
      })
    }
    result.value = out
    activeAssetIdx.value = 0
    if (out?.ok === false) {
      error.value = out.error || 'Generation failed'
    }
    emit('done', out)
    loadRecent()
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
  loadRecent()
  window.addEventListener('keydown', onGlobalKey)
})

onUnmounted(() => {
  window.removeEventListener('keydown', onGlobalKey)
  revokeFilePreviews()
  clearMask()
  clearInterval(tickTimer)
})
</script>

<style scoped>
.mode-seg {
  width: 100%;
  margin-bottom: 0.85rem;
}
.mode-seg .seg-btn {
  flex: 1;
  text-align: center;
  padding: 0.4rem 0.35rem;
}

.pill-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  margin-bottom: 0.7rem;
}

.field-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 0.5rem;
}

.nb3-panel {
  border: 1px solid rgba(224, 178, 81, 0.22);
  border-radius: 10px;
  padding: 0.65rem 0.75rem 0.45rem;
  margin-bottom: 0.78rem;
  background: rgba(224, 178, 81, 0.04);
}
.nb3-title {
  font-size: 0.72rem;
  font-weight: 650;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: var(--muted);
  margin-bottom: 0.5rem;
}

.checks {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
  margin-bottom: 0.2rem;
}
.check {
  display: flex;
  gap: 0.45rem;
  align-items: center;
  font-size: 0.84rem;
  cursor: pointer;
}

.src-thumbs {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 0.4rem;
  margin-bottom: 0.4rem;
}
.src-mini {
  width: 54px;
  height: 54px;
  border-radius: 6px;
  object-fit: cover;
  border: 1px solid var(--border-strong);
}
.src-names {
  font-size: 0.78rem;
  word-break: break-word;
}

.drop-sm {
  padding: 0.55rem 0.65rem;
  font-size: 0.8rem;
}

.mask-attached {
  display: flex;
  align-items: center;
  gap: 0.65rem;
  padding: 0.5rem 0.65rem;
  border: 1px solid var(--gold-dim);
  border-radius: 8px;
  background: var(--gold-soft);
}
.mask-mini {
  width: 48px;
  height: 48px;
  object-fit: contain;
  border-radius: 6px;
  border: 1px solid var(--border-strong);
  background: #000;
}
.mask-info {
  font-size: 0.78rem;
  min-width: 0;
}

.est-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}
.est-text {
  font-size: 0.78rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.foot-msg {
  margin: 0;
  font-size: 0.8rem;
}
.run-btn {
  width: 100%;
  padding: 0.62rem 1rem;
  font-size: 0.9rem;
}

/* Right stage */
.stage-meta {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  flex-wrap: wrap;
  min-width: 0;
}
.job-id {
  font-size: 0.78rem;
}
.stage-tools {
  display: flex;
  gap: 0.35rem;
  align-items: center;
}
.btn-active {
  border-color: var(--gold-dim);
  color: var(--gold);
  background: var(--gold-soft);
}

.hero-wrap {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
}
.hero-img {
  max-width: 100%;
  max-height: calc(100vh - 280px);
  border-radius: 10px;
  object-fit: contain;
  box-shadow: 0 18px 50px rgba(0, 0, 0, 0.55);
  border: 1px solid var(--border);
  cursor: zoom-in;
}
@media (max-width: 1024px) {
  .hero-img {
    max-height: 62vh;
  }
}

.empty-stage {
  text-align: center;
  max-width: 420px;
  padding: 2rem 1rem;
}
.empty-icon {
  width: 52px;
  height: 52px;
  margin: 0 auto 0.85rem;
  border-radius: 14px;
  background: var(--gold-soft);
  border: 1px solid rgba(224, 178, 81, 0.28);
  color: var(--gold);
  font-size: 1.4rem;
  display: flex;
  align-items: center;
  justify-content: center;
}
.empty-stage h3 {
  margin: 0 0 0.4rem;
  font-size: 1.05rem;
}
.empty-stage p {
  margin: 0.25rem 0;
  font-size: 0.86rem;
}

.spinner {
  width: 34px;
  height: 34px;
  margin: 0 auto 0.85rem;
  border: 3px solid var(--border-strong);
  border-top-color: var(--gold);
  border-radius: 50%;
  animation: spin 0.85s linear infinite;
}
@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

/* Layer strip */
.layer-strip {
  display: flex;
  gap: 0.55rem;
  padding: 0.55rem 0.9rem;
  overflow-x: auto;
  border-top: 1px solid var(--border);
  background: rgba(14, 18, 27, 0.88);
}
.layer-tile {
  display: flex;
  align-items: center;
  gap: 0.55rem;
  padding: 0.35rem 0.55rem;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--bg-panel);
  color: inherit;
  cursor: pointer;
  flex-shrink: 0;
  text-align: left;
  transition: border-color 0.14s, background 0.14s;
}
.layer-tile:hover {
  border-color: var(--border-strong);
}
.layer-tile.active {
  border-color: var(--gold);
  background: var(--gold-soft);
}
.layer-thumb {
  width: 46px;
  height: 46px;
  border-radius: 6px;
  object-fit: contain;
  border: 1px solid var(--border);
}
.layer-meta {
  display: flex;
  flex-direction: column;
  gap: 0.1rem;
  font-size: 0.78rem;
}
.layer-name {
  font-weight: 600;
}

/* Bottom Filmstrip */
.filmstrip {
  display: flex;
  align-items: center;
  gap: 0.65rem;
  padding: 0.5rem 0.9rem;
  border-top: 1px solid var(--border);
  background: rgba(10, 13, 19, 0.92);
}
.film-label {
  font-size: 0.72rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  flex-shrink: 0;
}
.film-scroll {
  display: flex;
  gap: 0.45rem;
  overflow-x: auto;
  padding: 2px 0;
}
.film-item {
  width: 56px;
  height: 56px;
  padding: 0;
  border-radius: 7px;
  overflow: hidden;
  border: 1.5px solid var(--border);
  background: #05070b;
  cursor: pointer;
  flex-shrink: 0;
  transition: border-color 0.14s, transform 0.1s;
}
.film-item:hover {
  border-color: var(--gold-dim);
  transform: translateY(-1px);
}
.film-item.active {
  border-color: var(--gold);
  box-shadow: 0 0 0 2px rgba(224, 178, 81, 0.25);
}
.film-item img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}
</style>
