<template>
  <div class="sr-shell">
    <!-- Left Queue Rail -->
    <aside class="sr-rail">
      <div class="sr-rail-head">
        <div>
          <h2>Screening Room</h2>
          <p class="sr-sub">Local LAN audition &amp; feedback</p>
        </div>
        <div class="sr-rail-actions">
          <button
            class="btn btn-sm btn-ghost"
            :class="{ 'chime-on': chimeEnabled }"
            @click="toggleChime"
            :title="chimeEnabled ? 'Chime enabled when new files arrive' : 'Chime muted'"
          >
            {{ chimeEnabled ? '🔔' : '🔕' }}
          </button>
          <button class="btn btn-sm btn-ghost" @click="refresh(false)" title="Refresh queue">↻</button>
        </div>
      </div>

      <div class="sr-live-bar">
        <span class="sr-live-pill" :class="{ on: sseConnected }">
          <span class="sr-dot"></span>
          {{ sseConnected ? 'Live LAN watch' : 'Reconnecting…' }}
        </span>
        <span class="sr-count" v-if="pendingCount > 0">{{ pendingCount }} waiting</span>
      </div>

      <div class="sr-list" v-if="reviews.length">
        <button
          v-for="r in reviews"
          :key="r.review_id"
          class="sr-row"
          :class="{ active: activeId === r.review_id, pending: r.status === 'pending' }"
          @click="selectReview(r.review_id)"
        >
          <div class="sr-row-top">
            <span class="sr-status-dot" :class="r.status"></span>
            <span class="sr-row-title">{{ r.title }}</span>
          </div>
          <div class="sr-row-meta">
            <span>{{ r.items.length }} item{{ r.items.length === 1 ? '' : 's' }}</span>
            <span>·</span>
            <span class="sr-status-txt" :class="r.status">{{ statusLabel(r.status) }}</span>
            <span>·</span>
            <span>{{ formatAgo(r.created_at) }}</span>
          </div>
        </button>
      </div>
      <div v-else class="sr-empty-rail">
        <div class="sr-empty-icon">🎧</div>
        <p>Waiting for incoming tracks, videos, images, or storyboards…</p>
        <p class="sr-muted">Keep this tab open — new screenings pop in automatically with a chime.</p>
      </div>
    </aside>

    <!-- Main Screening Stage -->
    <section class="sr-stage" v-if="active">
      <header class="sr-stage-head">
        <div class="sr-stage-titles">
          <div class="sr-title-row">
            <h2>{{ active.title }}</h2>
            <span class="sr-verdict-badge" :class="active.status">{{ statusLabel(active.status) }}</span>
          </div>
          <p v-if="active.question" class="sr-question">{{ active.question }}</p>
        </div>
        <div class="sr-stage-tools">
          <button
            v-if="videoItems.length >= 2"
            class="btn btn-sm"
            :class="abMode ? 'sr-ab-btn active' : 'btn-ghost sr-ab-btn'"
            @click="toggleAbMode"
            title="Side-by-side synced playback for comparing two video cuts (e.g. v2 vs v3)"
          >
            {{ abMode ? '✕ Exit A/B' : '⇄ A/B Sync' }}
          </button>
          <button
            v-if="playingItemId || abPlaying"
            class="btn btn-sm btn-ghost"
            @click="stopAllMedia"
            title="Pause active playback"
          >
            ⏹ Pause
          </button>
          <label class="sr-loop-toggle" v-if="hasVideo">
            <input type="checkbox" v-model="loopVideo" /> Loop video
          </label>
        </div>
      </header>

      <!-- Side-by-Side Synced A/B Video Compare Stage -->
      <ScreeningAbCompare
        v-if="abMode && videoItems.length >= 2"
        ref="abStageRef"
        :video-items="videoItems"
        :loop-video="loopVideo"
        :selected-ids="selectedIds"
        :saved-shader-ids="savedShaderIds"
        @toggle-pick="togglePick"
        @toggle-shader="toggleShaderSave"
        @sync-focus="onAbSyncFocus"
      />

      <!-- Group Filter Pills -->
      <div class="sr-groups" v-if="groups.length > 1">
        <button
          class="sr-group-pill"
          :class="{ active: activeGroup === '__all__' }"
          @click="activeGroup = '__all__'"
        >
          All ({{ active.items.length }})
        </button>
        <button
          v-for="g in groups"
          :key="g"
          class="sr-group-pill"
          :class="{ active: activeGroup === g }"
          @click="activeGroup = g"
        >
          {{ g }}
        </button>
      </div>

      <!-- Existing Decision Banner -->
      <div v-if="active.decision" class="sr-decided-banner" :class="active.decision.verdict">
        <div>
          <strong>Sent to agent: {{ statusLabel(active.decision.verdict) }}</strong>
          <span v-if="active.decision.selected_ids?.length">
            · Picks: <code>{{ active.decision.selected_ids.join(', ') }}</code>
          </span>
          <span v-if="active.decision.saved_shader_ids?.length">
            · 🎨 Saved shaders: <code>{{ active.decision.saved_shader_ids.join(', ') }}</code>
          </span>
          <span v-if="active.decision.timeline_notes?.length">
            · ⏱ {{ active.decision.timeline_notes.length }} timeline cue{{ active.decision.timeline_notes.length === 1 ? '' : 's' }}
          </span>
          <span v-if="active.decision.note"> · "{{ active.decision.note }}"</span>
        </div>
        <span class="sr-muted">You can adjust picks &amp; resubmit anytime</span>
      </div>

      <!-- Screening Sections / Candidate Cards -->
      <div class="sr-body">
        <div v-for="sec in groupedSections" :key="sec.name" class="sr-section">
          <h3 v-if="sec.name" class="sr-section-title">{{ sec.name }}</h3>
          <div class="sr-grid" :class="{ 'single-col': sec.isDocOnly }">
            <article
              v-for="item in sec.items"
              :key="item.id"
              class="sr-card"
              :class="{
                picked: isPicked(item.id),
                playing: playingItemId === item.id,
                'is-doc': item.kind === 'markdown' || item.kind === 'text',
              }"
            >
              <div class="sr-card-head">
                <div class="sr-card-titles">
                  <div class="sr-card-label">
                    <span class="sr-kind-ico">{{ kindIcon(item.kind) }}</span>
                    <span>{{ item.label }}</span>
                    <span v-if="playingItemId === item.id" class="sr-playing-pill">♫ Playing</span>
                  </div>
                  <div v-if="item.subtitle" class="sr-card-sub">{{ item.subtitle }}</div>
                </div>
                <div class="sr-card-actions">
                  <button
                    v-if="item.kind === 'video' || item.kind === 'image'"
                    class="sr-shader-btn"
                    :class="{ saved: isShaderSaved(item.id) }"
                    @click="toggleShaderSave(item.id)"
                    title="Flag this specific shader / look for the Shader Rolodex"
                  >
                    {{ isShaderSaved(item.id) ? '🎨 Shader Saved' : '🎨 Save Shader' }}
                  </button>
                  <button
                    v-if="item.kind !== 'markdown' || active.items.length > 1"
                    class="sr-pick-btn"
                    :class="{ picked: isPicked(item.id) }"
                    @click="togglePick(item.id)"
                  >
                    {{ isPicked(item.id) ? '★ Picked' : '☆ Pick' }}
                  </button>
                </div>
              </div>

              <!-- AUDIO -->
              <div v-if="item.kind === 'audio' && item.content_url" class="sr-media">
                <audio
                  controls
                  preload="metadata"
                  class="sr-audio"
                  :ref="(el) => setMediaRef(item.id, el)"
                  :src="authedReviewUrl(item.content_url)"
                  @loadedmetadata="onMediaMeta($event, item.id)"
                  @timeupdate="onMediaTimeUpdate($event, item.id)"
                  @play="onMediaPlay($event, item.id)"
                  @pause="onMediaPause(item.id)"
                  @ended="onMediaPause(item.id)"
                ></audio>
              </div>

              <!-- VIDEO -->
              <div v-else-if="item.kind === 'video' && item.content_url" class="sr-media">
                <video
                  controls
                  preload="metadata"
                  :loop="loopVideo"
                  class="sr-video"
                  :ref="(el) => setMediaRef(item.id, el)"
                  :src="authedReviewUrl(item.content_url)"
                  @loadedmetadata="onMediaMeta($event, item.id)"
                  @timeupdate="onMediaTimeUpdate($event, item.id)"
                  @play="onMediaPlay($event, item.id)"
                  @pause="onMediaPause(item.id)"
                  @ended="onMediaPause(item.id)"
                ></video>
              </div>

              <!-- IMAGE -->
              <div v-else-if="item.kind === 'image' && item.content_url" class="sr-media">
                <img
                  class="sr-img"
                  :src="authedReviewUrl(item.content_url)"
                  :alt="item.label"
                  @click="lightboxItem = item"
                />
              </div>

              <!-- MARKDOWN / TEXT -->
              <div
                v-if="item.inline_text"
                class="sr-doc-body"
                v-html="renderSafeMarkdown(item.inline_text)"
              ></div>

              <!-- Collapsible Notes / Lyrics Drawer -->
              <details v-if="item.notes" class="sr-notes">
                <summary>Lyrics / Notes</summary>
                <pre class="sr-notes-pre">{{ item.notes }}</pre>
              </details>
            </article>
          </div>
        </div>
      </div>

      <!-- Sticky Feedback / Timeline Cue & Verdict Bar -->
      <ScreeningCueDock
        ref="cueDockRef"
        :has-media="hasMedia"
        :focused-media-id="focusedMediaId"
        :focused-time="focusedTime"
        :focused-duration="focusedDuration"
        :is-focused-playing="isFocusedPlaying"
        :timeline-notes="timelineNotes"
        :selected-ids="selectedIds"
        :saved-shader-ids="savedShaderIds"
        :note-text="noteText"
        :coop-merge="coopMerge"
        :dirty-draft="dirtyDraft"
        :submitting="submitting"
        :items="active.items"
        @toggle-play="toggleFocusedPlayPause"
        @seek="seekFocusedTime"
        @jump-cue="jumpToCue"
        @add-cue="onAddCue"
        @remove-cue="onRemoveCue"
        @toggle-pick="togglePick"
        @toggle-shader="toggleShaderSave"
        @update:note-text="onNoteTextUpdate"
        @update:coop-merge="coopMerge = $event"
        @submit="submitVerdict"
      />
    </section>

    <section class="sr-stage sr-stage-empty" v-else>
      <div class="sr-empty-hero">
        <div class="sr-hero-icon">🎬</div>
        <h2>Screening Room Ready</h2>
        <p>
          Leave this page open on your big-speaker PC or Pi-5. As soon as new audio takes, video
          cuts, images, or storyboards land, they appear here automatically for one-click feedback.
        </p>
      </div>
    </section>

    <!-- Fullscreen Image Lightbox -->
    <div v-if="lightboxItem" class="sr-lightbox" @click="lightboxItem = null">
      <div class="sr-lightbox-inner" @click.stop>
        <div class="sr-lightbox-bar">
          <span>{{ lightboxItem.label }}</span>
          <button class="btn btn-sm btn-ghost" @click="lightboxItem = null">✕ Close (Esc)</button>
        </div>
        <img :src="authedReviewUrl(lightboxItem.content_url)" :alt="lightboxItem.label" />
      </div>
    </div>
  </div>
