<template>
  <div class="workstation">
    <!-- Left Control Rail -->
    <aside class="rail">
      <div class="rail-scroll">
        <div class="field">
          <label>Voice Engine</label>
          <select v-model="model">
            <optgroup label="Google Gemini TTS (Acting-Directed · ~$0.015/min)">
              <option value="gemini-tts">gemini-3.8-flash-tts (flagship · 30 voices + style)</option>
              <option value="gemini-tts-lite">gemini-3.8-flash-lite-tts (fast / budget)</option>
            </optgroup>
            <optgroup label="xAI Grok Voice TTS ($0.015 / 1k chars)">
              <option value="grok-tts">grok-tts (eve/ara/rex/sal/leo · [pause] [whisper])</option>
            </optgroup>
            <optgroup label="Local Offline Sidecar ($0.00)">
              <option value="local-tts">local-tts (Kokoro-82M / Kyutai Pocket-TTS)</option>
            </optgroup>
          </select>
        </div>

        <div class="grid-2">
          <div class="field">
            <label>Voice Preset</label>
            <select v-model="voice">
              <option v-for="v in voiceOptions" :key="v.id" :value="v.id">{{ v.label }}</option>
            </select>
          </div>
          <div class="field">
            <label>Custom Voice ID</label>
            <input v-model="customVoice" placeholder="optional override" />
          </div>
        </div>

        <div v-if="isGoogle" class="field">
          <label>Acting / Delivery Direction</label>
          <input
            v-model="style"
            placeholder="e.g. Speak softly, breathy late-night indie radio host…"
          />
          <div class="chips">
            <button
              v-for="p in stylePresets"
              :key="p.label"
              class="chip"
              type="button"
              @click="style = p.prompt"
            >
              {{ p.label }}
            </button>
          </div>
        </div>

        <div v-if="isXai" class="grid-2">
          <div class="field">
            <label>Language</label>
            <input v-model="language" placeholder="en" />
          </div>
          <div class="field">
            <label>Format</label>
            <select v-model="outputFormat">
              <option value="wav">WAV (lossless)</option>
              <option value="mp3">MP3 (compact)</option>
            </select>
          </div>
        </div>

        <div class="field">
          <div class="field-head">
            <label>Script / Narration ({{ text.length }} chars)</label>
            <span class="kbd">Ctrl+↵</span>
          </div>
          <textarea
            v-model="text"
            class="script-box"
            :placeholder="textPlaceholder"
            @keydown="onKey"
          />
        </div>
      </div>

      <!-- Sticky Footer -->
      <div class="rail-footer">
        <p v-if="error" class="err" style="margin: 0">{{ error }}</p>
        <div class="est-row">
          <span v-if="estimate" class="muted mono est-text">
            ≈ ${{ Number(estimate.estimated_usd).toFixed(4) }} · {{ estimate.model }}
          </span>
          <span v-else class="muted est-text">Ready</span>
          <span v-if="busy" class="badge run">Synthesizing…</span>
        </div>
        <button class="btn btn-primary run-btn" :disabled="busy || !text.trim()" @click="run">
          {{ busy ? 'Synthesizing…' : '🎙 Synthesize Voice' }}
        </button>
      </div>
    </aside>

    <!-- Right Voice Audition Stage -->
    <section class="stage-pane">
      <div class="stage-bar">
        <div class="stage-meta">
          <template v-if="result">
            <span class="badge done">{{ result.status }}</span>
            <span class="badge mono">{{ result.model }}</span>
            <span class="mono muted">{{ result.job_id }}</span>
          </template>
          <span v-else class="muted">Voice &amp; Narration Audition Stage</span>
        </div>
        <div class="row" v-if="result">
          <button class="btn btn-sm" type="button" @click="copyLibRef">
            Copy library:{{ result.job_id.slice(0, 8) }}…
          </button>
          <a class="btn btn-sm" :href="audioSrc" :download="`${result.job_id}.wav`">Download</a>
        </div>
      </div>

      <div class="stage-canvas voice-stage">
        <div v-if="busy && !result" class="empty-stage">
          <div class="spinner"></div>
          <p class="gold">Synthesizing voice track…</p>
        </div>

        <div v-else-if="!result" class="empty-stage">
          <div class="empty-icon">🎙</div>
          <h3>Narrator &amp; Voice Studio</h3>
          <p class="muted">
            Audition Google Gemini 3.8 acting-directed voices, xAI Grok TTS, or your local
            Kokoro / Pocket-TTS sidecar. Every take saves as <span class="mono">library:{job_id}</span>
            ready for multi-track short-film timelines.
          </p>
        </div>

        <div v-else class="player-card card">
          <div class="player-head">
            <span class="badge gold">🎙 {{ result.model }}</span>
            <span class="mono muted">{{ result.job_id }}</span>
          </div>
          <audio ref="audioEl" class="audio-el" controls autoplay :src="audioSrc" />
          <p v-if="result.prompt" class="transcript">"{{ result.prompt }}"</p>
        </div>
      </div>

      <!-- Recent Voice Takes -->
      <div class="takes-bar" v-if="recentTakes.length">
        <span class="film-label muted">Recent Takes</span>
        <div class="takes-scroll">
          <button
            v-for="t in recentTakes"
            :key="t.job_id"
            class="take-pill"
            :class="{ active: result?.job_id === t.job_id }"
            type="button"
            @click="inspectTake(t)"
          >
            <span class="take-model mono">{{ shortModel(t.model) }}</span>
            <span class="take-text">{{ (t.prompt || t.job_id).slice(0, 34) }}</span>
          </button>
        </div>
      </div>
    </section>
  </div>
