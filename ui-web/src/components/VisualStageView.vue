<template>
  <div class="tv-stage" @mousemove="pokeOverlay" @click="onStageClick">
    <VisualStageCanvas
      ref="canvasComp"
      :project="state.project"
      :shader-bundle="state.shaderBundle"
      :audio-telemetry="audioTel"
      :reactivity="state.reactivity"
      :bpm="state.bpm"
      :full-bleed="true"
      :show-hud="showOverlay"
      :show-bands="showOverlay"
    />

    <audio
      ref="audioEl"
      v-if="hasLinkedAudio"
      :src="audioUrl"
      crossorigin="anonymous"
      loop
      preload="auto"
      @play="playing = true"
      @pause="playing = false"
    />

    <div v-if="showOverlay" class="tv-controls" @click.stop>
      <button class="btn btn-sm" @click="goBack" title="Return to VJ Control Deck">
        ← VJ Deck
      </button>
      <span class="tv-title mono">{{ state.project?.name || projectId }}</span>
      <span class="ws-chip mono" :class="state.wsStatus">● {{ state.wsStatus }}</span>
      <button v-if="hasLinkedAudio" class="btn btn-sm btn-primary" @click="toggleAudio">
        {{ playing ? '⏸ Pause Audio' : '▶ Play Audio' }}
      </button>
      <button class="btn btn-sm" @click="toggleFullscreen">⛶ Fullscreen (F)</button>
      <button class="btn btn-sm btn-ghost" @click="hudPinned = !hudPinned; showOverlay = hudPinned">
        Hide HUD (H)
      </button>
    </div>
  </div>
</template>

<script setup>
import { ref, computed, onMounted, onUnmounted } from 'vue'
import { api } from '../api'
import { visual, visualState as state } from '../visualState'
import { LiveAudioTelemetry } from '../visualEngine'
import VisualStageCanvas from './VisualStageCanvas.vue'

const props = defineProps({
  projectId: { type: String, required: true },
})

const emit = defineEmits(['exit'])

const canvasComp = ref(null)
const audioEl = ref(null)
const audioTel = new LiveAudioTelemetry()
const playing = ref(false)
const showOverlay = ref(true)
const hudPinned = ref(false)
let hideTimer = 0

const hasLinkedAudio = computed(
  () => !!(state.project?.linked_audio_source || state.project?.linked_audio_project)
)
const audioUrl = computed(() => (props.projectId ? api.visualAudioUrl(props.projectId) : ''))

function pokeOverlay() {
  showOverlay.value = true
  if (hideTimer) clearTimeout(hideTimer)
  if (!hudPinned.value) {
    hideTimer = window.setTimeout(() => {
      showOverlay.value = false
    }, 3200)
  }
}

function toggleAudio() {
  if (!audioEl.value) return
  audioTel.attachAudioElement(audioEl.value)
  if (audioEl.value.paused) {
    audioEl.value.play().catch(() => {})
  } else {
    audioEl.value.pause()
  }
}

function onStageClick() {
  if (hasLinkedAudio.value && !playing.value) {
    toggleAudio()
  }
  pokeOverlay()
}

function toggleFullscreen() {
  canvasComp.value?.toggleFullscreen()
}

function goBack() {
  window.location.hash = `#/vj/${props.projectId}`
  emit('exit', props.projectId)
}

function onKey(e) {
  if (e.key === 'f' || e.key === 'F') toggleFullscreen()
  if (e.key === 'h' || e.key === 'H') {
    showOverlay.value = !showOverlay.value
    hudPinned.value = showOverlay.value
  }
  if (e.key === ' ' && hasLinkedAudio.value) {
    e.preventDefault()
    toggleAudio()
  }
}

onMounted(async () => {
  window.addEventListener('keydown', onKey)
  await visual.selectProject(props.projectId)
  pokeOverlay()
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKey)
  if (hideTimer) clearTimeout(hideTimer)
  audioTel.disableMic()
})
</script>

<style scoped>
.tv-stage {
  position: fixed;
  inset: 0;
  z-index: 900;
  background: #000;
  overflow: hidden;
  cursor: pointer;
}

.tv-controls {
  position: fixed;
  left: 16px;
  bottom: 16px;
  z-index: 950;
  display: flex;
  align-items: center;
  gap: 0.55rem;
  flex-wrap: wrap;
  padding: 0.45rem 0.7rem;
  border-radius: var(--radius);
  background: rgba(9, 12, 19, 0.78);
  border: 1px solid rgba(255, 255, 255, 0.16);
  backdrop-filter: blur(12px);
}

.tv-title {
  font-size: 0.8rem;
  color: var(--gold);
  padding: 0 0.25rem;
}

.ws-chip {
  font-size: 0.72rem;
  color: var(--muted);
}

.ws-chip.connected {
  color: var(--ok);
}
</style>
