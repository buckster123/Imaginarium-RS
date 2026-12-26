<template>
  <footer class="sr-footer">
    <!-- Live Timestamped Cue Timeline Dock -->
    <div v-if="hasMedia" class="sr-cue-dock">
      <div class="sr-cue-top">
        <div class="sr-cue-track-info">
          <button
            class="btn btn-sm sr-cue-play-btn"
            @click="$emit('toggle-play')"
            :disabled="!focusedMediaId"
            title="Play / Pause active track (Space anywhere, or Ctrl+Space while typing)"
          >
            {{ isFocusedPlaying ? '⏸' : '▶' }}
          </button>
          <span class="sr-cue-target" v-if="focusedMediaId">
            <strong>{{ itemLabel(focusedMediaId) }}</strong>
          </span>
          <span class="sr-cue-target sr-muted" v-else>
            Hit Play on any video or track to lock timeline cues
          </span>
          <span class="sr-cue-clock" v-if="focusedMediaId">
            {{ formatTimecode(focusedTime) }} / {{ formatMmss(focusedDuration) }}
          </span>
        </div>
        <div class="sr-cue-opts">
          <label class="sr-cue-opt" title="Automatically pause playback the instant you start typing a longer cue note">
            <input type="checkbox" v-model="autoPauseOnType" /> Pause on type
          </label>
          <span class="sr-cue-kbd" title="Keyboard shortcuts">
            <kbd>Space</kbd> / <kbd>Ctrl+Space</kbd> play·pause · <kbd>Enter</kbd> stamp cue
          </span>
        </div>
      </div>

      <!-- Visual Timeline Track with Clickable Cue Marker Dots -->
      <div
        v-if="focusedMediaId && focusedDuration > 0"
        class="sr-cue-rail"
        @click="onCueRailClick($event)"
        title="Click anywhere on the timeline to jump"
      >
        <div
          class="sr-cue-fill"
          :style="{ width: `${Math.min(100, (focusedTime / focusedDuration) * 100)}%` }"
        ></div>
        <button
          v-for="(cn, idx) in focusedItemNotes"
          :key="`${cn.item_id}-${cn.time_s}-${idx}`"
          class="sr-cue-dot"
          :style="{ left: `${Math.min(100, (cn.time_s / focusedDuration) * 100)}%` }"
          :title="`${formatTimecode(cn.time_s)} — ${cn.text}`"
          @click.stop="$emit('jump-cue', cn)"
        ></button>
      </div>

      <!-- Live Cue Input Row -->
      <div class="sr-cue-input-row">
        <button
          class="sr-cue-stamp-pill"
          :class="{ locked: cueLockedTime !== null }"
          @click="cueLockedTime = null"
          :disabled="!focusedMediaId"
          title="Timestamp that will be attached to this note (click to re-snap to live playhead)"
        >
          ⏱ {{ formatTimecode(effectiveCueTime) }}
          <span v-if="cueLockedTime !== null" class="sr-cue-resnap">⟲</span>
        </button>
        <input
          v-model="cueDraftText"
          type="text"
          class="sr-cue-input"
          :disabled="!focusedMediaId"
          :placeholder="focusedMediaId
            ? `Timestamped note at ${formatTimecode(effectiveCueTime)} — press Enter to drop marker (Ctrl+Space to pause/play)`
            : 'Start playing a track or video to drop timestamped timeline notes…'"
          @input="onCueDraftInput"
          @keydown.enter.prevent="commitCue"
          @keydown.space="onCueInputSpace"
        />
        <button
          class="btn btn-sm sr-cue-add-btn"
          :disabled="!focusedMediaId || !cueDraftText.trim()"
          @click="commitCue"
        >
          + Cue
        </button>
      </div>

      <!-- Recorded Timestamped Timeline Cues -->
      <div v-if="timelineNotes.length" class="sr-cue-list">
        <div
          v-for="(cn, idx) in timelineNotes"
          :key="`${cn.item_id}-${cn.time_s}-${idx}`"
          class="sr-cue-item"
          :class="{ current: cn.item_id === focusedMediaId && Math.abs(cn.time_s - focusedTime) < 1.5 }"
        >
          <button class="sr-cue-jump" @click="$emit('jump-cue', cn)" title="Jump to this moment">
            {{ formatTimecode(cn.time_s) }}
          </button>
          <span class="sr-cue-item-tag">{{ itemLabel(cn.item_id) }}</span>
          <span class="sr-cue-item-text">{{ cn.text }}</span>
          <button class="sr-chip-x" @click="$emit('remove-cue', idx)" aria-label="Remove cue">×</button>
        </div>
      </div>
    </div>

    <div class="sr-picks-summary">
      <span class="sr-picks-label">
        {{ selectedIds.length ? `Selected (${selectedIds.length}):` : 'No picks checked yet' }}
      </span>
      <span v-for="pid in selectedIds" :key="pid" class="sr-pick-chip">
        ★ {{ itemLabel(pid) }}
        <button class="sr-chip-x" @click="$emit('toggle-pick', pid)" aria-label="Remove pick">×</button>
      </span>
      <span v-for="sid in savedShaderIds" :key="`sh-${sid}`" class="sr-shader-chip">
        🎨 Save Shader: {{ itemLabel(sid) }}
        <button class="sr-chip-x" @click="$emit('toggle-shader', sid)" aria-label="Remove shader bookmark">×</button>
      </span>
      <span v-if="dirtyDraft" class="sr-dirty-pill" title="Unsaved local draft protected from SSE overwrite">
        ● Unsaved draft
      </span>
      <label class="sr-coop-opt" title="Merge picks, shaders & timeline cues atomically with other LAN Co-Op reviewers instead of replacing">
        <input
          type="checkbox"
          :checked="coopMerge"
          @change="$emit('update:coopMerge', $event.target.checked)"
        />
        Co-Op Merge
      </label>
    </div>

    <div class="sr-controls">
      <input
        :value="noteText"
        type="text"
        class="sr-note-input"
        placeholder="Optional note for Castor (e.g. 'MiniMax Take 2 hits the chills — roll video!')"
        @input="$emit('update:noteText', $event.target.value)"
        @keydown.enter.prevent="submitWithPendingCue('approved')"
      />
      <div class="sr-verdict-btns">
        <button
          class="btn sr-btn-approve"
          :disabled="submitting"
          @click="submitWithPendingCue('approved')"
        >
          ✓ Approve (Go)
        </button>
        <button
          class="btn sr-btn-revise"
          :disabled="submitting"
          @click="submitWithPendingCue('revise')"
        >
          ↻ Revise
        </button>
        <button
          class="btn sr-btn-reject"
          :disabled="submitting"
          @click="submitWithPendingCue('rejected')"
        >
          ✕ No-Go
        </button>
      </div>
    </div>
  </footer>
