<template>
  <div class="workstation">
    <!-- Left Control Rail -->
    <aside class="rail">
      <div class="rail-scroll">
        <!-- Mode switch: Music vs SFX -->
        <div class="seg mode-seg" role="tablist" aria-label="Audio Studio mode">
          <button
            class="seg-btn"
            :class="{ active: mode === 'music' }"
            type="button"
            @click="mode = 'music'"
          >
            🎵 Music
          </button>
          <button
            class="seg-btn"
            :class="{ active: mode === 'sfx' }"
            type="button"
            @click="mode = 'sfx'"
          >
            🔊 SFX &amp; Foley
          </button>
        </div>

        <!-- MUSIC MODE -->
        <template v-if="mode === 'music'">
          <div class="field">
            <label>Music Engine (Google Cloud + $0 Self-Hosted)</label>
            <select v-model="musicModel">
              <optgroup label="Google Lyria 4 (Gemini API · $0.10/track · 48 kHz)">
                <option value="lyria-4">lyria-4 (48 kHz stereo · up to 5m · Song Plan + audio seed)</option>
              </optgroup>
              <optgroup label="MiniMax-Music3 (SGLang-Omni :8814 · &lt;$20M/yr)">
                <option value="minimax-music-3">minimax-music-3 (flagship vocal · 32 kHz · up to 6m)</option>
              </optgroup>
              <optgroup label="ACE Music v1 Flash (acemusic.ai :23765 · &lt;$500k/yr)">
                <option value="ace-music-v1-flash">ace-music-v1-flash (48 kHz lossless · looped 2B · up to 10m)</option>
              </optgroup>
              <optgroup label="ACE-Step 1.5 (MIT · FastAPI or acestep.cpp :8815)">
                <option value="acestep-1.5-xl">acestep-1.5-xl (4B LM + 4B/5B DiT · up to 10m)</option>
                <option value="acestep-1.5">acestep-1.5 (lightweight / local GGUF 48 kHz)</option>
              </optgroup>
              <optgroup label="Stable Audio 3.0 (Licensed Data :8816 · <$1M/yr)">
                <option value="stable-audio-3-medium">stable-audio-3-medium (scores &amp; stems · up to 380s)</option>
                <option value="stable-audio-3-small-music">stable-audio-3-small-music (CPU-capable · up to 120s)</option>
              </optgroup>
            </select>
          </div>

          <div class="grid-3">
            <div class="field">
              <label>Duration (s)</label>
              <input v-model.number="musicDuration" type="number" min="5" :max="musicMaxDur" step="5" />
            </div>
            <div class="field">
              <label>Takes (1–8)</label>
              <input v-model.number="takes" type="number" min="1" max="8" />
            </div>
            <div class="field">
              <label>Seed</label>
              <input v-model="seedStr" type="text" placeholder="auto" />
            </div>
          </div>

          <div class="row-between">
            <label class="check-label">
              <input v-model="instrumental" type="checkbox" />
              <span>Instrumental only</span>
            </label>
            <span v-if="isMusic3" class="muted mono tiny">
              {{ music3Frames }} frames @ 25 Hz
            </span>
          </div>

          <div class="field">
            <div class="field-head">
              <label>{{ isMusic3 ? 'Structured Caption / Style' : 'Style / Music Prompt' }}</label>
              <span class="kbd">Ctrl+↵</span>
            </div>
            <textarea
              v-model="style"
              class="style-box"
              :placeholder="musicStylePlaceholder"
              @keydown="onKey"
            />
            <div class="chips">
              <button
                v-for="p in musicPresets"
                :key="p.label"
                class="chip"
                type="button"
                @click="applyMusicPreset(p)"
              >
                {{ p.label }}
              </button>
            </div>
          </div>

          <div v-if="(!instrumental || isAceFlash) && !isSa3Music" class="field">
            <label>
              {{
                instrumental && isAceFlash
                  ? 'Section Structure (Instrumental [Intro - ...] / [Drop - ...] tags)'
                  : 'Lyrics (put [Verse], [Chorus] on their own lines)'
              }}
            </label>
            <textarea
              v-model="lyrics"
              class="lyrics-box"
              :placeholder="
                instrumental && isAceFlash
                  ? '[Intro - Filtered Acid Pulse, Rain Static]\n\n[Groove A - Swung 2-Step Rimshots, Warm Sub-Bass]\n\n[Breakdown - Sub-Bass and Spectral Voices Only]\n\n[Drop 2 - Chopped Breakcore Glitches, Acid 303]\n\n[Outro - Beat Drops Out, Cavern Reverb Tail]'
                  : '[Verse]\nMorning light filtering through the pine\n\n[Chorus]\nSoftly the world begins to breathe'
              "
              @keydown="onKey"
            />
          </div>

          <!-- Inline Lint Hints -->
          <div v-if="liveWarnings.length" class="lint-box">
            <div v-for="(w, idx) in liveWarnings" :key="idx" class="lint-item">⚠ {{ w }}</div>
          </div>

          <!-- ACE Music / ACE-Step / Advanced Controls -->
          <details class="adv-box" :open="isAceFamily">
            <summary>
              {{
                isAceFlash
                  ? 'ACE Music v1 Flash Controls (BPM · Key · ABC Score)'
                  : isAceStep
                    ? 'ACE-Step Controls (BPM · Key · Covers)'
                    : 'Advanced / Reference Audio'
              }}
            </summary>
            <div class="adv-inner">
              <div v-if="isAceFamily" class="grid-2">
                <div class="field">
                  <label>BPM</label>
                  <input v-model="bpmStr" type="number" min="30" max="300" placeholder="auto" />
                </div>
                <div class="field">
                  <label>Key / Scale</label>
                  <input v-model="keyScale" placeholder="e.g. F minor, C major" />
                </div>
                <div class="field">
                  <label>Time Sig</label>
                  <input v-model="timeSig" placeholder="4/4" />
                </div>
                <div v-if="isAceStep" class="field">
                  <label>Vocal Lang</label>
                  <input v-model="vocalLang" placeholder="en" />
                </div>
              </div>
              <div class="grid-2">
                <div class="field">
                  <label>Steps</label>
                  <input v-model="stepsStr" type="number" min="1" max="100" :placeholder="isAceFlash ? 'auto' : 'default (8)'" />
                </div>
                <div v-if="isAceFamily" class="field">
                  <label class="check-label" style="margin-top: 1.45rem">
                    <input v-model="thinking" type="checkbox" />
                    <span>{{ isAceFlash ? 'ABC Score First' : '5Hz LM Thinking' }}</span>
                  </label>
                </div>
                <div v-else class="field">
                  <label>Init Noise (0–1)</label>
                  <input v-model="initNoiseStr" type="number" min="0" max="1" step="0.05" placeholder="0.6" />
                </div>
              </div>
              <div v-if="!isAceFlash" class="field">
                <label>Reference Audio (library:{job_id} — covers / repaint / A2A)</label>
                <input v-model="refAudio" placeholder="optional library:01M9..." />
              </div>
              <div v-if="!isAceFlash && refAudio.trim()" class="grid-2">
                <div class="field">
                  <label>Repaint Start (s)</label>
                  <input v-model="repaintStartStr" type="number" min="0" step="0.5" placeholder="optional" />
                </div>
                <div class="field">
                  <label>Repaint End (s)</label>
                  <input v-model="repaintEndStr" type="number" min="0" step="0.5" placeholder="optional" />
                </div>
              </div>
            </div>
          </details>

          <div class="ace-attribution">
            Open-weight music includes
            <a href="https://acemusic.ai" target="_blank" rel="noopener noreferrer">ACE Music</a>
            (acemusic.ai)
          </div>
        </template>

        <!-- SFX & FOLEY MODE -->
        <template v-else>
          <div class="field">
            <label>SFX Engine (Licensed Freesound / AudioSparx · $0)</label>
            <select v-model="sfxModel">
              <option value="stable-audio-3-small-sfx">
                stable-audio-3-small-sfx (433M CPU · ~0.7s · up to 120s)
              </option>
              <option value="stable-audio-3-medium">
                stable-audio-3-medium (1.4B CUDA · up to 380s)
              </option>
            </select>
          </div>

          <div class="grid-3">
            <div class="field">
              <label>Duration (s)</label>
              <input v-model.number="sfxDuration" type="number" min="1" :max="sfxMaxDur" step="1" />
            </div>
            <div class="field">
              <label>Takes (1–8)</label>
              <input v-model.number="takes" type="number" min="1" max="8" />
            </div>
            <div class="field">
              <label>Seed</label>
              <input v-model="seedStr" type="text" placeholder="auto" />
            </div>
          </div>

          <div class="field">
            <div class="field-head">
              <label>SFX / Foley Prompt</label>
              <span class="kbd">Ctrl+↵</span>
            </div>
            <textarea
              v-model="sfxPrompt"
              class="style-box"
              placeholder="TrackType: SFX, heavy steel vault door slamming shut with deep low-mid thud, close ribbon mic in dead concrete room, fast tail decay"
              @keydown="onKey"
            />
            <div class="chips">
              <button
                v-for="p in sfxPresets"
                :key="p.label"
                class="chip"
                type="button"
                @click="applySfxPreset(p)"
              >
                {{ p.label }}
              </button>
            </div>
          </div>

          <div v-if="liveWarnings.length" class="lint-box">
            <div v-for="(w, idx) in liveWarnings" :key="idx" class="lint-item">⚠ {{ w }}</div>
          </div>

          <details class="adv-box">
            <summary>Sampler &amp; Audio-to-Audio / Inpainting</summary>
            <div class="adv-inner">
              <div class="grid-2">
                <div class="field">
                  <label>Steps (default 8)</label>
                  <input v-model="sfxStepsStr" type="number" min="1" max="100" placeholder="8" />
                </div>
                <div class="field">
                  <label>CFG (1.0 post-trained)</label>
                  <input v-model="sfxCfgStr" type="number" min="0.5" max="15" step="0.5" placeholder="1.0" />
                </div>
              </div>
              <div class="field">
                <label>Negative Prompt (-base checkpoints)</label>
                <input v-model="sfxNeg" placeholder="optional e.g. muffled, distortion" />
              </div>
              <div class="field">
                <label>Init / Inpaint Audio (library:{job_id})</label>
                <input v-model="refAudio" placeholder="optional library:01M9..." />
              </div>
              <div v-if="refAudio.trim()" class="grid-3">
                <div class="field">
                  <label>Noise</label>
                  <input v-model="initNoiseStr" type="number" min="0" max="1" step="0.05" placeholder="0.6" />
                </div>
                <div class="field">
                  <label>Mask Start</label>
                  <input v-model="repaintStartStr" type="number" min="0" step="0.5" placeholder="s" />
                </div>
                <div class="field">
                  <label>Mask End</label>
                  <input v-model="repaintEndStr" type="number" min="0" step="0.5" placeholder="s" />
                </div>
              </div>
            </div>
          </details>
        </template>
      </div>

      <!-- Sticky Footer -->
      <div class="rail-footer">
        <p v-if="error" class="err" style="margin: 0">{{ error }}</p>
        <div class="est-row">
          <span class="muted mono est-text">
            {{ estLabel }} · {{ takes }} take{{ takes > 1 ? 's' : '' }} · {{ activeModel }}
          </span>
          <span v-if="busy" class="badge run">Generating…</span>
        </div>
        <button class="btn btn-primary run-btn" :disabled="busy || !canSubmit" @click="run">
          {{
            busy
              ? `Generating ${takes} take${takes > 1 ? 's' : ''}…`
              : mode === 'music'
                ? `🎵 Generate Music (${takes}×)`
                : `🔊 Generate SFX (${takes}×)`
          }}
        </button>
      </div>
    </aside>

    <!-- Right Multi-Take Audition Stage -->
    <section class="stage-pane">
      <div class="stage-bar">
        <div class="stage-meta">
          <template v-if="result">
            <span class="badge done">{{ result.status }}</span>
            <span class="badge mono">{{ result.model }}</span>
            <span class="badge">{{ (result.assets || []).length }} take(s)</span>
            <span class="mono muted">{{ result.job_id }}</span>
          </template>
          <span v-else class="muted">Open-Weight Music &amp; SFX Multi-Take Audition Stage</span>
        </div>
        <div class="row" v-if="result">
          <button class="btn btn-sm" type="button" @click="copyRef(`library:${result.job_id}`)">
            Copy library:{{ result.job_id.slice(0, 8) }}…
          </button>
        </div>
      </div>

      <div class="stage-canvas audio-stage">
        <div v-if="busy && !result" class="empty-stage">
          <div class="spinner"></div>
          <p class="gold">
            Generating {{ takes }} {{ mode === 'music' ? 'music' : 'SFX' }} take{{ takes > 1 ? 's' : '' }} on
            {{ activeModel }}…
          </p>
        </div>

        <div v-else-if="!result" class="empty-stage">
          <div class="empty-icon">{{ mode === 'music' ? '🎵' : '🔊' }}</div>
          <h3>Open-Weight Audio Studio</h3>
          <p class="muted">
            Generate full vocal songs with <strong>MiniMax-Music3</strong> (<span class="mono">:8814</span>),
            MIT tracks &amp; covers with <strong>ACE-Step 1.5/XL</strong> (<span class="mono">:8815</span>),
            or instant CPU foley &amp; licensed film scores with <strong>Stable Audio 3.0</strong>
            (<span class="mono">:8816</span>). Sweep <span class="mono">n=4–8</span> parallel takes and
            audition them side-by-side right here.
          </p>
        </div>

        <div v-else class="takes-grid-wrap">
          <div class="takes-grid">
            <div
              v-for="(asset, idx) in result.assets || []"
              :key="asset.id || idx"
              class="take-card card"
            >
              <div class="take-head">
                <div class="row">
                  <span class="badge gold">Take #{{ idx + 1 }}</span>
                  <span class="mono muted tiny">library:{{ result.job_id }}#{{ idx }}</span>
                </div>
                <div class="row">
                  <button
                    class="btn btn-sm"
                    type="button"
                    @click="copyRef(`library:${result.job_id}${idx > 0 ? `#${idx}` : ''}`)"
                  >
                    Copy ref
                  </button>
                  <a
                    class="btn btn-sm"
                    :href="takeUrl(result.job_id, idx)"
                    :download="`${result.job_id}_take${idx + 1}.wav`"
                  >
                    WAV
                  </a>
                </div>
              </div>
              <audio class="audio-el" controls :src="takeUrl(result.job_id, idx)" />
            </div>
          </div>

          <p v-if="result.prompt" class="prompt-preview">
            {{ result.prompt }}
          </p>
        </div>
      </div>

      <!-- Recent Audio Jobs Filmstrip -->
      <div class="takes-bar" v-if="recentJobs.length">
        <span class="film-label muted">Recent Audio</span>
        <div class="takes-scroll">
          <button
            v-for="j in recentJobs"
            :key="j.job_id"
            class="take-pill"
            :class="{ active: result?.job_id === j.job_id }"
            type="button"
            @click="inspectJob(j)"
          >
            <span class="take-model mono">{{ shortModel(j.model) }}</span>
            <span class="take-text">{{ (j.prompt || j.job_id).slice(0, 32) }}</span>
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

