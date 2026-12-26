<template>
  <div class="jobs-shell">
    <!-- Left Table -->
    <div class="jobs-main">
      <div class="jobs-bar">
        <h2>Jobs <span class="muted mono" style="font-size: 0.8rem">({{ items.length }})</span></h2>
        <div class="head-acts">
          <label class="auto muted">
            <input type="checkbox" v-model="autoRefresh" /> auto-poll
          </label>
          <button class="btn btn-sm" :disabled="loading" @click="load">↻ Refresh</button>
        </div>
      </div>

      <p v-if="error" class="err" style="padding: 0.5rem 1rem">{{ error }}</p>

      <div class="table-wrap" v-if="items.length">
        <table>
          <thead>
            <tr>
              <th style="width: 56px"></th>
              <th>Job</th>
              <th>Status</th>
              <th>Mode</th>
              <th>Model</th>
              <th>Prompt</th>
              <th>Created</th>
              <th></th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="j in items"
              :key="j.job_id"
              :class="{ active: detail?.job_id === j.job_id }"
              @click="open(j)"
            >
              <td>
                <img
                  :src="thumbSrc(j.job_id)"
                  class="row-thumb alpha-bg"
                  loading="lazy"
                  alt=""
                  @error="(e) => (e.target.style.opacity = '0.1')"
                />
              </td>
              <td class="mono">{{ short(j.job_id) }}</td>
              <td>
                <span class="badge" :class="badgeClass(j.status, j.ok)">{{ j.ok === false && j.status === 'done' ? 'failed' : j.status }}</span>
              </td>
              <td>{{ j.mode }}</td>
              <td class="mono">{{ j.model }}</td>
              <td class="prompt-col muted">{{ j.prompt || '—' }}</td>
              <td class="muted mono" style="font-size: 0.76rem">{{ shortTime(j.created_at) }}</td>
              <td class="acts" @click.stop>
                <button
                  v-if="isPending(j.status)"
                  class="btn btn-sm"
                  :disabled="waiting === j.job_id"
                  @click="wait(j)"
                >
                  Wait
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <p v-else-if="!loading" class="muted empty">
        No jobs yet — generate something in Image or Video Studio.
      </p>
    </div>

    <!-- Right Inspector -->
    <aside class="inspector" v-if="detail">
      <div class="stage-bar">
        <div class="row" style="align-items: center; gap: 0.45rem">
          <span class="badge" :class="badgeClass(detail.status, detail.ok)">{{ detail.ok === false && detail.status === 'done' ? 'failed' : detail.status }}</span>
          <span class="mono muted">{{ short(detail.job_id) }}</span>
        </div>
        <button class="btn btn-sm btn-ghost" @click="detail = null" title="Close inspector (Esc)">×</button>
      </div>

      <div class="insp-body">
        <div v-if="Array.isArray(detail.assets) && detail.assets.length > 1" class="seg" style="margin-bottom: 0.6rem">
          <button
            v-for="(a, idx) in detail.assets"
            :key="a.id || idx"
            class="seg-btn"
            :class="{ active: selectedAssetIdx === idx }"
            @click="selectedAssetIdx = idx"
          >
            #{{ idx }}
          </button>
        </div>
        <div v-if="mediaUrl" class="media">
          <audio v-if="isAudio" :key="mediaUrl" style="width: 100%; margin-bottom: 0.75rem" controls :src="mediaUrl" />
          <video v-else-if="isVideo" :key="mediaUrl" class="insp-media" controls :src="mediaUrl" />
          <img v-else class="insp-media alpha-bg" :src="mediaUrl" alt="asset" />
        </div>

        <p v-if="detail.error" class="err">{{ detail.error }}</p>
        <p v-if="detail.prompt" class="prompt-full">{{ detail.prompt }}</p>

        <details class="json-box">
          <summary class="muted">Raw job JSON</summary>
          <pre class="mono">{{ pretty(detail) }}</pre>
        </details>
      </div>

      <ChainBar
        v-if="detail.job_id"
        :result="detail"
        @chain="(p) => windowDispatchChain(p)"
        @to-jobs="() => {}"
      />
    </aside>
  </div>
</template>

<script setup>
import { ref, watch, onMounted, onUnmounted, computed } from 'vue'
import { api, authedContentUrl, authedThumbUrl } from '../api'
import { toastOk, toastErr } from '../toast'
import ChainBar from './ChainBar.vue'

const props = defineProps({ flash: Object })
const emit = defineEmits(['select'])

const items = ref([])
const loading = ref(false)
const error = ref('')
const detail = ref(null)
const selectedAssetIdx = ref(0)
const waiting = ref('')
const autoRefresh = ref(true)
let timer = null

const activeAsset = computed(() => {
  const list = Array.isArray(detail.value?.assets) ? detail.value.assets : []
  return list[selectedAssetIdx.value] || list[0] || null
})

const mediaUrl = computed(() => {
  if (!detail.value?.job_id) return ''
  return authedContentUrl(detail.value.job_id, selectedAssetIdx.value)
})
const isAudio = computed(() => {
  const a = activeAsset.value
  const p = a?.local_path || a?.url || ''
  return (
    /\.(wav|mp3|ogg|flac)$/i.test(p) ||
    a?.kind === 'audio' ||
    String(detail.value?.mode || '').includes('speech')
  )
})
const isVideo = computed(() => {
  const a = activeAsset.value
  const p = a?.local_path || a?.url || ''
  return (
    /\.mp4|\.webm/i.test(p) ||
    a?.kind === 'video' ||
    String(detail.value?.mode || '').includes('video')
  )
})

