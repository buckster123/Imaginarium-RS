<template>
  <div class="blender-studio studio-grid">
    <!-- Left Column: Controls -->
    <section class="studio-controls">
      <div class="status-banner" :class="status?.ready ? 'ready' : 'missing'">
        <div class="status-row">
          <strong>❖ Local Blender 3D Engine</strong>
          <span class="badge" :class="status?.ready ? 'done' : 'fail'">
            {{ status?.ready ? `v${status.version} · Ready` : status?.available ? 'Disabled' : 'Not Installed' }}
          </span>
        </div>
        <p v-if="status?.ready" class="muted tip" style="margin: 0.25rem 0 0">
          $0 local 3D renders saved straight to <span class="mono">library:&#123;job_id&#125;</span> — chain directly into Video Edit (V2V restyle) or Craft Timeline.
        </p>
        <p v-else class="muted tip" style="margin: 0.25rem 0 0">
          Optional feature. Install Blender 4.2+ / 5.2 LTS on <span class="mono">PATH</span> (or set <span class="mono">blender.binary</span> in <span class="mono">config.toml</span>) to unlock local 3D scenes.
        </p>
      </div>

      <div class="field">
        <label>3D Preset</label>
        <div class="preset-grid">
          <button
            v-for="p in presets"
            :key="p.id"
            class="preset-card"
            :class="{ active: preset === p.id }"
            @click="selectPreset(p.id)"
          >
            <div class="preset-title">{{ p.label }}</div>
            <div class="preset-sub muted">{{ p.id }}</div>
          </button>
        </div>
        <p v-if="activePresetInfo" class="muted tip" style="margin-top: 0.4rem">
          {{ activePresetInfo.description }}
        </p>
      </div>

      <!-- Source Job Picker (parallax_3d / emblem_3d) -->
      <div v-if="preset === 'parallax_3d' || preset === 'emblem_3d'" class="field">
        <label>
          {{ preset === 'parallax_3d' ? 'Source NB3 Decompose Job (auto-loads #0..#N layers)' : 'Source Transparent PNG / SVG Job' }}
        </label>
        <div class="row">
          <select v-model="sourceJobId" class="grow">
            <option value="">— pick a recent image job —</option>
            <option v-for="j in imageJobs" :key="j.job_id" :value="`library:${j.job_id}`">
              {{ j.job_id.slice(0, 12) }} · {{ assetCount(j) }} asset(s) · {{ (j.prompt || j.mode || '').slice(0, 44) }}
            </option>
          </select>
          <button class="btn btn-sm" @click="loadLibraryJobs">↻</button>
        </div>
        <input
          v-model="sourceJobId"
          class="mono"
          style="margin-top: 0.35rem"
          placeholder="library:01M9..."
        />
      </div>

      <!-- Audio Job Picker (audio_reactive) -->
      <div v-if="preset === 'audio_reactive'" class="field">
        <label>Audio Track (optional — leave blank for synthetic pulse)</label>
        <div class="row">
          <select v-model="audioJobId" class="grow">
            <option value="">— synthetic harmonic pulse —</option>
            <option v-for="j in audioJobs" :key="j.job_id" :value="`library:${j.job_id}`">
              {{ j.job_id.slice(0, 12) }} · {{ (j.prompt || 'audio').slice(0, 48) }}
            </option>
          </select>
          <button class="btn btn-sm" @click="loadLibraryJobs">↻</button>
        </div>
        <input
          v-model="audioJobId"
          class="mono"
          style="margin-top: 0.35rem"
          placeholder="library:01M9... (optional)"
        />
      </div>

      <!-- Scene / Move / Style / Material -->
      <div class="grid-2">
        <div v-if="activePresetInfo?.scenes?.length" class="field">
          <label>3D Scene</label>
          <select v-model="scene">
            <option v-for="s in activePresetInfo.scenes" :key="s" :value="s">{{ s }}</option>
          </select>
        </div>
        <div v-if="activePresetInfo?.camera_moves?.length" class="field">
          <label>Camera Move</label>
          <select v-model="cameraMove">
            <option v-for="m in activePresetInfo.camera_moves" :key="m" :value="m">{{ m }}</option>
          </select>
        </div>
        <div v-if="activePresetInfo?.styles?.length" class="field">
          <label>Shading Style</label>
          <select v-model="style">
            <option v-for="s in activePresetInfo.styles" :key="s" :value="s">{{ s }}</option>
          </select>
        </div>
        <div v-if="activePresetInfo?.materials?.length" class="field">
          <label>Material</label>
          <select v-model="material">
            <option v-for="m in activePresetInfo.materials" :key="m" :value="m">{{ m }}</option>
          </select>
        </div>
        <div class="field">
          <label>Palette</label>
          <select v-model="palette">
            <option value="obsidian_copper">obsidian_copper</option>
            <option value="nordic_slate">nordic_slate</option>
            <option value="monochrome">monochrome</option>
            <option value="emerald_abyss">emerald_abyss</option>
            <option value="solar_ember">solar_ember</option>
          </select>
        </div>
        <div v-if="preset === 'parallax_3d'" class="field">
          <label>3D Particles</label>
          <select v-model="particles">
            <option value="embers">embers</option>
            <option value="dust">dust</option>
            <option value="snow">snow</option>
            <option value="none">none</option>
          </select>
        </div>
      </div>

      <!-- Canvas & Timing -->
      <div class="grid-3">
        <div class="field">
          <label>Aspect Ratio</label>
          <select v-model="aspectRatio">
            <option value="21:9">21:9 (1456×624)</option>
            <option value="16:9">16:9 (1280×720)</option>
            <option value="9:16">9:16 (720×1280)</option>
            <option value="1:1">1:1 (1024×1024)</option>
            <option value="4:3">4:3 (1024×768)</option>
            <option value="5:2">5:2 (1600×640)</option>
          </select>
        </div>
        <div class="field">
          <label>Duration (s)</label>
          <input v-model.number="durS" type="number" min="1" max="30" step="0.5" />
        </div>
        <div class="field">
          <label>Engine</label>
          <select v-model="engine">
            <option value="">default ({{ status?.default_engine || 'eevee' }})</option>
            <option value="eevee">eevee</option>
            <option value="workbench">workbench (fastest)</option>
            <option value="cycles">cycles</option>
          </select>
        </div>
      </div>

      <div class="grid-3">
        <div class="field">
          <label>Intensity / Speed</label>
          <input v-model.number="intensity" type="number" min="0.2" max="3.0" step="0.1" />
        </div>
        <div v-if="preset === 'audio_reactive'" class="field">
          <label>Audio Offset (s)</label>
          <input v-model.number="inS" type="number" min="0" step="0.5" />
        </div>
        <div v-if="preset === 'parallax_3d'" class="field">
          <label>Depth Spread (m)</label>
          <input v-model.number="depthSpreadM" type="number" min="1" max="14" step="0.5" />
        </div>
        <div class="field">
          <label>Seed</label>
          <input v-model.number="seed" type="number" min="0" step="1" />
        </div>
      </div>

      <!-- Optional Multi-Pass Export -->
      <div class="field">
        <label>Extra Motion-Ref Passes (multi-asset output)</label>
        <div class="row" style="gap: 1rem">
          <label class="chk"><input type="checkbox" v-model="exportDepth" /> Depth pass (#1)</label>
          <label class="chk"><input type="checkbox" v-model="exportNormal" /> Normal pass (#2)</label>
        </div>
      </div>

      <div class="field">
        <label>Note (optional)</label>
        <input v-model="note" placeholder="e.g. Vortex corridor guide for Single #4" />
      </div>

      <div class="row">
        <button
          class="btn btn-primary grow"
          :disabled="busy || !status?.ready"
          @click="render"
        >
          {{ busy ? 'Rendering in Blender…' : '❖ Render 3D Clip ($0 Local)' }}
        </button>
      </div>
      <p v-if="error" class="err" style="margin-top: 0.5rem">{{ error }}</p>
    </section>

    <!-- Right Column: Stage & Chain Actions -->
    <section class="studio-stage">
      <div v-if="result && result.assets?.length" class="stage-inner">
        <div class="stage-head">
          <div class="row" style="gap: 0.5rem">
            <span class="badge done">{{ result.status }}</span>
            <span class="mono muted" style="font-size: 0.8rem">library:{{ result.job_id }}</span>
          </div>
          <div v-if="result.assets.length > 1" class="seg">
            <button
              v-for="(a, idx) in result.assets"
              :key="a.id"
              class="seg-btn"
              :class="{ active: activeAssetIdx === idx }"
              @click="activeAssetIdx = idx"
            >
              {{ idx === 0 ? 'Beauty #0' : idx === 1 ? 'Pass #1' : `Pass #${idx}` }}
            </button>
          </div>
        </div>

        <video
          :key="activeVideoUrl"
          :src="activeVideoUrl"
          class="stage-video"
          controls
          autoplay
          loop
          muted
          playsinline
        />

        <div class="chain-actions">
          <button
            class="btn btn-primary btn-sm"
            @click="$emit('chain', { action: 'video-edit', result })"
          >
            ✦ Restyle in Video Edit (V2V)
          </button>
          <button
            class="btn btn-sm"
            @click="$emit('chain', { action: 'video-craft', result })"
          >
            ✂ Send to Video Craft
          </button>
          <button class="btn btn-sm btn-ghost" @click="copyRef">
            Copy library:{{ result.job_id.slice(0, 8) }}…
          </button>
        </div>
      </div>

      <div v-else class="stage-empty">
        <div class="empty-icon">❖</div>
        <h3>Blender 3D &amp; Motion-Guide Stage</h3>
        <p class="muted">
          Render a zero-cost 3D parallax shot, procedural motion guide, beat-locked audio visualizer,
          or metallic emblem — then click <strong>Restyle in Video Edit (V2V)</strong> to transform
          the exact 3D camera choreography into surreal cinema.
        </p>
      </div>
    </section>
  </div>
</template>

<script setup>
import { ref, computed, onMounted, onBeforeUnmount } from 'vue'
import { api, authedContentUrl } from '../api'
import { toastOk, toastErr } from '../toast'

const emit = defineEmits(['done', 'busy', 'chain'])

const status = ref(null)
const recentJobs = ref([])
const preset = ref('motion_guide')
const sourceJobId = ref('')
const audioJobId = ref('')
const scene = ref('vortex_corridor')
const cameraMove = ref('push_in')
const style = ref('shaded')
const material = ref('brushed_copper')
const palette = ref('obsidian_copper')
const particles = ref('embers')
const aspectRatio = ref('21:9')
const durS = ref(6.0)
const engine = ref('')
const intensity = ref(1.0)
const inS = ref(0.0)
const depthSpreadM = ref(7.5)
const seed = ref(42)
const exportDepth = ref(false)
const exportNormal = ref(false)
const note = ref('')
const busy = ref(false)
const error = ref('')
const result = ref(null)
const activeAssetIdx = ref(0)

const presets = computed(() => status.value?.presets || [])
const activePresetInfo = computed(() => presets.value.find((p) => p.id === preset.value) || null)

let unmounted = false

function assetCount(j) {
  if (Array.isArray(j?.assets)) return j.assets.length
  const n = Number(j?.assets)
  return Number.isFinite(n) && n >= 0 ? n : 1
}

function jobHasKind(j, kind) {
  if (Array.isArray(j?.assets)) {
    return j.assets.some((a) => a.kind === kind)
  }
  const m = String(j?.mode || '').toLowerCase()
  if (kind === 'image') {
    return m.includes('image') || m.includes('svg') || m === 'import'
  }
  if (kind === 'audio') {
    return m.includes('music') || m.includes('sfx') || m.includes('speech') || m.includes('audio')
  }
  return false
}

const imageJobs = computed(() =>
  recentJobs.value.filter(
    (j) => (j.status === 'done' || j.status === 'completed') && j.ok !== false && jobHasKind(j, 'image')
  )
)
const audioJobs = computed(() =>
  recentJobs.value.filter(
    (j) => (j.status === 'done' || j.status === 'completed') && j.ok !== false && jobHasKind(j, 'audio')
  )
)

const activeVideoUrl = computed(() => {
  if (!result.value?.job_id) return ''
  return authedContentUrl(result.value.job_id, activeAssetIdx.value)
})

function selectPreset(id) {
  preset.value = id
  const info = presets.value.find((p) => p.id === id)
  if (info?.scenes?.length && !info.scenes.includes(scene.value)) {
    scene.value = info.scenes[0]
  }
  if (info?.camera_moves?.length && !info.camera_moves.includes(cameraMove.value)) {
    cameraMove.value = info.camera_moves[0]
  }
  if (info?.styles?.length && !info.styles.includes(style.value)) {
    style.value = info.styles[0]
  }
  if (info?.materials?.length && !info.materials.includes(material.value)) {
    material.value = info.materials[0]
  }
}

async function loadStatus() {
  try {
    status.value = await api.craftBlenderPresets()
    selectPreset(preset.value)
  } catch (e) {
    status.value = { ready: false, available: false, enabled: false, presets: [] }
  }
}

async function loadLibraryJobs() {
  try {
    const data = await api.jobs(40)
    recentJobs.value = Array.isArray(data) ? data : data?.jobs || []
  } catch {
    recentJobs.value = []
  }
}

async function render() {
  error.value = ''
  busy.value = true
  emit('busy', { busy: true, label: `Blender ${preset.value}…` })
  try {
    const passes = []
    if (exportDepth.value) passes.push('depth')
    if (exportNormal.value) passes.push('normal')

    const body = {
      preset: preset.value,
      palette: palette.value,
      aspect_ratio: aspectRatio.value,
      dur_s: Number(durS.value) || 6.0,
      fps: 24,
      intensity: Number(intensity.value) || 1.0,
      speed: Number(intensity.value) || 1.0,
      seed: Number(seed.value) || 42,
      export_passes: passes,
    }
    if (engine.value) body.engine = engine.value
    if (note.value.trim()) body.note = note.value.trim()
    if (preset.value === 'parallax_3d' || preset.value === 'emblem_3d') {
      if (!sourceJobId.value.trim()) {
        throw new Error('Select or enter a source library job id first')
      }
      body.source_job_id = sourceJobId.value.trim()
    }
    if (preset.value === 'parallax_3d') {
      body.camera_move = cameraMove.value
      body.particles = particles.value
      body.depth_spread_m = Number(depthSpreadM.value) || 7.5
    } else if (preset.value === 'motion_guide') {
      body.scene = scene.value
      body.style = style.value
    } else if (preset.value === 'audio_reactive') {
      body.scene = scene.value
      body.in_s = Number(inS.value) || 0.0
      if (audioJobId.value.trim()) body.audio_job_id = audioJobId.value.trim()
    } else if (preset.value === 'emblem_3d') {
      body.material = material.value
      body.camera_move = cameraMove.value
    }

    const pending = await api.craftBlenderRender(body, true)
    let current = pending
    while (!unmounted && (current.status === 'pending' || current.status === 'running')) {
      await new Promise((r) => setTimeout(r, 1500))
      if (unmounted) return
      current = await api.job(pending.job_id)
    }
    if (unmounted) return
    if (current.status !== 'done' || current.ok === false) {
      throw new Error(current.error || `Blender render ended with status ${current.status}`)
    }
    activeAssetIdx.value = 0
    result.value = current
    emit('done', current)
    await loadLibraryJobs()
  } catch (e) {
    error.value = e.message
    toastErr(e.message)
  } finally {
    busy.value = false
    emit('busy', { busy: false, label: '' })
  }
}

async function copyRef() {
  if (!result.value?.job_id) return
  const text = `library:${result.value.job_id}`
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text)
    } else {
      const ta = document.createElement('textarea')
      ta.value = text
      ta.style.position = 'fixed'
      ta.style.opacity = '0'
      document.body.appendChild(ta)
      ta.select()
      document.execCommand('copy')
      document.body.removeChild(ta)
    }
    toastOk(`Copied ${text}`)
  } catch {
    toastErr('Clipboard copy failed')
  }
}