</template>

<script setup>
import { ref, computed, watch, onMounted } from 'vue'
import { api, authedContentUrl } from '../api'
import { toastOk, toastErr } from '../toast'

const emit = defineEmits(['done', 'busy'])

const model = ref('gemini-tts')
const voice = ref('Aoede')
const customVoice = ref('')
const style = ref('Speak softly, breathy, intimate midnight radio voice, slight melancholy')
const language = ref('en')
const outputFormat = ref('wav')
const text = ref('')
const busy = ref(false)
const error = ref('')
const result = ref(null)
const estimate = ref(null)
const recentTakes = ref([])
const audioEl = ref(null)

const googleVoices = [
  { id: 'Aoede', label: 'Aoede (breezy / indie female)' },
  { id: 'Kore', label: 'Kore (firm / clear female)' },
  { id: 'Leda', label: 'Leda (youthful / airy female)' },
  { id: 'Despina', label: 'Despina (smooth / warm female)' },
  { id: 'Zephyr', label: 'Zephyr (bright)' },
  { id: 'Vindemiatrix', label: 'Vindemiatrix (gentle / hushed)' },
  { id: 'Sulafat', label: 'Sulafat (warm narrator)' },
  { id: 'Charon', label: 'Charon (informative / deep)' },
  { id: 'Fenrir', label: 'Fenrir (excitable / bold)' },
  { id: 'Orus', label: 'Orus (firm male)' },
  { id: 'Puck', label: 'Puck (upbeat)' },
]
const xaiVoices = [
  { id: 'eve', label: 'eve (expressive female)' },
  { id: 'ara', label: 'ara (warm conversational female)' },
  { id: 'sal', label: 'sal (smooth neutral)' },
  { id: 'rex', label: 'rex (clear bold male)' },
  { id: 'leo', label: 'leo (deep authoritative male)' },
]
const localVoices = [
  { id: 'af_sky', label: 'af_sky (Kokoro soft female)' },
  { id: 'af_heart', label: 'af_heart (Kokoro warm female)' },
  { id: 'af_bella', label: 'af_bella (Kokoro expressive female)' },
  { id: 'af_nicole', label: 'af_nicole (Kokoro whispery female)' },
  { id: 'bf_emma', label: 'bf_emma (Kokoro British female)' },
  { id: 'am_adam', label: 'am_adam (Kokoro male)' },
]

const stylePresets = [
  {
    label: 'CASTOR Midnight Radio',
    prompt: 'Speak softly, breathy, intimate late-night indie radio host, slight nostalgic melancholy',
  },
  {
    label: 'Haunted Whisper',
    prompt: 'Speak in a hushed, cinematic close-mic whisper with delicate pauses between phrases',
  },
  {
    label: 'Sci-Fi Transmission',
    prompt: 'Calm, poetic, slightly detached signal transmission from deep space',
  },
  {
    label: 'Warm Documentary',
    prompt: 'Warm, grounded documentary narrator with natural conversational cadence',
  },
]

const isGoogle = computed(() => model.value.startsWith('gemini'))
const isXai = computed(() => model.value === 'grok-tts')
const voiceOptions = computed(() =>
  isGoogle.value ? googleVoices : isXai.value ? xaiVoices : localVoices
)
const textPlaceholder = computed(() =>
  isXai.value
    ? 'The copper line is humming again. [pause] Do you hear the static between worlds?'
    : 'I waited where the copper meets the rain — listening for a frequency only you could hear.'
)
const audioSrc = computed(() => (result.value?.job_id ? authedContentUrl(result.value.job_id) : ''))