</template>

<script setup>
import { ref, computed, watch, onMounted, onUnmounted } from 'vue'
import { api, authedReviewUrl } from '../api'
import { toastOk, toastErr } from '../toast'
import ScreeningAbCompare from './ScreeningAbCompare.vue'
import ScreeningCueDock from './ScreeningCueDock.vue'

const props = defineProps({
  initialReviewId: { type: String, default: '' },
})
const emit = defineEmits(['pending-count'])

const reviews = ref([])
const activeId = ref('')
const activeGroup = ref('__all__')
const selectedIds = ref([])
const savedShaderIds = ref([])
const timelineNotes = ref([])
const noteText = ref('')
const dirtyDraft = ref(false)
const coopMerge = ref(false)
const submitting = ref(false)
const sseConnected = ref(false)
const playingItemId = ref('')
const focusedMediaId = ref('')
const focusedTime = ref(0)
const focusedDuration = ref(0)
const loopVideo = ref(true)
const lightboxItem = ref(null)
const chimeEnabled = ref(localStorage.getItem('imaginarium_screening_chime') !== 'off')
const abMode = ref(false)
const abPlaying = ref(false)
const abStageRef = ref(null)
const cueDockRef = ref(null)

let eventSource = null
let activeMediaEl = null
let chimeAudioCtx = null
const mediaRefs = new Map()
let knownIds = new Set()
let pollFallbackTimer = null

