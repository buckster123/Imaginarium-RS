<template>
  <div class="shell">
    <VisualStageView
      v-if="authed && vjStageProjectId"
      :project-id="vjStageProjectId"
      @exit="exitVjStage"
    />
    <header v-if="!(authed && vjStageProjectId)" class="top">
      <div class="brand">
        <span class="mark" aria-hidden="true">◆</span>
        <div class="brand-text">
          <h1>Imaginarium</h1>
          <span class="studio-pill">Studio+</span>
        </div>
      </div>

      <nav v-if="authed" class="seg nav-seg" aria-label="Primary studio navigation">
        <button
          v-for="t in tabs"
          :key="t.id"
          class="seg-btn"
          :class="{ active: tab === t.id }"
          @click="tab = t.id"
        >
          <span class="nav-ico" aria-hidden="true">{{ t.icon }}</span>
          {{ t.label }}
          <span v-if="t.id === 'screening' && pendingReviews > 0" class="nav-badge">{{ pendingReviews }}</span>
        </button>
      </nav>
      <div v-else-if="screeningOnly" class="seg nav-seg">
        <span class="seg-btn active">
          <span class="nav-ico" aria-hidden="true">🎬</span>
          LAN Screening Room
          <span v-if="pendingReviews > 0" class="nav-badge">{{ pendingReviews }}</span>
        </span>
      </div>

      <div class="top-right" v-if="authed">
        <span v-if="globalBusy" class="badge run pulse">● {{ busyLabel || 'working…' }}</span>
        <div class="providers" v-if="providers.length" title="Configured upstream providers on this node">
          <span
            v-for="p in providers"
            :key="p.id"
            class="badge"
            :class="p.configured ? 'done' : ''"
          >
            <span class="dot" :class="{ on: p.configured }"></span>
            {{ providerLabel(p.id) }}
          </span>
        </div>
        <span class="badge mono hide-sm" title="Node health">{{ healthLabel }}</span>
        <button class="btn btn-sm btn-ghost" @click="logout" title="Clear session token">Lock</button>
      </div>
      <div class="top-right" v-else-if="screeningOnly">
        <span class="badge done hide-sm">Local LAN · View &amp; Feedback</span>
        <span class="badge mono hide-sm" title="Node health">{{ healthLabel }}</span>
        <button class="btn btn-sm btn-ghost" @click="showUnlockGate = true">Full Studio</button>
      </div>
    </header>

    <main class="main" :class="{ padded: isPaddedTab }">
      <TokenGate v-if="(!authed && !screeningOnly) || showUnlockGate" @unlocked="onUnlock" />
      <ScreeningRoom
        v-else-if="screeningOnly"
        :initial-review-id="initialReviewId"
        @pending-count="pendingReviews = $event"
      />
      <template v-else>
        <ImageStudio
          v-show="tab === 'image'"
          ref="imageRef"
          :chain-payload="imageChain"
          @done="onJob"
          @busy="onBusy"
          @chain-consumed="imageChain = null"
        />
        <VideoStudio
          v-show="tab === 'video'"
          ref="videoRef"
          :chain-payload="videoChain"
          @done="onJob"
          @busy="onBusy"
          @chain-consumed="videoChain = null"
        />
        <VoiceStudio
          v-show="tab === 'voice'"
          @done="onJob"
          @busy="onBusy"
        />
        <AudioStudio
          v-show="tab === 'audio'"
          @done="onJob"
          @busy="onBusy"
        />
        <ForgeShell
          v-if="tab === 'forge'"
          :initial-project-id="initialForgeProjectId"
          @busy="onBusy"
        />
        <VisualForgeShell
          v-else-if="tab === 'vj'"
          :initial-project-id="initialVisualProjectId"
        />
        <CraftShell
          v-show="tab === 'craft'"
          :chain-payload="craftChain"
          @done="onJob"
          @busy="onBusy"
          @chain="handleChain"
          @chain-consumed="craftChain = null"
        />
        <ScreeningRoom
          v-if="tab === 'screening'"
          :initial-review-id="initialReviewId"
          @pending-count="pendingReviews = $event"
        />
        <LibraryView v-else-if="tab === 'library'" />
        <JobBoard v-else-if="tab === 'jobs'" :flash="flashJob" @select="selectedJob = $event" />
        <SettingsView v-else-if="tab === 'settings'" />
      </template>
    </main>

    <ToastHost />
  </div>
