<template>
  <div class="rack-layout" v-if="project">
    <!-- Left Rail: Track Selector & Sub-50ms Audition Bar -->
    <aside class="panel rail">
      <div class="panel-hdr">
        <h3>Instrument Rack</h3>
        <span class="badge mono">{{ trackList.length }} tracks</span>
      </div>
      <div class="rail-body">
        <button
          v-for="tr in trackList"
          :key="tr.id"
          class="rail-item"
          :class="{ active: state.selectedTrackId === tr.id }"
          @click="state.selectedTrackId = tr.id"
        >
          <strong>{{ tr.name }}</strong>
          <span class="mono muted">{{ sourceTitle(tr.source) }}</span>
        </button>
      </div>

      <!-- Instant Sub-50ms Audition & Live Probes -->
      <div class="audition-box" v-if="activeTrack">
        <div class="sub-lbl muted">Sub-50ms Patch Audition</div>
        <div class="row-gap">
          <select v-model="audPhrase" class="compact-sel full-flex">
            <option value="bass_riff_c2">Bass Riff (C2)</option>
            <option value="chord_c3_maj">Chord (C3 Maj)</option>
            <option value="arp16th">16th Arp</option>
            <option value="drum_hit">Drum Hit (36)</option>
            <option value="single_note">Single Note</option>
          </select>
          <button class="btn btn-sm btn-primary" @click="runAudition">⚡ Audition</button>
        </div>
        <div v-if="state.lastAudition" class="aud-stats mono">
          <span>{{ state.lastAudition.elapsed_ms.toFixed(1) }} ms</span>
          <span>{{ state.lastAudition.analysis.integrated_lufs.toFixed(1) }} LUFS</span>
          <span>{{ Math.round(state.lastAudition.analysis.spectral_centroid_hz) }} Hz</span>
        </div>
        <div v-if="Object.keys(state.liveProbes).length" class="probes-box">
          <div class="sub-lbl muted">Synth Probes</div>
          <div v-for="(vals, pid) in state.liveProbes" :key="pid" class="probe-row mono">
            <span>{{ pid }}</span>
            <span>{{ Array.isArray(vals) ? vals.map((v) => Number(v).toFixed(3)).join(', ') : vals }}</span>
          </div>
        </div>
      </div>
    </aside>

    <!-- Main Auto-Rack Panel -->
    <section class="panel rack-main">
      <div class="panel-hdr" v-if="activeTrack">
        <div>
          <h3>{{ activeTrack.name }} — {{ manifest?.display_name || sourceTitle(activeTrack.source) }}</h3>
          <span class="muted mono sub-meta">
            track.{{ activeTrack.id }} · poly={{ manifest?.max_polyphony || '?' }} ·
            {{ manifest?.controls?.length || 0 }} controls
          </span>
        </div>
        <div class="row-gap">
          <button
            class="btn btn-sm"
            @click="forge.cycleLock(`track.${activeTrack.id}`)"
          >
            {{ lockLabel(project.locks?.[`track.${activeTrack.id}`] || 'unlocked') }} Track
          </button>
          <button class="btn btn-sm btn-primary" @click="runAudition">▶ Audition</button>
        </div>
      </div>

      <div class="rack-scroll" v-if="activeTrack">
        <!-- Preset Picker & Forge-37 Morph Bar -->
        <div v-if="activePresets.length" class="preset-bar">
          <div class="preset-row">
            <label class="inline-lbl">
              <span class="muted">Preset</span>
              <select v-model="selectedPresetA" class="compact-sel" @change="applyPreset(selectedPresetA)">
                <option v-for="p in activePresets" :key="presetId(p)" :value="presetId(p)">
                  {{ presetLabel(p) }}
                </option>
              </select>
            </label>
            <template v-if="activeModelId === 'forge37'">
              <label class="inline-lbl">
                <span class="muted">Morph →</span>
                <select v-model="selectedPresetB" class="compact-sel">
                  <option v-for="p in activePresets" :key="presetId(p)" :value="presetId(p)">
                    {{ presetLabel(p) }}
                  </option>
                </select>
              </label>
              <label class="inline-lbl">
                <input v-model.number="morphAlpha" type="range" min="0" max="1" step="0.05" class="morph-rng" />
                <span class="mono">{{ Math.round(morphAlpha * 100) }}%</span>
              </label>
              <button class="btn btn-sm btn-primary" @click="morphForge37">Morph</button>
            </template>
          </div>
        </div>

        <!-- Phase 9 Tactile Vue Canvas (Hyper-Matrix DNA Map, Partial-Flock Starfield, Eigen-Mesh Ripple Tank, Airway-Vox Vowel XY, Chimera Helix) -->
        <ForgeCanvases
          v-if="activeModelId"
          :model-id="activeModelId"
          :params="mergedParams"
          :probes="state.liveProbes"
          @set-params="commitMultiParams"
          @audition="runAudition"
        />

        <!-- Live DSP Script Editor -->
        <div v-if="activeTrack.source?.kind === 'live_dsp'" class="dsp-editor">
          <div class="sub-lbl muted">Sandboxed Live Runtime DSP Script</div>
          <textarea v-model="liveScript" rows="3" class="mono script-box"></textarea>
          <div class="row-gap">
            <button class="btn btn-sm btn-primary" @click="evalLiveDsp(true)">
              Hot-Eval &amp; Audition
            </button>
            <button class="btn btn-sm" @click="evalLiveDsp(false)">Eval Only</button>
          </div>
        </div>

        <!-- Auto-Generated Controls Grouped by InstrumentManifest.controls[].group -->
        <div v-for="(controls, groupName) in groupedControls" :key="groupName" class="ctrl-group">
          <div class="group-hdr mono">{{ groupName }}</div>
          <div class="ctrl-grid">
            <div
              v-for="ctrl in controls"
              :key="ctrl.id"
              class="ctrl-card"
              :class="lockClass(paramLock(ctrl.id))"
            >
              <div class="ctrl-top">
                <span class="ctrl-label" :title="ctrl.id">{{ ctrl.label }}</span>
                <button
                  class="lock-chip"
                  :class="lockClass(paramLock(ctrl.id))"
                  :title="`Lock ${paramPath(ctrl.id)} (${paramLock(ctrl.id)})`"
                  @click="forge.cycleLock(paramPath(ctrl.id))"
                >
                  {{ lockIcon(paramLock(ctrl.id)) }}
                </button>
              </div>
              <div class="ctrl-val mono">
                {{ formatControlVal(ctrl, currentParamVal(ctrl)) }}
              </div>
              <input
                v-if="ctrl.min != null && ctrl.max != null"
                type="range"
                :min="ctrl.min"
                :max="ctrl.max"
                :step="controlStep(ctrl)"
                :value="currentParamVal(ctrl)"
                @input="onKnobInput(ctrl.id, Number($event.target.value))"
                @change="commitKnob(ctrl.id, Number($event.target.value))"
              />
              <select
                v-else-if="ctrl.variants?.length"
                class="compact-sel"
                :value="String(currentParamVal(ctrl))"
                @change="commitKnob(ctrl.id, Number($event.target.value) || 0)"
              >
                <option v-for="(v, idx) in ctrl.variants" :key="v" :value="idx">{{ v }}</option>
              </select>
            </div>
          </div>
        </div>

        <!-- CLAP Plugin Scanner & Inspector Drawer -->
        <div class="clap-box">
          <div class="panel-hdr clap-hdr">
            <h3>CLAP Plugin Host (clack-host)</h3>
            <button class="btn btn-sm" @click="scanClap">Scan System CLAP</button>
          </div>
          <div v-if="state.clapScan" class="clap-body">
            <div class="muted mono clap-meta">
              Searched: {{ state.clapScan.searched_dirs.join(', ') }} ·
              Found {{ state.clapScan.plugins.length }} plugin(s)
            </div>
            <div v-for="p in state.clapScan.plugins" :key="p.plugin_id" class="clap-row">
              <div>
                <strong>{{ p.name }}</strong>
                <span class="muted mono"> ({{ p.plugin_id }})</span>
              </div>
              <button class="btn btn-sm btn-primary" @click="mountClap(p)">Mount Track</button>
            </div>
            <p v-if="!state.clapScan.plugins.length" class="muted clap-empty">
              No `.clap` bundles installed on this host yet — drop any `.clap` plugin in `~/.clap` and click Scan.
            </p>
          </div>
        </div>
      </div>
      <p v-else class="muted empty-msg">Select a track to open its Auto-Rack.</p>
    </section>
  </div>