const active = computed(() => reviews.value.find((r) => r.review_id === activeId.value) || null)
const pendingCount = computed(() => reviews.value.filter((r) => r.status === 'pending').length)

watch(pendingCount, (n) => emit('pending-count', n), { immediate: true })

const hasVideo = computed(() => Boolean(active.value?.items?.some((it) => it.kind === 'video')))
const hasMedia = computed(() =>
  Boolean(active.value?.items?.some((it) => (it.kind === 'video' || it.kind === 'audio') && it.content_url))
)
const mediaItems = computed(() =>
  (active.value?.items || []).filter((it) => (it.kind === 'video' || it.kind === 'audio') && it.content_url)
)
const videoItems = computed(() =>
  (active.value?.items || []).filter((it) => it.kind === 'video' && it.content_url)
)

const isFocusedPlaying = computed(() => {
  if (abMode.value) return abPlaying.value
  return Boolean(focusedMediaId.value && playingItemId.value === focusedMediaId.value)
})

const groups = computed(() => {
  if (!active.value) return []
  const seen = []
  for (const it of active.value.items) {
    const g = (it.group || '').trim()
    if (g && !seen.includes(g)) seen.push(g)
  }
  return seen
})

const groupedSections = computed(() => {
  if (!active.value) return []
  const items =
    activeGroup.value === '__all__'
      ? active.value.items
      : active.value.items.filter((it) => (it.group || '').trim() === activeGroup.value)

  const map = new Map()
  for (const it of items) {
    const key = (it.group || '').trim()
    if (!map.has(key)) map.set(key, [])
    map.get(key).push(it)
  }
  return Array.from(map.entries()).map(([name, list]) => ({
    name,
    items: list,
    isDocOnly: list.every((i) => i.kind === 'markdown' || i.kind === 'text'),
  }))
})

function setMediaRef(itemId, el) {
  if (el) mediaRefs.set(itemId, el)
  else mediaRefs.delete(itemId)
}

