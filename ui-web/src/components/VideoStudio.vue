<template>
  <div class="workstation">
    <!-- Left Control Rail -->
    <aside class="rail">
      <div class="rail-scroll">
        <div class="seg mode-seg">
          <button
            v-for="m in modes"
            :key="m.id"
            class="seg-btn"
            :class="{ active: mode === m.id }"
            @click="mode = m.id"
          >
            {{ m.label }}
          </button>
        </div>

        <div class="field">
          <div class="field-head">
            <label>Prompt</label>
            <span class="kbd">Ctrl+↵</span>
          </div>
          <textarea
            v-model="prompt"
            placeholder="Slow anamorphic dolly across rain-slicked basalt cliffs…"
            @keydown="onPromptKey"
          />
        </div>

        <div class="field">
          <label>Model</label>
          <select v-model="model">
            <option value="">auto (1.5 generate / video edit+extend)</option>
            <option value="1.5">grok-imagine-video-1.5 (xAI flagship)</option>
            <option value="1.5-lite">grok-imagine-video-1.5-lite (xAI fast/budget)</option>
            <option value="video">grok-imagine-video (xAI legacy / edit / extend)</option>
            <option value="omni">gemini-omni-1.2-flash (Google AV · up to 4K)</option>
            <option value="h3-omni">minimax-h3-omni (Self-Hosted vLLM-Omni · Ref2VA / 32kHz)</option>
            <option value="h3-max">minimax-h3-max (fal.ai · Ref2VA / 32kHz / up to 2K)</option>
            <option value="h3-lipsync">minimax-h3-lipsync (fal.ai · Portrait + Audio Lip-Sync)</option>
            <option value="h3-turbo">minimax-h3-turbo (fal.ai · Fast Budget AV)</option>
          </select>
        </div>

        <div class="grid-2">
          <div class="field" v-if="mode === 't2v' || mode === 'i2v' || mode === 'r2v'">
            <label>Duration (s)</label>
            <input
              v-model.number="duration"
              type="number"
              :min="isH3Model ? 4 : 1"
              :max="isH3Lipsync ? 900 : 15"
            />
          </div>
          <div class="field" v-if="mode === 'extend'">
            <label>Extend (s)</label>
            <input v-model.number="extDuration" type="number" min="2" max="10" />
          </div>
          <div class="field">
            <label>Aspect Ratio</label>
            <select v-model="aspect">
              <option value="">default</option>
              <option>16:9</option>
              <option>21:9</option>
              <option>9:16</option>
              <option>1:1</option>
              <option>5:2</option>
            </select>
          </div>
          <div class="field">
            <label>Resolution</label>
            <select v-model="resolution">
              <option v-if="!isH3Model" value="720p">720p</option>
              <option v-if="isH3Model" value="768p">768p (H3 native)</option>
              <option value="480p">480p</option>
              <option value="1080p" :disabled="!isH3Model && isR2vLike">
                {{ isH3Model ? '1080p' : '1080p (solo T2V/I2V)' }}
              </option>
              <option v-if="isH3Model && model !== 'h3-turbo'" value="2k">2K</option>
            </select>
          </div>
          <div class="field" v-if="isH3Model">
            <label>Seed (optional)</label>
            <input v-model="seed" type="number" min="0" placeholder="random" />
          </div>
        </div>

        <div class="voices-box" v-if="!isH3Model && (mode === 't2v' || mode === 'r2v')">
          <div class="voices-title">Preset Voices (Video 1.5 · &lt;AUDIO_0..2&gt;)</div>
          <div class="grid-3">
            <div class="field" v-for="i in 3" :key="'v' + i">
              <label>Voice {{ i - 1 }}</label>
              <select v-model="voices[i - 1]">
                <option value="">none</option>
                <option v-for="v in voiceIds" :key="v" :value="v">{{ v }}</option>
              </select>
            </div>
          </div>
        </div>

        <div class="voices-box" v-if="isH3Model && (mode === 'r2v' || mode === 'i2v')">
          <div class="voices-title">
            {{ isH3Lipsync ? 'H3 Lip-Sync Audio Track (5s–15m)' : 'MiniMax H3 Multimodal Refs (&lt;Video N&gt; / &lt;Audio N&gt;)' }}
          </div>
          <div class="field" v-if="!isH3Lipsync">
            <label>Reference Videos (≤3 · library:{job_id} or upload)</label>
            <input
              v-model="refVideoText"
              placeholder="library:<blender_guide_id>, …"
            />
          </div>
          <div class="field">
            <label>Reference Audio Clips (≤{{ isH3Lipsync ? 1 : 3 }} · library:{job_id} or upload)</label>
            <input
              v-model="refAudioText"
              placeholder="library:<tts_or_sonus_slice_id>"
            />
            <input
              ref="refAudioInput"
              type="file"
              accept="audio/*"
              :multiple="!isH3Lipsync"
              style="margin-top: 0.35rem"
              @change="onPickRefAudios"
            />
          </div>
          <label v-if="isH3Lipsync" class="check">
            <input type="checkbox" v-model="enableTranscription" />
            Enable transcription-guided lip-sync alignment
          </label>
        </div>

        <div v-if="mode === 'i2v' || mode === 'edit' || mode === 'extend'" class="field">
          <div class="field-head">
            <label>{{ mode === 'i2v' ? 'Start image' : 'Source video' }}</label>
            <button
              v-if="oneFile || oneRef"
              class="btn btn-sm btn-ghost"
              type="button"
              @click="clearOne"
            >
              Clear
            </button>
          </div>
          <div
            class="drop"
            :class="{ drag }"
            @dragover.prevent="drag = true"
            @dragleave="drag = false"
            @drop.prevent="onDropOne"
            @click="$refs.one.click()"
          >
            <img
              v-if="mode === 'i2v' && onePreviewUrl"
              :src="onePreviewUrl"
              class="src-preview alpha-bg"
              alt="start frame"
            />
            <div>{{ oneLabel }}</div>
            <div v-if="chainNote" class="ok mono" style="font-size: 0.76rem">{{ chainNote }}</div>
          </div>
          <input
            ref="one"
            type="file"
            :accept="mode === 'i2v' ? 'image/*' : 'video/*'"
            hidden
            @change="onPickOne"
          />
        </div>

        <div v-if="mode === 'r2v'" class="field">
          <label>Reference images (or voices only)</label>
          <div
            class="drop"
            :class="{ drag }"
            @dragover.prevent="drag = true"
            @dragleave="drag = false"
            @drop.prevent="onDropRefs"
            @click="$refs.refs.click()"
          >
            {{ refFiles.length ? refFiles.map((f) => f.name).join(', ') : 'Drop reference images' }}
          </div>
          <input ref="refs" type="file" accept="image/*" multiple hidden @change="onPickRefs" />
        </div>

        <label class="check">
          <input type="checkbox" v-model="noWait" />
          Submit only (no_wait) — monitor in Jobs
        </label>
      </div>

      <!-- Sticky Rail Footer -->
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
          {{ busy ? busyMsg || 'Working…' : runLabel }}
        </button>
      </div>
    </aside>

    <!-- Right Cinema Theater Stage -->
    <section class="stage-pane">
      <div class="stage-bar">
        <div class="stage-meta">
          <template v-if="result">
            <span class="badge" :class="badgeClass(result.status)">{{ result.status }}</span>
            <span v-if="result.model" class="badge mono">{{ result.model }}</span>
            <span class="mono muted job-id">{{ result.job_id }}</span>
          </template>
          <span v-else class="muted">Cinema Viewport</span>
        </div>
      </div>

      <div class="stage-canvas">
        <div v-if="busy && !result" class="empty-stage">
          <div class="spinner"></div>
          <p class="gold">{{ busyMsg || 'Rendering video…' }}</p>
          <p class="muted">Video jobs can take 30–120s — or enable no_wait to batch in parallel</p>
        </div>

        <div v-else-if="!result" class="empty-stage">
          <div class="empty-icon">▶</div>
          <h3>Cinema Viewport</h3>
          <p class="muted">
            Generate from text, animate a still via <strong>I2V</strong>, or pick any recent clip
            from the filmstrip below.
          </p>
        </div>

        <div v-else class="video-wrap">
          <video v-if="videoSrc" class="hero-video" controls autoplay loop :src="videoSrc" />
          <p v-else class="muted">Job submitted ({{ result.status }}) — track progress in Jobs.</p>
        </div>
      </div>

      <ChainBar v-if="result" :result="result" @chain="emitChain" @to-jobs="emitJobs" />

      <div class="filmstrip" v-if="recentVideos.length">
        <span class="film-label muted">Recent</span>
        <div class="film-scroll">
          <button
            v-for="j in recentVideos"
            :key="j.job_id"
            class="film-item"
            :class="{ active: result?.job_id === j.job_id }"
            type="button"
            :title="`${j.model || j.mode} · ${j.job_id}`"
            @click="inspectJob(j)"
          >
            <img :src="thumbSrc(j.job_id)" loading="lazy" alt="" />
          </button>
        </div>
      </div>
    </section>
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

