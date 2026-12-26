<template>
  <div class="stage-wrap" :class="{ fullscreen: fullBleed }">
    <canvas ref="canvasRef" class="gpu-canvas"></canvas>

    <div v-if="engineError" class="stage-error mono">
      ⚠ {{ engineError }}
    </div>

    <div v-if="showHud" class="stage-hud">
      <span class="hud-pill mono" :class="backend">
        <span class="hud-dot"></span>
        {{ backend === 'webgpu' ? 'WebGPU' : backend === 'webgl2' ? 'WebGL2' : backend }}
      </span>
      <span class="hud-pill mono">{{ fps }} fps</span>
      <div v-if="showBands" class="band-bars" title="Live 7-band audio telemetry (Sub → Air)">
        <div
          v-for="(val, idx) in liveBands"
          :key="idx"
          class="band-bar"
          :style="{ height: `${Math.max(8, Math.round(val * 100))}%` }"
        ></div>
      </div>
      <button
        v-if="allowFullscreen"
        class="hud-btn"
        @click="toggleFullscreen"
        title="Toggle Fullscreen (F)"
      >
        ⛶
      </button>
    </div>
  </div>
</template>

<script setup>
import { ref, onMounted, onUnmounted, watch } from 'vue'
import { BrowserVisualStage, LiveAudioTelemetry } from '../visualEngine'

const props = defineProps({
  project: { type: Object, default: null },
  shaderBundle: { type: Object, default: null },
  audioTelemetry: { type: Object, default: null },
  reactivity: { type: Number, default: 1.45 },
  bpm: { type: Number, default: 128 },
  fullBleed: { type: Boolean, default: false },
  showHud: { type: Boolean, default: true },
  showBands: { type: Boolean, default: true },
  allowFullscreen: { type: Boolean, default: true },
})

const canvasRef = ref(null)
const backend = ref('initializing')
const engineError = ref('')
const fps = ref(60)
const liveBands = ref([0, 0, 0, 0, 0, 0, 0])

let stage = null
let hudTimer = 0
let ownedAudio = null
let disposed = false

function toggleFullscreen() {
  const el = canvasRef.value?.parentElement
  if (!el) return
  if (document.fullscreenElement) {
    document.exitFullscreen().catch(() => {})
  } else {
    el.requestFullscreen?.().catch(() => {})
  }
}

function setLocalUniform(name, value) {
  stage?.setLocalUniform(name, value)
}

function clearLocalUniforms() {
  stage?.clearLocalUniforms()
}

defineExpose({
  toggleFullscreen,
  setLocalUniform,
  clearLocalUniforms,
  getAudioTelemetry: () => stage?.audio || ownedAudio,
})

watch(
  () => props.project,
  (p) => {
    if (stage) {
      stage.setProject(p)
      stage.clearLocalUniforms()
    }
  },
  { deep: true }
)

watch(
  () => props.shaderBundle,
  (b) => {
    if (stage && b) {
      stage.setShaderBundle(b)
      engineError.value = stage.error || ''
    }
  },
  { deep: true }
)

watch(
  () => props.reactivity,
  (v) => {
    if (stage?.audio) stage.audio.reactivity = v
  }
)

watch(
  () => props.bpm,
  (v) => {
    if (stage?.audio) stage.audio.bpm = v
  }
)

onMounted(async () => {
  disposed = false
  const audio = props.audioTelemetry || (ownedAudio = new LiveAudioTelemetry())
  audio.reactivity = props.reactivity
  audio.bpm = props.bpm
  const nextStage = new BrowserVisualStage(canvasRef.value, audio)
  stage = nextStage
  const b = await nextStage.init()
  if (disposed || stage !== nextStage) {
    nextStage.destroy()
    ownedAudio?.destroy()
    return
  }
  backend.value = b
  engineError.value = nextStage.error || ''
  if (props.project) nextStage.setProject(props.project)
  if (props.shaderBundle) {
    nextStage.setShaderBundle(props.shaderBundle)
    engineError.value = nextStage.error || ''
  }
  nextStage.start()

  hudTimer = window.setInterval(() => {
    if (!stage) return
    fps.value = stage.fps
    if (stage.error !== engineError.value) engineError.value = stage.error || ''
    liveBands.value = Array.from(stage.audio.bands)
  }, 80)
})

onUnmounted(() => {
  disposed = true
  if (hudTimer) {
    clearInterval(hudTimer)
    hudTimer = 0
  }
  stage?.destroy()
  ownedAudio?.destroy()
  ownedAudio = null
  stage = null
})
</script>

<style scoped>
.stage-wrap {
  position: relative;
  width: 100%;
  aspect-ratio: 16 / 9;
  background: #04060b;
  border-radius: var(--radius);
  overflow: hidden;
  border: 1px solid var(--border-strong);
  box-shadow: 0 12px 36px rgba(0, 0, 0, 0.55);
}

.stage-wrap.fullscreen {
  width: 100vw;
  height: 100vh;
  aspect-ratio: auto;
  border-radius: 0;
  border: none;
  box-shadow: none;
}

.gpu-canvas {
  display: block;
  width: 100%;
  height: 100%;
}

.stage-error {
  position: absolute;
  inset: auto 12px 48px 12px;
  padding: 0.5rem 0.75rem;
  border-radius: var(--radius-sm);
  background: rgba(120, 22, 32, 0.88);
  border: 1px solid rgba(242, 116, 124, 0.6);
  color: #ffdce0;
  font-size: 0.78rem;
  backdrop-filter: blur(8px);
}

.stage-hud {
  position: absolute;
  top: 10px;
  right: 10px;
  display: flex;
  align-items: center;
  gap: 0.45rem;
  pointer-events: auto;
}

.hud-pill {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  padding: 0.22rem 0.55rem;
  border-radius: 999px;
  background: rgba(9, 12, 19, 0.72);
  border: 1px solid rgba(255, 255, 255, 0.14);
  font-size: 0.72rem;
  color: #dce4f2;
  backdrop-filter: blur(8px);
}

.hud-pill.webgpu .hud-dot {
  background: #5cd48b;
  box-shadow: 0 0 8px #5cd48b;
}

.hud-pill.webgl2 .hud-dot {
  background: #e0b251;
  box-shadow: 0 0 8px #e0b251;
}

.hud-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: #8b95a8;
}

.band-bars {
  display: flex;
  align-items: flex-end;
  gap: 2px;
  height: 22px;
  padding: 3px 6px;
  border-radius: 999px;
  background: rgba(9, 12, 19, 0.72);
  border: 1px solid rgba(255, 255, 255, 0.12);
  backdrop-filter: blur(8px);
}

.band-bar {
  width: 4px;
  border-radius: 2px;
  background: linear-gradient(180deg, #48daf4 0%, #e0b251 100%);
  transition: height 60ms linear;
}

.hud-btn {
  border: 1px solid rgba(255, 255, 255, 0.18);
  background: rgba(9, 12, 19, 0.72);
  color: #ece8de;
  border-radius: 8px;
  padding: 0.18rem 0.45rem;
  cursor: pointer;
  font-size: 0.85rem;
  backdrop-filter: blur(8px);
}

.hud-btn:hover {
  border-color: var(--gold);
  color: var(--gold);
}
</style>
