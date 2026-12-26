<template>
  <div class="workstation vf-workstation">
    <!-- Left Rail -->
    <aside class="rail">
      <div class="rail-scroll">
        <div class="seg mode-seg">
          <button
            class="seg-btn"
            :class="{ active: subTab === 'chain' }"
            @click="subTab = 'chain'"
          >
            ⛓ Chain
          </button>
          <button
            class="seg-btn"
            :class="{ active: subTab === 'lora' }"
            @click="subTab = 'lora'"
          >
            🧬 LoRA Lab
          </button>
          <button
            class="seg-btn"
            :class="{ active: subTab === 'dsp' }"
            @click="subTab = 'dsp'"
          >
            📈 Audio &amp; Masks
          </button>
        </div>

        <!-- TAB 1: MULTI-CLIP CHAIN PROJECTS -->
        <template v-if="subTab === 'chain'">
          <div class="field">
            <div class="field-head">
              <label>Active Video-Forge Project</label>
              <button type="button" class="btn btn-sm btn-ghost" @click="refreshProjects">
                ↻ Refresh
              </button>
            </div>
            <select v-model="selectedProjectId" @change="loadSelectedProject">
              <option value="">+ Create new chain project below…</option>
              <option v-for="p in projects" :key="p.id" :value="p.id">
                {{ p.name }} ({{ p.source_count }}S / {{ p.bridge_count }}B · {{ p.dirty_count }} dirty)
              </option>
            </select>
          </div>

          <div v-if="project" class="voices-box">
            <div class="field-head" style="margin-bottom: 0.35rem">
              <span class="voices-title" style="margin: 0">Checkpoints &amp; Reroll Note</span>
              <button type="button" class="btn btn-sm btn-ghost" @click="saveCheckpoint">
                + Save Snapshot
              </button>
            </div>
            <div class="grid-2" v-if="checkpoints.length">
              <select v-model="selectedCheckpointId">
                <option value="">Select checkpoint…</option>
                <option v-for="c in checkpoints" :key="c.checkpoint_id" :value="c.checkpoint_id">
                  {{ c.label || c.checkpoint_id }}
                </option>
              </select>
              <button
                type="button"
                class="btn btn-sm"
                :disabled="!selectedCheckpointId || busy"
                @click="rollbackCheckpoint"
              >
                Rollback
              </button>
            </div>
            <div class="field" style="margin-top: 0.45rem">
              <label>Timestamped Note (SEC:NOTE → auto-maps to slot)</label>
              <input v-model="rerollNoteSpec" placeholder="4.2:sharpen neon reflection on seam" />
            </div>
          </div>

          <div class="voices-box control-box">
            <div class="voices-title">New [S_i] ⇄ [B_k] Chain Project</div>
            <div class="field">
              <label>Project Name</label>
              <input v-model="newName" placeholder="Midnight Meridian · Act I" />
            </div>
            <div class="grid-2">
              <div class="field">
                <label>Video Model</label>
                <select v-model="newModel">
                  <option value="minimax-h3-omni">minimax-h3-omni (vLLM-Omni :8813)</option>
                  <option value="minimax-h3-max">minimax-h3-max (fal.ai)</option>
                  <option value="ltx-2.5">ltx-2.5 (Indie-Safe 48kHz)</option>
                  <option value="wan22-i2v-a14b">wan22-i2v-a14b (Apache 2.0)</option>
                  <option value="grok-imagine-video-1.5">grok-imagine-video-1.5</option>
                </select>
              </div>
              <div class="field">
                <label>Bridge Strategy</label>
                <select v-model="newBridgeStrategy">
                  <option value="endpoint_fl2va">endpoint_fl2va (Universal FLF)</option>
                  <option value="continue_from_chain">continue_from_chain (22f VRAM tail)</option>
                  <option value="timeline_guide_clips">timeline_guide_clips (Base H3 0/-22)</option>
                  <option value="latent_mask_seam">latent_mask_seam (1/256 AdaLN cosine)</option>
                </select>
              </div>
            </div>
            <div class="grid-2">
              <div class="field">
                <label>Source Window (5+17k)</label>
                <input v-model.number="newWindowFrames" type="number" min="22" step="17" />
              </div>
              <div class="field">
                <label>Bridge Window (5+17k)</label>
                <input v-model.number="newBridgeFrames" type="number" min="39" step="17" />
              </div>
            </div>
            <div class="grid-2">
              <div class="field">
                <label>Master Audio (optional)</label>
                <input v-model="newMasterAudio" placeholder="library:<song_job_id>" />
              </div>
              <div class="field">
                <label>LoRA Stack (loras/)</label>
                <input v-model="newLoraSpecs" placeholder="style.safetensors:0.75" />
              </div>
            </div>
            <label class="check">
              <input type="checkbox" v-model="newLoopAll" />
              Close N → 1 seamless infinite loop (auto-trims opening overlap)
            </label>

            <div class="sources-editor">
              <div class="field-head" style="margin-bottom: 0.35rem">
                <label>Source Anchors ({{ newSources.length }})</label>
                <button type="button" class="btn btn-sm btn-ghost" @click="addNewSource">
                  + Add Slot
                </button>
              </div>
              <div v-for="(s, idx) in newSources" :key="idx" class="src-row">
                <div class="field-head">
                  <span class="mono gold" style="font-size: 0.75rem">S{{ idx }}</span>
                  <button
                    v-if="newSources.length > 1"
                    type="button"
                    class="btn btn-sm btn-ghost"
                    @click="newSources.splice(idx, 1)"
                  >
                    ✕
                  </button>
                </div>
                <input
                  v-model="s.anchor_media"
                  placeholder="Anchor frame/clip: library:<job_id> (optional)"
                  style="margin-bottom: 0.28rem"
                />
                <input
                  v-model="s.prompt"
                  placeholder="Prompt or user guidance (or fill via Gemini Auto-Prompt)"
                />
              </div>
            </div>

            <button
              type="button"
              class="btn btn-primary"
              style="width: 100%; margin-top: 0.55rem"
              :disabled="busy"
              @click="createProject"
            >
              Create Video-Forge Chain Project
            </button>
          </div>
        </template>

        <!-- TAB 2: H3 LORA SURGEON & COMPOSER -->
        <template v-else-if="subTab === 'lora'">
          <div class="voices-box">
            <div class="field-head" style="margin-bottom: 0.35rem">
              <span class="voices-title" style="margin: 0">Confined loras/ (.safetensors)</span>
              <button type="button" class="btn btn-sm btn-ghost" @click="refreshLoras">
                ↻ Scan
              </button>
            </div>
            <div v-if="!loras.length" class="muted" style="font-size: 0.8rem; padding: 0.3rem 0">
              No .safetensors files in {IMAGINARIUM_HOME}/loras/ yet.
            </div>
            <div v-for="l in loras" :key="l.file_name" class="lora-item">
              <span class="mono" style="font-size: 0.76rem">{{ l.file_name }}</span>
              <button type="button" class="btn btn-sm btn-ghost" @click="inspectLora(l.file_name)">
                Inspect
              </button>
            </div>
          </div>

          <div class="voices-box control-box">
            <div class="voices-title">Selective 52-Block / Refiner Surgery</div>
            <div class="grid-2">
              <div class="field">
                <label>Source LoRA</label>
                <input v-model="exportSource" placeholder="full_h3.safetensors" />
              </div>
              <div class="field">
                <label>Output Filename</label>
                <input v-model="exportOutput" placeholder="motion_34_37.safetensors" />
              </div>
            </div>
            <div class="grid-2">
              <div class="field">
                <label>Block / Component Preset</label>
                <select v-model="exportPreset">
                  <option value="late_mlp_refiner">late_mlp_refiner (35-49 + refiner)</option>
                  <option value="motion_peak_34_37">motion_peak_34_37 (blocks 34-37)</option>
                  <option value="mid_style_12_32">mid_style_12_32 (blocks 12-32)</option>
                  <option value="main_blocks_only">main_blocks_only (0-49, no refiner)</option>
                  <option value="attn_only">attn_only (qkv + out)</option>
                  <option value="mlp_only">mlp_only (fc1 + fc2)</option>
                  <option value="full">full (all 208 targets)</option>
                </select>
              </div>
              <div class="field">
                <label>Baked Strength</label>
                <input v-model.number="exportStrength" type="number" step="0.05" />
              </div>
            </div>
            <label class="check">
              <input type="checkbox" v-model="exportOverwrite" />
              Overwrite output if it exists
            </label>
            <button
              type="button"
              class="btn btn-primary"
              style="width: 100%; margin-bottom: 0.45rem"
              :disabled="busy || !exportSource.trim() || !exportOutput.trim()"
              @click="runLoraExport"
            >
              Export Selective H3 LoRA
            </button>
          </div>

          <div class="voices-box">
            <div class="voices-title">Multi-LoRA Rank-Concatenated Composer</div>
            <div class="field">
              <label>Contributors (one per line: file.safetensors:strength[:preset])</label>
              <textarea
                v-model="composeLines"
                rows="3"
                placeholder="style.safetensors:0.75:mid_style_12_32&#10;motion.safetensors:0.60:motion_peak_34_37"
              />
            </div>
            <div class="grid-2">
              <div class="field">
                <label>Output Filename</label>
                <input v-model="composeOutput" placeholder="composed_combo.safetensors" />
              </div>
              <div class="field">
                <label>Output Dtype</label>
                <select v-model="composeDtype">
                  <option value="">auto-promote</option>
                  <option value="BF16">BF16</option>
                  <option value="F16">F16</option>
                  <option value="F32">F32</option>
                </select>
              </div>
            </div>
            <button
              type="button"
              class="btn"
              style="width: 100%; margin-bottom: 0.4rem"
              :disabled="busy || !composeLines.trim() || !composeOutput.trim()"
              @click="runLoraCompose"
            >
              Compose Combined .safetensors
            </button>
          </div>
        </template>

        <!-- TAB 3: TIMELINE, AUDIO ENVELOPE & EDT SPATIAL MASKS -->
        <template v-else>
          <div class="voices-box control-box">
            <div class="voices-title">H3 5+17k &amp; 40 Hz Timeline Planner</div>
            <div class="grid-3">
              <div class="field">
                <label>Anchors</label>
                <input v-model.number="planAnchors" type="number" min="1" />
              </div>
              <div class="field">
                <label>Window</label>
                <input v-model.number="planWindow" type="number" min="22" step="17" />
              </div>
              <div class="field">
                <label>Overlap</label>
                <input v-model.number="planContext" type="number" min="5" step="17" />
              </div>
            </div>
            <div class="grid-2">
              <div class="field">
                <label>Sigma Schedule</label>
                <select v-model="planSigma">
                  <option value="t2v_balanced_7">t2v_balanced_7</option>
                  <option value="t2v_max_surreal_6">t2v_max_surreal_6</option>
                  <option value="t2v_safest_8">t2v_safest_8</option>
                  <option value="i2v_surreal_7">i2v_surreal_7</option>
                  <option value="i2v_safe_surreal_8">i2v_safe_surreal_8</option>
                </select>
              </div>
              <label class="check" style="margin-top: 1.35rem">
                <input type="checkbox" v-model="planLoop" />
                Loop N → 1
              </label>
            </div>
            <button
              type="button"
              class="btn btn-sm"
              style="width: 100%; margin-bottom: 0.4rem"
              :disabled="busy"
              @click="runTimelinePlan"
            >
              Compute 5+17k / 40 Hz Plan
            </button>
          </div>

          <div class="voices-box">
            <div class="voices-title">Audio-Reactive (1,4,4,4,4) Envelope</div>
            <div class="field">
              <label>Audio Source (library:{job_id})</label>
              <input v-model="envAudioSource" placeholder="library:<track_or_stem_id>" />
            </div>
            <div class="grid-2">
              <div class="field">
                <label>Mode</label>
                <select v-model="envMode">
                  <option value="onset_bass">onset_bass (30-180 Hz kicks)</option>
                  <option value="onset_full">onset_full (30-8000 Hz)</option>
                  <option value="bass_energy">bass_energy</option>
                  <option value="rms_energy">rms_energy</option>
                  <option value="hybrid">hybrid (0.65 bass + 0.35 RMS)</option>
                </select>
              </div>
              <div class="field">
                <label>Frames (24 fps)</label>
                <input v-model.number="envFrames" type="number" min="5" />
              </div>
            </div>
            <button
              type="button"
              class="btn btn-sm"
              style="width: 100%; margin-bottom: 0.4rem"
              :disabled="busy || !envAudioSource.trim()"
              @click="runAudioEnvelope"
            >
              Extract Envelope &amp; 960×360 PNG Chart
            </button>
          </div>

          <div class="voices-box">
            <div class="voices-title">O(W×H) 2D EDT Spatial Mask Profiler</div>
            <div class="field">
              <label>Binary PNG Mask (library:{job_id})</label>
              <input v-model="maskSource" placeholder="library:<mask_png_id>" />
            </div>
            <div class="grid-3">
              <div class="field">
                <label>Mode</label>
                <select v-model="maskMode">
                  <option value="interior_gradient">interior_gradient</option>
                  <option value="outward_overlap">outward_overlap</option>
                  <option value="gaussian">gaussian</option>
                  <option value="average_inside">average_inside</option>
                  <option value="original">original</option>
                </select>
              </div>
              <div class="field">
                <label>Inward px</label>
                <input v-model.number="maskTransition" type="number" min="0" />
              </div>
              <div class="field">
                <label>Outer px</label>
                <input v-model.number="maskOuterFade" type="number" min="0" />
              </div>
            </div>
            <button
              type="button"
              class="btn btn-sm"
              style="width: 100%; margin-bottom: 0.4rem"
              :disabled="busy || !maskSource.trim()"
              @click="runMaskProfile"
            >
              Profile Mask &amp; Render 3-Panel Preview
            </button>
          </div>
        </template>

        <p v-if="error" class="err" style="font-size: 0.8rem">{{ error }}</p>
      </div>
    </aside>

    <!-- Right Stage -->
    <section class="stage-pane vf-stage">
      <div class="stage-bar">
        <div class="stage-meta">
          <template v-if="subTab === 'chain' && project">
            <span class="badge done">{{ project.bridge_strategy }}</span>
            <span class="badge mono">{{ project.model }}</span>
            <strong>{{ project.name }}</strong>
            <span class="mono muted" style="font-size: 0.75rem">{{ project.id }}</span>
            <a
              v-if="project.active_review_id"
              :href="`/#/screening/${project.active_review_id}`"
              target="_blank"
              class="badge run"
              style="text-decoration: none"
            >
              🛋 Screening #{{ project.active_review_id.slice(0, 8) }}
            </a>
          </template>
          <span v-else-if="subTab === 'lora'" class="gold">
            Pure-Rust H3 .safetensors LoRA Surgeon &amp; Composer (208 DiT/Refiner Targets)
          </span>
          <span v-else-if="subTab === 'dsp'" class="gold">
            H3 5+17k Timeline, (1,4,4,4,4) Audio Envelope &amp; 2D EDT Spatial Mask Lab
          </span>
          <span v-else class="muted">Video-Forge Chain Workstation</span>
        </div>

        <div v-if="subTab === 'chain' && project" class="vf-actions">
          <button
            type="button"
            class="btn btn-sm"
            :disabled="busy"
            @click="autopromptProject"
          >
            ✨ Gemini Auto-Prompt
          </button>
          <button
            type="button"
            class="btn btn-sm"
            :disabled="busy || (!checkedSlots.length && !rerollNoteSpec.trim())"
            @click="rerollSelectedSlots"
          >
            🎲 Reroll Selected ({{ checkedSlots.length }})
          </button>
          <button
            v-if="project.active_review_id"
            type="button"
            class="btn btn-sm"
            :disabled="busy"
            @click="ingestScreeningVerdict"
          >
            🔄 Ingest Screening Verdict
          </button>
          <button
            type="button"
            class="btn btn-sm"
            :disabled="busy"
            @click="publishToScreeningRoom"
          >
            🛋 Publish Review
          </button>
          <button
            type="button"
            class="btn btn-sm btn-primary"
            :disabled="busy"
            @click="renderProject"
          >
            {{ busy ? busyLabel || 'Working…' : '🎬 Render Dirty & Master Cut' }}
          </button>
        </div>
      </div>

      <div class="vf-body">
        <!-- CHAIN VIEW -->
        <template v-if="subTab === 'chain'">
          <div v-if="!project" class="empty-stage">
            <div class="empty-icon">⛓</div>
            <h3>Pure-Rust Video-Forge Chain</h3>
            <p class="muted">
              Build alternating <strong>[S_0] ⇄ [B_0] ⇄ [S_1]</strong> multi-clip sequences with 4
              seam-bridging strategies, SQLite-cached Gemini FFLF auto-prompting, and non-cascading
              Screening Room selective rerolls.
            </p>
          </div>

          <template v-else>
            <div v-if="previewVideoUrl" class="vf-player-box">
              <video :src="previewVideoUrl" controls autoplay loop class="vf-video" />
              <div class="muted mono" style="font-size: 0.75rem; margin-top: 0.3rem">
                Previewing: {{ previewLabel }}
              </div>
            </div>

            <div v-if="lastRerollPlan" class="reroll-banner">
              <strong>Non-Cascading Reroll Gen #{{ lastRerollPlan.reroll_generation }}:</strong>
              Full reroll:
              <code>{{ lastRerollPlan.full_reroll_slots?.join(', ') || 'none' }}</code> ·
              Half-bridge seam repair (neighbors untouched):
              <code>{{ lastRerollPlan.non_cascading_repair_bridges?.join(', ') || 'none' }}</code>
            </div>

            <div class="chain-rail">
              <div
                v-for="card in alternatingCards"
                :key="card.id"
                class="chain-card"
                :class="[card.kind, card.dirtyClass, { selected: checkedSlots.includes(card.id) }]"
              >
                <div class="card-top">
                  <label class="slot-check">
                    <input
                      type="checkbox"
                      :value="card.id"
                      v-model="checkedSlots"
                    />
                    <span class="mono">{{ card.id }}</span>
                  </label>
                  <span class="dirty-pill" :class="card.dirtyClass">{{ card.dirtyBadge }}</span>
                </div>

                <div class="card-meta mono muted">
                  {{ card.frames }}f · seed {{ card.seed }}
                  <span v-if="card.span">
                    · {{ card.span.master_start_s.toFixed(2) }}s–{{ card.span.master_end_s.toFixed(2) }}s
                  </span>
                </div>

                <p class="card-prompt">
                  {{ card.prompt || card.guidance || '(no prompt yet — run Gemini Auto-Prompt)' }}
                </p>

                <div class="card-foot">
                  <span class="muted" style="font-size: 0.72rem">
                    Takes: {{ card.takesCount }}
                  </span>
                  <button
                    v-if="card.activeJobId"
                    type="button"
                    class="btn btn-sm btn-ghost"
                    @click="auditionJob(card.activeJobId, card.id)"
                  >
                    ▶ {{ card.activeJobId.slice(0, 8) }}
                  </button>
                  <button
                    v-if="project.assembled_master_job_id && card.id === 'source:0'"
                    type="button"
                    class="btn btn-sm btn-ghost"
                    @click="auditionJob(project.assembled_master_job_id, 'Master Cut')"
                  >
                    ★ Master
                  </button>
                </div>
              </div>
            </div>
          </template>
        </template>

        <!-- LORA LAB VIEW -->
        <template v-else-if="subTab === 'lora'">
          <div v-if="loraReport" class="lab-card">
            <h4 style="margin-top: 0">{{ loraReportTitle }}</h4>
            <pre class="lab-pre">{{ JSON.stringify(loraReport, null, 2) }}</pre>
          </div>
          <div v-else class="empty-stage">
            <div class="empty-icon">🧬</div>
            <h3>H3 .safetensors LoRA Surgeon</h3>
            <p class="muted">
              Inspect 208 canonical MiniMax H3 DiT + token_refiner targets, prune/scale block ranges
              in pure Rust (BF16/F16/F32 RTNE), or rank-concatenate multiple LoRAs offline.
            </p>
          </div>
        </template>

        <!-- DSP / TIMELINE / MASK LAB VIEW -->
        <template v-else>
          <div v-if="envelopeResult" class="lab-card">
            <h4 style="margin-top: 0">
              Audio-Reactive (1,4,4,4,4) Envelope · Beat Guide Frames:
              <code>{{ envelopeResult.envelope.suggested_guide_frames?.join(', ') || 'none' }}</code>
            </h4>
            <img
              v-if="envelopeResult.chart_job_id"
              :src="authedContentUrl(envelopeResult.chart_job_id)"
              class="lab-img"
              alt="H3 Audio Envelope Chart"
            />
            <p class="muted mono" style="font-size: 0.78rem">
              {{ envelopeResult.envelope.summary }}
            </p>
          </div>

          <div v-if="maskResult" class="lab-card">
            <h4 style="margin-top: 0">
              2D EDT Profiled Spatial Mask · <code>library:{{ maskResult.mask_job_id }}</code>
              ({{ maskResult.width }}×{{ maskResult.height }})
            </h4>
            <img
              v-if="maskResult.preview_job_id"
              :src="authedContentUrl(maskResult.preview_job_id)"
              class="lab-img"
              alt="3-panel EDT mask preview"
            />
          </div>

          <div v-if="timelineResult" class="lab-card">
            <h4 style="margin-top: 0">
              H3 5+17k Plan · {{ timelineResult.plan.cycle_count }} cycles ·
              {{ timelineResult.plan.final_output_frames }}f
              ({{ timelineResult.plan.final_duration_s.toFixed(2) }}s)
            </h4>
            <pre class="lab-pre">{{ JSON.stringify(timelineResult, null, 2) }}</pre>
          </div>

          <div v-if="!envelopeResult && !maskResult && !timelineResult" class="empty-stage">
            <div class="empty-icon">📈</div>
            <h3>5+17k Timeline, Audio Envelope &amp; 2D EDT Masks</h3>
            <p class="muted">
              Plan drift-free 24 fps / 40 Hz cycles, extract beat-pinned H3 envelopes, or profile
              feathered/overlap spatial masks in pure Rust.
            </p>
          </div>
        </template>
      </div>
    </section>
  </div>
