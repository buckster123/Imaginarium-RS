<template>
  <div class="vj-shell">
    <!-- Top Multiplayer VJ Bar -->
    <div class="sub-bar">
      <div class="bar-left">
        <select
          class="proj-sel"
          :value="state.projectId"
          @change="visual.selectProject($event.target.value)"
          aria-label="Visual Forge Project"
        >
          <option v-if="!state.projects.length" value="">No Visual Forge projects yet</option>
          <option v-for="p in state.projects" :key="p.id" :value="p.id">
            {{ p.name }} ({{ p.resolution?.[0] }}×{{ p.resolution?.[1] }} @ {{ p.target_fps }}fps)
          </option>
        </select>

        <button class="btn btn-sm" @click="showNew = !showNew">+ New</button>

        <span
          class="ws-pill mono"
          :class="state.wsStatus"
          :title="`Full-duplex WebSocket /ws/visual/${state.projectId || '...'}`"
        >
          <span class="ws-dot"></span>
          {{ state.wsStatus === 'connected' ? 'LIVE WS' : state.wsStatus }}
        </span>
      </div>

      <div class="bar-right">
        <button
          class="btn btn-sm"
          :disabled="!state.project"
          @click="openTvStage"
          title="Open zero-chrome fullscreen LAN TV stage in a new tab"
        >
          📺 TV Stage
        </button>
        <button
          class="btn btn-sm"
          :disabled="!state.project || state.busy"
          @click="visual.captureFrame(2.0)"
          title="Render single lossless PNG + Vision Telemetry to Library"
        >
          📸 Capture
        </button>
        <button
          class="btn btn-sm"
          :disabled="!state.project || state.busy"
          @click="visual.evolveLook()"
          title="Breed mutant @param shader genomes on the GPU and hot-mount the #1 winner!"
        >
          🧬 Evolve Look
        </button>
        <button
          class="btn btn-sm btn-primary"
          :disabled="!state.project || state.busy"
          @click="doRender1080p"
          title="Render deterministic 1080p 60fps audio-reactive Vulkan pass ($0)"
        >
          🎬 Render {{ renderOpts.pass }}
        </button>
        <button
          class="btn btn-sm"
          :disabled="!state.project"
          @click="visual.saveCheckpoint('vj snapshot')"
        >
          ⚑ Checkpoint
        </button>
      </div>
    </div>

    <!-- Inline New Project Creator -->
    <div v-if="showNew" class="new-bar">
      <input v-model="newForm.name" class="compact-inp" placeholder="Visual project title (e.g. DJ MC Solar Set)" />
      <select v-model="newForm.preset_id" class="compact-inp">
        <option v-for="pr in state.presets" :key="pr.id" :value="pr.id">{{ pr.name }}</option>
      </select>
      <input
        v-model="newForm.audio_source"
        class="compact-inp wide"
        placeholder="Optional audio path or library:{job_id}"
      />
      <button class="btn btn-sm btn-primary" @click="doCreate">Create</button>
      <button class="btn btn-sm btn-ghost" @click="showNew = false">Cancel</button>
    </div>

    <!-- Busy Banner -->
    <div v-if="state.busy" class="busy-bar mono">
      ● {{ state.busyText }}
    </div>

    <!-- Empty Hero -->
    <div v-if="!state.project" class="empty-hero">
      <h2>✨ Imaginarium Visual Forge Mk2</h2>
      <p class="muted">
        Pure-Rust <code>wgpu 30</code> + <code>naga 30</code> audio-reactive GPU workstation — 60 fps native WebGPU / WebGL2 browser stage synced full-duplex with AI agents and your Radeon Vulkan render engine.
      </p>
      <button class="btn btn-primary" @click="showNew = true">+ Create Visual Forge Project</button>
    </div>

    <!-- Main Split: Left 60% Live GPU Stage + Audio Transport | Right 40% Multiplayer VJ Deck -->
    <div v-else class="vj-grid">
      <section class="stage-col">
        <VisualStageCanvas
          ref="stageCanvas"
          :project="state.project"
          :shader-bundle="state.shaderBundle"
          :audio-telemetry="audioTel"
          :reactivity="state.reactivity"
          :bpm="state.bpm"
        />

        <!-- Audio Reactivity & Transport Strip -->
        <div class="audio-strip">
          <div class="audio-row">
            <div class="seg">
              <button
                class="seg-btn"
                :class="{ active: audioMode === 'track' }"
                :disabled="!hasLinkedAudio"
                @click="setAudioMode('track')"
              >
                🎵 Linked Track
              </button>
              <button
                class="seg-btn"
                :class="{ active: audioMode === 'mic' }"
                @click="toggleMic"
              >
                🎙 Live Mic
              </button>
              <button
                class="seg-btn"
                :class="{ active: audioMode === 'synthetic' }"
                @click="setAudioMode('synthetic')"
              >
                ⚡ Synth Beat
              </button>
            </div>

            <label class="mini-knob mono" title="Global Audio-Reactivity Boost (crank up for louder pop!)">
              Punch <b>{{ state.reactivity.toFixed(2) }}×</b>
              <input
                type="range"
                min="0.3"
                max="3.0"
                step="0.05"
                v-model.number="state.reactivity"
              />
            </label>

            <label class="mini-knob mono" title="Beat Clock BPM">
              BPM
              <input
                type="number"
                min="40"
                max="240"
                step="1"
                class="bpm-num"
                v-model.number="state.bpm"
              />
            </label>
          </div>

          <div v-if="hasLinkedAudio" class="audio-player-row">
            <audio
              ref="audioEl"
              class="native-audio"
              :src="audioUrl"
              controls
              crossorigin="anonymous"
              loop
              @play="onAudioPlay"
            />
          </div>
          <div v-else class="audio-link-row">
            <input
              v-model="linkAudioInput"
              class="compact-inp wide"
              placeholder="Link audio: /path/to/track.mp3 or library:{job_id}"
            />
            <button class="btn btn-sm" @click="doLinkAudio">Link Audio</button>
          </div>
        </div>

        <!-- Last Render / Capture Result Pill -->
        <div v-if="state.lastRender || state.lastCapture" class="result-strip mono">
          <template v-if="state.lastRender">
            <span>🎬 Latest Render: <b>{{ state.lastRender.library_ref }}</b></span>
            <span>{{ state.lastRender.stats.width }}×{{ state.lastRender.stats.height }}@{{ state.lastRender.stats.fps }}fps · {{ state.lastRender.stats.wall_time_s }}s wall · {{ state.lastRender.stats.avg_gpu_frame_ms }}ms GPU</span>
            <a :href="authedContentUrl(state.lastRender.job_id)" target="_blank" class="btn btn-sm">Open MP4 ↗</a>
          </template>
          <template v-else-if="state.lastCapture">
            <span>📸 Latest Capture: <b>{{ state.lastCapture.library_ref }}</b></span>
            <span>luma={{ state.lastCapture.telemetry.mean_relative_luminance.toFixed(3) }} · contrast={{ state.lastCapture.telemetry.contrast_ratio.toFixed(2) }}</span>
            <a :href="authedContentUrl(state.lastCapture.job_id)" target="_blank" class="btn btn-sm">Open PNG ↗</a>
          </template>
        </div>
      </section>

      <!-- Right Multiplayer VJ Control Deck -->
      <aside class="deck-col">
        <div class="seg deck-tabs">
          <button class="seg-btn" :class="{ active: deckTab === 'deck' }" @click="deckTab = 'deck'">
            🎛 Knobs
          </button>
          <button class="seg-btn" :class="{ active: deckTab === 'bindings' }" @click="deckTab = 'bindings'">
            ⚡ Bindings ({{ state.project.bindings?.length || 0 }})
          </button>
          <button class="seg-btn" :class="{ active: deckTab === 'wgsl' }" @click="deckTab = 'wgsl'">
            🧬 WGSL
          </button>
          <button class="seg-btn" :class="{ active: deckTab === 'io' }" @click="openIoTab">
            💡 I/O
          </button>
          <button class="seg-btn" :class="{ active: deckTab === 'events' }" @click="deckTab = 'events'">
            📡 Feed ({{ state.events.length }})
          </button>
        </div>

        <!-- TAB 1: Presets & Auto-Generated @param Knobs + LockMode -->
        <div v-if="deckTab === 'deck'" class="deck-body">
          <div class="section-lbl">MIT/Apache Showcase Presets</div>
          <div class="preset-grid">
            <button
              v-for="pr in state.presets"
              :key="pr.id"
              class="preset-card"
              :class="{ active: activePresetId === pr.id }"
              @click="visual.switchPreset(pr.id)"
            >
              <span class="preset-name">{{ pr.name }}</span>
              <span class="preset-sub">{{ pr.manifest?.params?.length || 0 }} knobs</span>
            </button>
          </div>

          <div v-if="state.anatomy.length" class="section-lbl">Post-Human SynthAnatomy (4 GPU Modes)</div>
          <div v-if="state.anatomy.length" class="preset-grid">
            <button
              v-for="a in state.anatomy"
              :key="a.id"
              class="preset-card"
              :class="{ active: activeAnatomyMode === a.mode }"
              @click="visual.switchAnatomy(a.mode)"
            >
              <span class="preset-name">{{ a.name }}</span>
              <span class="preset-sub">synth_probes · {{ a.manifest?.params?.length || 0 }} knobs</span>
            </button>
          </div>

          <div v-if="state.isf.length" class="section-lbl">MIT ISF v2.0 (naga GLSL → WGSL) &amp; Vello HUD</div>
          <div v-if="state.isf.length" class="preset-grid">
            <button
              v-for="s in state.isf"
              :key="s.id"
              class="preset-card"
              :class="{ active: activeIsfId === s.id }"
              @click="visual.loadIsf(s.id)"
            >
              <span class="preset-name">{{ s.name }}</span>
              <span class="preset-sub">ISF v2.0 · {{ s.manifest?.params?.length || 0 }} inputs</span>
            </button>
          </div>

          <div class="hud-toggle-row">
            <button
              class="btn btn-sm"
              :class="{ 'btn-primary': hasVelloHud }"
              @click="visual.toggleVectorHud(!hasVelloHud, (state.project?.name || 'DJ MC LIVE').slice(0, 24))"
            >
              {{ hasVelloHud ? '✓ Vello 2D Scope & HUD Active (Render)' : '+ Add Vello 2D Scope & HUD Overlay' }}
            </button>
          </div>

          <div class="section-lbl">
            Live Shader Knobs · Layer <code class="mono">{{ activeLayerId }}</code>
          </div>
          <div v-if="!activeParams.length" class="muted small">
            Declare <code>// @param(name, min, max, default)</code> in WGSL to auto-generate knobs.
          </div>
          <div v-else class="knob-list">
            <div v-for="spec in activeParams" :key="spec.name" class="knob-row">
              <div class="knob-head">
                <span class="knob-label">{{ spec.label || spec.name }}</span>
                <div class="knob-right">
                  <span class="mono knob-val">{{ currentParamVal(spec).toFixed(2) }}</span>
                  <button
                    class="lock-btn"
                    :class="paramLock(spec.name)"
                    @click="cycleLock(spec.name)"
                    :title="`LockMode: ${paramLock(spec.name)} (click to cycle Unlocked → SoftGuard → HardLock)`"
                  >
                    {{ lockIcon(paramLock(spec.name)) }}
                  </button>
                </div>
              </div>
              <input
                type="range"
                class="knob-slider"
                :min="spec.min"
                :max="spec.max"
                :step="(spec.max - spec.min) / 200"
                :value="currentParamVal(spec)"
                @input="onKnobDrag(spec, Number($event.target.value))"
              />
            </div>
          </div>

          <div class="section-lbl">Quick Render Window</div>
          <div class="render-opts">
            <label class="mini-field">
              Start (s)
              <input type="number" v-model.number="renderOpts.start_s" min="0" step="1" class="compact-inp sm" />
            </label>
            <label class="mini-field">
              Dur (s)
              <input type="number" v-model.number="renderOpts.duration_s" min="2" max="120" step="1" class="compact-inp sm" />
            </label>
            <label class="mini-field">
              FPS
              <select v-model.number="renderOpts.fps" class="compact-inp sm">
                <option :value="24">24</option>
                <option :value="30">30</option>
                <option :value="60">60</option>
              </select>
            </label>
            <label class="mini-field">
              Pass
              <select v-model="renderOpts.pass" class="compact-inp">
                <option value="beauty">beauty (MP4)</option>
                <option value="beauty_alpha">beauty_alpha (VP9 WebM)</option>
                <option value="edges">edges (V2V MP4)</option>
                <option value="depth">depth (Z-Map MP4)</option>
                <option value="flow">flow (Optical Flow MP4)</option>
              </select>
            </label>
          </div>
        </div>

        <!-- TAB 2: Audio Signal Binding Patcher -->
        <div v-else-if="deckTab === 'bindings'" class="deck-body">
          <div class="section-lbl">Patch Audio Telemetry → Shader Knob</div>
          <div class="patch-form">
            <select v-model="newBind.source_signal" class="compact-inp">
              <option value="audio.band.sub">audio.band.sub (20–60 Hz)</option>
              <option value="audio.band.bass">audio.band.bass (60–250 Hz)</option>
              <option value="audio.band.low_mid">audio.band.low_mid</option>
              <option value="audio.band.mid">audio.band.mid (500–2k Hz)</option>
              <option value="audio.band.upper_mid">audio.band.upper_mid</option>
              <option value="audio.band.presence">audio.band.presence (4–8k Hz)</option>
              <option value="audio.band.air">audio.band.air (8–18k Hz)</option>
              <option value="lookahead.drop_urgency">lookahead.drop_urgency</option>
            </select>
            <select v-model="newBind.param_name" class="compact-inp">
              <option v-for="spec in activeParams" :key="spec.name" :value="spec.name">
                {{ spec.label || spec.name }} ({{ spec.min }}..{{ spec.max }})
              </option>
            </select>
            <div class="patch-row2">
              <input type="number" v-model.number="newBind.min" step="0.1" class="compact-inp sm" placeholder="Min" />
              <input type="number" v-model.number="newBind.max" step="0.1" class="compact-inp sm" placeholder="Max" />
              <select v-model="newBind.curve" class="compact-inp">
                <option value="attack_release">Attack/Release</option>
                <option value="smoothstep">Smoothstep</option>
                <option value="exp">Exp Punch</option>
                <option value="linear">Linear</option>
              </select>
              <button class="btn btn-sm btn-primary" @click="addBinding">+ Patch</button>
            </div>
          </div>

          <div class="section-lbl">Active Bindings</div>
          <div v-if="!(state.project.bindings || []).length" class="muted small">
            No custom bindings yet (presets already respond natively to all 7 bands + drop urgency!).
          </div>
          <div v-else class="bind-list">
            <div v-for="b in state.project.bindings" :key="b.id" class="bind-item">
              <div class="mono bind-main">
                <span class="sig">{{ b.source_signal }}</span> → <span class="tgt">{{ shortTarget(b.target_path) }}</span>
              </div>
              <div class="bind-meta mono">
                [{{ b.range?.[0] }}..{{ b.range?.[1] }}] · {{ b.curve?.kind || 'linear' }}
                <button class="btn-xs" @click="removeBinding(b.id)">✕</button>
              </div>
            </div>
          </div>
        </div>

        <!-- TAB 3: Live Self-Healing WGSL Editor -->
        <div v-else-if="deckTab === 'wgsl'" class="deck-body wgsl-body">
          <div class="wgsl-head">
            <span class="section-lbl">Live WGSL Fragment Shader (Ctrl+Enter)</span>
            <button class="btn btn-sm btn-primary" @click="compileWgsl">⚡ Compile &amp; Hot-Swap</button>
          </div>
          <textarea
            v-model="wgslDraft"
            class="wgsl-editor mono"
            spellcheck="false"
            @keydown.ctrl.enter.prevent="compileWgsl"
          ></textarea>
          <div v-if="state.lastWgslDiagnostics.length" class="diag-box mono">
            <div v-for="(d, idx) in state.lastWgslDiagnostics" :key="idx">
              line {{ d.line }}:{{ d.col }} — {{ d.message }}
            </div>
          </div>
        </div>

        <!-- TAB 4: Phase V5 Pro VJ I/O & Room Lighting (OSC, Art-Net, sACN, WLED DDP, MIDI) -->
        <div v-else-if="deckTab === 'io'" class="deck-body">
          <div class="section-lbl">Room Lighting Sync (WLED DDP / Art-Net 4 / sACN E1.31)</div>
          <div class="patch-form">
            <div class="patch-row2">
              <select v-model="ioForm.protocol" class="compact-inp">
                <option value="wled_ddp">WLED DDP (:4048)</option>
                <option value="artnet">Art-Net 4 (:6454)</option>
                <option value="sacn">sACN E1.31 (:5568)</option>
              </select>
              <input v-model="ioForm.dmxTarget" class="compact-inp wide" placeholder="192.168.0.50:4048" />
            </div>
            <div class="patch-row2">
              <input type="color" v-model="ioForm.colorHex" class="compact-inp sm" title="Lighting color" />
              <label class="mini-knob mono">
                Dim <b>{{ Math.round(ioForm.brightness * 100) }}%</b>
                <input type="range" min="0" max="1" step="0.05" v-model.number="ioForm.brightness" />
              </label>
              <button class="btn btn-sm btn-primary" @click="sendLights(false)">💡 Send Color</button>
              <button class="btn btn-sm" @click="sendLights(true)" title="Sample live GPU dominant color and sync lights">
                ✨ Sync From Stage
              </button>
            </div>
          </div>

          <div class="section-lbl" style="margin-top: 0.5rem">Send UDP OSC Message (rosc 0.11)</div>
          <div class="patch-form">
            <div class="patch-row2">
              <input v-model="ioForm.oscTarget" class="compact-inp" placeholder="127.0.0.1:9000" />
              <input v-model="ioForm.oscAddr" class="compact-inp wide" placeholder="/visual/param/bg/glow_intensity" />
              <input type="number" v-model.number="ioForm.oscVal" step="0.1" class="compact-inp sm" />
              <button class="btn btn-sm" @click="sendOsc">Send OSC</button>
            </div>
          </div>

          <div v-if="ioCaps" class="section-lbl" style="margin-top: 0.5rem">Node I/O Capabilities</div>
          <div v-if="ioCaps" class="ev-list mono">
            <div v-for="(val, key) in ioCapRows" :key="key" class="ev-item">
              <span class="ev-tag">{{ val.available ? '●' : '○' }} {{ key }}</span>
              <span class="ev-msg">{{ val.detail }}</span>
            </div>
          </div>
        </div>

        <!-- TAB 5: Full-Duplex Events & Checkpoints -->
        <div v-else class="deck-body">
          <div class="section-lbl">Checkpoints ({{ state.checkpoints.length }})</div>
          <div v-if="!state.checkpoints.length" class="muted small">No checkpoints saved yet.</div>
          <div v-else class="chk-list">
            <div v-for="c in state.checkpoints" :key="c.checkpoint_id" class="chk-item">
              <div>
                <b>{{ c.label }}</b>
                <div class="mono muted tiny">{{ c.checkpoint_id }}</div>
              </div>
              <button class="btn btn-sm" @click="visual.rollback(c.checkpoint_id)">↺ Restore</button>
            </div>
          </div>

          <div class="section-lbl" style="margin-top: 0.9rem">Full-Duplex Event Feed</div>
          <div class="ev-list mono">
            <div v-for="(ev, idx) in state.events" :key="idx" class="ev-item" :class="ev.event">
              <span class="ev-tag">{{ ev.event }}</span>
              <span class="ev-msg">{{ formatEvent(ev) }}</span>
            </div>
          </div>
        </div>
      </aside>
    </div>
  </div>
