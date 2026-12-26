<template>
  <div class="tracker-grid" v-if="project">
    <!-- Left Column: Track Strip & Mixer -->
    <aside class="panel track-col">
      <div class="panel-hdr">
        <h3>Tracks ({{ trackList.length }})</h3>
        <button class="btn btn-sm btn-primary" @click="showAddTrack = !showAddTrack">
          {{ showAddTrack ? 'Close' : '+ Track' }}
        </button>
      </div>

      <div v-if="showAddTrack" class="add-track-box">
        <div class="field">
          <label>Track ID</label>
          <input v-model="newTrack.id" placeholder="e.g. acid_2, bell, pad" />
        </div>
        <div class="field">
          <label>Display Name</label>
          <input v-model="newTrack.name" placeholder="Acid Lead" />
        </div>
        <div class="field">
          <label>Synth / Source</label>
          <select v-model="newTrack.model">
            <option value="forge37">Forge-37 Paraphonic Analog</option>
            <option value="circuit_drums">Circuit-Drums Analog Kit</option>
            <option value="acid_diode">Acid-Diode 18dB Bassline</option>
            <option value="juno_bbd">Poly-BBD DCO + Stereo Chorus</option>
            <option value="fm_6op">FM-6Op 6-Operator FM</option>
            <option value="phase_warp">Phase-Warp PD + XY Vector</option>
            <option value="macro24">Macro-24 Multi-Engine</option>
            <option value="hyper_matrix">Hyper-Matrix 16x16 Post-Human</option>
            <option value="partial_flock">Partial-Flock 256-Partial Ecology</option>
            <option value="eigen_mesh">Eigen-Mesh 32x32 2D FDTD Matter</option>
            <option value="chimera_splice">Chimera-Splice 4-Gene Acoustic DNA</option>
            <option value="airway_vox">Airway-Vox Physical Vocal Tract</option>
            <option value="westcoast_fold">WestCoast-Fold Wavefolder + WDF LPG</option>
            <option value="resonator_modal">Resonator-Modal 24-Mode Physical Body</option>
            <option value="aether_cloud">Aether-Cloud Granular Texture Engine</option>
            <option value="chip_fm">Chip-FM 4-Op Console &amp; Ring-Mod</option>
            <option value="subharmonic_swarm">Subharmonic-Swarm Undertone Cloud</option>
            <option value="chaos_attractor">Chaos-Attractor RK4 Resonator</option>
            <option value="live_dsp">Live Runtime DSP Script</option>
          </select>
        </div>
        <button class="btn btn-sm btn-primary full" @click="addTrack">Create Track</button>
      </div>

      <div class="track-list">
        <div
          v-for="tr in trackList"
          :key="tr.id"
          class="track-card"
          :class="{ selected: state.selectedTrackId === tr.id, locked: trackLock(tr.id) === 'hard_lock' }"
          @click="state.selectedTrackId = tr.id"
        >
          <div class="track-top">
            <div class="track-title">
              <span class="track-name">{{ tr.name }}</span>
              <span class="track-kind mono">{{ sourceBadge(tr.source) }}</span>
            </div>
            <div class="track-actions" @click.stop>
              <button
                class="pill-btn"
                :class="lockClass(trackLock(tr.id))"
                :title="`Track LockMode (${trackLock(tr.id)}) — click to cycle Unlocked → SoftGuard → HardLock`"
                @click="forge.cycleLock(`track.${tr.id}`)"
              >
                {{ lockIcon(trackLock(tr.id)) }}
              </button>
              <button
                class="pill-btn"
                :class="{ active: tr.mute }"
                title="Mute track"
                @click="toggleMixer(tr, 'mute')"
              >
                M
              </button>
              <button
                class="pill-btn solo"
                :class="{ active: tr.solo }"
                title="Solo track"
                @click="toggleMixer(tr, 'solo')"
              >
                S
              </button>
              <button
                class="pill-btn"
                title="Sub-50ms patch audition"
                @click="quickAudition(tr)"
              >
                ▶
              </button>
            </div>
          </div>

          <div class="track-sliders" @click.stop>
            <label class="mini-slider">
              <span class="mono">Gain {{ tr.gain_db.toFixed(1) }} dB</span>
              <input
                type="range"
                min="-36"
                max="6"
                step="0.5"
                :value="tr.gain_db"
                @change="setTrackParam(tr.id, 'gain_db', Number($event.target.value))"
              />
            </label>
            <label class="mini-slider">
              <span class="mono">Pan {{ formatPan(tr.pan) }}</span>
              <input
                type="range"
                min="-1"
                max="1"
                step="0.05"
                :value="tr.pan"
                @change="setTrackParam(tr.id, 'pan', Number($event.target.value))"
              />
            </label>
          </div>
          <div class="track-meta muted">
            <span>{{ (tr.clips || []).length }} clip(s)</span>
            <span v-if="(tr.fx || []).length">· {{ tr.fx.map((f) => f.kind).join(', ') }}</span>
          </div>
        </div>
        <p v-if="!trackList.length" class="muted empty-msg">
          No tracks yet. Click <strong>+ Track</strong> or let an agent compose!
        </p>
      </div>
    </aside>

    <!-- Center Column: Arrangement Timeline + Interactive Step Grid / Piano Roll -->
    <section class="center-col">
      <!-- Arrangement Overview -->
      <div class="panel arr-panel">
        <div class="panel-hdr">
          <h3>Arrangement Timeline ({{ totalBeats }} beats · {{ Math.ceil(totalBeats / 4) }} bars)</h3>
          <div class="row-gap">
            <select v-model="state.selectedPatternId" class="compact-sel" aria-label="Active Pattern">
              <option v-for="p in patternList" :key="p.id" :value="p.id">
                Pattern: {{ p.id }} ({{ p.length_beats }}b · {{ p.events.length }} notes)
              </option>
            </select>
            <button class="btn btn-sm" @click="createNewPattern">+ Pattern</button>
            <button
              class="btn btn-sm btn-primary"
              :disabled="!state.selectedTrackId || !state.selectedPatternId"
              @click="placeActivePattern"
              title="Place active pattern on selected track at beat 0"
            >
              Place Clip
            </button>
          </div>
        </div>

        <div class="arr-lanes">
          <div class="arr-ruler">
            <span class="lane-lbl mono">BAR</span>
            <div class="lane-bars">
              <span v-for="bar in barCount" :key="bar" class="bar-tick mono">{{ bar }}</span>
            </div>
          </div>
          <div
            v-for="tr in trackList"
            :key="tr.id"
            class="arr-lane"
            :class="{ selected: state.selectedTrackId === tr.id }"
            @click="state.selectedTrackId = tr.id"
          >
            <span class="lane-lbl mono">{{ tr.id }}</span>
            <div class="lane-track">
              <div
                v-for="(cl, idx) in tr.clips || []"
                :key="idx"
                class="clip-block"
                :style="clipStyle(cl)"
                @click.stop="selectClip(tr.id, cl.pattern_id)"
                :title="`${cl.pattern_id} @ beat ${cl.start_beat} ×${cl.repeats}`"
              >
                <span class="clip-name mono">{{ cl.pattern_id }}</span>
                <span class="clip-rep">×{{ cl.repeats }}</span>
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- Interactive 16-Step Tracker / Piano Roll Grid -->
      <div class="panel roll-panel">
        <div class="panel-hdr">
          <h3>
            Step Grid / Piano Roll
            <span v-if="activePattern" class="muted mono">
              — {{ activePattern.id }} ({{ activePattern.length_beats }} beats · {{ activePattern.events.length }} notes)
            </span>
          </h3>
          <div class="row-gap">
            <label class="inline-lbl muted">
              Octave
              <select v-model.number="baseOctave" class="compact-sel">
                <option :value="1">C1 (Sub/Drums)</option>
                <option :value="2">C2 (Bass/Acid)</option>
                <option :value="3">C3 (Chords)</option>
                <option :value="4">C4 (Lead)</option>
                <option :value="5">C5 (Bells)</option>
              </select>
            </label>
            <label class="inline-lbl muted">
              Vel
              <input v-model.number="paintVelocity" type="range" min="0.2" max="1" step="0.05" class="vel-rng" />
              <span class="mono">{{ Math.round(paintVelocity * 100) }}%</span>
            </label>
          </div>
        </div>

        <div v-if="activePattern" class="roll-scroll">
          <div class="roll-grid" :style="{ gridTemplateColumns: `64px repeat(${stepCount}, minmax(26px, 1fr))` }">
            <!-- Header row -->
            <div class="roll-corner mono">NOTE</div>
            <div
              v-for="s in stepCount"
              :key="'h' + s"
              class="roll-step-hdr mono"
              :class="{ beat: (s - 1) % 4 === 0 }"
            >
              {{ (s - 1) % 4 === 0 ? Math.floor((s - 1) / 4) + 1 : '·' }}
            </div>

            <!-- Note rows -->
            <template v-for="row in pitchRows" :key="row.midi">
              <div class="roll-note-lbl mono" :class="{ sharp: row.isSharp }">
                {{ row.label }}
              </div>
              <button
                v-for="s in stepCount"
                :key="row.midi + '-' + s"
                class="roll-cell"
                :class="{
                  beat: (s - 1) % 4 === 0,
                  on: hasNoteAt(row.midi, (s - 1) * 0.25),
                  accent: noteVelAt(row.midi, (s - 1) * 0.25) >= 0.85,
                }"
                @click="toggleStep(row.midi, (s - 1) * 0.25)"
                :title="`${row.label} @ beat ${((s - 1) * 0.25).toFixed(2)}`"
              ></button>
            </template>
          </div>
        </div>
        <p v-else class="muted empty-msg">Select or create a pattern above to edit notes live.</p>
      </div>
    </section>

    <!-- Right Column: Multiplayer Duplex Event Feed & Active Locks -->
    <aside class="panel events-col">
      <div class="panel-hdr">
        <h3>Multiplayer Duplex Feed</h3>
        <span class="badge mono">{{ Object.keys(project.locks || {}).length }} locks</span>
      </div>

      <div v-if="Object.keys(project.locks || {}).length" class="locks-box">
        <div class="sub-lbl muted">Active Guards &amp; HardLocks</div>
        <div v-for="(mode, path) in project.locks" :key="path" class="lock-row">
          <span class="mono lock-path">{{ path }}</span>
          <button class="pill-btn" :class="lockClass(mode)" @click="forge.cycleLock(path)">
            {{ lockIcon(mode) }} {{ mode }}
          </button>
        </div>
      </div>

      <div class="event-list">
        <div v-for="(ev, i) in state.events" :key="i" class="ev-card" :class="ev.event">
          <div class="ev-top">
            <span class="ev-kind mono">{{ ev.event }}</span>
            <span class="muted mono">{{ formatTime(ev.at) }}</span>
          </div>
          <div class="ev-body">
            <template v-if="ev.event === 'human_gesture'">
              <span class="mono">{{ ev.path }}</span> — {{ ev.detail || ev.summary || 'adjusted' }}
            </template>
            <template v-else-if="ev.event === 'lock_changed'">
              <span class="mono">{{ ev.path }}</span> → <strong>{{ ev.mode }}</strong>
            </template>
            <template v-else-if="ev.event === 'lock_rejected'">
              Blocked agent write on <span class="mono">{{ ev.path }}</span> ({{ ev.reason }})
            </template>
            <template v-else-if="ev.event === 'checkpoint_created'">
              Saved checkpoint <strong>{{ ev.label }}</strong>
            </template>
            <template v-else-if="ev.event === 'render_completed'">
              Rendered {{ ev.start_beat }}–{{ ev.end_beat }}b ({{ ev.library_job_id || ev.sha256?.slice(0, 8) }})
            </template>
            <template v-else-if="ev.event === 'sample_captured'">
              Mic/Sample <span class="mono">{{ ev.sample_id }}</span> ({{ ev.duration_s?.toFixed(2) }}s, MIDI {{ ev.root_note }})
            </template>
            <template v-else>
              {{ ev.detail || ev.message || ev.summary || JSON.stringify(ev) }}
            </template>
          </div>
        </div>
        <p v-if="!state.events.length" class="muted empty-msg">
          Move any knob, flip a Lock, or let an AI agent edit via MCP to watch live full-duplex events stream here.
        </p>
      </div>
    </aside>
  </div>
