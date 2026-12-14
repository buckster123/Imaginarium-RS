<template>
  <div class="forge-shell">
    <!-- Top Multiplayer Workstation Transport Bar -->
    <div class="sub-bar">
      <div class="bar-left">
        <select
          class="proj-sel"
          :value="state.projectId"
          @change="forge.selectProject($event.target.value)"
          aria-label="Audio Forge Project"
        >
          <option v-if="!state.projects.length" value="">No Audio Forge projects yet</option>
          <option v-for="p in state.projects" :key="p.id" :value="p.id">
            {{ p.name }} ({{ p.bpm }} BPM · {{ p.track_count }}t)
          </option>
        </select>

        <button class="btn btn-sm" @click="showNewModal = !showNewModal">+ New</button>

        <label v-if="state.project" class="bpm-chip mono" title="Project Tempo (BPM)">
          BPM
          <input
            type="number"
            min="40"
            max="260"
            step="1"
            :value="currentBpm"
            @change="updateBpm(Number($event.target.value))"
          />
        </label>

        <span
          class="ws-pill mono"
          :class="state.wsStatus"
          :title="`WebSocket /ws/audio/${state.projectId || '...'}`"
        >
          <span class="ws-dot"></span>
          {{ wsLabel }}
        </span>
      </div>

      <!-- Sub-View Switcher -->
      <div class="seg">
        <button class="seg-btn" :class="{ active: mode === 'tracker' }" @click="mode = 'tracker'">
          ▤ Tracker &amp; Roll
        </button>
        <button class="seg-btn" :class="{ active: mode === 'rack' }" @click="mode = 'rack'">
          🎛 Auto-Rack
        </button>
        <button class="seg-btn" :class="{ active: mode === 'samples' }" @click="mode = 'samples'">
          🎙 Sample Lab
        </button>
        <button class="seg-btn" :class="{ active: mode === 'hud' }" @click="mode = 'hud'">
          📊 Mix HUD
        </button>
      </div>

      <!-- Global Transport & Quick Checkpoint -->
      <div class="bar-right">
        <button
          v-if="!state.playing"
          class="btn btn-sm btn-primary"
          :disabled="!state.project || state.busy"
          @click="playOrRender"
        >
          ▶ {{ state.lastRender ? 'Play Master' : 'Render & Play' }}
        </button>
        <button v-else class="btn btn-sm btn-stop" @click="forge.stopPlayback()">
          ⏹ Stop ({{ Math.round(state.playProgress * 100) }}%)
        </button>
        <button
          class="btn btn-sm"
          :disabled="!state.project || state.busy"
          @click="forge.renderMaster()"
          title="Force fresh 48 kHz offline bounce + MIR analysis"
        >
          ⟳ Render
        </button>
        <button
          class="btn btn-sm"
          :disabled="!state.project"
          @click="forge.saveCheckpoint('quick save')"
          title="Save instant SQLite checkpoint"
        >
          ⚑ Checkpoint
        </button>
      </div>
    </div>

    <!-- Inline New Project Creator -->
    <div v-if="showNewModal" class="new-proj-bar">
      <input v-model="newProj.name" placeholder="Project title (e.g. Midnight Acid Jam)" class="compact-inp" />
      <input v-model.number="newProj.bpm" type="number" min="40" max="260" class="compact-inp bpm-in" />
      <input v-model="newProj.key" placeholder="F minor" class="compact-inp key-in" />
      <button class="btn btn-sm btn-primary" @click="doCreateProject">Create Project</button>
      <button class="btn btn-sm btn-ghost" @click="showNewModal = false">Cancel</button>
    </div>

    <!-- Playback Scrubber Strip -->
    <div v-if="state.playing || state.busy" class="transport-strip">
      <span class="mono strip-lbl">{{ state.busy ? state.busyText : `Playing: ${state.playLabel}` }}</span>
      <div class="strip-bar">
        <div
          class="strip-fill"
          :style="{ width: state.busy ? '100%' : `${Math.round(state.playProgress * 100)}%` }"
          :class="{ indeterminate: state.busy }"
        ></div>
      </div>
    </div>

    <!-- Active Sub-View -->
    <div class="forge-body">
      <div v-if="!state.project" class="empty-hero">
        <h2>🎛 Imaginarium Audio Forge</h2>
        <p class="muted">
          Deterministic 48 kHz multiplayer DAW for humans + AI agents. Create a project to compose with the 6-synth Classic Fleet, Live DSP scripts, Sample Forge, and CLAP plugins.
        </p>
        <button class="btn btn-primary" @click="showNewModal = true">+ Create Your First Audio Forge Project</button>
      </div>
      <template v-else>
        <ForgeTracker v-show="mode === 'tracker'" :forge="forge" />
        <ForgeRack v-show="mode === 'rack'" :forge="forge" />
        <ForgeSampleLab v-show="mode === 'samples'" :forge="forge" />
        <ForgeMixHud v-show="mode === 'hud'" :forge="forge" />
      </template>
    </div>
  </div>
</template>

<script setup>
import { ref, computed, onMounted, onUnmounted, watch } from 'vue'
import { createForgeState } from '../forgeState'
import { toastErr } from '../toast'
import ForgeTracker from './ForgeTracker.vue'
import ForgeRack from './ForgeRack.vue'
import ForgeSampleLab from './ForgeSampleLab.vue'
import ForgeMixHud from './ForgeMixHud.vue'