</template>

<script setup>
import { ref, computed, watch, onMounted } from 'vue'
import { api, authedContentUrl } from '../api'
import { toastOk, toastErr } from '../toast'

const props = defineProps({
  chainPayload: { type: Object, default: null },
})
const emit = defineEmits(['done', 'busy', 'chain-consumed'])

const subTab = ref('chain')
const busy = ref(false)
const busyLabel = ref('')
const error = ref('')

// Chain Project state
const projects = ref([])
const selectedProjectId = ref('')
const project = ref(null)
const plannedSpans = ref([])
const checkpoints = ref([])
const selectedCheckpointId = ref('')
const checkedSlots = ref([])
const rerollNoteSpec = ref('')
const lastRerollPlan = ref(null)
const previewJobId = ref('')
const previewLabel = ref('')

// New Project form
const newName = ref('H3 Chain Sequence')
const newModel = ref('minimax-h3-omni')
const newBridgeStrategy = ref('endpoint_fl2va')
const newWindowFrames = ref(124)
const newBridgeFrames = ref(73)
const newMasterAudio = ref('')
const newLoraSpecs = ref('')
const newLoopAll = ref(false)
const newSources = ref([
  { anchor_media: '', prompt: '' },
  { anchor_media: '', prompt: '' },
])

// LoRA Lab state
const loras = ref([])
const loraReport = ref(null)
const loraReportTitle = ref('')
const exportSource = ref('')
const exportOutput = ref('')
const exportPreset = ref('late_mlp_refiner')
const exportStrength = ref(1.0)
const exportOverwrite = ref(true)
const composeLines = ref('')
const composeOutput = ref('')
const composeDtype = ref('')