</template>

<script setup>
import { ref, computed, watch, onMounted, onUnmounted } from 'vue'
import { api, authedContentUrl } from '../api'
import { visual, visualState as state } from '../visualState'
import { LiveAudioTelemetry } from '../visualEngine'
import { toastErr, toastOk } from '../toast'
import VisualStageCanvas from './VisualStageCanvas.vue'

const props = defineProps({
  initialProjectId: { type: String, default: '' },
})

const stageCanvas = ref(null)
const audioEl = ref(null)
const audioTel = new LiveAudioTelemetry()
const showNew = ref(false)
const deckTab = ref('deck')
const audioMode = ref('synthetic')
const linkAudioInput = ref('')
const wgslDraft = ref('')

const newForm = ref({
  name: '',
  preset_id: 'aurora_ribbon',
  audio_source: '',
})

const renderOpts = ref({
  start_s: 0,
  duration_s: 15,
  fps: 60,
  pass: 'beauty',
})

const ioCaps = ref(null)
const ioForm = ref({
  protocol: 'wled_ddp',
  dmxTarget: '127.0.0.1:4048',
  colorHex: '#eeba58',
  brightness: 1.0,
  oscTarget: '127.0.0.1:9000',
  oscAddr: '/visual/param/bg/glow_intensity',
  oscVal: 1.5,
})