</template>

<script setup>
import { ref, computed, onMounted, onUnmounted } from 'vue'
import { api, clearToken, getToken, setToken } from './api'
import { toastOk, toastErr } from './toast'
import TokenGate from './components/TokenGate.vue'
import ImageStudio from './components/ImageStudio.vue'
import VideoStudio from './components/VideoStudio.vue'
import VoiceStudio from './components/VoiceStudio.vue'
import AudioStudio from './components/AudioStudio.vue'
import ForgeShell from './components/ForgeShell.vue'
import VisualForgeShell from './components/VisualForgeShell.vue'
import VisualStageView from './components/VisualStageView.vue'
import CraftShell from './components/CraftShell.vue'
import ScreeningRoom from './components/ScreeningRoom.vue'
import JobBoard from './components/JobBoard.vue'
import LibraryView from './components/LibraryView.vue'
import SettingsView from './components/SettingsView.vue'
import ToastHost from './components/ToastHost.vue'

const tabs = [
  { id: 'image', label: 'Image', icon: '✦' },
  { id: 'video', label: 'Video', icon: '▶' },
  { id: 'voice', label: 'Voice', icon: '🎙' },
  { id: 'audio', label: 'Audio', icon: '🎵' },
  { id: 'forge', label: 'Audio Forge', icon: '🎛' },
  { id: 'vj', label: 'Visual Forge', icon: '✨' },
  { id: 'craft', label: 'Craft', icon: '✎' },
  { id: 'screening', label: 'Screening', icon: '🎬' },
  { id: 'library', label: 'Library', icon: '⊞' },
  { id: 'jobs', label: 'Jobs', icon: '≡' },
  { id: 'settings', label: 'Settings', icon: '⚙' },
]

const authed = ref(false)
const screeningOnly = ref(false)
const showUnlockGate = ref(false)
const pendingReviews = ref(0)
const initialReviewId = ref('')
const initialForgeProjectId = ref('')
const initialVisualProjectId = ref('')
const vjStageProjectId = ref('')
const tab = ref('image')
const healthLabel = ref('…')
const providers = ref([])
const flashJob = ref(null)
const selectedJob = ref(null)
const globalBusy = ref(false)
const busyLabel = ref('')
const imageChain = ref(null)
const videoChain = ref(null)
const craftChain = ref(null)
const imageRef = ref(null)
const videoRef = ref(null)

const isPaddedTab = computed(
  () => ((!authed.value && !screeningOnly.value) || showUnlockGate.value) || tab.value === 'settings'
)

function providerLabel(id) {
  const map = {
    xai: 'xAI',
    google: 'Google',
    fal: 'fal',
    minimax_omni: 'H3',
    minimax_music: 'Music3',
    ace_music_flash: 'ACE Flash',
    acestep: 'ACE',
    stable_audio: 'SA3',
    local: 'Local',
  }
  return map[id] || id
}

async function probe() {
  try {
    const h = await api.health()
    healthLabel.value = `v${h.version || '?'}`
  } catch {
    healthLabel.value = 'offline'
  }
}

async function fetchProviders() {
  try {
    const data = await api.models()
    providers.value = Array.isArray(data?.providers) ? data.providers : []
  } catch {
    providers.value = []
  }
}

