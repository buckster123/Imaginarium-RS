<template>
  <div class="hud-layout" v-if="project">
    <!-- Top Row: Live 7-Band Meter Bridge + Master Loudness KPIs -->
    <section class="panel meters-panel">
      <div class="panel-hdr">
        <h3>
          7-Band Spectral Meter Bridge
          <span class="muted mono">({{ state.playing ? 'LIVE Web Audio FFT' : 'MIR Master Snapshot' }})</span>
        </h3>
        <div class="row-gap">
          <button class="btn btn-sm" :disabled="state.busy" @click="forge.analyzeMaster()">
            Run MIR Analyze
          </button>
          <button class="btn btn-sm btn-primary" :disabled="state.busy" @click="forge.renderMaster()">
            Render &amp; Play Master
          </button>
          <button
            class="btn btn-sm"
            :disabled="!masterRef"
            @click="sendToScreeningRoom"
            title="Publish current Master WAV + Inferno Spectrogram into LAN Screening Room"
          >
            🎬 Send to Screening Room
          </button>
        </div>
      </div>

      <div class="hud-top-grid">
        <!-- 7-Band Bar Visualizer -->
        <div class="bands-wrap">
          <div v-for="(val, idx) in displayBands" :key="idx" class="band-col">
            <div class="band-track">
              <div
                class="band-fill"
                :style="{ height: `${Math.round(Math.max(0.03, Math.min(1, val)) * 100)}%` }"
              ></div>
            </div>
            <span class="band-lbl mono">{{ BAND_LABELS[idx] }}</span>
          </div>
        </div>

        <!-- Master Loudness & Spatial KPIs -->
        <div class="kpi-grid" v-if="masterStats">
          <div class="kpi-card">
            <span class="kpi-lbl">Integrated LUFS</span>
            <strong class="kpi-val mono">{{ masterStats.integrated_lufs.toFixed(2) }}</strong>
          </div>
          <div class="kpi-card" :class="{ warn: masterStats.true_peak_dbtp > -0.5 }">
            <span class="kpi-lbl">True Peak</span>
            <strong class="kpi-val mono">{{ masterStats.true_peak_dbtp.toFixed(2) }} dBTP</strong>
          </div>
          <div class="kpi-card">
            <span class="kpi-lbl">Crest Factor</span>
            <strong class="kpi-val mono">{{ masterStats.crest_factor_db.toFixed(1) }} dB</strong>
          </div>
          <div class="kpi-card">
            <span class="kpi-lbl">Stereo Corr</span>
            <strong class="kpi-val mono">{{ masterStats.stereo_correlation.toFixed(3) }}</strong>
          </div>
          <div class="kpi-card">
            <span class="kpi-lbl">Low-End Corr</span>
            <strong class="kpi-val mono">{{ masterStats.low_end_correlation.toFixed(3) }}</strong>
          </div>
          <div class="kpi-card" :class="{ err: masterStats.clipping_samples > 0 }">
            <span class="kpi-lbl">Clips / Centroid</span>
            <strong class="kpi-val mono">
              {{ masterStats.clipping_samples }} · {{ Math.round(masterStats.spectral_centroid_hz) }} Hz
            </strong>
          </div>
        </div>
        <div v-else class="muted empty-kpi">
          Click <strong>Render &amp; Play Master</strong> or <strong>Run MIR Analyze</strong> to inspect LUFS, True Peak, 7-band balance, clash diagnostics, and Inferno Spectrogram.
        </div>
      </div>
    </section>

    <!-- Bottom Row: Spectrogram + Clash Diagnostics + Checkpoint Time-Machine -->
    <div class="hud-bottom-grid">
      <section class="panel">
        <div class="panel-hdr">
          <h3>Inferno Spectrogram &amp; Clash Diagnostics</h3>
          <span class="badge mono">{{ diagnostics.length }} alerts</span>
        </div>
        <div class="spec-body">
          <img
            v-if="spectrogramUrl"
            :src="spectrogramUrl"
            alt="Master Inferno Spectrogram"
            class="spec-img"
          />
          <div v-if="diagnostics.length" class="diag-list">
            <div v-for="(d, i) in diagnostics" :key="i" class="diag-card" :class="d.severity">
              <div class="diag-top mono">
                <strong>{{ d.severity.toUpperCase() }}</strong> · {{ d.code }} ({{ d.band }})
              </div>
              <p class="diag-detail">{{ d.detail }}</p>
              <p v-if="d.suggested_action" class="diag-fix muted">→ {{ d.suggested_action }}</p>
            </div>
          </div>
          <p v-else class="muted empty-msg">No frequency clashes or clipping warnings detected.</p>
        </div>
      </section>

      <aside class="panel">
        <div class="panel-hdr">
          <h3>Checkpoint A/B Time-Machine</h3>
          <span class="badge mono">{{ state.checkpoints.length }} saved</span>
        </div>
        <div class="chk-create">
          <input v-model="chkLabel" placeholder="e.g. before acid filter tweak" class="compact-inp full-flex" />
          <button class="btn btn-sm btn-primary" @click="saveChk">Save</button>
        </div>
        <div class="chk-list">
          <div v-for="c in state.checkpoints" :key="c.checkpoint_id || c.id" class="chk-row">
            <div>
              <strong>{{ c.label }}</strong>
              <div class="muted mono chk-id">{{ String(c.checkpoint_id || c.id || '').slice(0, 12) }} · {{ formatTime(c.created_at) }}</div>
            </div>
            <button class="btn btn-sm" @click="forge.rollbackCheckpoint(c.checkpoint_id || c.id)">Rollback</button>
          </div>
          <p v-if="!state.checkpoints.length" class="muted empty-msg">
            Save snapshots anytime to compare arrangements A/B or roll back an agent's pass cleanly.
          </p>
        </div>
      </aside>
    </div>
  </div>