const PREF = 'imaginarium_video_prefs'
const modes = [
  { id: 't2v', label: 'T2V' },
  { id: 'i2v', label: 'I2V' },
  { id: 'r2v', label: 'R2V' },
  { id: 'edit', label: 'Edit' },
  { id: 'extend', label: 'Extend' },
]
const mode = ref('t2v')
const prompt = ref('')
const model = ref('')
const duration = ref(6)
const extDuration = ref(6)
const aspect = ref('16:9')
const resolution = ref('720p')
const voices = ref(['', '', ''])
const voiceIds = ['eve', 'ara', 'leo', 'rex']
const refVideoText = ref('')
const refAudioText = ref('')
const refAudioFiles = ref([])
const seed = ref('')
const enableTranscription = ref(true)
const noWait = ref(false)
const oneFile = ref(null)
const oneRef = ref('')
const onePreviewUrl = ref('')
const chainNote = ref('')
const refFiles = ref([])
const drag = ref(false)
const busy = ref(false)
const busyMsg = ref('')
const error = ref('')
const result = ref(null)
const recentVideos = ref([])
const estimate = ref(null)
let tickTimer = null
let startedAt = 0

const oneLabel = computed(() => {
  if (oneFile.value) return oneFile.value.name
  if (oneRef.value) return 'Loaded from library'
  return mode.value === 'i2v' ? 'Drop or choose start image' : 'Drop or choose source video'
})