const ioCapRows = computed(() => {
  if (!ioCaps.value) return {}
  const { osc, artnet, sacn, wled_ddp, midi, lan_tv_stage, omt, syphon, spout2 } = ioCaps.value
  return { osc, artnet, sacn, wled_ddp, midi, lan_tv_stage, omt, syphon, spout2 }
})

async function openIoTab() {
  deckTab.value = 'io'
  if (!ioCaps.value) {
    try {
      const res = await api.visualIoStatus()
      ioCaps.value = res.capabilities
    } catch {}
  }
}

async function sendLights(fromStage) {
  try {
    if (fromStage && state.projectId) {
      const res = await api.visualSyncLights(state.projectId, {
        protocol: ioForm.value.protocol,
        target: ioForm.value.dmxTarget,
        brightness: ioForm.value.brightness,
      })
      toastOk(`Synced ${res.sync.color_hex} → ${ioForm.value.dmxTarget} (${res.sync.packets.length} pkt)`)
    } else {
      const res = await api.visualIoDmx({
        protocol: ioForm.value.protocol,
        target: ioForm.value.dmxTarget,
        universe: 1,
        color_hex: ioForm.value.colorHex,
        brightness: ioForm.value.brightness,
      })
      toastOk(`Sent ${res.lighting.protocol} (${res.lighting.bytes_sent}B → ${res.lighting.target})`)
    }
  } catch (e) {
    toastErr(`Lighting send failed: ${e.message}`)
  }
}

