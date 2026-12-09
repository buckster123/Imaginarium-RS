<template>
  <div class="settings-grid">
    <!-- Left Column: Session & LAN Tokens -->
    <section class="card">
      <h2>Session &amp; LAN Tokens</h2>
      <p class="muted tip">
        Admin-scoped token required to mint/revoke. Upstream API keys stay strictly on the node.
      </p>

      <div class="field">
        <label>Session token (sessionStorage)</label>
        <div class="row">
          <input v-model="tokenDraft" class="grow" type="password" autocomplete="off" />
          <button class="btn btn-sm" @click="saveToken">Save</button>
          <button class="btn btn-sm btn-ghost" @click="clear">Clear</button>
        </div>
      </div>

      <hr />

      <h3>Mint LAN token</h3>
      <div class="grid-2">
        <div class="field">
          <label>Label</label>
          <input v-model="label" placeholder="hermes-edge" />
        </div>
        <div class="field">
          <label>Scope</label>
          <select v-model="scope">
            <option value="read">read</option>
            <option value="write">write</option>
            <option value="admin">admin</option>
          </select>
        </div>
      </div>
      <button class="btn btn-primary btn-sm" :disabled="busy" @click="mint">Create Token</button>
      <p v-if="minted" class="ok mono" style="margin-top: 0.6rem; word-break: break-all">
        Copy now (shown once): {{ minted.token }}
      </p>

      <hr />

      <div class="sec-head">
        <h3>Minted tokens</h3>
        <button class="btn btn-sm" @click="loadTokens">↻ Refresh</button>
      </div>
      <ul v-if="tokens.length">
        <li v-for="t in tokens" :key="t.id" class="tok">
          <span class="mono">{{ t.id }}</span>
          <span class="badge">{{ t.scope }}</span>
          <span class="grow">{{ t.label }}</span>
          <button class="btn btn-sm btn-ghost" @click="revoke(t.id)">Revoke</button>
        </li>
      </ul>
      <p v-else class="muted tip">No minted tokens (or insufficient scope).</p>
      <p v-if="error" class="err">{{ error }}</p>
    </section>

    <!-- Right Column: Providers & Model Catalog -->
    <section class="card">
      <div class="sec-head">
        <h2>Providers &amp; Model Catalog</h2>
        <button class="btn btn-sm" @click="loadModels">↻ Refresh</button>
      </div>

      <div class="prov-grid" v-if="providers.length">
        <div v-for="p in providers" :key="p.id" class="prov-card">
          <div class="prov-top">
            <strong>{{
              p.id === 'xai'
                ? 'xAI Grok Imagine'
                : p.id === 'google'
                  ? 'Google Gemini Interactions'
                  : p.id === 'fal'
                    ? 'fal.ai (MiniMax H3 Max / Lip-Sync)'
                    : p.id === 'minimax_omni'
                      ? 'MiniMax H3 Self-Hosted (vLLM-Omni)'
                      : p.id === 'local'
                        ? 'Local TTS Sidecar'
                        : p.id
            }}</strong>
            <span class="badge" :class="p.configured ? 'done' : 'fail'">
              {{ p.configured ? 'Configured' : 'Missing Key' }}
            </span>
          </div>
          <div class="muted mono" style="font-size: 0.76rem">{{ p.env_hint || '—' }}</div>
        </div>
        <div v-if="blenderStatus" class="prov-card">
          <div class="prov-top">
            <strong>Local Blender 3D</strong>
            <span class="badge" :class="blenderStatus.ready ? 'done' : 'fail'">
              {{ blenderStatus.ready ? `v${blenderStatus.version} · Ready` : 'Optional · Absent' }}
            </span>
          </div>
          <div class="muted mono" style="font-size: 0.76rem">
            {{ blenderStatus.ready ? `${blenderStatus.binary} (${blenderStatus.default_engine})` : 'Install Blender 4.2+/5.2 LTS or set blender.binary' }}
          </div>
        </div>
      </div>

      <div class="cat-wrap" v-if="catalog.length">
        <table>
          <thead>
            <tr>
              <th>Model ID</th>
              <th>Kind</th>
              <th>Provider</th>
              <th>Resolutions</th>
              <th>Unit Cost</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="m in catalog" :key="m.id">
              <td class="mono">{{ m.id }}</td>
              <td><span class="badge">{{ m.kind }}</span></td>
              <td class="muted">{{ m.provider || 'xai' }}</td>
              <td class="mono muted">{{ (m.capabilities?.resolutions || []).join(', ') || '—' }}</td>
              <td class="mono muted">${{ Number(m.approx_usd_unit || 0).toFixed(3) }}/{{ m.unit }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>
  </div>
</template>

<script setup>
import { ref, computed, onMounted } from 'vue'
import { api, getToken, setToken, clearToken } from '../api'
import { toastOk } from '../toast'

const tokenDraft = ref(getToken())
const label = ref('studio')
const scope = ref('write')
const tokens = ref([])
const minted = ref(null)
const modelsData = ref(null)
const error = ref('')
const busy = ref(false)

const providers = computed(() => modelsData.value?.providers || [])
const blenderStatus = computed(() => modelsData.value?.blender || null)
const catalog = computed(() => modelsData.value?.models || [])

function saveToken() {
  setToken(tokenDraft.value.trim())
  toastOk('Session token updated')
}
function clear() {
  clearToken()
  tokenDraft.value = ''
  toastOk('Session token cleared')
}

async function loadTokens() {
  error.value = ''
  try {
    const data = await api.tokensList()
    tokens.value = data.tokens || data || []
  } catch (e) {
    error.value = e.message
  }
}

async function mint() {
  busy.value = true
  error.value = ''
  minted.value = null
  try {
    minted.value = await api.tokenCreate({ label: label.value, scope: scope.value })
    await loadTokens()
  } catch (e) {
    error.value = e.message
  } finally {
    busy.value = false
  }
}

async function revoke(id) {
  error.value = ''
  try {
    await api.tokenRevoke(id)
    await loadTokens()
  } catch (e) {
    error.value = e.message
  }
}

async function loadModels() {
  try {
    modelsData.value = await api.models()
  } catch (e) {
    error.value = e.message
  }
}

onMounted(() => {
  loadTokens().catch(() => {})
  loadModels().catch(() => {})
})
</script>

<style scoped>
.settings-grid {
  display: grid;
  grid-template-columns: 1fr 1.25fr;
  gap: 1rem;
  align-items: start;
}
@media (max-width: 960px) {
  .settings-grid {
    grid-template-columns: 1fr;
  }
}
h2, h3 { margin: 0 0 0.55rem; font-size: 1rem; }
.tip { margin: 0 0 0.85rem; font-size: 0.82rem; }
hr { border: none; border-top: 1px solid var(--border); margin: 1.1rem 0; }
.grow { flex: 1; min-width: 0; }
.sec-head { display: flex; justify-content: space-between; align-items: center; margin-bottom: 0.65rem; }
.sec-head h2, .sec-head h3 { margin: 0; }
.tok {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
  align-items: center;
  padding: 0.45rem 0;
  border-bottom: 1px solid var(--border);
  list-style: none;
  font-size: 0.84rem;
}
ul { padding: 0; margin: 0.5rem 0; }
.prov-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(210px, 1fr));
  gap: 0.65rem;
  margin-bottom: 1rem;
}
.prov-card {
  border: 1px solid var(--border);
  background: var(--bg-input);
  border-radius: 10px;
  padding: 0.7rem 0.8rem;
}
.prov-top {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 0.5rem;
  margin-bottom: 0.3rem;
  font-size: 0.86rem;
}
.cat-wrap {
  overflow-x: auto;
}
table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.82rem;
}
th, td {
  text-align: left;
  padding: 0.45rem 0.5rem;
  border-bottom: 1px solid var(--border);
}
th {
  color: var(--muted);
  font-size: 0.72rem;
  text-transform: uppercase;
  letter-spacing: 0.05em;
}
</style>