// DSP / Timeline / Mask Lab state
const planAnchors = ref(3)
const planWindow = ref(124)
const planContext = ref(22)
const planSigma = ref('t2v_balanced_7')
const planLoop = ref(false)
const timelineResult = ref(null)

const envAudioSource = ref('')
const envMode = ref('onset_bass')
const envFrames = ref(124)
const envelopeResult = ref(null)

const maskSource = ref('')
const maskMode = ref('interior_gradient')
const maskTransition = ref(96)
const maskOuterFade = ref(24)
const maskResult = ref(null)

function setBusyState(flag, label = '') {
  busy.value = flag
  busyLabel.value = label
  emit('busy', { busy: flag, label: label || 'video-forge' })
}

function parseLoraSpecList(raw) {
  return raw
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean)
    .map((entry) => {
      let left = entry
      let scale = 1.0
      const idx = entry.lastIndexOf(':')
      if (idx > 0) {
        const sc = Number(entry.slice(idx + 1))
        if (Number.isFinite(sc)) {
          scale = sc
          left = entry.slice(0, idx).trim()
        }
      }
      const eq = left.indexOf('=')
      if (eq > 0) {
        return { name: left.slice(0, eq).trim(), filename: left.slice(eq + 1).trim(), scale }
      }
      return { name: left.replace(/\.safetensors$/i, ''), filename: left, scale }
    })
}