async function sendOsc() {
  try {
    const res = await api.visualIoOsc({
      target: ioForm.value.oscTarget,
      address: ioForm.value.oscAddr,
      args: [Number(ioForm.value.oscVal)],
    })
    toastOk(`OSC sent ${res.osc.address} (${res.osc.bytes_sent}B)`)
  } catch (e) {
    toastErr(`OSC send failed: ${e.message}`)
  }
}

const newBind = ref({
  source_signal: 'audio.band.sub',
  param_name: '',
  min: 0.3,
  max: 2.0,
  curve: 'attack_release',
})

const activeLayer = computed(
  () =>
    state.project?.layers?.find((l) => l.enabled && l.source?.kind !== 'vector_overlay') ||
    state.project?.layers?.[0] ||
    null
)
const activeLayerId = computed(() => activeLayer.value?.id || 'bg')
const activePresetId = computed(() =>
  activeLayer.value?.source?.kind === 'builtin_preset'
    ? activeLayer.value.source.preset_id
    : ''
)
const activeAnatomyMode = computed(() =>
  activeLayer.value?.source?.kind === 'synth_anatomy'
    ? activeLayer.value.source.mode
    : ''
)
const activeIsfId = computed(() =>
  activeLayer.value?.source?.kind === 'isf_shader'
    ? activeLayer.value.source.isf_path
    : ''
)
const hasVelloHud = computed(() =>
  (state.project?.layers || []).some((l) => l.enabled && l.source?.kind === 'vector_overlay')
)
const activeParams = computed(
  () => state.shaderBundle?.bundle?.manifest?.params || activeLayer.value?.manifest?.params || []
)
const hasLinkedAudio = computed(
  () => !!(state.project?.linked_audio_source || state.project?.linked_audio_project)
)
const audioUrl = computed(() => (state.projectId ? api.visualAudioUrl(state.projectId) : ''))