function toggleAbMode() {
  stopAllMedia()
  abMode.value = !abMode.value
  abPlaying.value = false
}

function onAbSyncFocus({ itemId, time, duration, playing }) {
  if (!abMode.value) return
  if (itemId) focusedMediaId.value = itemId
  focusedTime.value = time
  if (duration > 0) focusedDuration.value = duration
  abPlaying.value = playing
}

function statusLabel(s) {
  return { pending: 'Pending', approved: 'Approved', revise: 'Revise', rejected: 'No-Go' }[s] || s
}

function kindIcon(k) {
  return { audio: '🎵', video: '🎬', image: '🖼', markdown: '📄', text: '📝' }[k] || '•'
}

function formatAgo(iso) {
  if (!iso) return ''
  const diff = Math.max(0, Math.floor((Date.now() - new Date(iso).getTime()) / 1000))
  if (diff < 60) return `${diff}s ago`
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`
  if (diff < 86400) return `${Math.floor(diff / 3600)}h ago`
  return `${Math.floor(diff / 86400)}d ago`
}

function itemLabel(id) {
  const it = active.value?.items?.find((x) => x.id === id)
  return it ? it.label : id
}

function isPicked(id) {
  return selectedIds.value.includes(id)
}

function togglePick(id) {
  if (!active.value) return
  dirtyDraft.value = true
  if (selectedIds.value.includes(id)) {
    selectedIds.value = selectedIds.value.filter((x) => x !== id)
  } else if (active.value.allow_multi_select) {
    selectedIds.value = [...selectedIds.value, id]
  } else {
    selectedIds.value = [id]
  }
}

function isShaderSaved(id) {
  return savedShaderIds.value.includes(id)
}

function toggleShaderSave(id) {
  dirtyDraft.value = true
  if (savedShaderIds.value.includes(id)) {
    savedShaderIds.value = savedShaderIds.value.filter((x) => x !== id)
  } else {
    savedShaderIds.value = [...savedShaderIds.value, id]
    toastOk(`Flagged shader for Rolodex: ${itemLabel(id)}`)
  }
}

function onNoteTextUpdate(val) {
  dirtyDraft.value = true
  noteText.value = val
}

function onAddCue(cue) {
  dirtyDraft.value = true
  const next = [...timelineNotes.value, cue]
  next.sort((a, b) => a.item_id.localeCompare(b.item_id) || a.time_s - b.time_s)
  timelineNotes.value = next
}

function onRemoveCue(idx) {
  dirtyDraft.value = true
  timelineNotes.value = timelineNotes.value.filter((_, i) => i !== idx)
}

function hydrateDecisionDraft(rec) {
  selectedIds.value = rec?.decision?.selected_ids ? [...rec.decision.selected_ids] : []
  savedShaderIds.value = rec?.decision?.saved_shader_ids ? [...rec.decision.saved_shader_ids] : []
  timelineNotes.value = Array.isArray(rec?.decision?.timeline_notes)
    ? rec.decision.timeline_notes.map((n) => ({ ...n }))
    : []
  noteText.value = rec?.decision?.note || ''
  dirtyDraft.value = false
}

function selectReview(id) {
  stopAllMedia()
  abMode.value = false
  abPlaying.value = false
  activeId.value = id
  activeGroup.value = '__all__'
  focusedMediaId.value = ''
  focusedTime.value = 0
  focusedDuration.value = 0
  cueDockRef.value?.resetDraftInput()
  const rec = reviews.value.find((r) => r.review_id === id)
  hydrateDecisionDraft(rec)
  if (id) {
    try {
      window.history.replaceState(null, '', `#/screening/${id}`)
    } catch {}
  }
}

function onMediaMeta(ev, itemId) {
  const el = ev.target
  if (!focusedMediaId.value) {
    focusedMediaId.value = itemId
    focusedDuration.value = Number.isFinite(el.duration) ? el.duration : 0
    focusedTime.value = el.currentTime || 0
  } else if (focusedMediaId.value === itemId) {
    focusedDuration.value = Number.isFinite(el.duration) ? el.duration : 0
  }
}

function onMediaTimeUpdate(ev, itemId) {
  if (focusedMediaId.value === itemId || playingItemId.value === itemId) {
    const el = ev.target
    focusedMediaId.value = itemId
    focusedTime.value = el.currentTime || 0
    if (Number.isFinite(el.duration) && el.duration > 0) {
      focusedDuration.value = el.duration
    }
  }
}

function onMediaPlay(ev, itemId) {
  const el = ev.target
  if (activeMediaEl && activeMediaEl !== el) {
    try {
      activeMediaEl.pause()
    } catch {}
  }
  activeMediaEl = el
  playingItemId.value = itemId
  focusedMediaId.value = itemId
  focusedTime.value = el.currentTime || 0
  if (Number.isFinite(el.duration) && el.duration > 0) {
    focusedDuration.value = el.duration
  }
}

function onMediaPause(itemId) {
  if (playingItemId.value === itemId) {
    playingItemId.value = ''
  }
}