</template>

<script setup>
import { ref, computed, watch } from 'vue'

const props = defineProps({
  hasMedia: { type: Boolean, default: false },
  focusedMediaId: { type: String, default: '' },
  focusedTime: { type: Number, default: 0 },
  focusedDuration: { type: Number, default: 0 },
  isFocusedPlaying: { type: Boolean, default: false },
  timelineNotes: { type: Array, default: () => [] },
  selectedIds: { type: Array, default: () => [] },
  savedShaderIds: { type: Array, default: () => [] },
  noteText: { type: String, default: '' },
  coopMerge: { type: Boolean, default: false },
  dirtyDraft: { type: Boolean, default: false },
  submitting: { type: Boolean, default: false },
  items: { type: Array, default: () => [] },
})

const emit = defineEmits([
  'toggle-play',
  'seek',
  'jump-cue',
  'add-cue',
  'remove-cue',
  'toggle-pick',
  'toggle-shader',
  'update:noteText',
  'update:coopMerge',
  'submit',
])

const cueDraftText = ref('')
const cueLockedTime = ref(null)
const autoPauseOnType = ref(localStorage.getItem('imaginarium_screening_autopause') === 'on')
let pausedByTyping = false

watch(autoPauseOnType, (v) => {
  localStorage.setItem('imaginarium_screening_autopause', v ? 'on' : 'off')
})

const effectiveCueTime = computed(() =>
  cueLockedTime.value !== null ? cueLockedTime.value : props.focusedTime
)

const focusedItemNotes = computed(() =>
  props.timelineNotes.filter((n) => n.item_id === props.focusedMediaId)
)

function itemLabel(id) {
  const it = props.items.find((x) => x.id === id)
  return it ? it.label : id
}

function formatMmss(sec) {
  const s = Math.max(0, Math.floor(sec || 0))
  const m = Math.floor(s / 60)
  const r = s % 60
  return `${m}:${String(r).padStart(2, '0')}`
}

function formatTimecode(sec) {
  const v = Math.max(0, Number(sec) || 0)
  const m = Math.floor(v / 60)
  const s = Math.floor(v % 60)
  const tenths = Math.floor((v - Math.floor(v)) * 10)
  return `${m}:${String(s).padStart(2, '0')}.${tenths}`
}

function onCueRailClick(ev) {
  if (!props.focusedMediaId || props.focusedDuration <= 0) return
  const rect = ev.currentTarget.getBoundingClientRect()
  const frac = Math.max(0, Math.min(1, (ev.clientX - rect.left) / Math.max(1, rect.width)))
  const targetSec = frac * props.focusedDuration
  emit('seek', targetSec)
  if (cueLockedTime.value !== null) cueLockedTime.value = targetSec
}