const localKnobValues = ref({})

watch(
  () => state.shaderBundle?.user_code,
  (code) => {
    if (typeof code === 'string' && code.length > 0) {
      wgslDraft.value = code
    }
  },
  { immediate: true }
)

watch(
  activeParams,
  (params) => {
    if (params.length && !params.some((p) => p.name === newBind.value.param_name)) {
      newBind.value.param_name = params[0].name
      newBind.value.min = params[0].min
      newBind.value.max = params[0].max
    }
  },
  { immediate: true }
)

watch(
  () => state.project,
  () => {
    localKnobValues.value = {}
  }
)

function currentParamVal(spec) {
  if (typeof localKnobValues.value[spec.name] === 'number') {
    return localKnobValues.value[spec.name]
  }
  const u = activeLayer.value?.source?.uniforms
  if (u && typeof u[spec.name] === 'number') return u[spec.name]
  return spec.default ?? 0
}

function onKnobDrag(spec, val) {
  localKnobValues.value = { ...localKnobValues.value, [spec.name]: val }
  stageCanvas.value?.setLocalUniform(spec.name, val)
  visual.setParamLive(activeLayerId.value, spec.name, val)
}

function paramLock(paramName) {
  const path = `scene.layer.${activeLayerId.value}.uniform.${paramName}`
  return state.project?.locks?.[path] || 'unlocked'
}