</template>

<script setup>
import { ref, computed, watch } from 'vue'
import { api } from '../api'
import { toastOk, toastErr } from '../toast'
import ForgeCanvases from './ForgeCanvases.vue'

const props = defineProps({
  forge: { type: Object, required: true },
})

const state = props.forge.state
const project = computed(() => state.project)
const trackList = computed(() => Object.values(project.value?.tracks || {}))
const activeTrack = computed(() => project.value?.tracks?.[state.selectedTrackId] || null)

const audPhrase = ref('bass_riff_c2')
const selectedPresetA = ref('')
const selectedPresetB = ref('')
const morphAlpha = ref(0.5)
const liveScript = ref('')
const localOverrides = ref({})
let debounceTimer = null

const activeModelId = computed(() => {
  const src = activeTrack.value?.source
  if (!src) return ''
  if (src.kind === 'native_synth') return src.model_id
  if (src.kind === 'live_dsp') return 'live_dsp'
  return ''
})

const manifest = computed(() => {
  if (!activeModelId.value) return null
  return state.manifests[activeModelId.value] || null
})

const activePresets = computed(() => {
  if (!activeModelId.value) return []
  return state.presets[activeModelId.value] || []
})

watch(
  activeTrack,
  async (tr) => {
    localOverrides.value = {}
    if (!tr) return
    if (tr.source?.kind === 'live_dsp') {
      liveScript.value = tr.source.script || ''
    }
    if (tr.source?.kind === 'native_synth') {
      const m = tr.source.model_id
      audPhrase.value = m === 'circuit_drums' ? 'drum_hit' : m === 'juno_bbd' ? 'chord_c3_maj' : 'bass_riff_c2'
      await props.forge.ensureManifest(m)
      if (['forge37', 'fm_6op', 'macro24', 'hyper_matrix', 'chimera_splice'].includes(m)) {
        const list = await props.forge.ensurePresets(m)
        if (list.length) {
          selectedPresetA.value = tr.source.preset || presetId(list[0])
          selectedPresetB.value = presetId(list[Math.min(1, list.length - 1)])
        }
      }
    } else if (tr.source?.kind === 'live_dsp') {
      await props.forge.ensureManifest('live_dsp')
    }
  },
  { immediate: true }
)

