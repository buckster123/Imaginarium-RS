<template>
  <div class="vj-shell">
    <!-- Top Multiplayer VJ Bar -->
    <div class="sub-bar">
      <div class="bar-left">
        <select
          class="proj-sel"
          :value="state.projectId"
          @change="visual.selectProject($event.target.value)"
          aria-label="Visual Forge Project"
        >
          <option v-if="!state.projects.length" value="">No Visual Forge projects yet</option>
          <option v-for="p in state.projects" :key="p.id" :value="p.id">
            {{ p.name }} ({{ p.resolution?.[0] }}×{{ p.resolution?.[1] }} @ {{ p.target_fps }}fps)
          </option>
        </select>

        <button class="btn btn-sm" @click="showNew = !showNew">+ New</button>

        <span
          class="ws-pill mono"
          :class="state.wsStatus"
          :title="`Full-duplex WebSocket /ws/visual/${state.projectId || '...'}`"
        >
          <span class="ws-dot"></span>
          {{ state.wsStatus === 'connected' ? 'LIVE WS' : state.wsStatus }}
        </span>
      </div>

      <div class="bar-right">
        <button
          class="btn btn-sm"
          :disabled="!state.project"
          @click="openTvStage"
          title="Open zero-chrome fullscreen LAN TV stage in a new tab"
        >
          📺 TV Stage
        </button>
        <button
          class="btn btn-sm"
          :disabled="!state.project || state.busy"
          @click="visual.captureFrame(2.0)"
          title="Render single lossless PNG + Vision Telemetry to Library"
        >
          📸 Capture
        </button>
        <button
          class="btn btn-sm"
          :disabled="!state.project || state.busy"
          @click="visual.evolveLook()"
          title="Breed mutant @param shader genomes on the GPU and hot-mount the #1 winner!"
        >
          🧬 Evolve Look
        </button>
        <button
          class="btn btn-sm btn-primary"
          :disabled="!state.project || state.busy"
          @click="doRender1080p"
          title="Render deterministic 1080p 60fps audio-reactive Vulkan pass ($0)"
        >
          🎬 Render {{ renderOpts.pass }}
        </button>
        <button
          class="btn btn-sm"
          :disabled="!state.project"
          @click="visual.saveCheckpoint('vj snapshot')"
        >
          ⚑ Checkpoint
        </button>
      </div>
    </div>

    <!-- Inline New Project Creator -->
    <div v-if="showNew" class="new-bar">
      <input v-model="newForm.name" class="compact-inp" placeholder="Visual project title (e.g. DJ MC Solar Set)" />
      <select v-model="newForm.preset_id" class="compact-inp">
        <option v-for="pr in state.presets" :key="pr.id" :value="pr.id">{{ pr.name }}</option>
      </select>
      <input
        v-model="newForm.audio_source"
        class="compact-inp wide"
        placeholder="Optional library:{job_id}"
      />
      <button class="btn btn-sm btn-primary" @click="doCreate">Create</button>
      <button class="btn btn-sm btn-ghost" @click="showNew = false">Cancel</button>
    </div>

    <!-- Busy Banner -->
    <div v-if="state.busy" class="busy-bar mono">
      ● {{ state.busyText }}
    </div>

    <!-- Empty Hero -->
    <div v-if="!state.project" class="empty-hero">
      <h2>✨ Imaginarium Visual Forge Mk2</h2>
      <p class="muted">
        Pure-Rust <code>wgpu 30</code> + <code>naga 30</code> audio-reactive GPU workstation — 60 fps native WebGPU / WebGL2 browser stage synced full-duplex with AI agents and your Radeon Vulkan render engine.
      </p>
      <button class="btn btn-primary" @click="showNew = true">+ Create Visual Forge Project</button>
    </div>

    <!-- Main Split: Left 60% Live GPU Stage + Audio Transport | Right 40% Multiplayer VJ Deck -->
    <div v-else class="vj-grid">
      <section class="stage-col">
        <VisualStageCanvas
          ref="stageCanvas"
          :project="state.project"
          :shader-bundle="state.shaderBundle"
          :audio-telemetry="audioTel"
          :reactivity="state.reactivity"
          :bpm="state.bpm"
        />

        <!-- Audio Reactivity & Transport Strip -->
        <div class="audio-strip">
          <div class="audio-row">
            <div class="seg">
              <button
                class="seg-btn"
                :class="{ active: audioMode === 'track' }"
                :disabled="!hasLinkedAudio"
                @click="setAudioMode('track')"
              >
                🎵 Linked Track
              </button>
              <button
                class="seg-btn"
                :class="{ active: audioMode === 'mic' }"
                @click="toggleMic"
              >
                🎙 Live Mic
              </button>
              <button
                class="seg-btn"
                :class="{ active: audioMode === 'synthetic' }"
                @click="setAudioMode('synthetic')"
              >
                ⚡ Synth Beat
              </button>
            </div>

            <label class="mini-knob mono" title="Global Audio-Reactivity Boost (crank up for louder pop!)">
              Punch <b>{{ state.reactivity.toFixed(2) }}×</b>
              <input
                type="range"
                min="0.3"
                max="3.0"
                step="0.05"
                v-model.number="state.reactivity"
              />
            </label>

            <label class="mini-knob mono" title="Beat Clock BPM">
              BPM
              <input
                type="number"
                min="40"
                max="240"
                step="1"
                class="bpm-num"
                v-model.number="state.bpm"
              />
            </label>
          </div>

          <div v-if="hasLinkedAudio" class="audio-player-row">
            <audio
              ref="audioEl"
              class="native-audio"
              :src="audioUrl"
              controls
              crossorigin="anonymous"
              loop
              @play="onAudioPlay"
            />
          </div>
          <div v-else class="audio-link-row">
            <input
              v-model="linkAudioInput"
              class="compact-inp wide"
              placeholder="Link audio: library:{job_id}"
            />
            <button class="btn btn-sm" @click="doLinkAudio">Link Audio</button>
          </div>
        </div>

        <!-- Last Render / Capture Result Pill -->
        <div v-if="state.lastRender || state.lastCapture" class="result-strip mono">
          <template v-if="state.lastRender">
            <span>🎬 Latest Render: <b>{{ state.lastRender.library_ref }}</b></span>
            <span>{{ state.lastRender.stats.width }}×{{ state.lastRender.stats.height }}@{{ state.lastRender.stats.fps }}fps · {{ state.lastRender.stats.wall_time_s }}s wall · {{ state.lastRender.stats.avg_gpu_frame_ms }}ms GPU</span>
            <a :href="authedContentUrl(state.lastRender.job_id)" target="_blank" class="btn btn-sm">Open MP4 ↗</a>
          </template>
          <template v-else-if="state.lastCapture">
            <span>📸 Latest Capture: <b>{{ state.lastCapture.library_ref }}</b></span>
            <span>luma={{ state.lastCapture.telemetry.mean_relative_luminance.toFixed(3) }} · contrast={{ state.lastCapture.telemetry.contrast_ratio.toFixed(2) }}</span>
            <a :href="authedContentUrl(state.lastCapture.job_id)" target="_blank" class="btn btn-sm">Open PNG ↗</a>
          </template>
        </div>
      </section>

      <VisualForgeDeck
        :render-opts="renderOpts"
        @set-local-uniform="onSetLocalUniform"
      />
    </div>
  </div>
