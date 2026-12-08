<template>
  <section class="card">
    <div class="head">
      <h2>Library</h2>
      <button class="btn" @click="load">Refresh jobs</button>
    </div>
    <p class="muted">
      Assets live on the fat node disk. Preview uses
      <span class="mono">/v1/library/{job_id}/content</span>.
    </p>
    <p v-if="error" class="err">{{ error }}</p>
    <div class="grid">
      <button
        v-for="j in items"
        :key="j.job_id"
        class="tile"
        @click="select(j)"
      >
        <div class="mono">{{ short(j.job_id) }}</div>
        <div class="muted">{{ j.mode }} · {{ j.status }}</div>
      </button>
    </div>
    <div v-if="selected" class="preview">
      <h3 class="mono">{{ selected.job_id }}</h3>
      <p class="muted mono" v-if="selected.model">{{ selected.model }} · {{ selected.mode }}</p>
      <video v-if="looksVideo(selected)" class="thumb" controls :src="src(selected)" />
      <div v-else-if="selectedAssets.length > 1" class="asset-grid">
        <div v-for="(a, i) in selectedAssets" :key="i" class="asset-item">
          <div class="asset-cap mono muted">
            #{{ i }} · {{ assetExt(a).toUpperCase() }}
          </div>
          <img class="thumb alpha-bg" :src="src(selected, i)" :alt="'asset ' + i" />
          <div class="asset-links">
            <a class="btn" :href="src(selected, i)" target="_blank" rel="noopener">Open</a>
            <button class="btn" type="button" @click="chainAsset('image-edit', i)">→ Edit</button>
            <button class="btn" type="button" @click="chainAsset('i2v', i)">→ I2V</button>
          </div>
        </div>
      </div>
      <img v-else class="thumb alpha-bg" :src="src(selected)" alt="" @error="imgErr = true" />
      <p v-if="imgErr" class="muted">No previewable asset for this job (or still pending).</p>
      <ChainBar :result="selected" @chain="emitChain" @to-jobs="emitJobs" />
    </div>
  </section>
</template>

<script setup>
import { ref, computed, onMounted } from 'vue'
import { api, authedContentUrl } from '../api'
import ChainBar from './ChainBar.vue'

const items = ref([])
const selected = ref(null)
const error = ref('')
const imgErr = ref(false)

const selectedAssets = computed(() => selected.value?.assets || [])

function short(id) {
  return id?.length > 14 ? id.slice(0, 12) + '…' : id
}
function src(j, index = 0) {
  return authedContentUrl(j.job_id, index)
}
function assetExt(a) {
  const p = String(a?.local_path || a?.url || '')
  const m = p.match(/\.([a-z0-9]+)$/i)
  return m ? m[1] : 'png'
}
function looksVideo(j) {
  const m = String(j.mode || '').toLowerCase()
  return m.includes('video') || m.includes('t2v') || m.includes('i2v') || m.includes('extend') || m === 'craft'
}
async function select(j) {
  imgErr.value = false
  selected.value = j
  try {
    const full = await api.job(j.job_id)
    if (full?.job_id === j.job_id) selected.value = full
  } catch {
    /* keep summary row */
  }
}
function chainAsset(action, assetIndex) {
  if (!selected.value) return
  window.dispatchEvent(
    new CustomEvent('imaginarium-chain', {
      detail: { action, result: selected.value, assetIndex },
    })
  )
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
    const data = await api.jobs(50)
    items.value = Array.isArray(data) ? data : data.jobs || []
  } catch (e) {
    error.value = e.message
  }
}

onMounted(load)
</script>

<style scoped>
.head { display: flex; justify-content: space-between; align-items: center; }
h2 { margin: 0; }
.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(160px, 1fr));
  gap: 0.6rem;
  margin: 1rem 0;
}
.tile {
  text-align: left;
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 10px;
  padding: 0.75rem;
  cursor: pointer;
  color: inherit;
}
.tile:hover { border-color: var(--gold-dim); }
.preview { margin-top: 1rem; }
.asset-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
  gap: 0.75rem;
  margin: 0.75rem 0;
}
.asset-item {
  border: 1px solid var(--border);
  border-radius: 10px;
  padding: 0.5rem;
  background: var(--bg);
}
.asset-cap { font-size: 0.78rem; margin-bottom: 0.35rem; }
.asset-links { display: flex; flex-wrap: wrap; gap: 0.35rem; margin-top: 0.45rem; }
.asset-links .btn { padding: 0.3rem 0.55rem; font-size: 0.8rem; }
</style>
