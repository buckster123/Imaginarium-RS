<template>
  <section class="sr-ab-stage">
    <div class="sr-ab-bar">
      <div class="sr-ab-selectors">
        <label class="sr-ab-sel">
          <span class="sr-ab-tag a">A</span>
          <select v-model="abIdA" @change="resetAbSync">
            <option v-for="v in videoItems" :key="v.id" :value="v.id">{{ v.label }}</option>
          </select>
        </label>
        <span class="sr-ab-vs">vs</span>
        <label class="sr-ab-sel">
          <span class="sr-ab-tag b">B</span>
          <select v-model="abIdB" @change="resetAbSync">
            <option v-for="v in videoItems" :key="v.id" :value="v.id">{{ v.label }}</option>
          </select>
        </label>
      </div>
      <div class="sr-ab-transport">
        <button class="btn btn-sm sr-ab-play" @click="togglePlay">
          {{ abPlaying ? '⏸ Pause Both' : '▶ Play Both' }}
        </button>
        <button class="btn btn-sm btn-ghost" @click="seek(0)" title="Restart both at 0:00">⏮ 0:00</button>
        <button
          class="btn btn-sm btn-ghost"
          :class="{ 'sr-ab-audio-on': abAudioSource === 'a' }"
          @click="setAbAudio('a')"
          title="Listen to A audio only (mutes B)"
        >
          🔊 Hear A
        </button>
        <button
          class="btn btn-sm btn-ghost"
          :class="{ 'sr-ab-audio-on': abAudioSource === 'b' }"
          @click="setAbAudio('b')"
          title="Listen to B audio only (mutes A)"
        >
          🔊 Hear B
        </button>
      </div>
    </div>

    <div class="sr-ab-scrub">
      <span class="sr-ab-time">{{ formatMmss(abTime) }}</span>
      <input
        type="range"
        min="0"
        :max="abDuration || 1"
        step="0.04"
        :value="abTime"
        @input="seek(Number($event.target.value))"
      />
      <span class="sr-ab-time">{{ formatMmss(abDuration) }}</span>
    </div>

    <div class="sr-ab-grid">
      <div class="sr-ab-pane" v-if="abItemA">
        <div class="sr-ab-pane-head">
          <span><strong class="sr-ab-tag a">A</strong> {{ abItemA.label }}</span>
          <div class="sr-card-actions">
            <button
              class="sr-shader-btn"
              :class="{ saved: savedShaderIds.includes(abItemA.id) }"
              @click="$emit('toggle-shader', abItemA.id)"
              title="Bookmark this shader / visual look to the Shader Rolodex"
            >
              {{ savedShaderIds.includes(abItemA.id) ? '🎨 Saved Shader' : '🎨 Save Shader' }}
            </button>
            <button
              class="sr-pick-btn"
              :class="{ picked: selectedIds.includes(abItemA.id) }"
              @click="$emit('toggle-pick', abItemA.id)"
            >
              {{ selectedIds.includes(abItemA.id) ? '★ Picked A' : '☆ Pick A' }}
            </button>
          </div>
        </div>
        <video
          ref="abVideoA"
          preload="metadata"
          :loop="loopVideo"
          :muted="abAudioSource !== 'a'"
          class="sr-video sr-ab-video"
          :src="authedReviewUrl(abItemA.content_url)"
          @loadedmetadata="onAbMeta"
          @timeupdate="onAbTimeUpdate"
          @ended="onAbEnded"
          @click="togglePlay"
        ></video>
      </div>
      <div class="sr-ab-pane" v-if="abItemB">
        <div class="sr-ab-pane-head">
          <span><strong class="sr-ab-tag b">B</strong> {{ abItemB.label }}</span>
          <div class="sr-card-actions">
            <button
              class="sr-shader-btn"
              :class="{ saved: savedShaderIds.includes(abItemB.id) }"
              @click="$emit('toggle-shader', abItemB.id)"
              title="Bookmark this shader / visual look to the Shader Rolodex"
            >
              {{ savedShaderIds.includes(abItemB.id) ? '🎨 Saved Shader' : '🎨 Save Shader' }}
            </button>
            <button
              class="sr-pick-btn"
              :class="{ picked: selectedIds.includes(abItemB.id) }"
              @click="$emit('toggle-pick', abItemB.id)"
            >
              {{ selectedIds.includes(abItemB.id) ? '★ Picked B' : '☆ Pick B' }}
            </button>
          </div>
        </div>
        <video
          ref="abVideoB"
          preload="metadata"
          :loop="loopVideo"
          :muted="abAudioSource !== 'b'"
          class="sr-video sr-ab-video"
          :src="authedReviewUrl(abItemB.content_url)"
          @loadedmetadata="onAbMeta"
          @click="togglePlay"
        ></video>
      </div>
    </div>
  </section>
