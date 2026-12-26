<template>
  <div class="sample-layout" v-if="project">
    <!-- Left Rail: Sample Vault + Browser Mic Capture -->
    <aside class="panel vault-col">
      <div class="panel-hdr">
        <h3>Sample Vault ({{ sampleList.length }})</h3>
      </div>

      <div class="mic-box">
        <div class="sub-lbl muted">Human Mic Capture → WAV</div>
        <div class="field">
          <input v-model="micSampleId" placeholder="sample id e.g. hum_take_1" />
        </div>
        <div class="row-gap">
          <button
            v-if="!recording"
            class="btn btn-sm btn-primary full-flex"
            @click="startMicRecord"
          >
            🎙 Record Mic
          </button>
          <button
            v-else
            class="btn btn-sm btn-rec full-flex"
            @click="stopMicRecord"
          >
            ⏹ Stop ({{ recSec.toFixed(1) }}s)
          </button>
        </div>
      </div>

      <div class="ingest-box">
        <div class="sub-lbl muted">Bounce Project → Sample</div>
        <div class="row-gap">
          <input v-model="bounceId" placeholder="bounce_loop_1" class="compact-inp full-flex" />
          <button class="btn btn-sm" @click="bounceToSample">Bounce 4b</button>
        </div>
      </div>

      <div class="vault-list">
        <button
          v-for="s in sampleList"
          :key="s.id"
          class="vault-item"
          :class="{ active: state.selectedSampleId === s.id }"
          @click="selectSample(s.id)"
        >
          <strong>{{ s.id }}</strong>
          <span class="mono muted">
            {{ s.duration_s.toFixed(2) }}s · MIDI {{ s.root_note }} · {{ (s.recipe || []).length }} ops
          </span>
        </button>
        <p v-if="!sampleList.length" class="muted empty-msg">
          Record a hum on your mic or bounce 4 bars of tracks to populate the Sample Vault!
        </p>
      </div>
    </aside>

    <!-- Main Waveform Canvas & Non-Destructive Recipe Lab -->
    <section class="panel lab-main">
      <div class="panel-hdr" v-if="activeSample">
        <div>
          <h3>{{ activeSample.id }}</h3>
          <span class="muted mono sub-meta">
            {{ activeSample.duration_s.toFixed(2) }}s · {{ activeSample.sample_rate }} Hz ·
            root MIDI {{ activeSample.root_note }} ·
            {{ inspection?.transient_count ?? inspection?.suggested_slices?.length ?? 0 }} transients
          </span>
        </div>
        <div class="row-gap">
          <button class="btn btn-sm btn-primary" @click="playActiveSample">▶ Play Sample</button>
          <button class="btn btn-sm" @click="inspectActiveSample">Refresh</button>
        </div>
      </div>

      <div class="lab-body" v-if="activeSample">
        <div class="canvas-wrap">
          <canvas ref="waveCanvas" width="960" height="220" class="wave-canvas"></canvas>
        </div>

        <div class="ops-bar">
          <button class="btn btn-sm" @click="applyRecipeOp({ op: 'strip_silence', threshold_db: -42, pad_ms: 12 })">
            ✂ Trim Silence
          </button>
          <button class="btn btn-sm" @click="applyRecipeOp({ op: 'normalize', target_peak_db: -1.0 })">
            📈 Normalize -1 dBFS
          </button>
          <button class="btn btn-sm" @click="applyRecipeOp({ op: 'reverse' })">
            ⇄ Reverse
          </button>
          <button class="btn btn-sm" @click="applyRecipeOp({ op: 'stretch_and_pitch', time_ratio: 1.0, semitones: 12 })">
            +12 st
          </button>
          <button class="btn btn-sm" @click="applyRecipeOp({ op: 'stretch_and_pitch', time_ratio: 0.5, semitones: 0 })">
            2× Speed
          </button>
          <button class="btn btn-sm btn-primary" @click="autoSlice">
            🔪 Auto-Slice → Kit
          </button>
          <button class="btn btn-sm btn-primary" @click="pitchToMidi">
            🎵 Hum → MIDI Pattern
          </button>
        </div>

        <div v-if="activeSample.recipe?.length" class="recipe-strip">
          <span class="sub-lbl muted">Non-Destructive Recipe Chain:</span>
          <span v-for="(op, idx) in activeSample.recipe" :key="idx" class="badge mono">
            {{ op.op }}
          </span>
        </div>

        <div v-if="inspection" class="inspect-grid mono">
          <div class="stat-pill">Peak: {{ inspection.peak_dbfs?.toFixed(1) }} dBFS</div>
          <div class="stat-pill">RMS: {{ inspection.rms_dbfs?.toFixed(1) }} dBFS</div>
          <div class="stat-pill">Est. F0: {{ inspection.detected_pitch_hz ? inspection.detected_pitch_hz.toFixed(1) + ' Hz' : '—' }}</div>
          <div class="stat-pill">Transients: {{ inspection.transient_count ?? inspection.suggested_slices?.length ?? 0 }}</div>
        </div>
      </div>
      <p v-else class="muted empty-msg">Select or record a sample to inspect its waveform &amp; slice markers.</p>
    </section>
  </div>