function onCueDraftInput() {
  if (!cueDraftText.value.trim()) {
    cueLockedTime.value = null
    return
  }
  if (cueLockedTime.value === null) {
    cueLockedTime.value = props.focusedTime
    if (autoPauseOnType.value && props.isFocusedPlaying) {
      emit('toggle-play')
      pausedByTyping = true
    }
  }
}

function onCueInputSpace(ev) {
  if (ev.ctrlKey || ev.metaKey || ev.altKey) {
    ev.preventDefault()
    emit('toggle-play')
  }
}

function commitCue() {
  const txt = cueDraftText.value.trim()
  if (!txt || !props.focusedMediaId) return
  const t = Math.round(Math.max(0, effectiveCueTime.value) * 100) / 100
  emit('add-cue', {
    item_id: props.focusedMediaId,
    time_s: t,
    text: txt,
  })
  cueDraftText.value = ''
  cueLockedTime.value = null
  if (pausedByTyping && !props.isFocusedPlaying) {
    pausedByTyping = false
    emit('toggle-play')
  }
}

function submitWithPendingCue(verdict) {
  if (cueDraftText.value.trim() && props.focusedMediaId) {
    commitCue()
  }
  emit('submit', verdict)
}

function resetDraftInput() {
  cueDraftText.value = ''
  cueLockedTime.value = null
  pausedByTyping = false
}

defineExpose({ resetDraftInput })
</script>