function toggleFocusedPlayPause() {
  if (abMode.value) {
    abStageRef.value?.togglePlay()
    return
  }
  let targetId = focusedMediaId.value
  if (!targetId && mediaItems.value.length > 0) {
    targetId = mediaItems.value[0].id
    focusedMediaId.value = targetId
  }
  if (!targetId) return
  const el = mediaRefs.get(targetId) || activeMediaEl
  if (!el) return
  if (el.paused) el.play().catch(() => {})
  else el.pause()
}

function seekFocusedTime(targetSec) {
  if (abMode.value) {
    abStageRef.value?.seek(targetSec)
    return
  }
  const el = (focusedMediaId.value && mediaRefs.get(focusedMediaId.value)) || activeMediaEl
  if (!el) return
  const dur = Number.isFinite(el.duration) && el.duration > 0 ? el.duration : 9999
  el.currentTime = Math.max(0, Math.min(dur, targetSec))
  focusedTime.value = el.currentTime
}

function nudgeFocusedTime(deltaSec) {
  seekFocusedTime(focusedTime.value + deltaSec)
}

function jumpToCue(cn) {
  if (abMode.value && abStageRef.value?.includesItem(cn.item_id)) {
    abStageRef.value.seek(cn.time_s)
    focusedMediaId.value = cn.item_id
    focusedTime.value = cn.time_s
    return
  }
  const el = mediaRefs.get(cn.item_id)
  if (!el) return
  focusedMediaId.value = cn.item_id
  try {
    el.currentTime = cn.time_s
    focusedTime.value = cn.time_s
    el.scrollIntoView({ behavior: 'smooth', block: 'nearest' })
    el.play().catch(() => {})
  } catch {}
}

function onGlobalKeydown(ev) {
  if (ev.key === 'Escape' && lightboxItem.value) {
    lightboxItem.value = null
    return
  }
  if (!active.value || !hasMedia.value || lightboxItem.value) return
  const tag = (ev.target?.tagName || '').toLowerCase()
  const isTyping = tag === 'input' || tag === 'textarea' || tag === 'select' || ev.target?.isContentEditable
  if (ev.code === 'Space') {
    if ((ev.ctrlKey || ev.metaKey) && isTyping) {
      ev.preventDefault()
      toggleFocusedPlayPause()
      return
    }
    if (!isTyping && tag !== 'button') {
      ev.preventDefault()
      toggleFocusedPlayPause()
    }
  } else if (ev.altKey && ev.code === 'ArrowLeft') {
    ev.preventDefault()
    nudgeFocusedTime(-3)
  } else if (ev.altKey && ev.code === 'ArrowRight') {
    ev.preventDefault()
    nudgeFocusedTime(3)
  }
}

function stopAllMedia() {
  if (activeMediaEl) {
    try {
      activeMediaEl.pause()
    } catch {}
    activeMediaEl = null
  }
  abStageRef.value?.pause()
  abPlaying.value = false
  playingItemId.value = ''
}

function toggleChime() {
  chimeEnabled.value = !chimeEnabled.value
  localStorage.setItem('imaginarium_screening_chime', chimeEnabled.value ? 'on' : 'off')
  if (chimeEnabled.value) playChime()
}

function playChime() {
  if (!chimeEnabled.value) return
  try {
    const AudioCtx = window.AudioContext || window.webkitAudioContext
    if (!AudioCtx) return
    if (!chimeAudioCtx || chimeAudioCtx.state === 'closed') {
      chimeAudioCtx = new AudioCtx()
    }
    if (chimeAudioCtx.state === 'suspended') {
      chimeAudioCtx.resume().catch(() => {})
    }
    const now = chimeAudioCtx.currentTime
    ;[880, 1318.5].forEach((freq, i) => {
      const osc = chimeAudioCtx.createOscillator()
      const gain = chimeAudioCtx.createGain()
      osc.type = 'sine'
      osc.frequency.setValueAtTime(freq, now + i * 0.11)
      gain.gain.setValueAtTime(0.001, now + i * 0.11)
      gain.gain.exponentialRampToValueAtTime(0.11, now + i * 0.11 + 0.02)
      gain.gain.exponentialRampToValueAtTime(0.0001, now + i * 0.11 + 0.48)
      osc.connect(gain)
      gain.connect(chimeAudioCtx.destination)
      osc.start(now + i * 0.11)
      osc.stop(now + i * 0.11 + 0.52)
    })
  } catch {
    /* autoplay policy before first gesture */
  }
}

function escapeHtml(str) {
  return String(str)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
}