const previewVideoUrl = computed(() => {
  const jid = previewJobId.value || project.value?.assembled_master_job_id || ''
  return jid ? authedContentUrl(jid) : ''
})

function formatDirty(d) {
  if (!d) return { badge: 'CLEAN', cls: 'clean' }
  const st = d.state || d
  if (st === 'clean') return { badge: 'CLEAN', cls: 'clean' }
  if (st === 'dirty_repair') {
    const side =
      d.repair_left_a && d.repair_right_b
        ? 'L+R'
        : d.repair_left_a
          ? 'LEFT'
          : 'RIGHT'
    return { badge: `HALF-REPAIR (${side})`, cls: 'repair' }
  }
  return { badge: 'DIRTY FULL', cls: 'dirty' }
}

const alternatingCards = computed(() => {
  if (!project.value) return []
  const spanMap = new Map((plannedSpans.value || []).map((s) => [s.slot_id, s]))
  const cards = []
  const srcs = project.value.sources || []
  const brs = project.value.bridges || []
  for (let i = 0; i < srcs.length; i++) {
    const s = srcs[i]
    const d = formatDirty(s.dirty)
    cards.push({
      id: s.id,
      kind: 'source-card',
      frames: s.frames,
      seed: s.seed,
      prompt: s.prompt,
      guidance: s.user_guidance,
      dirtyBadge: d.badge,
      dirtyClass: d.cls,
      activeJobId: s.active_job_id,
      takesCount: (s.takes || []).length,
      span: spanMap.get(s.id),
    })
    const b = brs.find((x) => x.from_source_index === i)
    if (b) {
      const bd = formatDirty(b.dirty)
      cards.push({
        id: b.id,
        kind: 'bridge-card',
        frames: b.frames,
        seed: b.seed,
        prompt: b.prompt,
        guidance: b.user_guidance,
        dirtyBadge: bd.badge,
        dirtyClass: bd.cls,
        activeJobId: b.active_job_id,
        takesCount: (b.takes || []).length,
        span: spanMap.get(b.id),
      })
    }
  }
  return cards
})

