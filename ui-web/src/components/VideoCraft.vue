<template>
  <div class="vcraft">
    <aside class="rail">
      <div class="rail-scroll">
        <div class="field">
          <label>Add clip from job ID</label>
          <div class="row">
            <input v-model="jobInput" class="grow" placeholder="paste job ULID" @keydown.enter="addJob" />
            <button class="btn btn-sm" @click="addJob">Add</button>
          </div>
          <button class="btn btn-sm" style="margin-top: 0.35rem" @click="loadRecentVideos">
            + Pull recent video jobs
          </button>
        </div>

        <div v-if="clips.length" class="clip-list">
          <div
            v-for="(c, i) in clips"
            :key="c.uid"
            class="clip card"
            :class="{ selected: selected === i }"
            @click="selectClip(i)"
          >
            <div class="clip-head">
              <span class="mono">#{{ i + 1 }} · {{ short(c.job_id) }}</span>
              <div class="row" style="gap: 0.2rem">
                <button class="btn btn-sm btn-ghost" :disabled="i === 0" @click.stop="move(i, -1)">↑</button>
                <button class="btn btn-sm btn-ghost" :disabled="i === clips.length - 1" @click.stop="move(i, 1)">↓</button>
                <button class="btn btn-sm btn-ghost" @click.stop="removeClip(i)">×</button>
              </div>
            </div>
            <div class="grid-3">
              <div class="field">
                <label>In (s)</label>
                <input type="number" min="0" step="0.1" v-model.number="c.in_s" />
              </div>
              <div class="field">
                <label>Out (s)</label>
                <input type="number" min="0" step="0.1" v-model.number="c.out_s" placeholder="end" />
              </div>
              <div class="field">
                <label>Gain dB</label>
                <input type="number" step="0.5" v-model.number="c.gain_db" />
              </div>
            </div>
          </div>
        </div>
        <p v-else class="muted tip">Add library video jobs above, trim/order them, and render locally.</p>

        <div class="grid-2">
          <div class="field"><label>Audio fade in {{ audioIn }}s</label>
            <input type="range" min="0" max="3" step="0.05" v-model.number="audioIn" /></div>
          <div class="field"><label>Audio fade out {{ audioOut }}s</label>
            <input type="range" min="0" max="3" step="0.05" v-model.number="audioOut" /></div>
          <div class="field"><label>Video fade in {{ videoIn }}s</label>
            <input type="range" min="0" max="3" step="0.05" v-model.number="videoIn" /></div>
          <div class="field"><label>Video fade out {{ videoOut }}s</label>
            <input type="range" min="0" max="3" step="0.05" v-model.number="videoOut" /></div>
        </div>

        <div class="grid-2">
          <div class="field">
            <label>Default cut transition</label>
            <select v-model="defaultTrans">
              <option value="cut">Hard cut (none)</option>
              <option value="dip_black">Dip to black (dark cinema, 0ms drift)</option>
              <option value="flash_white">Flash white (bright/drop, 0ms drift)</option>
              <option value="dissolve">Dissolve (crossfade)</option>
            </select>
          </div>
          <div class="field" v-if="defaultTrans !== 'cut'">
            <label>Transition dur {{ defaultTransDur }}s</label>
            <input type="range" min="0.1" max="1.0" step="0.02" v-model.number="defaultTransDur" />
          </div>
        </div>

        <details class="card hme-box">
          <summary>Hybrid Musical Engine (Audio + Gemini Director)</summary>
          <div class="hme-body">
            <div class="field">
              <label>Audio job ID</label>
              <input v-model="hmeSource" placeholder="library:{job_id} or ULID" />
            </div>
            <div class="row" style="gap: 0.5rem; align-items: center; margin-bottom: 0.45rem">
              <label style="display:flex; align-items:center; gap:0.35rem; margin:0">
                <input type="checkbox" v-model="hmeSemantic" />
                <span>Gemini Semantic Director</span>
              </label>
              <select v-if="hmeSemantic" v-model="hmeModel" class="grow">
                <option value="gemini-4-neon">gemini-4-neon (Flagship)</option>
                <option value="gemini-3.8-flash">gemini-3.8-flash (Fast ~$0.02)</option>
                <option value="gemini-4-argon">gemini-4-argon</option>
                <option value="gemini-3.1-pro-preview">gemini-3.1-pro-preview</option>
              </select>
            </div>
            <div class="field" v-if="hmeSemantic">
              <label>Reference lyrics (optional)</label>
              <textarea v-model="hmeLyrics" rows="3" placeholder="Paste song lyrics for verbatim phrase alignment…"></textarea>
            </div>
            <button class="btn btn-sm" style="width:100%" :disabled="!hmeSource.trim() || hmeBusy" @click="runAudioAnalysis">
              {{ hmeBusy ? 'Analyzing track…' : 'Run Hybrid Musical Analysis' }}
            </button>
            <div v-if="hmeResult" class="hme-out">
              <div class="mono" style="font-size:0.74rem">
                {{ hmeResult.bpm }} BPM · {{ hmeResult.duration_s }}s · {{ (hmeResult.vocal_pauses || []).length }} pauses
                <span v-if="hmeResult.semantic"> · {{ hmeResult.semantic.musical_profile?.key }}</span>
              </div>
              <div v-if="hmeResult.lipsync_blocks?.length" class="hme-blocks">
                <div v-for="b in hmeResult.lipsync_blocks" :key="b.index" class="hme-row">
                  <span class="mono">#{{ b.index }} [{{ b.has_vocals ? 'SING' : 'BROL' }}] {{ b.start_s }}–{{ b.end_s }}s ({{ b.section }})</span>
                  <span class="muted">{{ b.sung_lyrics || b.facial_expression_cue }}</span>
                </div>
              </div>
            </div>
          </div>
        </details>

        <div class="field">
          <label>Text overlay (optional)</label>
          <input v-model="overlayText" placeholder="Opening title or caption" />
        </div>
        <div class="grid-2" v-if="overlayText.trim()">
          <div class="field"><label>Start (s)</label><input type="number" min="0" step="0.1" v-model.number="ovStart" /></div>
          <div class="field"><label>End (s)</label><input type="number" min="0" step="0.1" v-model.number="ovEnd" /></div>
        </div>

        <div class="field"><label>Note</label><input v-model="note" placeholder="Master cut v1" /></div>
      </div>

      <div class="rail-footer">
        <p v-if="error" class="err" style="margin: 0">{{ error }}</p>
        <p v-if="lastId" class="ok mono" style="margin: 0; font-size: 0.76rem">Saved {{ lastId }}</p>
        <button class="btn btn-primary" style="width: 100%" :disabled="!clips.length || busy" @click="render()">
          {{ busy ? busyMsg : 'Render Timeline → Library' }}
        </button>
        <div class="row">
          <button class="btn btn-sm grow" :disabled="!clips.length || busy" @click="renderThen('extend')">
            Render → Extend
          </button>
          <button class="btn btn-sm grow" :disabled="!clips.length || busy" @click="renderThen('video-edit')">
            Render → AI Edit
          </button>
        </div>
      </div>
    </aside>

    <section class="stage-pane">
      <div class="stage-bar">
        <span class="muted">
          {{ result ? `Rendered ${result.job_id}` : selected != null ? `Previewing Clip #${selected + 1}` : 'Timeline Monitor' }}
        </span>
        <div class="row" v-if="clips.length">
          <button
            v-for="(c, i) in clips"
            :key="c.uid"
            class="btn btn-sm"
            :class="{ 'btn-primary': selected === i && !result }"
            @click="result = null; selectClip(i)"
          >
            Clip {{ i + 1 }}
          </button>
        </div>
      </div>

      <div class="stage-canvas">
        <video v-if="previewUrl" class="vid" controls :src="previewUrl" />
        <div v-else class="muted" style="text-align: center">
          Select a clip or render your timeline to preview here.
        </div>
      </div>

      <ChainBar v-if="result" :result="result" @chain="emitChain" @to-jobs="emitJobs" />
    </section>
  </div>