</template>

<script setup>
import { ref, computed, watch, nextTick, onBeforeUnmount } from 'vue'
import { api } from '../api'
import { toastOk, toastErr } from '../toast'

const props = defineProps({
  forge: { type: Object, required: true },
})

const state = props.forge.state
const project = computed(() => state.project)
const sampleList = computed(() => Object.values(project.value?.sample_vault || {}))
const activeSample = computed(() => project.value?.sample_vault?.[state.selectedSampleId] || null)

const micSampleId = ref('hum_take_1')
const bounceId = ref('bounce_loop_1')
const recording = ref(false)
const recSec = ref(0)
const inspection = ref(null)
const waveCanvas = ref(null)

let mediaStream = null
let recAudioCtx = null
let recProcessor = null
let recMuteGain = null
let recChunks = []
let recTimer = null

async function selectSample(id) {
  state.selectedSampleId = id
  await inspectActiveSample()
}

watch(
  activeSample,
  async (s) => {
    if (s) {
      await inspectActiveSample()
    } else {
      inspection.value = null
    }
  },
  { immediate: true }
)

async function inspectActiveSample() {
  if (!state.projectId || !state.selectedSampleId) return
  try {
    const res = await api.forgeSampleInspect(state.projectId, state.selectedSampleId)
    inspection.value = res.sample
    await nextTick()
    await drawWaveform()
  } catch (e) {
    toastErr(e.message)
  }
}

async function drawWaveform() {
  const canvas = waveCanvas.value
  if (!canvas || !state.projectId || !state.selectedSampleId) return
  const ctx = canvas.getContext('2d')
  const W = canvas.width
  const H = canvas.height
  ctx.fillStyle = '#0c1018'
  ctx.fillRect(0, 0, W, H)

  // Center line
  ctx.strokeStyle = 'rgba(255,255,255,0.08)'
  ctx.beginPath()
  ctx.moveTo(0, H / 2)
  ctx.lineTo(W, H / 2)
  ctx.stroke()

  try {
    const url = api.forgeSampleAudioUrl(state.projectId, state.selectedSampleId)
    const res = await fetch(url)
    if (!res.ok) return
    const arr = await res.arrayBuffer()
    const tmpCtx = new (window.AudioContext || window.webkitAudioContext)()
    let audioBuf
    try {
      audioBuf = await tmpCtx.decodeAudioData(arr)
    } finally {
      await tmpCtx.close().catch(() => {})
    }
    const ch = audioBuf.getChannelData(0)

    const step = Math.max(1, Math.floor(ch.length / W))
    ctx.strokeStyle = '#e0b251'
    ctx.lineWidth = 1.2
    ctx.beginPath()
    for (let x = 0; x < W; x++) {
      let min = 1
      let max = -1
      const start = x * step
      for (let i = 0; i < step && start + i < ch.length; i++) {
        const v = ch[start + i]
        if (v < min) min = v
        if (v > max) max = v
      }
      ctx.moveTo(x, ((1 - max) * 0.5) * H)
      ctx.lineTo(x, ((1 - min) * 0.5) * H)
    }
    ctx.stroke()

    // Draw transient slice markers in cyan
    const dur = audioBuf.duration || activeSample.value?.duration_s || 1
    const sr = inspection.value?.sample_rate || audioBuf.sampleRate || 48000
    ctx.strokeStyle = 'rgba(115, 183, 255, 0.7)'
    ctx.lineWidth = 1
    for (const pad of inspection.value?.suggested_slices || []) {
      const t = (pad.start_frame || 0) / sr
      const x = (t / dur) * W
      ctx.beginPath()
      ctx.moveTo(x, 0)
      ctx.lineTo(x, H)
      ctx.stroke()
    }
  } catch {}
}

async function playActiveSample() {
  if (!state.projectId || !state.selectedSampleId) return
  const url = api.forgeSampleAudioUrl(state.projectId, state.selectedSampleId)
  await props.forge.playUrl(url, `Sample: ${state.selectedSampleId}`)
}