const mode = ref('music')
const musicModel = ref('minimax-music-3')
const sfxModel = ref('stable-audio-3-small-sfx')
const musicDuration = ref(180)
const sfxDuration = ref(5)
const takes = ref(2)
const seedStr = ref('')
const instrumental = ref(false)
const style = ref('')
const lyrics = ref('')
const bpmStr = ref('')
const keyScale = ref('')
const timeSig = ref('')
const vocalLang = ref('en')
const stepsStr = ref('')
const thinking = ref(true)
const refAudio = ref('')
const initNoiseStr = ref('')
const repaintStartStr = ref('')
const repaintEndStr = ref('')

const sfxPrompt = ref('')
const sfxNeg = ref('')
const sfxStepsStr = ref('8')
const sfxCfgStr = ref('1.0')

const busy = ref(false)
const error = ref('')
const result = ref(null)
const recentJobs = ref([])
const estimatedUsd = ref(0)

const estLabel = computed(() =>
  estimatedUsd.value > 0 ? `~$${estimatedUsd.value.toFixed(2)} API` : '$0.00 Local/Self-Hosted'
)

const musicPresets = [
  {
    label: 'CASTOR Nordic Noir (Music3)',
    model: 'minimax-music-3',
    instrumental: false,
    style:
      '### Global Metadata\nDark Nordic indie synth-pop ballad at a slow tempo (around 88 BPM), moving from hushed melancholic restraint to an expansive, cathartic climax. Intimate late-night studio mix with wide reverb tails and warm analog saturation.\n\n### Vocal Details\nSolo female lead vocalist with a haunting, breathy contralto timbre. Verses are delivered close-mic and whispered; choruses open into sustained emotive vibrato with subtle double-tracked harmonies.\n\n### Arrangement\nIntro: Sparse felt piano chords over faint tape hiss and distant sub-bass swell.\nVerse: Minimal piano ostinato with breathing analog pads.\nChorus: Wide stereo synth strings, crisp snare with cavernous tail, and resonant bassline bloom under the vocal.\nOutro: Strips back to solitary felt piano decaying into silence.',
  },
  {
    label: 'Masked DJ Glitch Garage (ACE Flash)',
    model: 'ace-music-v1-flash',
    instrumental: true,
    bpm: '134',
    keyScale: 'C minor',
    style:
      'Nocturnal UK future garage and experimental glitch IDM instrumental, 134 BPM, swung vinyl-crackle two-step rimshot percussion, warm rolling sub-bass swells, spectral pitched wordless female vocal fragments in cavernous tunnel reverb, fractured polyrhythmic snare micro-edits, detuned Rhodes chords emerging from static',
    lyrics:
      '[Intro - Rain Vinyl Static, Distant Sub-Bass Swell]\n\n[Groove A - Swung 2-Step Rimshots, Warm Sub-Bass]\n\n[Breakdown - Detuned Rhodes, Spectral Chopped Voices Only]\n\n[Drop 2 - Polyrhythmic Glitch Snares, Heavy Rolling Sub]\n\n[Outro - Beat Drops Out, Rain Static Reverb Tail]',
  },
  {
    label: 'Cyberpunk Synthwave (ACE-Step)',
    model: 'acestep-1.5-xl',
    instrumental: true,
    style:
      '1990s cyberpunk anime synthwave instrumental, driving arpeggiated analog bass, punchy gated reverb drums, shimmering neon lead synths, dark rainy nocturnal atmosphere, warm tape saturation',
  },
  {
    label: 'Film Score Bed (SA3)',
    model: 'stable-audio-3-medium',
    instrumental: true,
    style:
      'TrackType: Music, VocalType: Instrumental, Genre: Cinematic, Instruments: Cello, Felt Piano, Analog Pad, tense noir underscore at 76 BPM with sustained low strings and sparse muted piano notes',
  },
]