</template>

<script setup>
import { ref, computed, watch } from 'vue'
import { api, getToken } from '../api'
import { toastOk, toastErr } from '../toast'
import ChainBar from './ChainBar.vue'

const props = defineProps({ chainPayload: { type: Object, default: null } })
const emit = defineEmits(['done', 'busy', 'chain-consumed'])

const jobInput = ref('')
const clips = ref([])
const audioIn = ref(0.25)
const audioOut = ref(0.4)
const videoIn = ref(0.15)
const videoOut = ref(0.35)
const defaultTrans = ref('cut')
const defaultTransDur = ref(0.22)
const hmeSource = ref('')
const hmeSemantic = ref(true)
const hmeModel = ref('gemini-4-neon')
const hmeLyrics = ref('')
const hmeBusy = ref(false)
const hmeResult = ref(null)
const overlayText = ref('')
const ovStart = ref(0.3)
const ovEnd = ref(2.5)
const note = ref('')
const busy = ref(false)
const busyMsg = ref('Rendering…')
const error = ref('')
const lastId = ref('')
const selected = ref(null)
const result = ref(null)
let uidSeq = 1

watch(
  () => props.chainPayload,
  (p) => {
    if (!p?.result?.job_id) return
    if (p.action === 'video-craft' || p.action === 'craft-video') {
      addClip(p.result.job_id)
      emit('chain-consumed')
    }
  }
)

