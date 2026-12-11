<template>
  <div class="lib-shell">
    <!-- Left Visual Gallery -->
    <div class="lib-main">
      <div class="lib-bar">
        <div class="seg">
          <button class="seg-btn" :class="{ active: filter === 'all' }" @click="filter = 'all'">
            All ({{ items.length }})
          </button>
          <button class="seg-btn" :class="{ active: filter === 'image' }" @click="filter = 'image'">
            Images
          </button>
          <button class="seg-btn" :class="{ active: filter === 'video' }" @click="filter = 'video'">
            Videos
          </button>
        </div>

        <input
          v-model="query"
          class="search"
          type="search"
          placeholder="Filter by ID, model, or mode…"
        />

        <button class="btn btn-sm" @click="load">↻ Refresh</button>
      </div>

      <p v-if="error" class="err" style="padding: 0 1rem">{{ error }}</p>

      <div class="gallery" v-if="filtered.length">
        <button
          v-for="j in filtered"
          :key="j.job_id"
          class="gal-card"
          :class="{ active: selected?.job_id === j.job_id }"
          type="button"
          @click="select(j)"
        >
          <div class="gal-media alpha-bg">
            <img
              :src="thumbSrc(j.job_id)"
              loading="lazy"
              alt=""
              @error="onThumbErr($event)"
            />
            <span class="gal-kind badge">{{ looksAudio(j) ? 'AUDIO' : looksVideo(j) ? 'VIDEO' : 'IMG' }}</span>
          </div>
          <div class="gal-foot">
            <div class="gal-top">
              <span class="mono">{{ short(j.job_id) }}</span>
              <span class="badge" :class="badgeClass(j.status)">{{ j.status }}</span>
            </div>
            <div class="muted gal-sub">{{ j.model || j.mode }}</div>
          </div>
        </button>
      </div>

      <div v-else class="empty-gal muted">
        No matching library assets.
      </div>
    </div>

    <!-- Right Sticky Inspector -->
    <aside class="inspector" v-if="selected">
      <div class="stage-bar">
        <div class="insp-head">
          <span class="badge" :class="badgeClass(selected.status)">{{ selected.status }}</span>
          <span class="mono muted">{{ short(selected.job_id) }}</span>
        </div>
        <button class="btn btn-sm btn-ghost" @click="selected = null">×</button>
      </div>

      <div class="insp-body">
        <div class="insp-preview">
          <audio
            v-if="looksAudio(selected)"
            style="width: 100%"
            controls
            :src="src(selected, activeIdx)"
          />
          <video v-else-if="looksVideo(selected)" class="insp-media" controls :src="src(selected)" />
          <img
            v-else
            class="insp-media alpha-bg"
            :src="src(selected, activeIdx)"
            alt=""
            @click="lightboxOpen = true"
            @error="imgErr = true"
          />
        </div>

        <p v-if="imgErr" class="muted">No previewable asset for this job (or still pending).</p>

        <!-- Multi-asset layer strip -->
        <div v-if="selectedAssets.length > 1" class="layer-grid">
          <button
            v-for="(a, i) in selectedAssets"
            :key="i"
            class="layer-btn"
            :class="{ active: activeIdx === i }"
            type="button"
            @click="activeIdx = i"
          >
            <img :src="src(selected, i)" class="alpha-bg" alt="" />
            <span class="mono">#{{ i }} · {{ assetExt(a).toUpperCase() }}</span>
          </button>
        </div>

        <div class="meta-list">
          <div class="meta-row">
            <span class="muted">Job ID</span>
            <span class="mono">{{ selected.job_id }}</span>
          </div>
          <div class="meta-row" v-if="selected.model">
            <span class="muted">Model</span>
            <span class="mono">{{ selected.model }}</span>
          </div>
          <div class="meta-row" v-if="selected.mode">
            <span class="muted">Mode</span>
            <span>{{ selected.mode }}</span>
          </div>
          <div class="meta-row" v-if="selected.prompt">
            <span class="muted">Prompt</span>
            <span class="prompt-val">{{ selected.prompt }}</span>
          </div>
        </div>
      </div>

      <ChainBar
        :result="selected"
        :asset-index="activeIdx"
        @chain="emitChain"
        @to-jobs="emitJobs"
      />
    </aside>

    <div
      v-if="lightboxOpen && selected && !looksVideo(selected)"
      class="lightbox"
      @click.self="lightboxOpen = false"
    >
      <img :src="src(selected, activeIdx)" class="alpha-bg" alt="" />
      <div class="lightbox-bar">
        <span class="badge mono">{{ selected.job_id }}</span>
        <button class="btn btn-sm" @click="lightboxOpen = false">Close</button>
      </div>
    </div>
  </div>