const sfxPresets = [
  {
    label: 'Vault Slam',
    duration: 4,
    prompt:
      'TrackType: SFX, heavy steel vault door slamming shut with deep low-mid thud, close ribbon mic in dead concrete chamber, fast tail decay',
  },
  {
    label: 'Sci-Fi Riser',
    duration: 6,
    prompt:
      'TrackType: SFX, escalating dark analog sci-fi tension riser building pitch and harmonic saturation into a crisp sub-bass impact drop',
  },
  {
    label: 'Tape Stop Sub',
    duration: 3,
    prompt:
      'TrackType: SFX, massive sub-bass note mimicking a vinyl record or analog tape machine powering down with smeared descending pitch',
  },
  {
    label: 'Rainy Noir Alley',
    duration: 15,
    prompt:
      'TrackType: SFX, steady midnight rain falling onto wet asphalt and tin awnings in a quiet city alley, distant low neon transformer hum, stereo field recording',
  },
]

const activeModel = computed(() => (mode.value === 'music' ? musicModel.value : sfxModel.value))
const isLyria4 = computed(() => musicModel.value === 'lyria-4')
const isMusic3 = computed(() => musicModel.value === 'minimax-music-3')
const isAceFlash = computed(() => musicModel.value === 'ace-music-v1-flash')
const isAceStep = computed(() => musicModel.value.startsWith('acestep'))
const isAceFamily = computed(() => isAceFlash.value || isAceStep.value)
const isSa3Music = computed(() => musicModel.value.startsWith('stable-audio-3'))
const musicMaxDur = computed(() =>
  isLyria4.value
    ? 300
    : isMusic3.value
      ? 360
      : isAceFamily.value
        ? 600
        : musicModel.value === 'stable-audio-3-medium'
          ? 380
          : 120
)
const sfxMaxDur = computed(() => (sfxModel.value === 'stable-audio-3-medium' ? 380 : 120))
const music3Frames = computed(() =>
  Math.min(9000, Math.max(25, Math.round((Number(musicDuration.value) || 180) * 25)))
)