function short(id) {
  return id?.length > 14 ? id.slice(0, 12) + '…' : id
}

function contentUrl(jobId) {
  const t = getToken()
  return api.libraryContentUrl(jobId) + (t ? `?token=${encodeURIComponent(t)}` : '')
}

const previewUrl = computed(() => {
  if (result.value?.job_id) return contentUrl(result.value.job_id)
  if (selected.value != null && clips.value[selected.value]) {
    return contentUrl(clips.value[selected.value].job_id)
  }
  return ''
})

function normalizeJobId(raw) {
  const s = String(raw || '').trim()
  if (!s) return ''
  const stripped = s.startsWith('library:') ? s.slice('library:'.length) : s
  return stripped.split('#')[0].trim()
}

function addClip(jobId) {
  const id = normalizeJobId(jobId)
  if (!id) return
  clips.value.push({
    uid: uidSeq++,
    job_id: id,
    in_s: 0,
    out_s: 0,
    gain_db: 0,
  })
  selected.value = clips.value.length - 1
  toastOk(`Clip added ${short(id)}`)
}

function addJob() {
  addClip(jobInput.value)
  jobInput.value = ''
}

function removeClip(i) {
  clips.value.splice(i, 1)
  if (selected.value === i) selected.value = null
}

function move(i, dir) {
  const j = i + dir
  if (j < 0 || j >= clips.value.length) return
  const t = clips.value[i]
  clips.value[i] = clips.value[j]
  clips.value[j] = t
  selected.value = j
}

function selectClip(i) {
  selected.value = i
}

async function loadRecentVideos() {
  try {
    const data = await api.jobs(40)
    const list = Array.isArray(data) ? data : data.jobs || []
    const vids = list.filter((j) => {
      const m = String(j.mode || '')
      return m.includes('video') || m.includes('craft')
    })
    if (!vids.length) {
      toastErr('No recent video-ish jobs')
      return
    }
    // add first pending selection - show as quick picks via adding top 3
    for (const j of vids.slice(0, 5)) {
      if (!clips.value.some((c) => c.job_id === j.job_id)) addClip(j.job_id)
    }
  } catch (e) {
    toastErr(e.message)
  }
}

async function render() {
  if (!clips.value.length) return null
  error.value = ''
  busy.value = true
  busyMsg.value = 'ffmpeg rendering…'
  emit('busy', { busy: true, label: 'ffmpeg' })
  const started = Date.now()
  const tick = setInterval(() => {
    const s = Math.round((Date.now() - started) / 1000)
    busyMsg.value = `ffmpeg rendering… ${s}s`
    emit('busy', { busy: true, label: `${s}s` })
  }, 500)
  try {
    const style =
      defaultTrans.value !== 'cut'
        ? {
            default_transition: {
              kind: defaultTrans.value,
              dur_s: defaultTransDur.value,
            },
          }
        : undefined
    const body = {
      version: 1,
      clips: clips.value.map((c) => ({
        job_id: c.job_id,
        in_s: Number(c.in_s) || 0,
        out_s: Number(c.out_s) || 0,
        gain_db: Number(c.gain_db) || 0,
      })),
      audio_fade_in_s: audioIn.value,
      audio_fade_out_s: audioOut.value,
      video_fade_in_s: videoIn.value,
      video_fade_out_s: videoOut.value,
      ...(style ? { style } : {}),
      overlays: overlayText.value.trim()
        ? [
            {
              text: overlayText.value.trim(),
              start_s: ovStart.value,
              end_s: ovEnd.value,
              x: 40,
              y: 40,
              fontsize: 32,
            },
          ]
        : [],
      note: note.value || 'video craft render',
    }
    result.value = await api.craftVideoRender(body)
    lastId.value = result.value.job_id
    toastOk(`Rendered ${short(result.value.job_id)}`)
    emit('done', result.value)
    return result.value
  } catch (e) {
    error.value = e.message
    toastErr(e.message)
    return null
  } finally {
    clearInterval(tick)
    busy.value = false
    emit('busy', { busy: false })
  }
}