</template>

<script setup>
import { ref, computed } from 'vue'
import { toastOk, toastErr } from '../toast'

const props = defineProps({
  forge: { type: Object, required: true },
})

const state = props.forge.state
const project = computed(() => state.project)
const trackList = computed(() => Object.values(project.value?.tracks || {}))
const patternList = computed(() => Object.values(project.value?.patterns || {}))
const activePattern = computed(() => project.value?.patterns?.[state.selectedPatternId] || null)

const showAddTrack = ref(false)
const newTrack = ref({ id: '', name: '', model: 'acid_diode' })
const baseOctave = ref(2)
const paintVelocity = ref(0.85)

const totalBeats = computed(() => props.forge.computeProjectEndBeat(project.value))
const barCount = computed(() => Math.max(4, Math.ceil(totalBeats.value / 4)))
const stepCount = computed(() => {
  const beats = activePattern.value?.length_beats || 4
  return Math.min(32, Math.max(16, Math.round(beats * 4)))
})

const NOTE_NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B']
const DRUM_LABELS = {
  36: '36 KICK',
  37: '37 RIM',
  38: '38 SNR',
  39: '39 CLAP',
  42: '42 CHH',
  45: '45 LTOM',
  46: '46 OHH',
  47: '47 MTOM',
  50: '50 HTOM',
  56: '56 COWB',
}