const selectedVoices = computed(() => voices.value.filter(Boolean))
const isH3Model = computed(() =>
  ['h3-omni', 'h3-max', 'h3-lipsync', 'h3-turbo'].includes(model.value)
)
const isH3Lipsync = computed(() => model.value === 'h3-lipsync')
const parsedRefVideos = computed(() =>
  refVideoText.value
    .split(/[\s,]+/)
    .map((s) => s.trim())
    .filter(Boolean)
)
const parsedRefAudioRefs = computed(() =>
  refAudioText.value
    .split(/[\s,]+/)
    .map((s) => s.trim())
    .filter(Boolean)
)
const isR2vLike = computed(
  () => mode.value === 'r2v' || (mode.value === 't2v' && selectedVoices.value.length > 0)
)

const canRun = computed(() => {
  if (mode.value === 'edit' || mode.value === 'extend')
    return (!!oneFile.value || !!oneRef.value) && !!prompt.value.trim()
  if (mode.value === 'i2v') {
    if (isH3Lipsync.value) {
      return (
        (!!oneFile.value || !!oneRef.value) &&
        (parsedRefAudioRefs.value.length > 0 || refAudioFiles.value.length > 0)
      )
    }
    return !!oneFile.value || !!oneRef.value
  }
  if (mode.value === 'r2v') {
    const hasVisual = refFiles.value.length > 0 || parsedRefVideos.value.length > 0
    const hasAudio =
      selectedVoices.value.length > 0 ||
      parsedRefAudioRefs.value.length > 0 ||
      refAudioFiles.value.length > 0
    return !!prompt.value.trim() && (hasVisual || (!isH3Model.value && hasAudio))
  }
  return !!prompt.value.trim()
})

const runLabel = computed(() => {
  if (isH3Lipsync.value) return 'Render H3 Lip-Sync Video'
  if (mode.value === 'i2v') return 'Animate Image → Video'
  if (mode.value === 'extend') return 'Extend Clip'
  if (mode.value === 'edit') return 'Edit Video'
  if (mode.value === 'r2v') return isH3Model.value ? 'Generate H3 Ref2VA' : 'Generate Reference Video'
  return 'Generate Video'
})

const videoSrc = computed(() => {
  const st = String(result.value?.status || '').toLowerCase()
  if (!result.value?.job_id || (st !== 'done' && st !== 'completed')) return ''
  return authedContentUrl(result.value.job_id)
})