watch(
  () => props.flash,
  (j) => {
    if (j) {
      load()
      selectedAssetIdx.value = 0
      detail.value = j
    }
  }
)

watch(autoRefresh, (v) => {
  clearInterval(timer)
  if (v)
    timer = setInterval(() => {
      if (items.value.some((j) => isPending(j.status))) load({ quiet: true })
    }, 4000)
})

function thumbSrc(id) {
  return authedThumbUrl(id)
}
function short(id) {
  return id?.length > 12 ? id.slice(0, 10) + '…' : id
}
function shortTime(ts) {
  if (!ts) return ''
  return String(ts).replace('T', ' ').slice(0, 19)
}
function pretty(o) {
  return JSON.stringify(o, null, 2)
}
function badgeClass(s, ok = true) {
  if (ok === false || s === 'failed' || s === 'error' || s === 'cancelled' || s === 'expired') return 'fail'
  if (s === 'completed' || s === 'done') return 'done'
  return 'run'
}
function isPending(s) {
  return ['pending', 'submitted', 'processing', 'running', 'in_progress'].includes(
    String(s || '').toLowerCase()
  )
}

function windowDispatchChain(p) {
  window.dispatchEvent(new CustomEvent('imaginarium-chain', { detail: p }))
}

async function load(opts = {}) {
  if (!opts.quiet) loading.value = true
  error.value = ''
  try {
    const data = await api.jobs(60)
    items.value = Array.isArray(data) ? data : data.jobs || []
  } catch (e) {
    if (!opts.quiet) {
      error.value = e.message
      toastErr(e.message)
    }
  } finally {
    loading.value = false
  }
}

async function open(j) {
  try {
    selectedAssetIdx.value = 0
    detail.value = await api.job(j.job_id)
    emit('select', detail.value)
  } catch (e) {
    error.value = e.message
    toastErr(e.message)
  }
}

async function wait(j) {
  waiting.value = j.job_id
  error.value = ''
  try {
    detail.value = await api.jobWait(j.job_id)
    toastOk(`Job ${detail.value.status}`)
    await load()
  } catch (e) {
    error.value = e.message
    toastErr(e.message)
  } finally {
    waiting.value = ''
  }
}

function onKeydown(ev) {
  if (ev.key === 'Escape' && detail.value) {
    detail.value = null
  }
}

onMounted(() => {
  load()
  window.addEventListener('keydown', onKeydown)
  timer = setInterval(() => {
    if (autoRefresh.value && items.value.some((j) => isPending(j.status))) load({ quiet: true })
  }, 4000)
})
onUnmounted(() => {
  clearInterval(timer)
  window.removeEventListener('keydown', onKeydown)
})
</script>

<style scoped>
.jobs-shell {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  height: calc(100vh - var(--topbar-h));
  overflow: hidden;
}
@media (max-width: 1024px) {
  .jobs-shell {
    grid-template-columns: 1fr;
    height: auto;
    overflow: visible;
  }
}
.jobs-main {
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
}
.jobs-bar {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 0.65rem 1rem;
  border-bottom: 1px solid var(--border);
  background: rgba(16, 21, 31, 0.72);
}
.jobs-bar h2 {
  margin: 0;
  font-size: 1rem;
}
.head-acts {
  display: flex;
  gap: 0.65rem;
  align-items: center;
}
.auto {
  display: flex;
  gap: 0.35rem;
  align-items: center;
  font-size: 0.82rem;
}
.table-wrap {
  flex: 1;
  overflow: auto;
}
table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.84rem;
}
th,
td {
  text-align: left;
  padding: 0.45rem 0.65rem;
  border-bottom: 1px solid var(--border);
  vertical-align: middle;
}
th {
  position: sticky;
  top: 0;
  background: var(--surface);
  color: var(--muted);
  font-weight: 600;
  font-size: 0.72rem;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  z-index: 2;
}
tbody tr {
  cursor: pointer;
  transition: background 0.12s;
}
tbody tr:hover {
  background: rgba(255, 255, 255, 0.03);
}
tbody tr.active {
  background: rgba(224, 178, 81, 0.08);
}
.row-thumb {
  width: 44px;
  height: 32px;
  border-radius: 5px;
  object-fit: cover;
  display: block;
  border: 1px solid var(--border);
}
.prompt-col {
  max-width: 280px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.acts {
  white-space: nowrap;
}
.empty {
  padding: 2.5rem;
  text-align: center;
}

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
.insp-body {
  flex: 1;
  overflow-y: auto;
  padding: 0.9rem;
}
.insp-media {
  width: 100%;
  max-height: 340px;
  object-fit: contain;
  border-radius: 10px;
  border: 1px solid var(--border);
  margin-bottom: 0.75rem;
}
.prompt-full {
  font-size: 0.85rem;
  background: var(--bg-input);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 0.65rem 0.75rem;
  margin: 0 0 0.75rem;
}
.json-box summary {
  cursor: pointer;
  font-size: 0.8rem;
  margin-bottom: 0.45rem;
}
pre {
  max-height: 260px;
  overflow: auto;
  background: var(--bg-input);
  border: 1px solid var(--border);
  padding: 0.7rem;
  border-radius: 8px;
  font-size: 0.74rem;
}
</style>