const isDrumTrack = computed(() => {
  const tr = project.value?.tracks?.[state.selectedTrackId]
  return tr?.source?.model_id === 'circuit_drums'
})

const pitchRows = computed(() => {
  if (isDrumTrack.value) {
    return [56, 50, 47, 46, 45, 42, 39, 38, 37, 36].map((midi) => ({
      midi,
      label: DRUM_LABELS[midi] || String(midi),
      isSharp: false,
    }))
  }
  const base = (baseOctave.value + 1) * 12
  const rows = []
  for (let i = 15; i >= 0; i--) {
    const midi = Math.min(108, Math.max(24, base + i))
    const name = NOTE_NAMES[midi % 12]
    const oct = Math.floor(midi / 12) - 1
    rows.push({ midi, label: `${name}${oct}`, isSharp: name.includes('#') })
  }
  return rows
})

function sourceBadge(src) {
  if (!src) return 'unknown'
  if (src.kind === 'native_synth') return src.model_id
  if (src.kind === 'clap_plugin') return `CLAP:${src.plugin_id}`
  return src.kind
}

function trackLock(tid) {
  return project.value?.locks?.[`track.${tid}`] || 'unlocked'
}

function lockIcon(mode) {
  if (mode === 'hard_lock') return '🔒'
  if (mode === 'soft_guard') return '🛡'
  return '🔓'
}