async function tryAuth() {
  // Support ?token=<tok> on direct LAN TV Stage links (/?token=...#/vj/stage/<id>)
  const qs = new URLSearchParams(window.location.search)
  const urlTok = qs.get('token')
  if (urlTok) {
    setToken(urlTok)
    qs.delete('token')
    const clean =
      window.location.pathname +
      (qs.toString() ? `?${qs.toString()}` : '') +
      (window.location.hash || '')
    window.history.replaceState({}, '', clean)
  }

  const hash = window.location.hash || ''
  const match = hash.match(/^#\/screening(?:\/([A-Za-z0-9_-]+))?/)
  if (match) {
    tab.value = 'screening'
    if (match[1]) initialReviewId.value = match[1]
  }
  const forgeMatch = hash.match(/^#\/forge(?:\/([A-Za-z0-9_-]+))?/)
  if (forgeMatch) {
    tab.value = 'forge'
    if (forgeMatch[1]) initialForgeProjectId.value = forgeMatch[1]
  }
  const vjStageMatch = hash.match(/^#\/vj\/stage\/([A-Za-z0-9_-]+)/)
  if (vjStageMatch) {
    vjStageProjectId.value = vjStageMatch[1]
    tab.value = 'vj'
  } else {
    const vjMatch = hash.match(/^#\/vj(?:\/([A-Za-z0-9_-]+))?/)
    if (vjMatch) {
      tab.value = 'vj'
      if (vjMatch[1]) initialVisualProjectId.value = vjMatch[1]
    }
  }
  if (!getToken()) {
    try {
      const data = await api.models()
      providers.value = Array.isArray(data?.providers) ? data.providers : []
      authed.value = true
      screeningOnly.value = false
      return
    } catch {
      // Probe LAN-only Screening Room access (strict RFC1918 view + feedback mode)
      try {
        await api.reviews(1)
        screeningOnly.value = true
        authed.value = false
        tab.value = 'screening'
        return
      } catch {
        authed.value = false
        screeningOnly.value = false
        return
      }
    }
  }
  try {
    const data = await api.models()
    providers.value = Array.isArray(data?.providers) ? data.providers : []
    authed.value = true
    screeningOnly.value = false
  } catch (e) {
    if (e.status === 401) {
      clearToken()
      authed.value = false
      toastErr('Token rejected — unlock again')
    } else {
      authed.value = true
    }
  }
}

async function onUnlock() {
  authed.value = true
  screeningOnly.value = false
  showUnlockGate.value = false
  toastOk('Studio unlocked')
  await Promise.all([probe(), fetchProviders()])
}

function logout() {
  clearToken()
  authed.value = false
  vjStageProjectId.value = ''
  providers.value = []
  toastOk('Locked')
}

function onUnauthorized() {
  if (!authed.value) return
  authed.value = false
  vjStageProjectId.value = ''
  providers.value = []
  toastErr('Session locked (401 Unauthorized) — please enter a valid token')
}

function onJob(job) {
  flashJob.value = job
  if (job?.ok === false) {
    toastErr(job.error || `Job failed: ${String(job.job_id || '').slice(0, 12)}…`)
  } else {
    toastOk(`Job ${job.status || 'done'}: ${String(job.job_id || '').slice(0, 12)}…`)
  }
}

function onBusy({ busy, label }) {
  globalBusy.value = !!busy
  busyLabel.value = label || ''
}

function handleChain(payload) {
  const { action, result } = payload
  if (action === 'i2v' || action === 'extend' || action === 'video-edit') {
    videoChain.value = { action, result, ...payload }
    tab.value = 'video'
    toastOk(
      action === 'i2v'
        ? 'Loaded image → Video I2V'
        : action === 'extend'
          ? 'Loaded clip → Extend'
          : 'Loaded clip → AI edit'
    )
  } else if (
    action === 'image-edit' ||
    action === 'image-decompose' ||
    action === 'image-upscale' ||
    action === 'image-continue'
  ) {
    imageChain.value = {
      action,
      result,
      assetIndex: payload.assetIndex,
      maskResult: payload.maskResult,
      hint: payload.hint,
    }
    tab.value = 'image'
    const label =
      action === 'image-decompose'
        ? 'Loaded image → NB3 Decompose layers'
        : action === 'image-upscale'
          ? 'Loaded image → NB3 Upscale'
          : action === 'image-continue'
            ? 'Continuing Nano Banana turn'
            : payload.maskResult
              ? 'Craft + hard binary mask → NB3 AI fill'
              : 'Loaded image → Image AI edit'
    toastOk(label)
  } else if (action === 'craft' || action === 'image-craft') {
    craftChain.value = { action, result, assetIndex: payload.assetIndex }
    tab.value = 'craft'
    toastOk('Loaded image → Image craft')
  } else if (action === 'video-craft' || action === 'craft-video') {
    craftChain.value = { action, result }
    tab.value = 'craft'
    toastOk('Loaded clip → Video craft')
  }
}

function onChainEvent(ev) {
  handleChain(ev.detail)
}
function onToJobsEvent(ev) {
  flashJob.value = ev.detail
  tab.value = 'jobs'
}

function exitVjStage(pid) {
  vjStageProjectId.value = ''
  if (pid) initialVisualProjectId.value = pid
  tab.value = 'vj'
}

function onHashChange() {
  const hash = window.location.hash || ''
  const st = hash.match(/^#\/vj\/stage\/([A-Za-z0-9_-]+)/)
  if (st) {
    vjStageProjectId.value = st[1]
    tab.value = 'vj'
  } else {
    vjStageProjectId.value = ''
    const vj = hash.match(/^#\/vj(?:\/([A-Za-z0-9_-]+))?/)
    if (vj) {
      tab.value = 'vj'
      if (vj[1]) initialVisualProjectId.value = vj[1]
    }
  }
}

onMounted(async () => {
  window.addEventListener('imaginarium-chain', onChainEvent)
  window.addEventListener('imaginarium-to-jobs', onToJobsEvent)
  window.addEventListener('imaginarium-unauthorized', onUnauthorized)
  window.addEventListener('hashchange', onHashChange)
  await probe()
  await tryAuth()
})

onUnmounted(() => {
  window.removeEventListener('imaginarium-chain', onChainEvent)
  window.removeEventListener('imaginarium-to-jobs', onToJobsEvent)
  window.removeEventListener('imaginarium-unauthorized', onUnauthorized)
  window.removeEventListener('hashchange', onHashChange)
})
</script>

<style scoped>
.shell {
  min-height: 100vh;
  width: 100%;
  display: flex;
  flex-direction: column;
}

.top {
  position: sticky;
  top: 0;
  z-index: 500;
  min-height: var(--topbar-h);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
  flex-wrap: wrap;
  padding: 0.45rem 1.15rem;
  background: rgba(11, 15, 22, 0.88);
  backdrop-filter: blur(14px);
  border-bottom: 1px solid var(--border);
}

.brand {
  display: flex;
  gap: 0.55rem;
  align-items: center;
}

.mark {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border-radius: 8px;
  background: linear-gradient(135deg, #e7bd62, #9e6f1e);
  color: #161005;
  font-size: 0.95rem;
  font-weight: 800;
  box-shadow: 0 2px 10px rgba(224, 178, 81, 0.25);
}

.brand-text {
  display: flex;
  align-items: baseline;
  gap: 0.45rem;
}

.brand h1 {
  margin: 0;
  font-size: 1.06rem;
  font-weight: 700;
  letter-spacing: 0.01em;
}

.studio-pill {
  font-size: 0.68rem;
  font-weight: 650;
  text-transform: uppercase;
  letter-spacing: 0.08em;
  color: var(--gold);
  background: var(--gold-soft);
  border: 1px solid rgba(224, 178, 81, 0.28);
  border-radius: 999px;
  padding: 0.06rem 0.42rem;
}

.nav-seg {
  overflow-x: auto;
  max-width: 100%;
}

.nav-ico {
  font-size: 0.8em;
  margin-right: 0.22rem;
  opacity: 0.85;
}
.nav-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 17px;
  height: 17px;
  padding: 0 5px;
  margin-left: 0.32rem;
  border-radius: 999px;
  background: var(--gold);
  color: #161005;
  font-size: 0.7rem;
  font-weight: 800;
}

.top-right {
  display: flex;
  align-items: center;
  gap: 0.45rem;
}

.providers {
  display: flex;
  gap: 0.35rem;
}

.dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--muted);
  opacity: 0.5;
}
.dot.on {
  background: var(--ok);
  opacity: 1;
  box-shadow: 0 0 6px rgba(92, 212, 139, 0.6);
}

.pulse {
  animation: pulse 1.6s ease-in-out infinite;
}
@keyframes pulse {
  0%, 100% { opacity: 1; }
  50% { opacity: 0.65; }
}

.main {
  flex: 1;
  min-height: 0;
  width: 100%;
}
.main.padded {
  padding: 1.25rem;
  max-width: 1440px;
  margin: 0 auto;
}

@media (max-width: 760px) {
  .hide-sm {
    display: none;
  }
}
</style>