const musicStylePlaceholder = computed(() =>
  isLyria4.value
    ? 'Natural studio brief for Google Lyria 4 (45–300s · 48 kHz · optional audio reference seed & lyrics; ~$0.10/track)'
    : isMusic3.value
      ? '### Global Metadata\n...\n\n### Vocal Details\n...\n\n### Arrangement\n...'
      : isSa3Music.value
        ? 'TrackType: Music, VocalType: Instrumental, Genre: Cinematic, ...'
        : 'Genre, emotion, instruments, timbre, production style (set BPM/Key in ACE-Step Controls below)'
)

const liveWarnings = computed(() => {
  const out = []
  if (mode.value === 'music' && isMusic3.value) {
    const low = style.value.toLowerCase()
    if (style.value.trim() && (!low.includes('global metadata') || !low.includes('arrangement'))) {
      out.push('Tip: Use 3-tier Structured Caption headings (### Global Metadata / ### Vocal Details / ### Arrangement) for best Music3 control.')
    }
    if (!instrumental.value && lyrics.value.trim()) {
      const hasInline = lyrics.value.split('\n').some((ln) => {
        const t = ln.trim()
        const m = t.match(/^\[[^\]]+\](.+)$/)
        return !!(m && m[1].trim())
      })
      if (hasInline) {
        out.push('Put every [Section] tag on its own line — SGLang-Omni drops lyrics on the same line as [Verse].')
      }
    }
  } else if (
    (mode.value === 'sfx' && sfxPrompt.value.trim() && !sfxPrompt.value.toLowerCase().includes('tracktype:')) ||
    (mode.value === 'music' && isSa3Music.value && style.value.trim() && !style.value.toLowerCase().includes('tracktype:'))
  ) {
    out.push(
      mode.value === 'sfx'
        ? 'Tip: Prefixing "TrackType: SFX, " boosts Stable Audio 3 adherence.'
        : 'Tip: Prefixing "TrackType: Music, VocalType: Instrumental, " boosts Stable Audio 3 score quality.'
    )
  }
  return out
})

