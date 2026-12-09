<template>
  <div v-if="result" class="chain-bar">
    <div class="chain-group">
      <button class="btn btn-sm" type="button" @click="copyId" title="Copy job ULID">
        Copy ID
      </button>
      <a class="btn btn-sm" :href="contentUrl" target="_blank" rel="noopener">Open</a>
      <a class="btn btn-sm" :href="contentUrl" :download="downloadName">Download</a>
      <button class="btn btn-sm btn-ghost" type="button" @click="$emit('to-jobs', result)">
        Jobs
      </button>
    </div>

    <div class="chain-sep" aria-hidden="true"></div>

    <div class="chain-group">
      <!-- Image paths -->
      <template v-if="isImage">
        <button class="btn btn-sm" type="button" @click="go('craft')">✎ Craft / Mask</button>
        <button class="btn btn-sm" type="button" @click="go('image-edit')">→ AI Edit</button>
        <button v-if="isGoogleJob" class="btn btn-sm" type="button" @click="go('image-continue')">
          ↻ Continue
        </button>
        <button class="btn btn-sm" type="button" @click="go('image-decompose')">◫ Decompose</button>
        <button class="btn btn-sm" type="button" @click="go('image-upscale')">⤢ Upscale</button>
        <button class="btn btn-sm btn-primary" type="button" @click="go('i2v')">▶ Animate I2V</button>
      </template>

      <!-- Video paths -->
      <template v-else-if="isVideo">
        <button class="btn btn-sm" type="button" @click="go('video-craft')">✂ Video Craft</button>
        <button class="btn btn-sm" type="button" @click="go('video-edit')">→ AI Edit</button>
        <button class="btn btn-sm btn-primary" type="button" @click="go('extend')">▶ Extend</button>
      </template>
    </div>
  </div>
</template>

<script setup>
import { computed } from 'vue'
import { authedContentUrl } from '../api'
import { toastOk, toastErr } from '../toast'

const props = defineProps({
  result: { type: Object, required: true },
  assetIndex: { type: Number, default: 0 },
})
const emit = defineEmits(['chain', 'to-jobs'])

const asset = computed(
  () => (props.result?.assets && props.result.assets[props.assetIndex]) || props.result?.assets?.[0] || null
)
const mode = computed(() => String(props.result?.mode || '').toLowerCase())

const isGoogleJob = computed(() => {
  const m = String(props.result?.model || '').toLowerCase()
  return m.includes('gemini') || m.includes('nano-banana') || m.startsWith('nb')
})

const isImage = computed(() => {
  const a = asset.value
  const p = (a?.local_path || a?.url || a?.mime_type || '').toLowerCase()
  if (a?.kind === 'image') return true
  if (a?.kind === 'video') return false
  if (/\.(png|jpe?g|webp|gif|svg)$/i.test(p) || p.includes('image/')) return true
  if (/\.(mp4|webm|mov)$/i.test(p) || p.includes('video/')) return false
  if (mode.value.includes('video') || mode.value.includes('t2v') || mode.value.includes('i2v'))
    return false
  if (mode.value.includes('image') || mode.value.includes('craft_export')) return true
  if (mode.value.includes('craft')) return !p.includes('video')
  return true
})

const isVideo = computed(() => {
  if (isImage.value) return false
  const a = asset.value
  const p = (a?.local_path || a?.url || a?.mime_type || '').toLowerCase()
  if (a?.kind === 'video') return true
  if (/\.(mp4|webm|mov)$/i.test(p) || p.includes('video/')) return true
  return (
    mode.value.includes('video') ||
    mode.value.includes('t2v') ||
    mode.value.includes('extend') ||
    mode.value.includes('craft')
  )
})

const contentUrl = computed(() => {
  const id = props.result?.job_id
  if (!id) return asset.value?.url || asset.value?.public_url || '#'
  return authedContentUrl(id, props.assetIndex || 0)
})

const downloadName = computed(() => {
  const id = props.result.job_id || 'asset'
  const idx = props.assetIndex > 0 ? `_layer${props.assetIndex}` : ''
  if (isVideo.value) return `${id}.mp4`
  const p = String(asset.value?.local_path || asset.value?.mime_type || '').toLowerCase()
  if (p.endsWith('.svg') || p.includes('svg')) return `${id}${idx}.svg`
  if (p.endsWith('.jpg') || p.endsWith('.jpeg')) return `${id}${idx}.jpg`
  if (p.endsWith('.webp')) return `${id}${idx}.webp`
  return `${id}${idx}.png`
})

function go(action) {
  emit('chain', { action, result: props.result, assetIndex: props.assetIndex || 0 })
}

async function copyId() {
  try {
    await navigator.clipboard.writeText(props.result.job_id || '')
    toastOk('Job ID copied')
  } catch {
    toastErr('Clipboard failed')
  }
}
</script>

<style scoped>
.chain-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 0.5rem;
  padding: 0.55rem 0.85rem;
  border-top: 1px solid var(--border);
  background: rgba(16, 21, 31, 0.86);
}
.chain-group {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.35rem;
}
.chain-sep {
  flex: 1;
  min-width: 8px;
}
</style>