function lockClass(mode) {
  if (mode === 'hard_lock') return 'lock-hard'
  if (mode === 'soft_guard') return 'lock-soft'
  return ''
}

function formatPan(p) {
  if (Math.abs(p) < 0.03) return 'C'
  return p < 0 ? `L${Math.round(-p * 100)}` : `R${Math.round(p * 100)}`
}

function formatTime(iso) {
  if (!iso) return ''
  try {
    return new Date(iso).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' })
  } catch {
    return ''
  }
}

function clipStyle(cl) {
  const pat = project.value?.patterns?.[cl.pattern_id]
  const len = (pat?.length_beats || 4) * Math.max(1, cl.repeats || 1)
  const leftPct = ((cl.start_beat || 0) / totalBeats.value) * 100
  const widthPct = Math.max(3, (len / totalBeats.value) * 100)
  return { left: `${leftPct}%`, width: `${Math.min(100 - leftPct, widthPct)}%` }
}

function selectClip(tid, pid) {
  state.selectedTrackId = tid
  state.selectedPatternId = pid
}

function hasNoteAt(midi, beat) {
  if (!activePattern.value) return false
  return activePattern.value.events.some(
    (e) => e.note === midi && Math.abs(e.beat - beat) < 0.06
  )
}

function noteVelAt(midi, beat) {
  if (!activePattern.value) return 0
  const ev = activePattern.value.events.find(
    (e) => e.note === midi && Math.abs(e.beat - beat) < 0.06
  )
  return ev ? ev.velocity : 0
}