function renderSafeMarkdown(md) {
  const lines = escapeHtml(md).split('\n')
  const out = []
  let inList = false
  for (const raw of lines) {
    const line = raw
      .replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>')
      .replace(/`([^`]+)`/g, '<code>$1</code>')
    if (/^###\s+/.test(line)) {
      if (inList) { out.push('</ul>'); inList = false }
      out.push(`<h4>${line.replace(/^###\s+/, '')}</h4>`)
    } else if (/^##\s+/.test(line)) {
      if (inList) { out.push('</ul>'); inList = false }
      out.push(`<h3>${line.replace(/^##\s+/, '')}</h3>`)
    } else if (/^#\s+/.test(line)) {
      if (inList) { out.push('</ul>'); inList = false }
      out.push(`<h2>${line.replace(/^#\s+/, '')}</h2>`)
    } else if (/^[-*]\s+/.test(line)) {
      if (!inList) { out.push('<ul>'); inList = true }
      out.push(`<li>${line.replace(/^[-*]\s+/, '')}</li>`)
    } else if (/^&gt;\s?/.test(line)) {
      if (inList) { out.push('</ul>'); inList = false }
      out.push(`<blockquote>${line.replace(/^&gt;\s?/, '')}</blockquote>`)
    } else if (line.trim() === '') {
      if (inList) { out.push('</ul>'); inList = false }
      out.push('<div class="md-gap"></div>')
    } else {
      if (inList) { out.push('</ul>'); inList = false }
      out.push(`<p>${line}</p>`)
    }
  }
  if (inList) out.push('</ul>')
  return out.join('')
}

async function refresh(fromEvent = false) {
  try {
    const data = await api.reviews(30)
    const list = Array.isArray(data?.reviews) ? data.reviews : []
    const hadKnown = knownIds.size > 0
    const newlyAdded = list.filter((r) => !knownIds.has(r.review_id))
    knownIds = new Set(list.map((r) => r.review_id))
    reviews.value = list

    if (hadKnown && newlyAdded.length > 0 && fromEvent) {
      playChime()
      toastOk(`Ding! New screening: ${newlyAdded[0].title}`)
      if (!dirtyDraft.value && (!active.value || active.value.status !== 'pending')) {
        selectReview(newlyAdded[0].review_id)
      }
      return
    }

    if (!activeId.value && list.length > 0) {
      const target =
        (props.initialReviewId && list.find((r) => r.review_id === props.initialReviewId)?.review_id) ||
        list.find((r) => r.status === 'pending')?.review_id ||
        list[0].review_id
      selectReview(target)
    } else if (activeId.value) {
      const cur = list.find((r) => r.review_id === activeId.value)
      // Never overwrite an active reviewer's unsaved picks, shader bookmarks, cues, or note!
      if (cur && cur.decision && !submitting.value && !dirtyDraft.value) {
        hydrateDecisionDraft(cur)
      }
    }
  } catch (e) {
    if (!fromEvent) toastErr(e.message || 'Could not load Screening Room')
  }
}

async function submitVerdict(verdict) {
  if (!active.value || submitting.value) return
  submitting.value = true
  try {
    const res = await api.reviewDecide(active.value.review_id, {
      verdict,
      selected_ids: selectedIds.value,
      saved_shader_ids: savedShaderIds.value,
      timeline_notes: timelineNotes.value,
      note: noteText.value.trim() || null,
      merge: coopMerge.value,
    })
    const updated = res?.review
    if (updated) {
      reviews.value = reviews.value.map((r) =>
        r.review_id === updated.review_id ? updated : r
      )
      hydrateDecisionDraft(updated)
    } else {
      dirtyDraft.value = false
    }
    toastOk(`Feedback sent: ${statusLabel(verdict)}`)
  } catch (e) {
    toastErr(e.message || 'Could not send feedback')
  } finally {
    submitting.value = false
  }
}

function connectSse() {
  if (eventSource) {
    try { eventSource.close() } catch {}
  }
  try {
    eventSource = new EventSource(api.reviewEventsUrl())
    eventSource.onopen = () => {
      sseConnected.value = true
    }
    eventSource.addEventListener('review', () => {
      refresh(true)
    })
    eventSource.onerror = () => {
      sseConnected.value = false
    }
  } catch {
    sseConnected.value = false
  }
}

onMounted(async () => {
  await refresh(false)
  connectSse()
  window.addEventListener('keydown', onGlobalKeydown)
  pollFallbackTimer = setInterval(() => {
    if (!sseConnected.value) refresh(true)
  }, 15000)
})

onUnmounted(() => {
  window.removeEventListener('keydown', onGlobalKeydown)
  stopAllMedia()
  if (eventSource) {
    try { eventSource.close() } catch {}
  }
  if (pollFallbackTimer) clearInterval(pollFallbackTimer)
  if (chimeAudioCtx) {
    try { chimeAudioCtx.close() } catch {}
    chimeAudioCtx = null
  }
})
</script>