async function renderThen(action) {
  const job = await render()
  if (!job) return
  window.dispatchEvent(
    new CustomEvent('imaginarium-chain', {
      detail: { action, result: job },
    })
  )
  toastOk(action === 'extend' ? 'Cut → Extend' : 'Cut → AI video edit')
}

async function runAudioAnalysis() {
  if (!hmeSource.value.trim()) return
  hmeBusy.value = true
  try {
    const payload = {
      source: hmeSource.value.trim(),
      semantic: hmeSemantic.value,
      ...(hmeSemantic.value ? { model: hmeModel.value } : {}),
      ...(hmeSemantic.value && hmeLyrics.value.trim() ? { lyrics: hmeLyrics.value.trim() } : {}),
    }
    hmeResult.value = await api.audioAnalyze(payload)
    toastOk(
      hmeSemantic.value
        ? `Hybrid analysis ready (${hmeResult.value.lipsync_blocks?.length || 0} blocks)`
        : `DSP analysis ready (${hmeResult.value.bpm} BPM)`
    )
  } catch (e) {
    toastErr(e.message)
  } finally {
    hmeBusy.value = false
  }
}

function emitChain(p) {
  window.dispatchEvent(new CustomEvent('imaginarium-chain', { detail: p }))
}
function emitJobs(job) {
  window.dispatchEvent(new CustomEvent('imaginarium-to-jobs', { detail: job }))
  emit('done', job)
}
</script>

<style scoped>
.vcraft {
  display: grid;
  grid-template-columns: 380px minmax(0, 1fr);
  flex: 1;
  min-height: 0;
  overflow: hidden;
}
@media (max-width: 1024px) {
  .vcraft {
    grid-template-columns: 1fr;
    overflow: visible;
  }
}
.tip { margin: 0 0 0.75rem; font-size: 0.8rem; }
.grow { flex: 1; min-width: 0; }
.grid-3 { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 0.4rem; }
.clip-list { display: flex; flex-direction: column; gap: 0.5rem; margin: 0.65rem 0; }
.clip { padding: 0.6rem; cursor: pointer; }
.clip.selected { border-color: var(--gold-dim); background: rgba(224, 178, 81, 0.05); }
.clip-head { display: flex; justify-content: space-between; align-items: center; margin-bottom: 0.4rem; font-size: 0.82rem; }
.vid { width: 100%; max-height: calc(100vh - 230px); border-radius: 10px; background: #000; box-shadow: 0 18px 50px rgba(0, 0, 0, 0.55); border: 1px solid var(--border); }
input[type='range'] { width: 100%; }
.hme-box { margin: 0.65rem 0; padding: 0.55rem 0.65rem; }
.hme-box summary { cursor: pointer; font-size: 0.82rem; font-weight: 600; }
.hme-body { margin-top: 0.55rem; }
.hme-out { margin-top: 0.55rem; padding-top: 0.45rem; border-top: 1px solid var(--border); }
.hme-blocks { display: flex; flex-direction: column; gap: 0.35rem; max-height: 180px; overflow-y: auto; margin-top: 0.4rem; }
.hme-row { display: flex; flex-direction: column; font-size: 0.72rem; line-height: 1.3; padding: 0.25rem 0.35rem; background: rgba(255, 255, 255, 0.03); border-radius: 6px; }
</style>
