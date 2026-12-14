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
            v-if="playingItemId"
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
      <section v-if="abMode && videoItems.length >= 2" class="sr-ab-stage">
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
            <button class="btn btn-sm sr-ab-play" @click="toggleAbPlay">
              {{ abPlaying ? '⏸ Pause Both' : '▶ Play Both' }}
            </button>
            <button class="btn btn-sm btn-ghost" @click="seekAb(0)" title="Restart both at 0:00">⏮ 0:00</button>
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
            @input="seekAb(Number($event.target.value))"
          />
          <span class="sr-ab-time">{{ formatMmss(abDuration) }}</span>
        </div>

        <div class="sr-ab-grid">
          <div class="sr-ab-pane" v-if="abItemA">
            <div class="sr-ab-pane-head">
              <span><strong class="sr-ab-tag a">A</strong> {{ abItemA.label }}</span>
              <button
                class="sr-pick-btn"
                :class="{ picked: isPicked(abItemA.id) }"
                @click="togglePick(abItemA.id)"
              >
                {{ isPicked(abItemA.id) ? '★ Picked A' : '☆ Pick A' }}
              </button>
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
              @ended="abPlaying = false"
              @click="toggleAbPlay"
            ></video>
          </div>
          <div class="sr-ab-pane" v-if="abItemB">
            <div class="sr-ab-pane-head">
              <span><strong class="sr-ab-tag b">B</strong> {{ abItemB.label }}</span>
              <button
                class="sr-pick-btn"
                :class="{ picked: isPicked(abItemB.id) }"
                @click="togglePick(abItemB.id)"
              >
                {{ isPicked(abItemB.id) ? '★ Picked B' : '☆ Pick B' }}
              </button>
            </div>
            <video
              ref="abVideoB"
              preload="metadata"
              :loop="loopVideo"
              :muted="abAudioSource !== 'b'"
              class="sr-video sr-ab-video"
              :src="authedReviewUrl(abItemB.content_url)"
              @loadedmetadata="onAbMeta"
              @click="toggleAbPlay"
            ></video>
          </div>
        </div>
      </section>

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
                <button
                  v-if="item.kind !== 'markdown' || active.items.length > 1"
                  class="sr-pick-btn"
                  :class="{ picked: isPicked(item.id) }"
                  @click="togglePick(item.id)"
                >
                  {{ isPicked(item.id) ? '★ Picked' : '☆ Pick' }}
                </button>
              </div>

              <!-- AUDIO -->
              <div v-if="item.kind === 'audio' && item.content_url" class="sr-media">
                <audio
                  controls
                  preload="metadata"
                  class="sr-audio"
                  :src="authedReviewUrl(item.content_url)"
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
                  :src="authedReviewUrl(item.content_url)"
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

      <!-- Sticky Feedback / Verdict Bar -->
      <footer class="sr-footer">
        <div class="sr-picks-summary">
          <span class="sr-picks-label">
            {{ selectedIds.length ? `Selected (${selectedIds.length}):` : 'No picks checked yet' }}
          </span>
          <span v-for="pid in selectedIds" :key="pid" class="sr-pick-chip">
            ★ {{ itemLabel(pid) }}
            <button class="sr-chip-x" @click="togglePick(pid)" aria-label="Remove pick">×</button>
          </span>
        </div>

        <div class="sr-controls">
          <input
            v-model="noteText"
            type="text"
            class="sr-note-input"
            placeholder="Optional note for Castor (e.g. 'MiniMax Take 2 hits the chills — roll video!')"
            @keydown.enter.prevent="submitVerdict('approved')"
          />
          <div class="sr-verdict-btns">
            <button
              class="btn sr-btn-approve"
              :disabled="submitting"
              @click="submitVerdict('approved')"
            >
              ✓ Approve (Go)
            </button>
            <button
              class="btn sr-btn-revise"
              :disabled="submitting"
              @click="submitVerdict('revise')"
            >
              ↻ Revise
            </button>
            <button
              class="btn sr-btn-reject"
              :disabled="submitting"
              @click="submitVerdict('rejected')"
            >
              ✕ No-Go
            </button>
          </div>
        </div>
      </footer>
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
          <button class="btn btn-sm btn-ghost" @click="lightboxItem = null">✕ Close</button>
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