onMounted(() => {
  loadStatus()
  loadLibraryJobs()
})

onBeforeUnmount(() => {
  unmounted = true
})
</script>

<style scoped>
.blender-studio {
  flex: 1;
  min-height: 0;
}
.status-banner {
  border: 1px solid var(--border);
  background: var(--bg-input);
  border-radius: 10px;
  padding: 0.7rem 0.85rem;
  margin-bottom: 0.9rem;
}
.status-banner.ready {
  border-color: rgba(243, 167, 78, 0.35);
}
.status-row {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 0.5rem;
}
.preset-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0.45rem;
}
.preset-card {
  text-align: left;
  padding: 0.55rem 0.7rem;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--bg-input);
  color: var(--text);
  cursor: pointer;
  transition: border-color 0.15s ease, background 0.15s ease;
}
.preset-card.active {
  border-color: var(--accent);
  background: rgba(243, 167, 78, 0.12);
}
.preset-title {
  font-size: 0.84rem;
  font-weight: 600;
}
.preset-sub {
  font-size: 0.72rem;
  font-family: var(--mono);
}
.grid-3 {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 0.6rem;
}
.chk {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  font-size: 0.82rem;
  cursor: pointer;
}
.stage-inner {
  width: 100%;
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}
.stage-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.5rem;
}
.stage-video {
  width: 100%;
  max-height: 62vh;
  border-radius: 10px;
  background: #06070a;
  border: 1px solid var(--border);
}
.chain-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
}
.stage-empty {
  text-align: center;
  max-width: 440px;
  margin: auto;
  padding: 2rem 1rem;
}
.empty-icon {
  font-size: 2.2rem;
  color: var(--accent);
  margin-bottom: 0.5rem;
}
</style>