const groupedControls = computed(() => {
  const groups = {}
  for (const c of manifest.value?.controls || []) {
    const g = c.group || 'General'
    if (!groups[g]) groups[g] = []
    groups[g].push(c)
  }
  return groups
})

const mergedParams = computed(() => ({
  ...(activeTrack.value?.source?.params || {}),
  ...localOverrides.value,
}))

function sourceTitle(src) {
  if (!src) return ''
  if (src.kind === 'native_synth') return src.preset ? `${src.model_id} (${src.preset})` : src.model_id
  if (src.kind === 'clap_plugin') return `CLAP ${src.plugin_id}`
  return src.kind
}

function presetId(p) {
  return typeof p === 'string' ? p : p.id
}

function presetLabel(p) {
  return typeof p === 'string' ? p : `${p.id} [${p.category}]`
}

function paramPath(ctrlId) {
  return `track.${activeTrack.value?.id}.inst.${ctrlId}`
}

function paramLock(ctrlId) {
  return project.value?.locks?.[paramPath(ctrlId)] || 'unlocked'
}

function lockIcon(mode) {
  return mode === 'hard_lock' ? '🔒' : mode === 'soft_guard' ? '🛡' : '🔓'
}

function lockLabel(mode) {
  return mode === 'hard_lock' ? '🔒 HardLocked' : mode === 'soft_guard' ? '🛡 SoftGuard' : '🔓 Unlocked'
}

function lockClass(mode) {
  return mode === 'hard_lock' ? 'lock-hard' : mode === 'soft_guard' ? 'lock-soft' : ''
}

function currentParamVal(ctrl) {
  if (ctrl.id in localOverrides.value) return localOverrides.value[ctrl.id]
  const params = activeTrack.value?.source?.params || {}
  if (ctrl.id in params) return params[ctrl.id]
  const def = ctrl.default
  if (def && typeof def === 'object' && 'value' in def) return def.value
  return ctrl.min ?? 0
}

function controlStep(ctrl) {
  const span = (ctrl.max ?? 1) - (ctrl.min ?? 0)
  if (span >= 500) return 5
  if (span >= 50) return 0.5
  if (span >= 10) return 0.1
  return 0.01
}

function formatControlVal(ctrl, val) {
  const n = Number(val)
  if (!Number.isFinite(n)) return String(val)
  const digits = Math.abs(n) >= 100 ? 0 : Math.abs(n) >= 10 ? 1 : 2
  return ctrl.unit ? `${n.toFixed(digits)} ${ctrl.unit}` : n.toFixed(digits)
}