const props = defineProps({
  initialReviewId: { type: String, default: '' },
})
const emit = defineEmits(['pending-count'])

const reviews = ref([])
const activeId = ref('')
const activeGroup = ref('__all__')
const selectedIds = ref([])
const noteText = ref('')
const submitting = ref(false)
const sseConnected = ref(false)
const playingItemId = ref('')
const loopVideo = ref(true)
const lightboxItem = ref(null)
const chimeEnabled = ref(localStorage.getItem('imaginarium_screening_chime') !== 'off')
const abMode = ref(false)
const abIdA = ref('')
const abIdB = ref('')
const abPlaying = ref(false)
const abAudioSource = ref('a')
const abTime = ref(0)
const abDuration = ref(0)
const abVideoA = ref(null)
const abVideoB = ref(null)

let eventSource = null
let activeMediaEl = null
let knownIds = new Set()
let pollFallbackTimer = null

const active = computed(() => reviews.value.find((r) => r.review_id === activeId.value) || null)
const pendingCount = computed(() => reviews.value.filter((r) => r.status === 'pending').length)

watch(pendingCount, (n) => emit('pending-count', n), { immediate: true })

const hasVideo = computed(() =>
  Boolean(active.value?.items?.some((it) => it.kind === 'video'))
)
const videoItems = computed(() =>
  (active.value?.items || []).filter((it) => it.kind === 'video' && it.content_url)
)
const abItemA = computed(() => videoItems.value.find((it) => it.id === abIdA.value) || videoItems.value[0] || null)
const abItemB = computed(() => videoItems.value.find((it) => it.id === abIdB.value) || videoItems.value[1] || videoItems.value[0] || null)

function formatMmss(sec) {
  const s = Math.max(0, Math.floor(sec || 0))
  const m = Math.floor(s / 60)
  const r = s % 60
  return `${m}:${String(r).padStart(2, '0')}`
}

function toggleAbMode() {
  stopAllMedia()
  abMode.value = !abMode.value
  abPlaying.value = false
  if (abMode.value && videoItems.value.length >= 2) {
    abIdA.value = videoItems.value[0].id
    abIdB.value = videoItems.value[1].id
    abTime.value = 0
    abDuration.value = 0
  }
}

function resetAbSync() {
  abPlaying.value = false
  abTime.value = 0
  for (const el of [abVideoA.value, abVideoB.value]) {
    if (el) {
      try {
        el.pause()
        el.currentTime = 0
      } catch {
        /* ignore */
      }
    }
  }
}

function onAbMeta() {
  const dA = abVideoA.value?.duration || 0
  const dB = abVideoB.value?.duration || 0
  abDuration.value = Math.max(Number.isFinite(dA) ? dA : 0, Number.isFinite(dB) ? dB : 0)
}

function onAbTimeUpdate() {
  const a = abVideoA.value
  const b = abVideoB.value
  if (!a) return
  abTime.value = a.currentTime || 0
  if (b && abPlaying.value && Math.abs((b.currentTime || 0) - a.currentTime) > 0.14) {
    try {
      b.currentTime = a.currentTime
    } catch {
      /* ignore */
    }
  }
}

function toggleAbPlay() {
  const a = abVideoA.value
  const b = abVideoB.value
  if (!a || !b) return
  if (abPlaying.value) {
    a.pause()
    b.pause()
    abPlaying.value = false
  } else {
    try {
      b.currentTime = a.currentTime
    } catch {
      /* ignore */
    }
    a.muted = abAudioSource.value !== 'a'
    b.muted = abAudioSource.value !== 'b'
    Promise.all([a.play().catch(() => {}), b.play().catch(() => {})]).then(() => {
      abPlaying.value = !a.paused
    })
  }
}

function seekAb(sec) {
  abTime.value = sec
  for (const el of [abVideoA.value, abVideoB.value]) {
    if (el) {
      try {
        el.currentTime = sec
      } catch {
        /* ignore */
      }
    }
  }
}