<style scoped>
.sr-shell {
  display: grid;
  grid-template-columns: 290px minmax(0, 1fr);
  min-height: calc(100vh - var(--topbar-h));
  width: 100%;
}
.sr-rail {
  border-right: 1px solid var(--border);
  background: rgba(13, 18, 28, 0.72);
  display: flex;
  flex-direction: column;
  padding: 0.9rem;
  gap: 0.75rem;
}
.sr-rail-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 0.5rem;
}
.sr-rail-head h2 {
  margin: 0;
  font-size: 1.02rem;
  font-weight: 700;
}
.sr-sub {
  margin: 0.12rem 0 0;
  font-size: 0.76rem;
  color: var(--muted);
}
.sr-rail-actions {
  display: flex;
  gap: 0.25rem;
}
.chime-on {
  color: var(--gold);
}
.sr-live-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 0.75rem;
}
.sr-live-pill {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  color: var(--muted);
}
.sr-live-pill.on {
  color: var(--ok);
}
.sr-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: currentColor;
}
.sr-count {
  background: var(--gold-soft);
  color: var(--gold);
  border: 1px solid var(--gold-dim);
  border-radius: 999px;
  padding: 0.06rem 0.48rem;
  font-weight: 600;
}
.sr-list {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
  overflow-y: auto;
}
.sr-row {
  text-align: left;
  background: var(--bg-panel);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 0.65rem 0.75rem;
  cursor: pointer;
  transition: border-color 0.15s, background 0.15s;
}
.sr-row:hover {
  border-color: var(--border-strong);
}
.sr-row.active {
  border-color: var(--gold);
  background: rgba(224, 178, 81, 0.09);
}
.sr-row-top {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  font-weight: 600;
  font-size: 0.88rem;
}
.sr-row-title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sr-row-meta {
  display: flex;
  gap: 0.35rem;
  font-size: 0.74rem;
  color: var(--muted);
  margin-top: 0.25rem;
}
.sr-status-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  flex-shrink: 0;
  background: var(--muted);
}
.sr-status-dot.pending {
  background: var(--gold);
  box-shadow: 0 0 8px rgba(224, 178, 81, 0.7);
}
.sr-status-dot.approved { background: var(--ok); }
.sr-status-dot.revise { background: var(--warn); }
.sr-status-dot.rejected { background: var(--err); }
.sr-status-txt.pending { color: var(--gold); }
.sr-status-txt.approved { color: var(--ok); }
.sr-status-txt.revise { color: var(--warn); }
.sr-status-txt.rejected { color: var(--err); }
.sr-empty-rail {
  margin-top: 1.5rem;
  text-align: center;
  color: var(--muted);
  font-size: 0.84rem;
  padding: 0.75rem;
}
.sr-empty-icon {
  font-size: 2rem;
  margin-bottom: 0.4rem;
}
.sr-muted {
  color: var(--muted);
  font-size: 0.78rem;
}
.sr-stage {
  display: flex;
  flex-direction: column;
  min-width: 0;
  padding: 1.1rem 1.4rem 0;
}
.sr-stage-empty {
  align-items: center;
  justify-content: center;
}
.sr-empty-hero {
  max-width: 460px;
  text-align: center;
  color: var(--muted);
}
.sr-hero-icon {
  font-size: 2.8rem;
  margin-bottom: 0.5rem;
}
.sr-empty-hero h2 {
  color: var(--text);
  margin: 0 0 0.4rem;
}
.sr-stage-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 1rem;
  margin-bottom: 0.85rem;
}
.sr-title-row {
  display: flex;
  align-items: center;
  gap: 0.6rem;
  flex-wrap: wrap;
}
.sr-title-row h2 {
  margin: 0;
  font-size: 1.32rem;
  font-weight: 700;
}
.sr-question {
  margin: 0.3rem 0 0;
  color: var(--muted);
  font-size: 0.92rem;
}
.sr-verdict-badge {
  font-size: 0.72rem;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  font-weight: 700;
  padding: 0.15rem 0.55rem;
  border-radius: 999px;
  border: 1px solid var(--border-strong);
}
.sr-verdict-badge.pending { color: var(--gold); background: var(--gold-soft); border-color: var(--gold-dim); }
.sr-verdict-badge.approved { color: var(--ok); background: rgba(92, 212, 139, 0.12); border-color: rgba(92, 212, 139, 0.4); }
.sr-verdict-badge.revise { color: var(--warn); background: rgba(235, 185, 104, 0.12); border-color: rgba(235, 185, 104, 0.4); }
.sr-verdict-badge.rejected { color: var(--err); background: rgba(242, 116, 124, 0.12); border-color: rgba(242, 116, 124, 0.4); }
.sr-stage-tools {
  display: flex;
  align-items: center;
  gap: 0.65rem;
}
.sr-loop-toggle {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  font-size: 0.82rem;
  color: var(--muted);
  cursor: pointer;
}
.sr-ab-btn.active {
  background: var(--gold-soft);
  color: var(--gold);
  border: 1px solid var(--gold-dim);
}
.sr-groups {
  display: flex;
  gap: 0.45rem;
  flex-wrap: wrap;
  margin-bottom: 0.85rem;
}
.sr-group-pill {
  background: var(--bg-panel);
  border: 1px solid var(--border);
  border-radius: 999px;
  padding: 0.3rem 0.8rem;
  font-size: 0.82rem;
  cursor: pointer;
  color: var(--muted);
}
.sr-group-pill.active {
  color: var(--gold);
  border-color: var(--gold);
  background: var(--gold-soft);
}
.sr-decided-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 0.5rem;
  padding: 0.65rem 0.9rem;
  border-radius: var(--radius-sm);
  margin-bottom: 0.9rem;
  border: 1px solid var(--border-strong);
  background: rgba(92, 212, 139, 0.08);
  font-size: 0.88rem;
}
.sr-decided-banner.approved { border-color: rgba(92, 212, 139, 0.45); }
.sr-decided-banner.revise { background: rgba(235, 185, 104, 0.09); border-color: rgba(235, 185, 104, 0.45); }
.sr-decided-banner.rejected { background: rgba(242, 116, 124, 0.09); border-color: rgba(242, 116, 124, 0.45); }
.sr-body {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 1.2rem;
  padding-bottom: 1.25rem;
}
.sr-section-title {
  margin: 0 0 0.6rem;
  font-size: 0.92rem;
  text-transform: uppercase;
  letter-spacing: 0.07em;
  color: var(--gold);
}
.sr-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(380px, 1fr));
  gap: 0.85rem;
}
.sr-grid.single-col {
  grid-template-columns: 1fr;
}
.sr-card {
  background: var(--bg-panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 0.9rem 1rem;
  display: flex;
  flex-direction: column;
  gap: 0.65rem;
  transition: border-color 0.15s, box-shadow 0.15s;
}
.sr-card.playing {
  border-color: var(--accent);
  box-shadow: 0 0 0 1px rgba(115, 183, 255, 0.35), 0 8px 24px rgba(0, 0, 0, 0.35);
}
.sr-card.picked {
  border-color: var(--gold);
  box-shadow: 0 0 0 1px rgba(224, 178, 81, 0.45), 0 8px 24px rgba(0, 0, 0, 0.35);
}
.sr-card-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 0.7rem;
}
.sr-card-label {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  font-weight: 650;
  font-size: 0.98rem;
  flex-wrap: wrap;
}
.sr-card-sub {
  font-size: 0.78rem;
  color: var(--muted);
  margin-top: 0.18rem;
  font-family: var(--mono);
}
.sr-playing-pill {
  font-size: 0.7rem;
  font-weight: 700;
  color: var(--accent);
  background: rgba(115, 183, 255, 0.14);
  border: 1px solid rgba(115, 183, 255, 0.35);
  border-radius: 999px;
  padding: 0.06rem 0.45rem;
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
.sr-audio {
  width: 100%;
  height: 44px;
}
.sr-video {
  width: 100%;
  max-height: 420px;
  border-radius: var(--radius-sm);
  background: #000;
}
.sr-img {
  width: 100%;
  max-height: 360px;
  object-fit: contain;
  border-radius: var(--radius-sm);
  background: #070a0f;
  cursor: zoom-in;
}
.sr-doc-body {
  background: var(--bg-input);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 0.85rem 1rem;
  max-height: 420px;
  overflow-y: auto;
  font-size: 0.9rem;
  line-height: 1.55;
}
.sr-doc-body :deep(h2),
.sr-doc-body :deep(h3),
.sr-doc-body :deep(h4) {
  margin: 0.5rem 0 0.3rem;
  color: var(--gold);
}
.sr-doc-body :deep(p) {
  margin: 0.15rem 0;
}
.sr-doc-body :deep(.md-gap) {
  height: 0.45rem;
}
.sr-doc-body :deep(blockquote) {
  margin: 0.4rem 0;
  padding-left: 0.75rem;
  border-left: 2px solid var(--gold-dim);
  color: var(--muted);
}
.sr-notes {
  border-top: 1px solid var(--border);
  padding-top: 0.45rem;
  font-size: 0.82rem;
}
.sr-notes summary {
  cursor: pointer;
  color: var(--muted);
  user-select: none;
}
.sr-notes-pre {
  margin: 0.45rem 0 0;
  white-space: pre-wrap;
  font-family: var(--font);
  font-size: 0.84rem;
  line-height: 1.5;
  color: var(--text);
  background: var(--bg-input);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 0.65rem 0.8rem;
  max-height: 260px;
  overflow-y: auto;
}
.sr-lightbox {
  position: fixed;
  inset: 0;
  z-index: 900;
  background: rgba(5, 7, 11, 0.9);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 1.5rem;
}
.sr-lightbox-inner {
  max-width: 94vw;
  max-height: 92vh;
  display: flex;
  flex-direction: column;
  gap: 0.6rem;
}
.sr-lightbox-bar {
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-weight: 600;
}
.sr-lightbox-inner img {
  max-width: 92vw;
  max-height: 84vh;
  object-fit: contain;
  border-radius: var(--radius);
}
@media (max-width: 860px) {
  .sr-shell {
    grid-template-columns: 1fr;
  }
  .sr-rail {
    border-right: none;
    border-bottom: 1px solid var(--border);
    max-height: 240px;
  }
  .sr-grid {
    grid-template-columns: 1fr;
  }
}
</style>