async function applyRecipeOp(op) {
  if (!state.projectId || !state.selectedSampleId) return
  try {
    await api.forgeSampleRecipe(state.projectId, state.selectedSampleId, {
      ops: [op],
      replace: false,
    })
    await props.forge.selectProject(state.projectId)
    await inspectActiveSample()
    toastOk(`Applied ${op.op}`)
  } catch (e) {
    toastErr(e.message)
  }
}

async function autoSlice() {
  if (!state.projectId || !state.selectedSampleId) return
  try {
    const res = await api.forgeSampleSlice(state.projectId, state.selectedSampleId, {
      sensitivity: 0.5,
      min_slice_ms: 60.0,
      create_kit_track_id: `kit_${state.selectedSampleId.slice(0, 10)}`,
    })
    await props.forge.selectProject(state.projectId)
    toastOk(`Sliced into ${res.slice?.slice_count ?? res.slice?.slices?.length ?? 0} pads!`)
  } catch (e) {
    toastErr(e.message)
  }
}

async function pitchToMidi() {
  if (!state.projectId || !state.selectedSampleId) return
  try {
    const patId = `midi_${state.selectedSampleId.slice(0, 10)}`
    const bpm = project.value?.bpm_map?.[0]?.bpm ?? 128
    const res = await api.forgeSamplePitchToMidi(state.projectId, state.selectedSampleId, {
      pattern_id: patId,
      bpm,
      quantize_subdivision: 4,
    })
    await props.forge.selectProject(state.projectId)
    state.selectedPatternId = patId
    toastOk(`Extracted ${res.midi?.pattern?.events?.length ?? 0} MIDI notes → '${patId}'`)
  } catch (e) {
    toastErr(e.message)
  }
}

async function bounceToSample() {
  if (!state.projectId) return
  const sid = (bounceId.value || `bounce_${Date.now() % 1000}`).trim()
  try {
    await api.forgeSampleBounce(state.projectId, {
      sample_id: sid,
      start_beat: 0.0,
      end_beat: 4.0,
      create_sampler_track_id: `smp_${sid.slice(0, 10)}`,
    })
    await props.forge.selectProject(state.projectId)
    state.selectedSampleId = sid
    toastOk(`Bounced 4 beats → sample '${sid}'`)
  } catch (e) {
    toastErr(e.message)
  }
}

function encodeMonoWav16(samples, sampleRate) {
  const buf = new ArrayBuffer(44 + samples.length * 2)
  const view = new DataView(buf)
  const writeStr = (off, s) => {
    for (let i = 0; i < s.length; i++) view.setUint8(off + i, s.charCodeAt(i))
  }
  writeStr(0, 'RIFF')
  view.setUint32(4, 36 + samples.length * 2, true)
  writeStr(8, 'WAVE')
  writeStr(12, 'fmt ')
  view.setUint32(16, 16, true)
  view.setUint16(20, 1, true)
  view.setUint16(22, 1, true)
  view.setUint32(24, sampleRate, true)
  view.setUint32(28, sampleRate * 2, true)
  view.setUint16(32, 2, true)
  view.setUint16(34, 16, true)
  writeStr(36, 'data')
  view.setUint32(40, samples.length * 2, true)
  let off = 44
  for (let i = 0; i < samples.length; i++) {
    const s = Math.max(-1, Math.min(1, samples[i]))
    view.setInt16(off, s < 0 ? s * 0x8000 : s * 0x7fff, true)
    off += 2
  }
  return new Uint8Array(buf)
}

function bytesToBase64(bytes) {
  let bin = ''
  const chunk = 0x8000
  for (let i = 0; i < bytes.length; i += chunk) {
    bin += String.fromCharCode(...bytes.subarray(i, i + chunk))
  }
  return btoa(bin)
}

async function cleanupMic() {
  if (recTimer) {
    clearInterval(recTimer)
    recTimer = null
  }
  try {
    recProcessor?.disconnect()
    recMuteGain?.disconnect()
    mediaStream?.getTracks().forEach((t) => t.stop())
    await recAudioCtx?.close()
  } catch {}
  recProcessor = null
  recMuteGain = null
  mediaStream = null
  recAudioCtx = null
}