async function toggleStep(midi, beat) {
  if (!activePattern.value) return
  const pat = activePattern.value
  const existing = pat.events.filter(
    (e) => !(e.note === midi && Math.abs(e.beat - beat) < 0.06)
  )
  const wasPresent = existing.length !== pat.events.length
  const nextEvents = wasPresent
    ? existing
    : [
        ...existing,
        {
          beat,
          duration_beats: 0.22,
          note: midi,
          velocity: paintVelocity.value,
          probability: 1.0,
          ratchet: 1,
        },
      ]
  try {
    await props.forge.sendCommands(
      [
        {
          op: 'upsert_pattern',
          pattern: { ...pat, events: nextEvents },
        },
      ],
      'human'
    )
  } catch (e) {
    toastErr(e.message)
  }
}

async function setTrackParam(tid, field, val) {
  try {
    await props.forge.sendCommands(
      [{ op: 'set_param', target: `track.${tid}.${field}`, value: val }],
      'human'
    )
  } catch (e) {
    toastErr(e.message)
  }
}

async function toggleMixer(tr, field) {
  try {
    await props.forge.sendCommands(
      [{ op: 'set_mixer', track_id: tr.id, [field]: !tr[field] }],
      'human'
    )
  } catch (e) {
    toastErr(e.message)
  }
}

async function quickAudition(tr) {
  const phrase = tr.source?.model_id === 'circuit_drums' ? 'drum_hit' : 'bass_riff_c2'
  try {
    const aud = await props.forge.auditionTrack(tr.id, phrase, {}, true)
    if (aud) {
      toastOk(`Audition ${tr.id}: ${aud.elapsed_ms.toFixed(1)} ms · ${aud.analysis.integrated_lufs.toFixed(1)} LUFS`)
    }
  } catch (e) {
    toastErr(e.message)
  }
}

async function addTrack() {
  const id = (newTrack.value.id || `${newTrack.value.model}_${trackList.value.length + 1}`)
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9_]/g, '_')
  const name = newTrack.value.name.trim() || id
  const source =
    newTrack.value.model === 'live_dsp'
      ? {
          kind: 'live_dsp',
          script: '(saw(freq) + 0.4 * sine(freq * 0.5)) >> moog(param("cutoff", 1600), param("q", 0.35)) * env()',
          params: {},
        }
      : { kind: 'native_synth', model_id: newTrack.value.model, params: {} }
  try {
    await props.forge.sendCommands(
      [{ op: 'create_track', track_id: id, name, source }],
      'human'
    )
    state.selectedTrackId = id
    showAddTrack.value = false
    newTrack.value = { id: '', name: '', model: 'acid_diode' }
    toastOk(`Track '${id}' created`)
  } catch (e) {
    toastErr(e.message)
  }
}

async function createNewPattern() {
  const id = `pat_${patternList.value.length + 1}`
  try {
    await props.forge.sendCommands(
      [
        {
          op: 'upsert_pattern',
          pattern: { id, length_beats: 4.0, steps_per_beat: 4, events: [], automation: {} },
        },
      ],
      'human'
    )
    state.selectedPatternId = id
    toastOk(`Created pattern '${id}'`)
  } catch (e) {
    toastErr(e.message)
  }
}