function lockIcon(mode) {
  if (mode === 'hard_lock') return '🔒'
  if (mode === 'soft_guard') return '🛡'
  return '🔓'
}

function cycleLock(paramName) {
  const path = `scene.layer.${activeLayerId.value}.uniform.${paramName}`
  const cur = paramLock(paramName)
  const next = cur === 'unlocked' ? 'soft_guard' : cur === 'soft_guard' ? 'hard_lock' : 'unlocked'
  visual.toggleLock(path, next)
}

function setAudioMode(mode) {
  audioMode.value = mode
  audioTel.setMode(mode)
  if (mode === 'track' && audioEl.value) {
    audioTel.attachAudioElement(audioEl.value)
    audioEl.value.play().catch(() => {})
  }
}

function onAudioPlay() {
  if (audioEl.value) {
    audioTel.attachAudioElement(audioEl.value)
    audioMode.value = 'track'
  }
}

async function toggleMic() {
  if (audioMode.value === 'mic') {
    setAudioMode('synthetic')
    return
  }
  try {
    await audioTel.enableMic()
    audioMode.value = 'mic'
    toastOk('Live microphone FFT reactivity enabled')
  } catch (e) {
    toastErr(`Mic access denied: ${e.message}`)
  }
}

async function doCreate() {
  const name = newForm.value.name.trim() || 'Visual Forge Session'
  const created = await visual.createProject({
    name,
    width: 1920,
    height: 1080,
    fps: 60,
    preset_id: newForm.value.preset_id,
    audio_source: newForm.value.audio_source.trim() || undefined,
  })
  if (created) {
    showNew.value = false
    newForm.value.name = ''
    newForm.value.audio_source = ''
  }
}

async function doLinkAudio() {
  const src = linkAudioInput.value.trim()
  if (!src) return
  await visual.sendCommands([{ op: 'link_audio', audio_source: src }], 'human')
  linkAudioInput.value = ''
  toastOk('Linked audio source to project')
}