</template>

<script setup>
import { ref, computed, onMounted, onUnmounted } from 'vue'
import { api, authedContentUrl, getToken } from '../api'
import { visual, visualState as state } from '../visualState'
import { LiveAudioTelemetry } from '../visualEngine'
import { toastErr, toastOk } from '../toast'
import VisualStageCanvas from './VisualStageCanvas.vue'
import VisualForgeDeck from './VisualForgeDeck.vue'

const props = defineProps({
  initialProjectId: { type: String, default: '' },
})

const stageCanvas = ref(null)
const audioEl = ref(null)
const audioTel = new LiveAudioTelemetry()
const showNew = ref(false)
const audioMode = ref('synthetic')
const linkAudioInput = ref('')

const newForm = ref({
  name: '',
  preset_id: 'aurora_ribbon',
  audio_source: '',
})

const renderOpts = ref({
  start_s: 0,
  duration_s: 15,
  fps: 60,
  pass: 'beauty',
})

const hasLinkedAudio = computed(
  () => !!(state.project?.linked_audio_source || state.project?.linked_audio_project)
)
const audioUrl = computed(() => (state.projectId ? api.visualAudioUrl(state.projectId) : ''))

function onSetLocalUniform({ name, value }) {
  stageCanvas.value?.setLocalUniform(name, value)
}

function setAudioMode(mode) {
  audioMode.value = mode
  audioTel.setMode(mode)
  if (mode === 'track' && audioEl.value) {
    audioTel.attachAudioElement(audioEl.value)
    audioEl.value.play().catch(() => {})
  }
}

function onAudioPlay() {
  if (audioEl.value) {
    audioTel.attachAudioElement(audioEl.value)
    audioMode.value = 'track'
  }
}

async function toggleMic() {
  if (audioMode.value === 'mic') {
    setAudioMode('synthetic')
    return
  }
  try {
    await audioTel.enableMic()
    audioMode.value = 'mic'
    toastOk('Live microphone FFT reactivity enabled')
  } catch (e) {
    toastErr(`Mic access denied: ${e.message}`)
  }
}