const canSubmit = computed(() =>
  mode.value === 'music' ? style.value.trim().length > 0 : sfxPrompt.value.trim().length > 0
)

function applyMusicPreset(p) {
  musicModel.value = p.model
  instrumental.value = p.instrumental
  style.value = p.style
  if (p.lyrics !== undefined) lyrics.value = p.lyrics
  if (p.bpm !== undefined) bpmStr.value = p.bpm
  if (p.keyScale !== undefined) keyScale.value = p.keyScale
}

function applySfxPreset(p) {
  sfxDuration.value = p.duration
  sfxPrompt.value = p.prompt
}

function takeUrl(jobId, idx) {
  return authedContentUrl(jobId, idx)
}

function parseOptionalInt(v) {
  const s = String(v ?? '').trim()
  if (!s) return undefined
  const n = Number.parseInt(s, 10)
  return Number.isFinite(n) ? n : undefined
}

function parseOptionalFloat(v) {
  const s = String(v ?? '').trim()
  if (!s) return undefined
  const n = Number.parseFloat(s)
  return Number.isFinite(n) ? n : undefined
}

function shortModel(m) {
  const s = String(m || '')
  if (s.includes('music-3')) return 'music3'
  if (s.includes('v1-flash')) return 'ace-flash'
  if (s.includes('acestep-1.5-xl')) return 'ace-xl'
  if (s.includes('acestep')) return 'ace-1.5'
  if (s.includes('small-sfx')) return 'sa3-sfx'
  if (s.includes('small-music')) return 'sa3-sm'
  if (s.includes('stable-audio')) return 'sa3-med'
  return s.slice(0, 8)
}