async function addBinding() {
  if (!newBind.value.param_name) return
  const curveObj =
    newBind.value.curve === 'attack_release'
      ? { kind: 'attack_release', attack_ms: 14, release_ms: 130 }
      : newBind.value.curve === 'exp'
        ? { kind: 'exp', power: 2.0 }
        : { kind: newBind.value.curve }
  const id = `bind_${Date.now().toString(36)}`
  await visual.sendCommands(
    [
      {
        op: 'upsert_binding',
        binding: {
          id,
          source_signal: newBind.value.source_signal,
          target_path: `scene.layer.${activeLayerId.value}.uniform.${newBind.value.param_name}`,
          range: [Number(newBind.value.min), Number(newBind.value.max)],
          curve: curveObj,
          enabled: true,
        },
      },
    ],
    'human'
  )
}

async function removeBinding(bindingId) {
  await visual.sendCommands([{ op: 'remove_binding', binding_id: bindingId }], 'human')
}

function shortTarget(path) {
  const parts = String(path || '').split('.')
  return parts[parts.length - 1] || path
}

async function compileWgsl() {
  await visual.evalWgsl(wgslDraft.value, activeLayerId.value, 1)
}

function openTvStage() {
  if (!state.projectId) return
  const url = `${window.location.origin}${window.location.pathname}#/vj/stage/${state.projectId}`
  window.open(url, '_blank')
}

async function doRender1080p() {
  await visual.renderClip({
    start_s: renderOpts.value.start_s,
    duration_s: renderOpts.value.duration_s,
    fps: renderOpts.value.fps,
    pass: renderOpts.value.pass,
    width: 1920,
    height: 1080,
  })
}

function formatEvent(ev) {
  if (ev.detail) return ev.detail
  if (ev.error) return ev.error
  if (ev.label) return ev.label
  if (ev.library_job_id) return `library:${ev.library_job_id} (${ev.frames}f ${ev.pass})`
  if (ev.layer_id) return `layer ${ev.layer_id} (${ev.param_count ?? 0} knobs)`
  if (ev.path) return `${ev.path} → ${ev.mode || ev.value}`
  return ev.message || ''
}

onMounted(async () => {
  await visual.refreshCatalog(props.initialProjectId)
})

onUnmounted(() => {
  audioTel.disableMic()
  visual.disconnect()
})
</script>

<style scoped>
.vj-shell {
  display: flex;
  flex-direction: column;
  height: calc(100vh - var(--topbar-h));
  overflow: hidden;
}

.sub-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  flex-wrap: wrap;
  padding: 0.5rem 1rem;
  background: var(--surface);
  border-bottom: 1px solid var(--border);
}

.bar-left,
.bar-right {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  flex-wrap: wrap;
}

.proj-sel {
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  padding: 0.35rem 0.65rem;
  min-width: 240px;
}

.ws-pill {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  font-size: 0.72rem;
  padding: 0.22rem 0.55rem;
  border-radius: 999px;
  border: 1px solid var(--border-strong);
  color: var(--muted);
}

.ws-pill.connected {
  color: var(--ok);
  border-color: rgba(92, 212, 139, 0.45);
}

.ws-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: currentColor;
}

.new-bar {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.55rem 1rem;
  background: var(--bg-elev);
  border-bottom: 1px solid var(--border);
}

.busy-bar {
  padding: 0.35rem 1rem;
  background: rgba(224, 178, 81, 0.14);
  border-bottom: 1px solid var(--gold-dim);
  color: var(--gold);
  font-size: 0.78rem;
}

.compact-inp {
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  padding: 0.32rem 0.55rem;
  font-size: 0.82rem;
}

.compact-inp.wide {
  flex: 1;
  min-width: 200px;
}

.compact-inp.sm {
  width: 76px;
}

.empty-hero {
  margin: auto;
  text-align: center;
  max-width: 540px;
  padding: 2rem;
}

.vj-grid {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(0, 1.45fr) minmax(320px, 0.95fr);
  gap: 0.9rem;
  padding: 0.85rem 1rem;
  overflow: hidden;
}

@media (max-width: 1024px) {
  .vj-grid {
    grid-template-columns: 1fr;
    overflow-y: auto;
  }
}

.stage-col {
  display: flex;
  flex-direction: column;
  gap: 0.7rem;
  min-height: 0;
  overflow-y: auto;
}