function addNewSource() {
  newSources.value.push({ anchor_media: '', prompt: '' })
}

function auditionJob(jobId, label) {
  previewJobId.value = jobId
  previewLabel.value = `${label} (${jobId})`
}

async function refreshProjects() {
  try {
    const res = await api.videoForgeProjects()
    projects.value = res.projects || []
  } catch (e) {
    toastErr(e.message || String(e))
  }
}

async function loadSelectedProject() {
  if (!selectedProjectId.value) {
    project.value = null
    plannedSpans.value = []
    checkpoints.value = []
    return
  }
  try {
    const res = await api.videoForgeGetProject(selectedProjectId.value)
    project.value = res.project
    plannedSpans.value = res.planned_spans || []
    checkedSlots.value = []
    if (project.value?.assembled_master_job_id) {
      previewJobId.value = project.value.assembled_master_job_id
      previewLabel.value = `Master Cut (${project.value.assembled_master_job_id})`
    }
    const chk = await api.videoForgeCheckpoints(selectedProjectId.value)
    checkpoints.value = chk.checkpoints || []
  } catch (e) {
    error.value = e.message || String(e)
    toastErr(error.value)
  }
}

async function createProject() {
  error.value = ''
  setBusyState(true, 'Creating project…')
  try {
    const sources = newSources.value.map((s, idx) => ({
      label: `S${idx}`,
      anchor_media: s.anchor_media.trim() || undefined,
      prompt: s.prompt.trim() || undefined,
    }))
    const res = await api.videoForgeCreateProject({
      name: newName.value.trim() || 'H3 Chain Sequence',
      model: newModel.value,
      bridge_strategy: newBridgeStrategy.value,
      loop_all: newLoopAll.value,
      window_frames: Number(newWindowFrames.value) || 124,
      bridge_frames: Number(newBridgeFrames.value) || 73,
      master_audio_job_id: newMasterAudio.value.trim() || undefined,
      loras: parseLoraSpecList(newLoraSpecs.value),
      sources,
    })
    project.value = res.project
    plannedSpans.value = res.planned_spans || []
    selectedProjectId.value = res.project.id
    await refreshProjects()
    toastOk(`Created Video-Forge project "${res.project.name}"`)
  } catch (e) {
    error.value = e.message || String(e)
    toastErr(error.value)
  } finally {
    setBusyState(false)
  }
}