function setAbAudio(which) {
  abAudioSource.value = which
  if (abVideoA.value) abVideoA.value.muted = which !== 'a'
  if (abVideoB.value) abVideoB.value.muted = which !== 'b'
}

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

function statusLabel(s) {
  const m = {
    pending: 'Pending',
    approved: 'Approved',
    revise: 'Revise',
    rejected: 'No-Go',
  }
  return m[s] || s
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
  if (selectedIds.value.includes(id)) {
    selectedIds.value = selectedIds.value.filter((x) => x !== id)
  } else if (active.value.allow_multi_select) {
    selectedIds.value = [...selectedIds.value, id]
  } else {
    selectedIds.value = [id]
  }
}

function selectReview(id) {
  stopAllMedia()
  abMode.value = false
  abPlaying.value = false
  activeId.value = id
  activeGroup.value = '__all__'
  const rec = reviews.value.find((r) => r.review_id === id)
  selectedIds.value = rec?.decision?.selected_ids ? [...rec.decision.selected_ids] : []
  noteText.value = rec?.decision?.note || ''
  if (id) {
    try {
      window.history.replaceState(null, '', `#/screening/${id}`)
    } catch {
      /* ignore */
    }
  }
}

function onMediaPlay(ev, itemId) {
  const el = ev.target
  if (activeMediaEl && activeMediaEl !== el) {
    try {
      activeMediaEl.pause()
    } catch {
      /* ignore */
    }
  }
  activeMediaEl = el
  playingItemId.value = itemId
}

function onMediaPause(itemId) {
  if (playingItemId.value === itemId) {
    playingItemId.value = ''
  }
}

function stopAllMedia() {
  if (activeMediaEl) {
    try {
      activeMediaEl.pause()
    } catch {
      /* ignore */
    }
    activeMediaEl = null
  }
  for (const el of [abVideoA.value, abVideoB.value]) {
    if (el) {
      try {
        el.pause()
      } catch {
        /* ignore */
      }
    }
  }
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
    const ctx = new AudioCtx()
    const now = ctx.currentTime
    ;[880, 1318.5].forEach((freq, i) => {
      const osc = ctx.createOscillator()
      const gain = ctx.createGain()
      osc.type = 'sine'
      osc.frequency.setValueAtTime(freq, now + i * 0.11)
      gain.gain.setValueAtTime(0.001, now + i * 0.11)
      gain.gain.exponentialRampToValueAtTime(0.11, now + i * 0.11 + 0.02)
      gain.gain.exponentialRampToValueAtTime(0.0001, now + i * 0.11 + 0.48)
      osc.connect(gain)
      gain.connect(ctx.destination)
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
      if (!active.value || active.value.status !== 'pending') {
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
      if (cur && cur.decision && !submitting.value) {
        selectedIds.value = [...(cur.decision.selected_ids || [])]
        noteText.value = cur.decision.note || ''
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
      note: noteText.value.trim() || null,
    })
    const updated = res?.review
    if (updated) {
      reviews.value = reviews.value.map((r) =>
        r.review_id === updated.review_id ? updated : r
      )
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
    try { eventSource.close() } catch { /* ignore */ }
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
  // Gentle fallback poll every 15s in case a proxy drops SSE
  pollFallbackTimer = setInterval(() => {
    if (!sseConnected.value) refresh(true)
  }, 15000)
})

onUnmounted(() => {
  stopAllMedia()
  if (eventSource) {
    try { eventSource.close() } catch { /* ignore */ }
  }
  if (pollFallbackTimer) clearInterval(pollFallbackTimer)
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

.sr-ab-btn.active {
  background: var(--gold-soft);
  color: var(--gold);
  border: 1px solid var(--gold-dim);
}
.sr-ab-stage {
  background: rgba(13, 18, 28, 0.88);
  border: 1px solid var(--gold-dim);
  border-radius: var(--radius);
  padding: 0.85rem 1rem;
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
.sr-ab-video {
  cursor: pointer;
}

@media (max-width: 860px) {
  .sr-ab-grid {
    grid-template-columns: 1fr;
  }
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