.audio-strip {
  display: flex;
  flex-direction: column;
  gap: 0.55rem;
  padding: 0.65rem 0.8rem;
  background: var(--bg-panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
}

.audio-row,
.audio-link-row {
  display: flex;
  align-items: center;
  gap: 0.7rem;
  flex-wrap: wrap;
}

.mini-knob {
  display: inline-flex;
  align-items: center;
  gap: 0.45rem;
  font-size: 0.76rem;
  color: var(--muted);
}

.mini-knob b {
  color: var(--gold);
}

.bpm-num {
  width: 62px;
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: 6px;
  padding: 0.18rem 0.35rem;
  color: var(--text);
}

.native-audio {
  width: 100%;
  height: 36px;
}

.result-strip {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.65rem;
  flex-wrap: wrap;
  padding: 0.5rem 0.75rem;
  background: rgba(92, 212, 139, 0.08);
  border: 1px solid rgba(92, 212, 139, 0.32);
  border-radius: var(--radius-sm);
  font-size: 0.76rem;
}

.deck-col {
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--bg-panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  overflow: hidden;
}

.deck-tabs {
  margin: 0.55rem;
}

.deck-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 0.45rem 0.75rem 0.85rem;
  display: flex;
  flex-direction: column;
  gap: 0.65rem;
}

.section-lbl {
  font-size: 0.72rem;
  text-transform: uppercase;
  letter-spacing: 0.07em;
  color: var(--muted);
  font-weight: 600;
}

.preset-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0.45rem;
}

.preset-card {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 0.12rem;
  padding: 0.5rem 0.65rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-strong);
  background: var(--bg-elev);
  cursor: pointer;
  text-align: left;
}

.preset-card.active {
  border-color: var(--gold);
  background: var(--gold-soft);
}

.preset-name {
  font-weight: 600;
  font-size: 0.82rem;
}

.preset-sub {
  font-size: 0.7rem;
  color: var(--muted);
}

.knob-list {
  display: flex;
  flex-direction: column;
  gap: 0.6rem;
}

.knob-row {
  padding: 0.5rem 0.65rem;
  border-radius: var(--radius-sm);
  background: var(--bg-input);
  border: 1px solid var(--border);
}

.knob-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 0.3rem;
}

.knob-label {
  font-size: 0.82rem;
  font-weight: 500;
}

.knob-right {
  display: flex;
  align-items: center;
  gap: 0.4rem;
}

.knob-val {
  font-size: 0.76rem;
  color: var(--gold);
}

.knob-slider {
  width: 100%;
  accent-color: var(--gold);
}

.lock-btn {
  border: 1px solid var(--border-strong);
  background: var(--bg-elev);
  border-radius: 6px;
  padding: 0.1rem 0.35rem;
  cursor: pointer;
  font-size: 0.75rem;
}

.lock-btn.hard_lock {
  border-color: var(--err);
  background: rgba(242, 116, 124, 0.16);
}

.lock-btn.soft_guard {
  border-color: var(--warn);
  background: rgba(235, 185, 104, 0.16);
}

.render-opts {
  display: flex;
  gap: 0.6rem;
  flex-wrap: wrap;
}

.mini-field {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  font-size: 0.74rem;
  color: var(--muted);
}

.patch-form {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
}

.patch-row2 {
  display: flex;
  gap: 0.4rem;
  flex-wrap: wrap;
  align-items: center;
}

.bind-list,
.chk-list,
.ev-list {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}

.bind-item,
.chk-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  padding: 0.45rem 0.6rem;
  border-radius: var(--radius-sm);
  background: var(--bg-input);
  border: 1px solid var(--border);
  font-size: 0.78rem;
}

.sig {
  color: #48daf4;
}

.tgt {
  color: var(--gold);
}

.btn-xs {
  border: 1px solid var(--border-strong);
  background: transparent;
  border-radius: 4px;
  padding: 0.08rem 0.32rem;
  cursor: pointer;
  margin-left: 0.4rem;
}

.wgsl-body {
  height: 100%;
}

.wgsl-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.wgsl-editor {
  flex: 1;
  min-height: 280px;
  width: 100%;
  resize: none;
  background: #080b11;
  color: #dce8ff;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  padding: 0.6rem;
  font-size: 0.76rem;
  line-height: 1.45;
}

.diag-box {
  padding: 0.5rem 0.65rem;
  border-radius: var(--radius-sm);
  background: rgba(242, 116, 124, 0.14);
  border: 1px solid rgba(242, 116, 124, 0.5);
  color: #ffb8be;
  font-size: 0.74rem;
}

.ev-item {
  display: flex;
  gap: 0.45rem;
  font-size: 0.72rem;
  padding: 0.28rem 0.45rem;
  border-radius: 6px;
  background: var(--bg-input);
}

.ev-tag {
  color: var(--gold);
  font-weight: 600;
  white-space: nowrap;
}

.ev-item.shader_error .ev-tag {
  color: var(--err);
}

.ev-item.shader_compiled .ev-tag {
  color: var(--ok);
}

.small {
  font-size: 0.8rem;
}

.tiny {
  font-size: 0.68rem;
}
</style>