</template>

<script setup>
import { ref, computed, watch, onBeforeUnmount } from 'vue'
import { authedReviewUrl } from '../api'

const props = defineProps({
  videoItems: { type: Array, required: true },
  loopVideo: { type: Boolean, default: true },
  selectedIds: { type: Array, default: () => [] },
  savedShaderIds: { type: Array, default: () => [] },
})

const emit = defineEmits(['toggle-pick', 'toggle-shader', 'sync-focus'])

const abIdA = ref(props.videoItems[0]?.id || '')
const abIdB = ref(props.videoItems[1]?.id || props.videoItems[0]?.id || '')
const abPlaying = ref(false)
const abAudioSource = ref('a')
const abTime = ref(0)
const abDuration = ref(0)
const abVideoA = ref(null)
const abVideoB = ref(null)

const abItemA = computed(
  () => props.videoItems.find((it) => it.id === abIdA.value) || props.videoItems[0] || null
)
const abItemB = computed(
  () =>
    props.videoItems.find((it) => it.id === abIdB.value) ||
    props.videoItems[1] ||
    props.videoItems[0] ||
    null
)

watch(
  () => props.videoItems,
  (list) => {
    if (list.length >= 2) {
      if (!list.some((x) => x.id === abIdA.value)) abIdA.value = list[0].id
      if (!list.some((x) => x.id === abIdB.value)) abIdB.value = list[1].id
    }
  },
  { immediate: true }
)

function formatMmss(sec) {
  const s = Math.max(0, Math.floor(sec || 0))
  const m = Math.floor(s / 60)
  const r = s % 60
  return `${m}:${String(r).padStart(2, '0')}`
}

function emitFocus() {
  const curItem = abAudioSource.value === 'b' ? abItemB.value : abItemA.value
  emit('sync-focus', {
    itemId: curItem?.id || '',
    time: abTime.value,
    duration: abDuration.value,
    playing: abPlaying.value,
  })
}

function resetAbSync() {
  abPlaying.value = false
  abTime.value = 0
  for (const el of [abVideoA.value, abVideoB.value]) {
    if (el) {
      try {
        el.pause()
        el.currentTime = 0
      } catch {}
    }
  }
  emitFocus()
}

function onAbMeta() {
  const dA = abVideoA.value?.duration || 0
  const dB = abVideoB.value?.duration || 0
  abDuration.value = Math.max(Number.isFinite(dA) ? dA : 0, Number.isFinite(dB) ? dB : 0)
  emitFocus()
}

function onAbTimeUpdate() {
  const a = abVideoA.value
  const b = abVideoB.value
  if (!a) return
  abTime.value = a.currentTime || 0
  if (b && abPlaying.value && Math.abs((b.currentTime || 0) - a.currentTime) > 0.14) {
    try {
      b.currentTime = a.currentTime
    } catch {}
  }
  emitFocus()
}

function onAbEnded() {
  abPlaying.value = false
  emitFocus()
}

function togglePlay() {
  const a = abVideoA.value
  const b = abVideoB.value
  if (!a || !b) return
  if (abPlaying.value) {
    a.pause()
    b.pause()
    abPlaying.value = false
    emitFocus()
  } else {
    try {
      b.currentTime = a.currentTime
    } catch {}
    a.muted = abAudioSource.value !== 'a'
    b.muted = abAudioSource.value !== 'b'
    Promise.all([a.play().catch(() => {}), b.play().catch(() => {})]).then(() => {
      abPlaying.value = !a.paused
      emitFocus()
    })
  }
}

function seek(sec) {
  const clamped = Math.max(0, Math.min(abDuration.value || 9999, sec))
  abTime.value = clamped
  for (const el of [abVideoA.value, abVideoB.value]) {
    if (el) {
      try {
        el.currentTime = clamped
      } catch {}
    }
  }
  emitFocus()
}

function pause() {
  resetAbSync()
}