async function copyRef(text) {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text)
    } else {
      const ta = document.createElement('textarea')
      ta.value = text
      ta.style.position = 'fixed'
      ta.style.opacity = '0'
      document.body.appendChild(ta)
      ta.select()
      document.execCommand('copy')
      document.body.removeChild(ta)
    }
    toastOk(`Copied ${text}`)
  } catch {
    toastErr('Clipboard failed')
  }
}

let estSeq = 0
async function refreshEstimate() {
  const seq = ++estSeq
  const n = Math.min(8, Math.max(1, Number(takes.value) || 1))
  const dur = mode.value === 'music' ? Number(musicDuration.value) || 180 : Number(sfxDuration.value) || 5
  try {
    const est = await api.estimate({
      kind: mode.value === 'music' ? 'music' : 'sfx',
      model: activeModel.value,
      n,
      duration: Math.max(1, Math.round(dur)),
    })
    if (seq === estSeq && typeof est?.estimated_usd === 'number') {
      estimatedUsd.value = est.estimated_usd
    }
  } catch {
    if (seq === estSeq) {
      estimatedUsd.value = activeModel.value === 'lyria-4' ? 0.1 * n : 0
    }
  }
}

watch([mode, musicModel, sfxModel, musicDuration, sfxDuration, takes], refreshEstimate, {
  immediate: true,
})