function onKnobInput(ctrlId, val) {
  localOverrides.value = { ...localOverrides.value, [ctrlId]: val }
  clearTimeout(debounceTimer)
  debounceTimer = setTimeout(() => commitKnob(ctrlId, val), 110)
}

async function commitKnob(ctrlId, val) {
  if (!activeTrack.value) return
  try {
    await props.forge.sendCommands(
      [{ op: 'set_param', target: paramPath(ctrlId), value: val }],
      'human'
    )
  } catch (e) {
    toastErr(e.message)
  }
}

async function commitMultiParams(map) {
  if (!activeTrack.value || !map) return
  localOverrides.value = { ...localOverrides.value, ...map }
  const cmds = Object.entries(map).map(([k, v]) => ({
    op: 'set_param',
    target: paramPath(k),
    value: v,
  }))
  if (!cmds.length) return
  try {
    await props.forge.sendCommands(cmds, 'human')
  } catch (e) {
    toastErr(e.message)
  }
}

async function applyPreset(presetName) {
  if (!activeTrack.value || !activeModelId.value) return
  const tr = activeTrack.value
  try {
    await props.forge.sendCommands(
      [
        {
          op: 'create_track',
          track_id: tr.id,
          name: tr.name,
          source: {
            kind: 'native_synth',
            model_id: activeModelId.value,
            preset: presetName,
            params: {},
          },
          bus_id: tr.bus_id || null,
        },
      ],
      'human'
    )
    toastOk(`Loaded preset '${presetName}'`)
  } catch (e) {
    toastErr(e.message)
  }
}

async function morphForge37() {
  if (!activeTrack.value) return
  try {
    await api.forgeSynthMorph(state.projectId, {
      track_id: activeTrack.value.id,
      preset_a: selectedPresetA.value,
      preset_b: selectedPresetB.value,
      alpha: morphAlpha.value,
    })
    await props.forge.selectProject(state.projectId)
    toastOk(`Morphed ${selectedPresetA.value} → ${selectedPresetB.value} (${Math.round(morphAlpha.value * 100)}%)`)
  } catch (e) {
    toastErr(e.message)
  }
}

async function evalLiveDsp(audition) {
  if (!activeTrack.value) return
  try {
    const res = await api.forgeSynthEvalDsp(state.projectId, {
      track_id: activeTrack.value.id,
      script: liveScript.value,
      params: {},
      audition,
    })
    if (res?.live_dsp?.manifest) {
      state.manifests.live_dsp = res.live_dsp.manifest
    }
    if (res?.live_dsp?.audition?.audio_library_ref) {
      await props.forge.playLibraryRef(res.live_dsp.audition.audio_library_ref, 'Live DSP')
    }
    toastOk(`Live DSP compiled (${res?.live_dsp?.ast_nodes || 0} AST nodes)`)
  } catch (e) {
    toastErr(e.message)
  }
}

async function runAudition() {
  if (!activeTrack.value) return
  try {
    const aud = await props.forge.auditionTrack(activeTrack.value.id, audPhrase.value, {}, true)
    if (aud) {
      toastOk(`${aud.elapsed_ms.toFixed(1)} ms · ${aud.analysis.integrated_lufs.toFixed(1)} LUFS`)
    }
  } catch (e) {
    toastErr(e.message)
  }
}

async function scanClap() {
  try {
    const res = await api.forgeClapScan([])
    state.clapScan = res.scan
    toastOk(`CLAP scan: ${res.scan.plugins.length} plugin(s) found`)
  } catch (e) {
    toastErr(e.message)
  }
}

async function mountClap(plugin) {
  const tid = `clap_${plugin.name.toLowerCase().replace(/[^a-z0-9]/g, '_').slice(0, 14)}`
  try {
    await props.forge.sendCommands(
      [
        {
          op: 'create_track',
          track_id: tid,
          name: plugin.name,
          source: {
            kind: 'clap_plugin',
            plugin_path: plugin.path,
            plugin_id: plugin.plugin_id,
            params: {},
          },
        },
      ],
      'human'
    )
    state.selectedTrackId = tid
    toastOk(`Mounted CLAP plugin '${plugin.name}'`)
  } catch (e) {
    toastErr(e.message)
  }
}
</script>