<style scoped>
.sr-footer {
  position: sticky;
  bottom: 0;
  background: rgba(11, 15, 22, 0.94);
  backdrop-filter: blur(14px);
  border-top: 1px solid var(--border-strong);
  margin: 0 -1.4rem;
  padding: 0.85rem 1.4rem;
  display: flex;
  flex-direction: column;
  gap: 0.55rem;
}
.sr-muted {
  color: var(--muted);
  font-size: 0.78rem;
}
.sr-picks-summary {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  flex-wrap: wrap;
  font-size: 0.82rem;
}
.sr-picks-label {
  color: var(--muted);
  font-weight: 600;
}
.sr-pick-chip {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
  background: var(--gold-soft);
  color: var(--gold);
  border: 1px solid var(--gold-dim);
  border-radius: 999px;
  padding: 0.12rem 0.55rem;
  font-size: 0.8rem;
}
.sr-shader-chip {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
  background: rgba(139, 99, 247, 0.18);
  color: #d6c8ff;
  border: 1px solid rgba(167, 139, 250, 0.45);
  border-radius: 999px;
  padding: 0.12rem 0.55rem;
  font-size: 0.8rem;
}
.sr-dirty-pill {
  font-size: 0.74rem;
  color: var(--warn);
  padding: 0.08rem 0.45rem;
  border-radius: 999px;
  background: rgba(235, 185, 104, 0.12);
  border: 1px solid rgba(235, 185, 104, 0.35);
}
.sr-coop-opt {
  margin-left: auto;
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
  font-size: 0.76rem;
  color: var(--muted);
  cursor: pointer;
}
.sr-chip-x {
  background: none;
  border: none;
  color: inherit;
  cursor: pointer;
  padding: 0;
  font-weight: 700;
}
.sr-controls {
  display: flex;
  gap: 0.7rem;
  align-items: center;
  flex-wrap: wrap;
}
.sr-note-input {
  flex: 1;
  min-width: 240px;
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  padding: 0.55rem 0.8rem;
  font-size: 0.9rem;
}
.sr-note-input:focus {
  outline: none;
  border-color: var(--gold);
}
.sr-verdict-btns {
  display: flex;
  gap: 0.5rem;
  flex-wrap: wrap;
}
.sr-btn-approve {
  background: linear-gradient(135deg, #4ec67d, #2d8a53);
  color: #06140c;
  font-weight: 700;
  border: none;
  padding: 0.58rem 1.15rem;
}
.sr-btn-revise {
  background: rgba(235, 185, 104, 0.18);
  color: var(--warn);
  border: 1px solid rgba(235, 185, 104, 0.45);
  font-weight: 650;
  padding: 0.58rem 0.95rem;
}
.sr-btn-reject {
  background: rgba(242, 116, 124, 0.16);
  color: var(--err);
  border: 1px solid rgba(242, 116, 124, 0.45);
  font-weight: 650;
  padding: 0.58rem 0.95rem;
}
.sr-cue-dock {
  background: rgba(17, 23, 36, 0.9);
  border: 1px solid rgba(115, 183, 255, 0.25);
  border-radius: var(--radius-sm);
  padding: 0.55rem 0.75rem;
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
}
.sr-cue-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.6rem;
  flex-wrap: wrap;
  font-size: 0.8rem;
}
.sr-cue-track-info {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  min-width: 0;
}
.sr-cue-play-btn {
  min-width: 32px;
  padding: 0.2rem 0.5rem;
  background: rgba(115, 183, 255, 0.16);
  color: var(--accent);
  border: 1px solid rgba(115, 183, 255, 0.35);
  font-weight: 700;
}
.sr-cue-target {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  max-width: 300px;
}
.sr-cue-clock {
  font-family: var(--mono);
  font-size: 0.78rem;
  color: var(--gold);
  background: rgba(224, 178, 81, 0.1);
  border: 1px solid rgba(224, 178, 81, 0.28);
  border-radius: 6px;
  padding: 0.08rem 0.42rem;
}
.sr-cue-opts {
  display: flex;
  align-items: center;
  gap: 0.7rem;
  flex-wrap: wrap;
  font-size: 0.75rem;
  color: var(--muted);
}
.sr-cue-opt {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
  cursor: pointer;
  color: var(--text);
}
.sr-cue-kbd kbd {
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: 4px;
  padding: 0.04rem 0.3rem;
  font-family: var(--mono);
  font-size: 0.7rem;
  color: var(--text);
}
.sr-cue-rail {
  position: relative;
  height: 10px;
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.08);
  cursor: pointer;
  margin: 0.1rem 0;
}
.sr-cue-fill {
  height: 100%;
  border-radius: 999px;
  background: linear-gradient(90deg, #5698f5, #a98bff);
  pointer-events: none;
}
.sr-cue-dot {
  position: absolute;
  top: 50%;
  transform: translate(-50%, -50%);
  width: 11px;
  height: 11px;
  border-radius: 50%;
  border: 2px solid #0b0f16;
  background: var(--gold);
  box-shadow: 0 0 8px rgba(231, 189, 98, 0.85);
  cursor: pointer;
  padding: 0;
}
.sr-cue-dot:hover {
  transform: translate(-50%, -50%) scale(1.28);
}
.sr-cue-input-row {
  display: flex;
  align-items: center;
  gap: 0.45rem;
}
.sr-cue-stamp-pill {
  flex-shrink: 0;
  font-family: var(--mono);
  font-size: 0.78rem;
  font-weight: 700;
  color: var(--accent);
  background: rgba(115, 183, 255, 0.14);
  border: 1px solid rgba(115, 183, 255, 0.38);
  border-radius: var(--radius-sm);
  padding: 0.38rem 0.55rem;
  cursor: pointer;
}
.sr-cue-stamp-pill.locked {
  color: var(--gold);
  background: rgba(224, 178, 81, 0.16);
  border-color: rgba(224, 178, 81, 0.48);
}
.sr-cue-resnap {
  margin-left: 0.25rem;
  opacity: 0.85;
}
.sr-cue-input {
  flex: 1;
  min-width: 180px;
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  padding: 0.42rem 0.7rem;
  font-size: 0.86rem;
  color: var(--text);
}
.sr-cue-input:focus {
  outline: none;
  border-color: var(--accent);
}
.sr-cue-add-btn {
  background: rgba(115, 183, 255, 0.18);
  color: var(--accent);
  border: 1px solid rgba(115, 183, 255, 0.42);
  font-weight: 650;
}
.sr-cue-list {
  display: flex;
  flex-direction: column;
  gap: 0.28rem;
  max-height: 118px;
  overflow-y: auto;
  padding-top: 0.2rem;
  border-top: 1px solid var(--border);
}
.sr-cue-item {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  font-size: 0.8rem;
  padding: 0.2rem 0.4rem;
  border-radius: 6px;
  background: rgba(255, 255, 255, 0.03);
}
.sr-cue-item.current {
  background: rgba(224, 178, 81, 0.12);
  border: 1px solid rgba(224, 178, 81, 0.32);
}
.sr-cue-jump {
  font-family: var(--mono);
  font-size: 0.74rem;
  font-weight: 700;
  color: var(--gold);
  background: rgba(224, 178, 81, 0.14);
  border: 1px solid rgba(224, 178, 81, 0.35);
  border-radius: 5px;
  padding: 0.08rem 0.38rem;
  cursor: pointer;
  flex-shrink: 0;
}
.sr-cue-jump:hover {
  background: rgba(224, 178, 81, 0.28);
}
.sr-cue-item-tag {
  font-size: 0.72rem;
  color: var(--muted);
  background: var(--bg-input);
  border: 1px solid var(--border);
  border-radius: 999px;
  padding: 0.04rem 0.42rem;
  max-width: 150px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  flex-shrink: 0;
}
.sr-cue-item-text {
  flex: 1;
  min-width: 0;
  color: var(--text);
}
</style>