async function doCreate() {
  const name = newForm.value.name.trim() || 'Visual Forge Session'
  const created = await visual.createProject({
    name,
    width: 1920,
    height: 1080,
    fps: 60,
    preset_id: newForm.value.preset_id,
    audio_source: newForm.value.audio_source.trim() || undefined,
  })
  if (created) {
    showNew.value = false
    newForm.value.name = ''
    newForm.value.audio_source = ''
  }
}

async function doLinkAudio() {
  const src = linkAudioInput.value.trim()
  if (!src) return
  await visual.sendCommands([{ op: 'link_audio', audio_source: src }], 'human')
  linkAudioInput.value = ''
  toastOk('Linked audio source to project')
}

function openTvStage() {
  if (!state.projectId) return
  const tok = getToken()
  const qs = tok ? `?token=${encodeURIComponent(tok)}` : ''
  const url = `${window.location.origin}${window.location.pathname}${qs}#/vj/stage/${state.projectId}`
  window.open(url, '_blank')
}

async function doRender1080p() {
  await visual.renderClip({
    start_s: renderOpts.value.start_s,
    duration_s: renderOpts.value.duration_s,
    fps: renderOpts.value.fps,
    pass: renderOpts.value.pass,
    width: 1920,
    height: 1080,
  })
}

onMounted(async () => {
  await visual.refreshCatalog(props.initialProjectId)
})

onUnmounted(() => {
  audioTel.destroy()
  visual.disconnect()
})
</script>

<style scoped>
.vj-shell {
  display: flex;
  flex-direction: column;
  height: calc(100vh - var(--topbar-h));
  overflow: hidden;
}

.sub-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  flex-wrap: wrap;
  padding: 0.5rem 1rem;
  background: var(--surface);
  border-bottom: 1px solid var(--border);
}

.bar-left,
.bar-right {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  flex-wrap: wrap;
}

.proj-sel {
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  padding: 0.35rem 0.65rem;
  min-width: 240px;
}

.ws-pill {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  font-size: 0.72rem;
  padding: 0.22rem 0.55rem;
  border-radius: var(--radius-sm);
  border-radius: 999px;
  border: 1px solid var(--border-strong);
  color: var(--muted);
}

.ws-pill.connected {
  color: var(--ok);
  border-color: rgba(92, 212, 139, 0.45);
}

.ws-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: currentColor;
}

.new-bar {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.55rem 1rem;
  background: var(--bg-elev);
  border-bottom: 1px solid var(--border);
}

.busy-bar {
  padding: 0.35rem 1rem;
  background: rgba(224, 178, 81, 0.14);
  border-bottom: 1px solid var(--gold-dim);
  color: var(--gold);
  font-size: 0.78rem;
}

.compact-inp {
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  padding: 0.32rem 0.55rem;
  font-size: 0.82rem;
}

.compact-inp.wide {
  flex: 1;
  min-width: 200px;
}

.empty-hero {
  margin: auto;
  text-align: center;
  max-width: 540px;
  padding: 2rem;
}

.vj-grid {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(0, 1.45fr) minmax(320px, 0.95fr);
  gap: 0.9rem;
  padding: 0.85rem 1rem;
  overflow: hidden;
}

@media (max-width: 1024px) {
  .vj-grid {
    grid-template-columns: 1fr;
    overflow-y: auto;
  }
}

.stage-col {
  display: flex;
  flex-direction: column;
  gap: 0.7rem;
  min-height: 0;
  overflow-y: auto;
}

.audio-strip {
  display: flex;
  flex-direction: column;
  gap: 0.55rem;
  padding: 0.65rem 0.8rem;
  background: var(--bg-panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
}

.audio-row,
.audio-link-row {
  display: flex;
  align-items: center;
  gap: 0.7rem;
  flex-wrap: wrap;
}

.mini-knob {
  display: inline-flex;
  align-items: center;
  gap: 0.45rem;
  font-size: 0.76rem;
  color: var(--muted);
}

.mini-knob b {
  color: var(--gold);
}

.bpm-num {
  width: 62px;
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: 6px;
  padding: 0.18rem 0.35rem;
  color: var(--text);
}

.native-audio {
  width: 100%;
  height: 36px;
}

.result-strip {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.65rem;
  flex-wrap: wrap;
  padding: 0.5rem 0.75rem;
  background: rgba(92, 212, 139, 0.08);
  border: 1px solid rgba(92, 212, 139, 0.32);
  border-radius: var(--radius-sm);
  font-size: 0.76rem;
}
</style>