<style scoped>
.rack-layout {
  display: grid;
  grid-template-columns: 270px minmax(0, 1fr);
  gap: 0.75rem;
  padding: 0.75rem;
  height: 100%;
  min-height: 0;
}
@media (max-width: 960px) {
  .rack-layout {
    grid-template-columns: 1fr;
    height: auto;
  }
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
  padding: 0.55rem 0.85rem;
  border-bottom: 1px solid var(--border);
  background: rgba(255, 255, 255, 0.02);
}
.panel-hdr h3 {
  margin: 0;
  font-size: 0.86rem;
}
.sub-meta {
  font-size: 0.72rem;
}
.rail-body {
  flex: 1;
  overflow-y: auto;
  padding: 0.5rem;
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
}
.rail-item {
  text-align: left;
  border: 1px solid var(--border);
  background: var(--bg-elev);
  border-radius: var(--radius-sm);
  padding: 0.5rem 0.65rem;
  display: flex;
  flex-direction: column;
  gap: 0.12rem;
  cursor: pointer;
}
.rail-item.active {
  border-color: var(--gold);
  background: var(--gold-soft);
}
.rail-item span {
  font-size: 0.72rem;
}
.audition-box {
  border-top: 1px solid var(--border);
  padding: 0.65rem;
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
  background: rgba(224, 178, 81, 0.04);
}
.aud-stats {
  display: flex;
  justify-content: space-between;
  font-size: 0.72rem;
  color: var(--ok);
}
.probes-box {
  border-top: 1px solid var(--border);
  padding-top: 0.4rem;
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
}
.probe-row {
  display: flex;
  justify-content: space-between;
  font-size: 0.7rem;
  color: var(--accent);
}
.rack-scroll {
  flex: 1;
  overflow-y: auto;
  padding: 0.8rem;
  display: flex;
  flex-direction: column;
  gap: 0.85rem;
}
.preset-bar {
  background: var(--bg-elev);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 0.55rem 0.75rem;
}
.preset-row {
  display: flex;
  align-items: center;
  gap: 0.65rem;
  flex-wrap: wrap;
}
.morph-rng {
  width: 96px;
  accent-color: var(--gold);
}
.dsp-editor {
  background: var(--bg-elev);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 0.65rem;
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
}
.script-box {
  width: 100%;
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: 6px;
  padding: 0.45rem;
  font-size: 0.8rem;
}
.ctrl-group {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
}
.group-hdr {
  font-size: 0.72rem;
  text-transform: uppercase;
  letter-spacing: 0.08em;
  color: var(--gold);
  border-bottom: 1px solid var(--border);
  padding-bottom: 0.2rem;
}
.ctrl-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(175px, 1fr));
  gap: 0.55rem;
}
.ctrl-card {
  background: var(--bg-elev);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 0.5rem 0.6rem;
  display: flex;
  flex-direction: column;
  gap: 0.28rem;
}
.ctrl-card.lock-soft {
  border-color: rgba(235, 185, 104, 0.55);
}
.ctrl-card.lock-hard {
  border-color: rgba(242, 116, 124, 0.7);
  background: rgba(242, 116, 124, 0.08);
}
.ctrl-top {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 0.35rem;
}
.ctrl-label {
  font-size: 0.76rem;
  font-weight: 550;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.lock-chip {
  border: 1px solid var(--border);
  background: var(--bg-input);
  border-radius: 5px;
  padding: 0.08rem 0.28rem;
  font-size: 0.72rem;
  cursor: pointer;
}
.ctrl-val {
  font-size: 0.78rem;
  color: var(--gold);
}
.ctrl-card input[type='range'] {
  width: 100%;
  accent-color: var(--gold);
}
.clap-box {
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  overflow: hidden;
  background: var(--bg-elev);
}
.clap-hdr {
  padding: 0.45rem 0.7rem;
}
.clap-body {
  padding: 0.6rem 0.75rem;
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}
.clap-meta,
.clap-empty {
  font-size: 0.74rem;
  margin: 0;
}
.clap-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  font-size: 0.8rem;
}
.sub-lbl {
  font-size: 0.7rem;
  text-transform: uppercase;
  letter-spacing: 0.06em;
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
.inline-lbl {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  font-size: 0.78rem;
}
.compact-sel {
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: 6px;
  padding: 0.24rem 0.45rem;
  font-size: 0.78rem;
}
.empty-msg {
  padding: 1.2rem;
  text-align: center;
}
</style>