</template>

<script setup>
import { ref, computed, onMounted } from 'vue'
import { api, authedContentUrl, authedThumbUrl } from '../api'
import ChainBar from './ChainBar.vue'

const items = ref([])
const selected = ref(null)
const activeIdx = ref(0)
const filter = ref('all')
const query = ref('')
const error = ref('')
const imgErr = ref(false)
const lightboxOpen = ref(false)

const selectedAssets = computed(() => selected.value?.assets || [])

const filtered = computed(() => {
  const q = query.value.trim().toLowerCase()
  return items.value.filter((j) => {
    const vid = looksVideo(j)
    if (filter.value === 'image' && vid) return false
    if (filter.value === 'video' && !vid) return false
    if (!q) return true
    return (
      String(j.job_id || '').toLowerCase().includes(q) ||
      String(j.model || '').toLowerCase().includes(q) ||
      String(j.mode || '').toLowerCase().includes(q) ||
      String(j.prompt || '').toLowerCase().includes(q)
    )
  })
})

function short(id) {
  return id?.length > 14 ? id.slice(0, 12) + '…' : id
}
function src(j, index = 0) {
  return authedContentUrl(j.job_id, index)
}
function thumbSrc(id) {
  return authedThumbUrl(id)
}
function onThumbErr(e) {
  e.target.style.opacity = '0.15'
}
function assetExt(a) {
  const p = String(a?.local_path || a?.url || '')
  const m = p.match(/\.([a-z0-9]+)$/i)
  return m ? m[1] : 'png'
}
function looksAudio(j) {
  const m = String(j.mode || '').toLowerCase()
  const a = j.assets?.[0]
  return (
    m.includes('speech') ||
    m.includes('music') ||
    m.includes('sfx') ||
    a?.kind === 'audio' ||
    /\.(wav|mp3|ogg|flac)$/i.test(a?.local_path || '')
  )
}
function looksVideo(j) {
  const m = String(j.mode || '').toLowerCase()
  return (
    m.includes('video') ||
    m.includes('t2v') ||
    m.includes('i2v') ||
    m.includes('extend') ||
    m === 'craft'
  )
}
function badgeClass(s) {
  if (s === 'completed' || s === 'done') return 'done'
  if (s === 'failed' || s === 'error') return 'fail'
  return 'run'
}

async function select(j) {
  imgErr.value = false
  activeIdx.value = 0
  selected.value = j
  try {
    const full = await api.job(j.job_id)
    if (full?.job_id === j.job_id) selected.value = full
  } catch {
    /* keep summary row */
  }
}

function emitChain(payload) {
  window.dispatchEvent(new CustomEvent('imaginarium-chain', { detail: payload }))
}
function emitJobs(job) {
  window.dispatchEvent(new CustomEvent('imaginarium-to-jobs', { detail: job }))
}

async function load() {
  error.value = ''
  try {
    const data = await api.jobs(80)
    items.value = Array.isArray(data) ? data : data.jobs || []
  } catch (e) {
    error.value = e.message
  }
}

onMounted(load)
</script>