async function placeActivePattern() {
  if (!state.selectedTrackId || !state.selectedPatternId) return
  try {
    await props.forge.sendCommands(
      [
        {
          op: 'place_clip',
          track_id: state.selectedTrackId,
          pattern_id: state.selectedPatternId,
          start_beat: 0.0,
          repeats: 4,
        },
      ],
      'human'
    )
    toastOk(`Placed '${state.selectedPatternId}' on '${state.selectedTrackId}'`)
  } catch (e) {
    toastErr(e.message)
  }
}
</script>

<style scoped>
.tracker-grid {
  display: grid;
  grid-template-columns: 290px minmax(0, 1fr) 290px;
  gap: 0.75rem;
  padding: 0.75rem;
  height: 100%;
  min-height: 0;
}
@media (max-width: 1180px) {
  .tracker-grid {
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
  padding: 0.55rem 0.8rem;
  border-bottom: 1px solid var(--border);
  background: rgba(255, 255, 255, 0.02);
}
.panel-hdr h3 {
  margin: 0;
  font-size: 0.84rem;
  font-weight: 650;
  letter-spacing: 0.02em;
}
.track-list,
.event-list {
  flex: 1;
  overflow-y: auto;
  padding: 0.55rem;
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}
.add-track-box {
  padding: 0.65rem;
  border-bottom: 1px solid var(--border);
  background: rgba(224, 178, 81, 0.05);
}
.full {
  width: 100%;
}
.track-card {
  border: 1px solid var(--border);
  background: var(--bg-elev);
  border-radius: var(--radius-sm);
  padding: 0.55rem 0.65rem;
  cursor: pointer;
  transition: border-color 0.14s, background 0.14s;
}
.track-card:hover {
  border-color: var(--border-strong);
}
.track-card.selected {
  border-color: var(--gold);
  background: rgba(224, 178, 81, 0.08);
}
.track-card.locked {
  border-color: rgba(242, 116, 124, 0.55);
}
.track-top {
  display: flex;
  justify-content: space-between;
  align-items: flex-start;
  gap: 0.4rem;
}
.track-title {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.track-name {
  font-weight: 600;
  font-size: 0.84rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.track-kind {
  font-size: 0.7rem;
  color: var(--gold);
}
.track-actions {
  display: flex;
  gap: 0.22rem;
}
.pill-btn {
  border: 1px solid var(--border-strong);
  background: var(--bg-input);
  color: var(--muted);
  border-radius: 5px;
  padding: 0.12rem 0.36rem;
  font-size: 0.72rem;
  cursor: pointer;
}
.pill-btn:hover {
  color: var(--text);
  border-color: var(--gold-dim);
}
.pill-btn.active {
  background: rgba(242, 116, 124, 0.2);
  border-color: var(--err);
  color: var(--err);
}
.pill-btn.solo.active {
  background: var(--gold-soft);
  border-color: var(--gold);
  color: var(--gold);
}
.pill-btn.lock-soft {
  background: rgba(235, 185, 104, 0.18);
  border-color: var(--warn);
  color: var(--warn);
}
.pill-btn.lock-hard {
  background: rgba(242, 116, 124, 0.22);
  border-color: var(--err);
  color: var(--err);
}
.track-sliders {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 0.45rem;
  margin-top: 0.45rem;
}
.mini-slider {
  display: flex;
  flex-direction: column;
  gap: 0.12rem;
  font-size: 0.68rem;
  color: var(--muted);
}
.mini-slider input {
  width: 100%;
  accent-color: var(--gold);
}
.track-meta {
  margin-top: 0.3rem;
  font-size: 0.7rem;
}

.center-col {
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
  min-height: 0;
}
.arr-panel {
  flex: 0 0 auto;
  max-height: 36%;
}
.arr-lanes {
  overflow-y: auto;
  padding: 0.5rem 0.75rem;
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
}
.arr-ruler,
.arr-lane {
  display: grid;
  grid-template-columns: 82px 1fr;
  align-items: center;
  gap: 0.5rem;
}
.arr-lane {
  padding: 0.18rem 0.25rem;
  border-radius: 6px;
  cursor: pointer;
}
.arr-lane.selected {
  background: rgba(224, 178, 81, 0.08);
}
.lane-lbl {
  font-size: 0.72rem;
  color: var(--muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.lane-bars {
  display: flex;
  justify-content: space-between;
  font-size: 0.68rem;
  color: var(--muted);
  border-bottom: 1px solid var(--border);
  padding-bottom: 0.15rem;
}
.lane-track {
  position: relative;
  height: 24px;
  background: var(--bg-input);
  border: 1px solid var(--border);
  border-radius: 5px;
  overflow: hidden;
}
.clip-block {
  position: absolute;
  top: 2px;
  bottom: 2px;
  background: linear-gradient(90deg, rgba(224, 178, 81, 0.32), rgba(115, 183, 255, 0.28));
  border: 1px solid rgba(224, 178, 81, 0.55);
  border-radius: 4px;
  padding: 0 0.35rem;
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 0.68rem;
  overflow: hidden;
}
.clip-rep {
  opacity: 0.75;
  font-size: 0.64rem;
}

.roll-panel {
  flex: 1;
  min-height: 260px;
}
.roll-scroll {
  flex: 1;
  overflow: auto;
  padding: 0.55rem;
}
.roll-grid {
  display: grid;
  gap: 2px;
  align-items: stretch;
}
.roll-corner,
.roll-step-hdr {
  font-size: 0.68rem;
  color: var(--muted);
  text-align: center;
  padding: 0.15rem 0;
}
.roll-step-hdr.beat {
  color: var(--gold);
  font-weight: 700;
}
.roll-note-lbl {
  font-size: 0.68rem;
  padding: 0.12rem 0.35rem;
  background: var(--bg-elev);
  border-radius: 3px;
  color: var(--text);
  display: flex;
  align-items: center;
}
.roll-note-lbl.sharp {
  background: #0d121b;
  color: var(--muted);
}
.roll-cell {
  border: 1px solid rgba(255, 255, 255, 0.05);
  background: var(--bg-input);
  border-radius: 3px;
  min-height: 20px;
  cursor: pointer;
  padding: 0;
}
.roll-cell.beat {
  border-left-color: rgba(224, 178, 81, 0.25);
}
.roll-cell:hover {
  background: rgba(224, 178, 81, 0.2);
}
.roll-cell.on {
  background: linear-gradient(180deg, #e0b251, #b48327);
  border-color: #f4d07c;
}
.roll-cell.on.accent {
  background: linear-gradient(180deg, #ff7a85, #d44252);
  border-color: #ffa5ad;
}

.row-gap {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  flex-wrap: wrap;
}
.compact-sel {
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: 6px;
  padding: 0.2rem 0.45rem;
  font-size: 0.78rem;
}
.inline-lbl {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  font-size: 0.76rem;
}
.vel-rng {
  width: 68px;
  accent-color: var(--gold);
}

.locks-box {
  padding: 0.55rem 0.65rem;
  border-bottom: 1px solid var(--border);
  background: rgba(242, 116, 124, 0.05);
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
}
.sub-lbl {
  font-size: 0.72rem;
  text-transform: uppercase;
  letter-spacing: 0.06em;
}
.lock-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.35rem;
  font-size: 0.72rem;
}
.lock-path {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.ev-card {
  border: 1px solid var(--border);
  border-left: 3px solid var(--accent);
  background: var(--bg-elev);
  border-radius: 6px;
  padding: 0.45rem 0.55rem;
  font-size: 0.76rem;
}
.ev-card.lock_rejected {
  border-left-color: var(--err);
  background: rgba(242, 116, 124, 0.09);
}
.ev-card.human_gesture {
  border-left-color: var(--gold);
}
.ev-card.render_completed {
  border-left-color: var(--ok);
}
.ev-top {
  display: flex;
  justify-content: space-between;
  font-size: 0.68rem;
  margin-bottom: 0.15rem;
}
.ev-kind {
  color: var(--gold);
}
.empty-msg {
  font-size: 0.8rem;
  padding: 0.75rem;
  text-align: center;
}
</style>