</template>

<script setup>
import { ref, computed } from 'vue'
import { api, authedContentUrl } from '../api'
import { libraryRefToJobId } from '../forgeState'
import { toastOk, toastErr } from '../toast'

const props = defineProps({
  forge: { type: Object, required: true },
})

const state = props.forge.state
const project = computed(() => state.project)
const chkLabel = ref('')

const BAND_LABELS = ['SUB', 'BASS', 'LMID', 'MID', 'UMID', 'PRES', 'AIR']

const masterStats = computed(() => state.lastAnalysis?.master || null)
const diagnostics = computed(() => state.lastAnalysis?.diagnostics || [])
const displayBands = computed(() => {
  if (state.playing) return state.liveBands7
  if (masterStats.value?.bands_7_norm?.length === 7) return masterStats.value.bands_7_norm
  return state.liveBands7
})

const masterRef = computed(() => state.lastRender?.master_library_ref || '')
const spectrogramRef = computed(
  () => state.lastAnalysis?.spectrogram_ref || state.lastRender?.spectrogram_library_ref || ''
)
const spectrogramUrl = computed(() => {
  const jid = libraryRefToJobId(spectrogramRef.value)
  return jid ? authedContentUrl(jid, 0) : ''
})

function formatTime(iso) {
  if (!iso) return ''
  try {
    return new Date(iso).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
  } catch {
    return ''
  }
}

async function saveChk() {
  try {
    await props.forge.saveCheckpoint(chkLabel.value.trim() || 'snapshot')
    chkLabel.value = ''
  } catch (e) {
    toastErr(e.message)
  }
}

async function sendToScreeningRoom() {
  if (!masterRef.value || !project.value) return
  try {
    const items = [
      {
        id: 'master',
        kind: 'audio',
        label: `${project.value.name} — Master WAV`,
        source: masterRef.value,
        subtitle: masterStats.value
          ? `${masterStats.value.integrated_lufs.toFixed(1)} LUFS · ${masterStats.value.true_peak_dbtp.toFixed(1)} dBTP`
          : '48 kHz 24-bit WAV',
      },
    ]
    if (spectrogramRef.value) {
      items.push({
        id: 'spectrogram',
        kind: 'image',
        label: 'Inferno Spectrogram',
        source: spectrogramRef.value,
      })
    }
    const res = await api.reviewCreate({
      title: `Audio Forge — ${project.value.name}`,
      question: 'Audition this Audio Forge render and leave mix feedback.',
      items,
    })
    const rid = res.review_id || res.review?.review_id || res.review?.id
    toastOk(`Published to Screening Room: /#/screening/${rid}`)
  } catch (e) {
    toastErr(`Screening Room export failed: ${e.message}`)
  }
}
</script>