async function autopromptProject() {
  if (!project.value) return
  error.value = ''
  setBusyState(true, 'Gemini Auto-Prompt…')
  try {
    const res = await api.videoForgeProjectAutoprompt(project.value.id, {})
    project.value = res.project
    toastOk(
      `Auto-prompted ${res.autoprompt?.prompts?.length || 0} transitions (cache hits: ${res.autoprompt?.cache_hits || 0})`
    )
  } catch (e) {
    error.value = e.message || String(e)
    toastErr(error.value)
  } finally {
    setBusyState(false)
  }
}

async function rerollSelectedSlots() {
  if (!project.value) return
  error.value = ''
  setBusyState(true, 'Planning reroll…')
  try {
    const timeline_notes = []
    const rawNote = rerollNoteSpec.value.trim()
    if (rawNote) {
      const idx = rawNote.indexOf(':')
      if (idx <= 0) throw new Error('Expected timestamped note as SEC:NOTE (e.g. 4.2:fix seam)')
      const time_s = Number(rawNote.slice(0, idx))
      if (!Number.isFinite(time_s) || time_s < 0) throw new Error('Invalid timestamp seconds')
      timeline_notes.push({ time_s, text: rawNote.slice(idx + 1).trim() })
    }
    const res = await api.videoForgeProjectReroll(project.value.id, {
      slot_ids: checkedSlots.value,
      timeline_notes,
    })
    project.value = res.project
    lastRerollPlan.value = res.reroll_plan
    checkedSlots.value = []
    rerollNoteSpec.value = ''
    toastOk('Selective non-cascading reroll planned')
  } catch (e) {
    error.value = e.message || String(e)
    toastErr(error.value)
  } finally {
    setBusyState(false)
  }
}

async function ingestScreeningVerdict() {
  if (!project.value) return
  error.value = ''
  setBusyState(true, 'Ingesting verdict…')
  try {
    const res = await api.videoForgeProjectReroll(project.value.id, {
      ingest_active_review: true,
    })
    project.value = res.project
    lastRerollPlan.value = res.reroll_plan
    toastOk('Ingested Screening Room verdict & timeline notes')
  } catch (e) {
    error.value = e.message || String(e)
    toastErr(error.value)
  } finally {
    setBusyState(false)
  }
}