async function startMicRecord() {
  await cleanupMic()
  try {
    mediaStream = await navigator.mediaDevices.getUserMedia({ audio: true })
    recAudioCtx = new (window.AudioContext || window.webkitAudioContext)()
    const src = recAudioCtx.createMediaStreamSource(mediaStream)
    recProcessor = recAudioCtx.createScriptProcessor(4096, 1, 1)
    // Route ScriptProcessor through a 0-gain node so live mic never feeds back into speakers!
    recMuteGain = recAudioCtx.createGain()
    recMuteGain.gain.value = 0
    recChunks = []
    recProcessor.onaudioprocess = (ev) => {
      recChunks.push(new Float32Array(ev.inputBuffer.getChannelData(0)))
    }
    src.connect(recProcessor)
    recProcessor.connect(recMuteGain)
    recMuteGain.connect(recAudioCtx.destination)
    recording.value = true
    recSec.value = 0
    recTimer = setInterval(() => {
      recSec.value += 0.1
    }, 100)
  } catch (e) {
    await cleanupMic()
    toastErr(`Mic access failed: ${e.message}`)
  }
}

async function stopMicRecord() {
  recording.value = false
  const sr = recAudioCtx?.sampleRate || 48000
  await cleanupMic()
  const total = recChunks.reduce((a, b) => a + b.length, 0)
  if (!total) return
  const merged = new Float32Array(total)
  let offset = 0
  for (const c of recChunks) {
    merged.set(c, offset)
    offset += c.length
  }
  recChunks = []
  const wav = encodeMonoWav16(merged, sr)
  const b64 = bytesToBase64(wav)
  const sid = (micSampleId.value || `mic_${Date.now() % 10000}`).trim()
  try {
    await api.forgeSampleUploadMic(state.projectId, {
      sample_id: sid,
      audio_b64: b64,
      auto_trim_mic: true,
    })
    await props.forge.selectProject(state.projectId)
    state.selectedSampleId = sid
    toastOk(`Mic take '${sid}' captured (${(total / sr).toFixed(1)}s)`)
  } catch (e) {
    toastErr(`Mic upload failed: ${e.message}`)
  }
}

onBeforeUnmount(() => {
  recording.value = false
  cleanupMic()
})
</script>

<style scoped>
.sample-layout {
  display: grid;
  grid-template-columns: 280px minmax(0, 1fr);
  gap: 0.75rem;
  padding: 0.75rem;
  height: 100%;
  min-height: 0;
}
@media (max-width: 960px) {
  .sample-layout {
    grid-template-columns: 1fr;
    height: auto;
  }
}
.panel {
  background: var(--bg-panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
}
.panel-hdr {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  padding: 0.55rem 0.85rem;
  border-bottom: 1px solid var(--border);
  background: rgba(255, 255, 255, 0.02);
}
.panel-hdr h3 {
  margin: 0;
  font-size: 0.86rem;
}
.mic-box,
.ingest-box {
  padding: 0.6rem;
  border-bottom: 1px solid var(--border);
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}
.btn-rec {
  background: rgba(242, 116, 124, 0.25);
  border-color: var(--err);
  color: var(--err);
}
.vault-list {
  flex: 1;
  overflow-y: auto;
  padding: 0.5rem;
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
}
.vault-item {
  text-align: left;
  border: 1px solid var(--border);
  background: var(--bg-elev);
  border-radius: var(--radius-sm);
  padding: 0.5rem 0.65rem;
  display: flex;
  flex-direction: column;
  gap: 0.12rem;
  cursor: pointer;
}
.vault-item.active {
  border-color: var(--gold);
  background: var(--gold-soft);
}
.vault-item span {
  font-size: 0.72rem;
}
.lab-body {
  flex: 1;
  overflow-y: auto;
  padding: 0.85rem;
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}
.canvas-wrap {
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  overflow: hidden;
  background: #0c1018;
}
.wave-canvas {
  width: 100%;
  height: 220px;
  display: block;
}
.ops-bar {
  display: flex;
  gap: 0.45rem;
  flex-wrap: wrap;
}
.recipe-strip {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  flex-wrap: wrap;
}
.inspect-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(170px, 1fr));
  gap: 0.5rem;
}
.stat-pill {
  background: var(--bg-elev);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 0.45rem 0.65rem;
  font-size: 0.78rem;
}
.compact-inp {
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: 6px;
  padding: 0.25rem 0.5rem;
  font-size: 0.8rem;
}
.sub-lbl {
  font-size: 0.7rem;
  text-transform: uppercase;
  letter-spacing: 0.06em;
}
.sub-meta {
  font-size: 0.72rem;
}
.row-gap {
  display: flex;
  align-items: center;
  gap: 0.45rem;
}
.full-flex {
  flex: 1;
}
.empty-msg {
  padding: 1.2rem;
  text-align: center;
}
</style>