watch([mode, duration, extDuration, model, aspect, resolution, selectedVoices], () => {
  if (isH3Model.value && resolution.value === '720p') resolution.value = '768p'
  if (!isH3Model.value && (resolution.value === '768p' || resolution.value === '2k')) {
    resolution.value = '720p'
  }
  if (!isH3Model.value && isR2vLike.value && resolution.value === '1080p') {
    resolution.value = '720p'
  }
  if (isH3Lipsync.value && mode.value !== 'i2v') mode.value = 'i2v'
  savePrefs()
  refreshEstimate()
})

watch(
  () => props.chainPayload,
  async (p) => {
    if (!p) return
    if (p.action === 'i2v') {
      mode.value = 'i2v'
      loadJobMedia(p.result, p.assetIndex || 0)
    } else if (p.action === 'extend') {
      mode.value = 'extend'
      loadJobMedia(p.result, p.assetIndex || 0)
    } else if (p.action === 'video-edit') {
      mode.value = 'edit'
      loadJobMedia(p.result, p.assetIndex || 0)
    }
    emit('chain-consumed')
  }
)

function savePrefs() {
  sessionStorage.setItem(
    PREF,
    JSON.stringify({
      model: model.value,
      duration: duration.value,
      extDuration: extDuration.value,
      aspect: aspect.value,
      resolution: resolution.value,
      noWait: noWait.value,
    })
  )
}

function loadPrefs() {
  try {
    const j = JSON.parse(sessionStorage.getItem(PREF) || '{}')
    if (j.model != null) model.value = j.model
    if (j.duration) duration.value = j.duration
    if (j.extDuration) extDuration.value = j.extDuration
    if (j.aspect != null) aspect.value = j.aspect
    if (j.resolution) resolution.value = j.resolution
    if (j.noWait != null) noWait.value = j.noWait
  } catch {
    /* ignore */
  }
}

function clearOne() {
  if (onePreviewUrl.value && onePreviewUrl.value.startsWith('blob:')) {
    URL.revokeObjectURL(onePreviewUrl.value)
  }
  oneFile.value = null
  oneRef.value = ''
  onePreviewUrl.value = ''
  chainNote.value = ''
}

function loadJobMedia(job, assetIndex = 0) {
  clearOne()
  if (!job?.job_id) return
  oneRef.value = assetIndex > 0 ? `library:${job.job_id}#${assetIndex}` : `library:${job.job_id}`
  onePreviewUrl.value = authedContentUrl(job.job_id, assetIndex)
  const idxTag = assetIndex > 0 ? `#${assetIndex}` : ''
  chainNote.value = `${job.job_id.slice(0, 12)}…${idxTag}`
}

async function loadRecent() {
  try {
    const data = await api.jobs(30)
    const list = Array.isArray(data) ? data : data.jobs || []
    recentVideos.value = list
      .filter((j) => {
        const m = String(j.mode || '').toLowerCase()
        const st = String(j.status || '').toLowerCase()
        return (
          (st === 'done' || st === 'completed') &&
          (m.includes('video') ||
            m.includes('t2v') ||
            m.includes('i2v') ||
            m.includes('extend') ||
            m === 'craft')
        )
      })
      .slice(0, 14)
  } catch {
    /* ignore */
  }
}

async function inspectJob(j) {
  try {
    result.value = await api.job(j.job_id)
  } catch (e) {
    toastErr(e.message || String(e))
  }
}

function thumbSrc(id) {
  return authedThumbUrl(id)
}

async function refreshEstimate() {
  try {
    const m =
      model.value || (mode.value === 'edit' || mode.value === 'extend' ? 'video' : '1.5')
    const d = mode.value === 'extend' ? extDuration.value : duration.value
    estimate.value = await api.estimate({
      kind: 'video',
      model: m,
      duration: d,
      resolution: resolution.value || undefined,
    })
  } catch {
    estimate.value = null
  }
}