async function renderProject() {
  if (!project.value) return
  error.value = ''
  setBusyState(true, 'Rendering dirty slots…')
  try {
    const res = await api.videoForgeProjectRender(project.value.id, { assemble_master: true })
    if (res.project) project.value = res.project
    await loadSelectedProject()
    await refreshProjects()
    if (res.render?.assembled_master_job_id) {
      auditionJob(res.render.assembled_master_job_id, 'Master Cut')
      emit('done', { job_id: res.render.assembled_master_job_id })
    }
    toastOk('Rendered dirty slots & assembled Master Cut')
  } catch (e) {
    error.value = e.message || String(e)
    toastErr(error.value)
  } finally {
    setBusyState(false)
  }
}

async function publishToScreeningRoom() {
  if (!project.value) return
  error.value = ''
  setBusyState(true, 'Publishing review…')
  try {
    const res = await api.videoForgePublishReview(project.value.id, {})
    project.value = res.project
    toastOk(`Published to Screening Room (#${res.review?.review_id?.slice(0, 8)})`)
  } catch (e) {
    error.value = e.message || String(e)
    toastErr(error.value)
  } finally {
    setBusyState(false)
  }
}

async function saveCheckpoint() {
  if (!project.value) return
  try {
    const label = `gen-${project.value.reroll_generation || 0}`
    await api.videoForgeCreateCheckpoint(project.value.id, label)
    const chk = await api.videoForgeCheckpoints(project.value.id)
    checkpoints.value = chk.checkpoints || []
    toastOk(`Saved checkpoint "${label}"`)
  } catch (e) {
    toastErr(e.message || String(e))
  }
}

async function rollbackCheckpoint() {
  if (!project.value || !selectedCheckpointId.value) return
  setBusyState(true, 'Rolling back…')
  try {
    const res = await api.videoForgeRollbackCheckpoint(
      project.value.id,
      selectedCheckpointId.value
    )
    project.value = res.project
    toastOk('Rolled back project to checkpoint')
  } catch (e) {
    toastErr(e.message || String(e))
  } finally {
    setBusyState(false)
  }
}

// LoRA Lab actions
async function refreshLoras() {
  try {
    const res = await api.videoForgeLoras()
    loras.value = res.loras || []
  } catch (e) {
    toastErr(e.message || String(e))
  }
}

async function inspectLora(filename) {
  setBusyState(true, 'Inspecting LoRA…')
  try {
    const res = await api.videoForgeLoraInspect(filename)
    loraReportTitle.value = `Inspection · ${filename}`
    loraReport.value = res.inspection
    exportSource.value = filename
  } catch (e) {
    toastErr(e.message || String(e))
  } finally {
    setBusyState(false)
  }
}

async function runLoraExport() {
  setBusyState(true, 'Exporting selective LoRA…')
  try {
    const res = await api.videoForgeLoraExport({
      source: exportSource.value.trim(),
      output: exportOutput.value.trim(),
      preset: exportPreset.value,
      strength: Number(exportStrength.value),
      overwrite: exportOverwrite.value,
    })
    loraReportTitle.value = `Exported · ${exportOutput.value.trim()}`
    loraReport.value = res.export
    await refreshLoras()
    toastOk('Exported selective H3 LoRA')
  } catch (e) {
    toastErr(e.message || String(e))
  } finally {
    setBusyState(false)
  }
}

async function runLoraCompose() {
  setBusyState(true, 'Composing LoRAs…')
  try {
    const inputs = composeLines.value
      .split('\n')
      .map((l) => l.trim())
      .filter(Boolean)
      .map((line) => {
        const parts = line.split(':')
        return {
          source: parts[0].trim(),
          strength: parts[1] ? Number(parts[1]) : 1.0,
          preset: parts[2] ? parts[2].trim() : undefined,
        }
      })
    const res = await api.videoForgeLoraCompose({
      inputs,
      output: composeOutput.value.trim(),
      output_dtype: composeDtype.value || undefined,
      overwrite: true,
    })
    loraReportTitle.value = `Composed · ${composeOutput.value.trim()}`
    loraReport.value = res.compose
    await refreshLoras()
    toastOk('Composed multi-LoRA .safetensors')
  } catch (e) {
    toastErr(e.message || String(e))
  } finally {
    setBusyState(false)
  }
}

// DSP / Timeline / Mask Lab actions
async function runTimelinePlan() {
  setBusyState(true, 'Planning timeline…')
  try {
    timelineResult.value = await api.videoForgeTimelinePlan({
      anchor_count: Number(planAnchors.value) || 2,
      window_frames: Number(planWindow.value) || 124,
      context_frames: Number(planContext.value) || 22,
      loop_all: planLoop.value,
      sigma_preset: planSigma.value || undefined,
    })
  } catch (e) {
    toastErr(e.message || String(e))
  } finally {
    setBusyState(false)
  }
}

async function runAudioEnvelope() {
  setBusyState(true, 'Extracting H3 envelope…')
  try {
    envelopeResult.value = await api.videoForgeAudioEnvelope({
      audio_source: envAudioSource.value.trim(),
      spec: {
        mode: envMode.value,
        num_frames: Number(envFrames.value) || 124,
      },
      import_chart: true,
    })
    toastOk('Extracted H3 audio envelope & chart')
  } catch (e) {
    toastErr(e.message || String(e))
  } finally {
    setBusyState(false)
  }
}

async function runMaskProfile() {
  setBusyState(true, 'Profiling 2D EDT mask…')
  try {
    maskResult.value = await api.videoForgeMaskProfile({
      mask_source: maskSource.value.trim(),
      spec: {
        mode: maskMode.value,
        transition_width: Number(maskTransition.value) || 96,
        outer_fade: Number(maskOuterFade.value) || 24,
      },
      import_preview: true,
    })
    toastOk(`Profiled spatial mask → library:${maskResult.value.mask_job_id}`)
  } catch (e) {
    toastErr(e.message || String(e))
  } finally {
    setBusyState(false)
  }
}