<style scoped>
.lib-shell {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  height: calc(100vh - var(--topbar-h));
  overflow: hidden;
}
@media (max-width: 1024px) {
  .lib-shell {
    grid-template-columns: 1fr;
    height: auto;
    overflow: visible;
  }
}

.lib-main {
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
}
.lib-bar {
  display: flex;
  align-items: center;
  gap: 0.65rem;
  flex-wrap: wrap;
  padding: 0.65rem 1rem;
  border-bottom: 1px solid var(--border);
  background: rgba(16, 21, 31, 0.72);
}
.search {
  flex: 1;
  min-width: 180px;
  max-width: 380px;
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: 8px;
  padding: 0.42rem 0.68rem;
  font-size: 0.84rem;
  outline: none;
}
.search:focus {
  border-color: var(--gold-dim);
}

.gallery {
  flex: 1;
  overflow-y: auto;
  padding: 1rem;
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
  align-content: start;
  gap: 0.8rem;
}
.gal-card {
  display: flex;
  flex-direction: column;
  padding: 0;
  overflow: hidden;
  text-align: left;
  background: var(--bg-panel);
  border: 1px solid var(--border);
  border-radius: 10px;
  color: inherit;
  cursor: pointer;
  transition: border-color 0.14s, transform 0.12s, box-shadow 0.14s;
}
.gal-card:hover {
  border-color: var(--gold-dim);
  transform: translateY(-2px);
  box-shadow: 0 10px 26px rgba(0, 0, 0, 0.35);
}
.gal-card.active {
  border-color: var(--gold);
  box-shadow: 0 0 0 2px rgba(224, 178, 81, 0.25);
}
.gal-media {
  position: relative;
  aspect-ratio: 16 / 10;
  width: 100%;
  overflow: hidden;
}
.gal-media img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}
.gal-kind {
  position: absolute;
  top: 6px;
  left: 6px;
  background: rgba(10, 13, 19, 0.82);
  font-size: 0.66rem;
}
.gal-foot {
  padding: 0.55rem 0.65rem;
}
.gal-top {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 0.35rem;
  font-size: 0.78rem;
}
.gal-sub {
  font-size: 0.76rem;
  margin-top: 0.2rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.empty-gal {
  padding: 3rem;
  text-align: center;
}

/* Right inspector */
.inspector {
  width: 440px;
  display: flex;
  flex-direction: column;
  border-left: 1px solid var(--border);
  background: var(--surface);
  height: 100%;
  min-height: 0;
}
@media (max-width: 1024px) {
  .inspector {
    width: 100%;
    height: auto;
    border-left: none;
    border-top: 1px solid var(--border);
  }
}
.insp-head {
  display: flex;
  align-items: center;
  gap: 0.45rem;
}
.insp-body {
  flex: 1;
  overflow-y: auto;
  padding: 0.9rem;
}
.insp-preview {
  display: flex;
  justify-content: center;
  margin-bottom: 0.85rem;
}
.insp-media {
  width: 100%;
  max-height: 360px;
  object-fit: contain;
  border-radius: 10px;
  border: 1px solid var(--border);
  cursor: zoom-in;
}
.layer-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(92px, 1fr));
  gap: 0.45rem;
  margin-bottom: 0.85rem;
}
.layer-btn {
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
  padding: 0.3rem;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--bg-panel);
  color: inherit;
  font-size: 0.72rem;
  cursor: pointer;
}
.layer-btn.active {
  border-color: var(--gold);
  background: var(--gold-soft);
}
.layer-btn img {
  width: 100%;
  aspect-ratio: 1;
  object-fit: contain;
  border-radius: 5px;
}
.meta-list {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
  font-size: 0.82rem;
}
.meta-row {
  display: flex;
  justify-content: space-between;
  gap: 0.75rem;
  padding-bottom: 0.35rem;
  border-bottom: 1px solid var(--border);
}
.prompt-val {
  text-align: right;
  word-break: break-word;
}
</style>