<style scoped>
.hud-layout {
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
  padding: 0.75rem;
  height: 100%;
  min-height: 0;
  overflow-y: auto;
}
.panel {
  background: var(--bg-panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
}
.panel-hdr {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  flex-wrap: wrap;
  padding: 0.55rem 0.85rem;
  border-bottom: 1px solid var(--border);
  background: rgba(255, 255, 255, 0.02);
}
.panel-hdr h3 {
  margin: 0;
  font-size: 0.86rem;
}
.hud-top-grid {
  display: grid;
  grid-template-columns: 320px minmax(0, 1fr);
  gap: 0.85rem;
  padding: 0.8rem;
  align-items: stretch;
}
@media (max-width: 960px) {
  .hud-top-grid {
    grid-template-columns: 1fr;
  }
}
.bands-wrap {
  display: grid;
  grid-template-columns: repeat(7, 1fr);
  gap: 0.45rem;
  background: var(--bg-input);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 0.65rem 0.55rem 0.4rem;
  height: 148px;
}
.band-col {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.25rem;
  min-height: 0;
}
.band-track {
  flex: 1;
  width: 100%;
  background: rgba(255, 255, 255, 0.05);
  border-radius: 4px;
  display: flex;
  align-items: flex-end;
  overflow: hidden;
}
.band-fill {
  width: 100%;
  background: linear-gradient(180deg, #f2747c 0%, #e0b251 40%, #5cd48b 100%);
  transition: height 0.06s linear;
}
.band-lbl {
  font-size: 0.64rem;
  color: var(--muted);
}
.kpi-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 0.55rem;
}
.kpi-card {
  background: var(--bg-elev);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 0.55rem 0.7rem;
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 0.18rem;
}
.kpi-card.warn {
  border-color: var(--warn);
}
.kpi-card.err {
  border-color: var(--err);
}
.kpi-lbl {
  font-size: 0.7rem;
  color: var(--muted);
  text-transform: uppercase;
  letter-spacing: 0.05em;
}
.kpi-val {
  font-size: 1rem;
  color: var(--gold);
}
.empty-kpi {
  display: flex;
  align-items: center;
  padding: 1rem;
  font-size: 0.84rem;
}
.hud-bottom-grid {
  display: grid;
  grid-template-columns: minmax(0, 1.5fr) minmax(280px, 0.9fr);
  gap: 0.75rem;
  flex: 1;
  min-height: 300px;
}
@media (max-width: 960px) {
  .hud-bottom-grid {
    grid-template-columns: 1fr;
  }
}
.spec-body {
  padding: 0.75rem;
  display: flex;
  flex-direction: column;
  gap: 0.65rem;
  overflow-y: auto;
}
.spec-img {
  width: 100%;
  max-height: 240px;
  object-fit: cover;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-strong);
}
.diag-list {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
}
.diag-card {
  background: var(--bg-elev);
  border: 1px solid var(--border);
  border-left: 3px solid var(--accent);
  border-radius: 6px;
  padding: 0.5rem 0.65rem;
  font-size: 0.78rem;
}
.diag-card.warn {
  border-left-color: var(--warn);
}
.diag-card.error {
  border-left-color: var(--err);
}
.diag-top {
  font-size: 0.72rem;
  color: var(--gold);
  margin-bottom: 0.2rem;
}
.diag-detail,
.diag-fix {
  margin: 0.1rem 0;
}
.chk-create {
  display: flex;
  gap: 0.45rem;
  padding: 0.6rem;
  border-bottom: 1px solid var(--border);
}
.chk-list {
  flex: 1;
  overflow-y: auto;
  padding: 0.55rem;
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
}
.chk-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  background: var(--bg-elev);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 0.5rem 0.65rem;
  font-size: 0.8rem;
}
.chk-id {
  font-size: 0.7rem;
}
.compact-inp {
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: 6px;
  padding: 0.25rem 0.5rem;
  font-size: 0.8rem;
}
.row-gap {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  flex-wrap: wrap;
}
.full-flex {
  flex: 1;
}
.empty-msg {
  padding: 0.9rem;
  text-align: center;
  font-size: 0.8rem;
}
</style>