watch(model, () => {
  const opts = voiceOptions.value
  if (!opts.some((v) => v.id === voice.value)) voice.value = opts[0].id
  refreshEstimate()
})
watch(text, () => refreshEstimate())

async function refreshEstimate() {
  try {
    estimate.value = await api.estimate({
      kind: 'speech',
      model: model.value,
      chars: Math.max(1, text.value.trim().length || 200),
    })
  } catch {
    estimate.value = null
  }
}

async function loadRecent() {
  try {
    const data = await api.jobs(40)
    const list = Array.isArray(data) ? data : data.jobs || []
    recentTakes.value = list
      .filter((j) => String(j.mode || '').toLowerCase() === 'speech_generate')
      .slice(0, 14)
  } catch {
    /* ignore */
  }
}

function shortModel(m) {
  const s = String(m || '')
  if (s.includes('3.8-flash-lite')) return 'gem-lite'
  if (s.includes('3.8-flash')) return 'gem-3.8'
  if (s.includes('grok')) return 'grok-tts'
  return 'local'
}

async function inspectTake(t) {
  try {
    result.value = await api.job(t.job_id)
  } catch (e) {
    toastErr(e.message)
  }
}

async function copyLibRef() {
  if (!result.value?.job_id) return
  try {
    await navigator.clipboard.writeText(`library:${result.value.job_id}`)
    toastOk('Copied library reference')
  } catch {
    toastErr('Clipboard failed')
  }
}

function onKey(e) {
  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
    e.preventDefault()
    run()
  }
}

async function run() {
  if (!text.value.trim()) return
  error.value = ''
  busy.value = true
  emit('busy', { busy: true, label: 'voice' })
  try {
    const out = await api.speechGen({
      text: text.value,
      model: model.value,
      voice: customVoice.value.trim() || voice.value,
      style: isGoogle.value && style.value.trim() ? style.value.trim() : undefined,
      language: isXai.value ? language.value || 'en' : undefined,
      output_format: isXai.value ? outputFormat.value : 'wav',
    })
    result.value = out
    emit('done', out)
    loadRecent()
  } catch (e) {
    error.value = e.message || String(e)
    toastErr(error.value)
  } finally {
    busy.value = false
    emit('busy', { busy: false })
  }
}

onMounted(() => {
  refreshEstimate()
  loadRecent()
})
</script>

<style scoped>
.field-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
}
.script-box {
  min-height: 150px;
}
.chips {
  display: flex;
  flex-wrap: wrap;
  gap: 0.3rem;
  margin-top: 0.35rem;
}
.chip {
  border: 1px solid var(--border-strong);
  background: var(--bg-elev);
  color: var(--muted);
  border-radius: 999px;
  padding: 0.2rem 0.55rem;
  font-size: 0.72rem;
  cursor: pointer;
}
.chip:hover {
  border-color: var(--gold-dim);
  color: var(--gold);
}
.est-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}
.est-text {
  font-size: 0.78rem;
}
.run-btn {
  width: 100%;
  padding: 0.62rem 1rem;
}
.stage-meta {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  flex-wrap: wrap;
}
.player-card {
  width: 100%;
  max-width: 640px;
  padding: 1.35rem 1.5rem;
  box-shadow: 0 20px 60px rgba(0, 0, 0, 0.45);
}
.player-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-bottom: 0.9rem;
}
.audio-el {
  width: 100%;
  margin-bottom: 0.9rem;
}
.transcript {
  margin: 0;
  padding: 0.75rem 0.9rem;
  border-radius: 8px;
  background: var(--bg-input);
  border: 1px solid var(--border);
  font-style: italic;
  color: var(--text);
}
.empty-stage {
  text-align: center;
  max-width: 440px;
  padding: 2rem;
}
.empty-icon {
  width: 54px;
  height: 54px;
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
.takes-bar {
  display: flex;
  align-items: center;
  gap: 0.65rem;
  padding: 0.55rem 0.9rem;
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
.takes-scroll {
  display: flex;
  gap: 0.45rem;
  overflow-x: auto;
}
.take-pill {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  padding: 0.32rem 0.65rem;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--bg-panel);
  color: inherit;
  font-size: 0.78rem;
  cursor: pointer;
  flex-shrink: 0;
}
.take-pill.active,
.take-pill:hover {
  border-color: var(--gold);
  background: var(--gold-soft);
}
.take-model {
  color: var(--gold);
  font-size: 0.72rem;
}
</style>