function setOneFile(f) {
  clearOne()
  if (!f) return
  oneFile.value = f
  if (f.type.startsWith('image/')) onePreviewUrl.value = URL.createObjectURL(f)
}
function onPickOne(e) {
  setOneFile(e.target.files?.[0] || null)
}
function onDropOne(e) {
  drag.value = false
  setOneFile(e.dataTransfer.files?.[0] || null)
}
function onPickRefs(e) {
  refFiles.value = [...(e.target.files || [])]
}
function onPickRefAudios(e) {
  refAudioFiles.value = [...(e.target.files || [])]
}
function onDropRefs(e) {
  drag.value = false
  refFiles.value = [...(e.dataTransfer.files || [])].filter((f) => f.type.startsWith('image/'))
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
  emit('busy', { busy: v, label: msg || 'video' })
  if (v) {
    startedAt = Date.now()
    clearInterval(tickTimer)
    tickTimer = setInterval(() => {
      const s = Math.round((Date.now() - startedAt) / 1000)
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

async function oneMedia() {
  if (oneRef.value) return oneRef.value
  if (oneFile.value) return fileToDataUrl(oneFile.value)
  throw new Error('media required')
}

async function run() {
  error.value = ''
  if (!canRun.value) return
  setBusy(true, 'Working…')
  try {
    const bodyBase = {
      prompt: prompt.value || undefined,
      model: model.value || undefined,
      no_wait: noWait.value,
      aspect_ratio: aspect.value || undefined,
      resolution: resolution.value || undefined,
      seed: isH3Model.value && seed.value !== '' ? Number(seed.value) : undefined,
      enable_transcription: isH3Lipsync.value ? enableTranscription.value : undefined,
    }
    const collectH3Audios = async () => {
      const list = [...parsedRefAudioRefs.value]
      for (const f of refAudioFiles.value) list.push(await fileToDataUrl(f))
      return list
    }
    let out
    if (mode.value === 't2v') {
      out = await api.videoGen({
        ...bodyBase,
        duration: duration.value,
        reference_audios: !isH3Model.value && selectedVoices.value.length ? selectedVoices.value : undefined,
      })
    } else if (mode.value === 'i2v') {
      const image = await oneMedia()
      const h3Audios = isH3Model.value ? await collectH3Audios() : []
      out = await api.videoGen({
        ...bodyBase,
        image,
        reference_videos: isH3Model.value && parsedRefVideos.value.length ? parsedRefVideos.value : undefined,
        reference_audios: h3Audios.length ? h3Audios : undefined,
        duration: duration.value,
      })
    } else if (mode.value === 'r2v') {
      const reference_images = []
      for (const f of refFiles.value) reference_images.push(await fileToDataUrl(f))
      const audios = isH3Model.value ? await collectH3Audios() : selectedVoices.value
      out = await api.videoGen({
        ...bodyBase,
        reference_images: reference_images.length ? reference_images : undefined,
        reference_videos: isH3Model.value && parsedRefVideos.value.length ? parsedRefVideos.value : undefined,
        reference_audios: audios.length ? audios : undefined,
        duration: duration.value,
      })
    } else if (mode.value === 'edit') {
      const video = await oneMedia()
      out = await api.videoEdit({
        prompt: prompt.value,
        video,
        model: model.value || undefined,
        no_wait: noWait.value,
      })
    } else {
      const video = await oneMedia()
      out = await api.videoExtend({
        prompt: prompt.value,
        video,
        duration: extDuration.value,
        model: model.value || undefined,
        no_wait: noWait.value,
      })
    }
    result.value = out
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
})

onUnmounted(() => {
  clearOne()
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
  padding: 0.4rem 0.25rem;
}
.field-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
}
.voices-box {
  border: 1px solid var(--border);
  border-radius: 10px;
  padding: 0.6rem 0.7rem 0.2rem;
  margin-bottom: 0.75rem;
  background: rgba(255, 255, 255, 0.02);
}
.voices-title {
  font-size: 0.7rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  color: var(--muted);
  margin-bottom: 0.45rem;
}
.grid-3 {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 0.45rem;
}
.src-preview {
  max-height: 92px;
  max-width: 100%;
  border-radius: 6px;
  margin-bottom: 0.4rem;
  object-fit: contain;
}
.check {
  display: flex;
  gap: 0.45rem;
  align-items: center;
  margin: 0.4rem 0;
  color: var(--muted);
  font-size: 0.84rem;
  cursor: pointer;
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

.stage-meta {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  flex-wrap: wrap;
}
.job-id {
  font-size: 0.78rem;
}
.video-wrap {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
}
.hero-video {
  max-width: 100%;
  max-height: calc(100vh - 245px);
  width: 100%;
  border-radius: 10px;
  background: #000;
  box-shadow: 0 18px 50px rgba(0, 0, 0, 0.6);
  border: 1px solid var(--border);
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
  font-size: 1.35rem;
  display: flex;
  align-items: center;
  justify-content: center;
}
.empty-stage h3 {
  margin: 0 0 0.4rem;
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
  width: 78px;
  height: 48px;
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