function setAbAudio(which) {
  abAudioSource.value = which
  if (abVideoA.value) abVideoA.value.muted = which !== 'a'
  if (abVideoB.value) abVideoB.value.muted = which !== 'b'
  emitFocus()
}

function includesItem(itemId) {
  return abItemA.value?.id === itemId || abItemB.value?.id === itemId
}

defineExpose({
  togglePlay,
  seek,
  pause,
  includesItem,
})

onBeforeUnmount(() => {
  for (const el of [abVideoA.value, abVideoB.value]) {
    try {
      el?.pause()
    } catch {}
  }
})
</script>

<style scoped>
.sr-ab-stage {
  background: rgba(13, 18, 28, 0.88);
  border: 1px solid var(--gold-dim);
  border-radius: var(--radius);
  padding: 0.85rem 1rem;
  margin-bottom: 0.9rem;
  display: flex;
  flex-direction: column;
  gap: 0.7rem;
}
.sr-ab-bar {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 0.75rem;
  flex-wrap: wrap;
}
.sr-ab-selectors,
.sr-ab-transport {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  flex-wrap: wrap;
}
.sr-ab-sel {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
}
.sr-ab-sel select {
  background: var(--bg-input);
  color: var(--text);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  padding: 0.3rem 0.55rem;
  font-size: 0.84rem;
  max-width: 240px;
}
.sr-ab-tag {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  border-radius: 6px;
  font-size: 0.75rem;
  font-weight: 800;
}
.sr-ab-tag.a {
  background: rgba(231, 189, 98, 0.22);
  color: var(--gold);
  border: 1px solid var(--gold-dim);
}
.sr-ab-tag.b {
  background: rgba(110, 211, 232, 0.2);
  color: #6ed3e8;
  border: 1px solid rgba(110, 211, 232, 0.45);
}
.sr-ab-vs {
  color: var(--muted);
  font-size: 0.8rem;
  font-weight: 600;
}
.sr-ab-play {
  background: linear-gradient(135deg, #e7bd62, #b88425);
  color: #161005;
  font-weight: 700;
  border: none;
}
.sr-ab-audio-on {
  background: rgba(115, 183, 255, 0.16);
  color: var(--accent);
  border-color: rgba(115, 183, 255, 0.45);
}
.sr-ab-scrub {
  display: flex;
  align-items: center;
  gap: 0.6rem;
}
.sr-ab-scrub input[type='range'] {
  flex: 1;
  accent-color: var(--gold);
}
.sr-ab-time {
  font-family: var(--mono);
  font-size: 0.78rem;
  color: var(--muted);
  min-width: 38px;
}
.sr-ab-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0.85rem;
}
.sr-ab-pane {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
}
.sr-ab-pane-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 0.5rem;
  font-size: 0.86rem;
}
.sr-video {
  width: 100%;
  max-height: 420px;
  border-radius: var(--radius-sm);
  background: #000;
}
.sr-ab-video {
  cursor: pointer;
}
.sr-card-actions {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  flex-shrink: 0;
  flex-wrap: wrap;
}
.sr-pick-btn {
  flex-shrink: 0;
  border-radius: 999px;
  border: 1px solid var(--border-strong);
  background: var(--bg-elev);
  color: var(--text);
  padding: 0.32rem 0.78rem;
  font-size: 0.84rem;
  font-weight: 600;
  cursor: pointer;
  transition: all 0.14s;
}
.sr-pick-btn:hover {
  border-color: var(--gold);
}
.sr-pick-btn.picked {
  background: linear-gradient(135deg, #e7bd62, #b88425);
  color: #161005;
  border-color: #f0ca78;
}
.sr-shader-btn {
  flex-shrink: 0;
  border-radius: 999px;
  border: 1px solid rgba(154, 123, 255, 0.35);
  background: rgba(114, 78, 224, 0.12);
  color: #cfc0ff;
  padding: 0.3rem 0.68rem;
  font-size: 0.78rem;
  font-weight: 600;
  cursor: pointer;
  transition: all 0.14s;
}
.sr-shader-btn:hover {
  border-color: #a98bff;
  background: rgba(134, 96, 245, 0.24);
}
.sr-shader-btn.saved {
  background: linear-gradient(135deg, #8b63f7, #5632ba);
  color: #fff;
  border-color: #b79bff;
  box-shadow: 0 0 12px rgba(139, 99, 247, 0.35);
}
@media (max-width: 860px) {
  .sr-ab-grid {
    grid-template-columns: 1fr;
  }
}
</style>