watch(
  () => props.chainPayload,
  (p) => {
    if (!p?.result?.job_id) return
    const refStr = `library:${p.result.job_id}`
    const emptySlot = newSources.value.find((s) => !s.anchor_media)
    if (emptySlot) emptySlot.anchor_media = refStr
    else newSources.value.push({ anchor_media: refStr, prompt: '' })
    emit('chain-consumed')
  }
)

onMounted(() => {
  refreshProjects()
  refreshLoras()
})
</script>

<style scoped>
.vf-workstation {
  height: 100%;
}
.mode-seg {
  width: 100%;
  margin-bottom: 0.75rem;
}
.mode-seg .seg-btn {
  flex: 1;
  text-align: center;
  padding: 0.38rem 0.25rem;
  font-size: 0.78rem;
}
.field-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
}
.voices-box {
  border: 1px solid var(--border);
  border-radius: 10px;
  padding: 0.6rem 0.7rem 0.45rem;
  margin-bottom: 0.75rem;
  background: rgba(255, 255, 255, 0.02);
}
.control-box {
  border-color: rgba(224, 178, 81, 0.3);
  background: rgba(224, 178, 81, 0.04);
}
.voices-title {
  font-size: 0.7rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  color: var(--muted);
  margin-bottom: 0.45rem;
}
.grid-3 {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 0.45rem;
}
.check {
  display: flex;
  gap: 0.45rem;
  align-items: center;
  margin: 0.4rem 0;
  color: var(--muted);
  font-size: 0.82rem;
  cursor: pointer;
}
.src-row {
  padding: 0.45rem;
  border: 1px solid var(--border);
  border-radius: 8px;
  margin-bottom: 0.4rem;
  background: rgba(0, 0, 0, 0.2);
}
.lora-item {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 0.28rem 0;
  border-bottom: 1px solid rgba(255, 255, 255, 0.05);
}
.vf-stage {
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.vf-actions {
  display: flex;
  gap: 0.4rem;
  flex-wrap: wrap;
}
.vf-body {
  flex: 1;
  overflow-y: auto;
  padding: 1rem;
}
.vf-player-box {
  margin-bottom: 1rem;
  text-align: center;
}
.vf-video {
  max-height: 320px;
  max-width: 100%;
  border-radius: 10px;
  border: 1px solid var(--border);
  background: #000;
}
.reroll-banner {
  padding: 0.55rem 0.8rem;
  border-radius: 8px;
  border: 1px solid rgba(115, 183, 255, 0.35);
  background: rgba(86, 152, 245, 0.08);
  font-size: 0.8rem;
  margin-bottom: 0.9rem;
}
.chain-rail {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(255px, 1fr));
  gap: 0.75rem;
}
.chain-card {
  border: 1px solid var(--border);
  border-radius: 10px;
  padding: 0.7rem;
  background: rgba(18, 23, 34, 0.85);
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}
.chain-card.bridge-card {
  background: rgba(25, 31, 46, 0.65);
  border-style: dashed;
}
.chain-card.selected {
  border-color: var(--gold);
  box-shadow: 0 0 0 1px var(--gold);
}
.card-top {
  display: flex;
  justify-content: space-between;
  align-items: center;
}
.slot-check {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  font-weight: 600;
  font-size: 0.82rem;
  cursor: pointer;
}
.dirty-pill {
  font-size: 0.66rem;
  font-weight: 700;
  padding: 0.12rem 0.45rem;
  border-radius: 999px;
}
.dirty-pill.clean {
  background: rgba(46, 204, 113, 0.16);
  color: #6ee7a0;
}
.dirty-pill.dirty {
  background: rgba(224, 178, 81, 0.2);
  color: var(--gold);
}
.dirty-pill.repair {
  background: rgba(86, 152, 245, 0.22);
  color: #8cc4ff;
}
.card-meta {
  font-size: 0.74rem;
}
.card-prompt {
  font-size: 0.78rem;
  color: var(--text);
  margin: 0.15rem 0;
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow: hidden;
  flex: 1;
}
.card-foot {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 0.35rem;
  border-top: 1px solid rgba(255, 255, 255, 0.06);
  padding-top: 0.35rem;
}
.lab-card {
  border: 1px solid var(--border);
  border-radius: 10px;
  padding: 0.9rem;
  margin-bottom: 1rem;
  background: rgba(16, 21, 31, 0.8);
}
.lab-img {
  max-width: 100%;
  border-radius: 8px;
  border: 1px solid var(--border);
  display: block;
  margin: 0.5rem 0;
}
.lab-pre {
  max-height: 420px;
  overflow: auto;
  font-size: 0.75rem;
  background: #080b10;
  padding: 0.65rem;
  border-radius: 8px;
  border: 1px solid var(--border);
}
.empty-stage {
  text-align: center;
  max-width: 460px;
  margin: 3rem auto;
}
.empty-icon {
  width: 52px;
  height: 52px;
  margin: 0 auto 0.85rem;
  border-radius: 14px;
  background: var(--gold-soft);
  border: 1px solid rgba(224, 178, 81, 0.28);
  color: var(--gold);
  font-size: 1.35rem;
  display: flex;
  align-items: center;
  justify-content: center;
}
</style>