const props = defineProps({
  initialProjectId: { type: String, default: '' },
})
const emit = defineEmits(['busy'])

const forge = createForgeState()
const state = forge.state
const mode = ref('tracker')
const showNewModal = ref(false)
const newProj = ref({ name: 'New Forge Session', bpm: 128, key: 'F minor' })

const currentBpm = computed(() => state.project?.bpm_map?.[0]?.bpm ?? 128)
const wsLabel = computed(() => {
  if (state.wsStatus === 'connected') return 'LIVE WS'
  if (state.wsStatus === 'connecting') return 'CONNECTING'
  if (state.wsStatus === 'reconnecting') return 'RECONNECTING'
  return 'OFFLINE'
})

watch(
  () => [state.busy, state.busyText],
  ([busy, label]) => emit('busy', { busy, label })
)

async function updateBpm(bpm) {
  if (!Number.isFinite(bpm) || bpm < 30 || bpm > 300) return
  try {
    await forge.sendCommands([{ op: 'set_tempo', bpm, at_beat: 0.0 }], 'human')
  } catch (e) {
    toastErr(e.message)
  }
}

async function doCreateProject() {
  try {
    await forge.createProject(newProj.value.name.trim() || 'Untitled Forge', newProj.value.bpm, newProj.value.key)
    showNewModal.value = false
  } catch (e) {
    toastErr(e.message)
  }
}

async function playOrRender() {
  if (state.lastRender?.master_library_ref) {
    await forge.playLibraryRef(state.lastRender.master_library_ref, state.project?.name || 'Master')
  } else {
    await forge.renderMaster()
  }
}

onMounted(async () => {
  await forge.loadCatalog()
  if (props.initialProjectId) {
    await forge.selectProject(props.initialProjectId)
  }
})

onUnmounted(() => {
  forge.destroy()
})
</script>

<style scoped>
.forge-shell {
  display: flex;
  flex-direction: column;
  height: calc(100vh - var(--topbar-h));
}
@media (max-width: 1024px) {
  .forge-shell {
    height: auto;
  }
}
.sub-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.7rem;
  flex-wrap: wrap;
  padding: 0.45rem 0.9rem;
  border-bottom: 1px solid var(--border);
  background: rgba(16, 21, 31, 0.85);
}
.bar-left,
.bar-right {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  flex-wrap: wrap;
}
.proj-sel {
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: 7px;
  padding: 0.28rem 0.55rem;
  font-size: 0.82rem;
  max-width: 260px;
}
.bpm-chip {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
  background: var(--bg-input);
  border: 1px solid var(--border);
  border-radius: 7px;
  padding: 0.16rem 0.4rem;
  font-size: 0.75rem;
  color: var(--muted);
}
.bpm-chip input {
  width: 50px;
  background: transparent;
  border: none;
  color: var(--gold);
  font-weight: 700;
  text-align: right;
}
.ws-pill {
  display: inline-flex;
  align-items: center;
  gap: 0.32rem;
  padding: 0.2rem 0.5rem;
  border-radius: 999px;
  font-size: 0.7rem;
  border: 1px solid var(--border);
  background: var(--bg-input);
  color: var(--muted);
}
.ws-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--muted);
}
.ws-pill.connected {
  border-color: rgba(92, 212, 139, 0.45);
  color: var(--ok);
}
.ws-pill.connected .ws-dot {
  background: var(--ok);
  box-shadow: 0 0 8px rgba(92, 212, 139, 0.8);
}
.ws-pill.reconnecting {
  color: var(--warn);
}
.ws-pill.reconnecting .ws-dot {
  background: var(--warn);
}
.btn-stop {
  background: rgba(242, 116, 124, 0.2);
  border-color: var(--err);
  color: var(--err);
}
.new-proj-bar {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  flex-wrap: wrap;
  padding: 0.5rem 0.9rem;
  background: rgba(224, 178, 81, 0.08);
  border-bottom: 1px solid var(--border);
}
.compact-inp {
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: 6px;
  padding: 0.28rem 0.55rem;
  font-size: 0.82rem;
}
.bpm-in {
  width: 78px;
}
.key-in {
  width: 110px;
}
.transport-strip {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  padding: 0.28rem 0.9rem;
  background: rgba(224, 178, 81, 0.08);
  border-bottom: 1px solid var(--border);
  font-size: 0.74rem;
}
.strip-lbl {
  color: var(--gold);
  white-space: nowrap;
}
.strip-bar {
  flex: 1;
  height: 5px;
  background: rgba(255, 255, 255, 0.08);
  border-radius: 999px;
  overflow: hidden;
}
.strip-fill {
  height: 100%;
  background: linear-gradient(90deg, #e0b251, #5cd48b);
  transition: width 0.08s linear;
}
.strip-fill.indeterminate {
  opacity: 0.65;
  animation: pulse 1.2s ease-in-out infinite;
}
.forge-body {
  flex: 1;
  min-height: 0;
  overflow: hidden;
}
.empty-hero {
  max-width: 540px;
  margin: 4rem auto;
  text-align: center;
  padding: 2rem;
  background: var(--bg-panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
}
</style>