async function loadRecent() {
  try {
    const data = await api.jobs(40)
    const list = Array.isArray(data) ? data : data.jobs || []
    recentJobs.value = list
      .filter((j) => {
        const m = String(j.mode || '').toLowerCase()
        return m === 'music_generate' || m === 'sfx_generate'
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
    toastErr(e.message)
  }
}

function onKey(e) {
  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
    e.preventDefault()
    run()
  }
}

async function run() {
  if (!canSubmit.value || busy.value) return
  error.value = ''
  busy.value = true
  emit('busy', { busy: true, label: mode.value === 'music' ? 'music' : 'sfx' })
  try {
    const n = Math.min(8, Math.max(1, Number(takes.value) || 1))
    const seed = parseOptionalInt(seedStr.value)
    let out
    if (mode.value === 'music') {
      out = await api.musicGen({
        model: musicModel.value,
        style: style.value.trim(),
        lyrics: (!instrumental.value || isAceFlash.value) && lyrics.value.trim() ? lyrics.value : undefined,
        instrumental: instrumental.value,
        duration_s: Number(musicDuration.value) || undefined,
        bpm: isAceFamily.value ? parseOptionalInt(bpmStr.value) : undefined,
        key_scale: isAceFamily.value && keyScale.value.trim() ? keyScale.value.trim() : undefined,
        time_signature: isAceFamily.value && timeSig.value.trim() ? timeSig.value.trim() : undefined,
        vocal_language: isAceStep.value && vocalLang.value.trim() ? vocalLang.value.trim() : undefined,
        n,
        seed,
        steps: parseOptionalInt(stepsStr.value),
        thinking: isAceFamily.value ? thinking.value : undefined,
        reference_audio: refAudio.value.trim() || undefined,
        init_noise_level: parseOptionalFloat(initNoiseStr.value),
        repaint_start_s: parseOptionalFloat(repaintStartStr.value),
        repaint_end_s: parseOptionalFloat(repaintEndStr.value),
      })
    } else {
      out = await api.sfxGen({
        model: sfxModel.value,
        prompt: sfxPrompt.value.trim(),
        negative_prompt: sfxNeg.value.trim() || undefined,
        duration_s: Number(sfxDuration.value) || 5.0,
        steps: parseOptionalInt(sfxStepsStr.value),
        cfg_scale: parseOptionalFloat(sfxCfgStr.value),
        n,
        seed,
        init_audio: refAudio.value.trim() || undefined,
        init_noise_level: parseOptionalFloat(initNoiseStr.value),
        inpaint_start_s: parseOptionalFloat(repaintStartStr.value),
        inpaint_end_s: parseOptionalFloat(repaintEndStr.value),
      })
    }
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
  loadRecent()
})
</script>

<style scoped>
.mode-seg {
  display: grid;
  grid-template-columns: 1fr 1fr;
  width: 100%;
  margin-bottom: 0.75rem;
}
.grid-3 {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 0.5rem;
}
.row-between {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 0.65rem;
}
.check-label {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
  font-size: 0.82rem;
  cursor: pointer;
}
.tiny {
  font-size: 0.72rem;
}
.field-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
}
.style-box {
  min-height: 120px;
}
.lyrics-box {
  min-height: 115px;
  font-family: var(--mono);
  font-size: 0.8rem;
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
.lint-box {
  margin: 0.5rem 0;
  padding: 0.55rem 0.7rem;
  border-radius: 8px;
  background: rgba(224, 178, 81, 0.08);
  border: 1px solid rgba(224, 178, 81, 0.32);
  color: var(--gold);
  font-size: 0.76rem;
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
}
.adv-box {
  margin-top: 0.45rem;
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 0.45rem 0.65rem;
  background: var(--bg-input);
}
.adv-box summary {
  cursor: pointer;
  font-size: 0.78rem;
  color: var(--muted);
  font-weight: 600;
}
.adv-inner {
  margin-top: 0.6rem;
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
.audio-stage {
  align-items: flex-start;
  overflow-y: auto;
  padding: 1.25rem;
}
.takes-grid-wrap {
  width: 100%;
  max-width: 1080px;
  margin: 0 auto;
  display: flex;
  flex-direction: column;
  gap: 1rem;
}
.takes-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(310px, 1fr));
  gap: 0.9rem;
}
.take-card {
  padding: 1rem 1.1rem;
  display: flex;
  flex-direction: column;
  gap: 0.7rem;
}
.take-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  flex-wrap: wrap;
}
.audio-el {
  width: 100%;
}
.prompt-preview {
  margin: 0;
  padding: 0.75rem 0.95rem;
  border-radius: 8px;
  background: var(--bg-input);
  border: 1px solid var(--border);
  color: var(--muted);
  font-size: 0.8rem;
  white-space: pre-wrap;
}
.empty-stage {
  text-align: center;
  max-width: 480px;
  margin: auto;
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
.ace-attribution {
  margin-top: 0.35rem;
  font-size: 0.78rem;
  color: var(--text-muted, #9aa4b2);
  line-height: 1.35;
}
.ace-attribution a {
  color: var(--gold, #e5b869);
  font-weight: 600;
  text-decoration: underline;
}
</style>
