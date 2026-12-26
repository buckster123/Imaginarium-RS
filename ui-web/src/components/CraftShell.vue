<template>
  <div class="craft-shell">
    <div class="sub-bar">
      <div class="seg">
        <button class="seg-btn" :class="{ active: mode === 'image' }" @click="mode = 'image'">
          ✎ Image Craft &amp; Mask
        </button>
        <button class="seg-btn" :class="{ active: mode === 'video' }" @click="mode = 'video'">
          ✂ Video Craft Timeline
        </button>
        <button class="seg-btn" :class="{ active: mode === 'blender' }" @click="mode = 'blender'">
          ❖ 3D Scene (Blender)
        </button>
        <button
          class="seg-btn"
          :class="{ active: mode === 'video-forge' }"
          @click="mode = 'video-forge'"
        >
          ⛓ Video Forge (H3 Chain &amp; LoRA)
        </button>
      </div>
      <span class="muted sub-hint">
        {{
          mode === 'image'
            ? 'Paint, crop, color-grade, or paint a hard binary mask for Nano Banana 3 fill'
            : mode === 'video'
              ? 'Trim, mix fades, add text overlays, and render locally with ffmpeg'
              : mode === 'blender'
                ? 'Optional local Blender 3D parallax, motion guides (for V2V restyle), audio-reactive scenes & 3D emblems'
                : 'Pure-Rust MiniMax H3 multi-clip [S_i] ⇄ [B_k] chain, non-cascading Screening Room rerolls, .safetensors LoRA surgeon & audio/mask labs'
        }}
      </span>
    </div>

    <ImageCraft
      v-show="mode === 'image'"
      :chain-payload="imageChain"
      @done="$emit('done', $event)"
      @busy="$emit('busy', $event)"
      @chain-consumed="$emit('chain-consumed')"
    />
    <VideoCraft
      v-show="mode === 'video'"
      :chain-payload="videoChain"
      @done="$emit('done', $event)"
      @busy="$emit('busy', $event)"
      @chain-consumed="$emit('chain-consumed')"
    />
    <BlenderStudio
      v-show="mode === 'blender'"
      @done="$emit('done', $event)"
      @busy="$emit('busy', $event)"
      @chain="$emit('chain', $event)"
    />
    <VideoForgeChain
      v-show="mode === 'video-forge'"
      :chain-payload="videoForgeChain"
      @done="$emit('done', $event)"
      @busy="$emit('busy', $event)"
      @chain-consumed="$emit('chain-consumed')"
    />
  </div>
</template>

<script setup>
import { ref, watch } from 'vue'
import ImageCraft from './ImageCraft.vue'
import VideoCraft from './VideoCraft.vue'
import BlenderStudio from './BlenderStudio.vue'
import VideoForgeChain from './VideoForgeChain.vue'

const props = defineProps({
  chainPayload: { type: Object, default: null },
})
defineEmits(['done', 'busy', 'chain', 'chain-consumed'])

const mode = ref('image')
const imageChain = ref(null)
const videoChain = ref(null)
const videoForgeChain = ref(null)

watch(
  () => props.chainPayload,
  (p) => {
    if (!p) return
    if (p.action === 'craft' || p.action === 'image-craft') {
      mode.value = 'image'
      imageChain.value = p
    } else if (p.action === 'video-craft' || p.action === 'craft-video') {
      mode.value = 'video'
      videoChain.value = p
    } else if (p.action === 'video-forge') {
      mode.value = 'video-forge'
      videoForgeChain.value = p
    }
  }
)
</script>

<style scoped>
.craft-shell {
  display: flex;
  flex-direction: column;
  height: calc(100vh - var(--topbar-h));
}
@media (max-width: 1024px) {
  .craft-shell {
    height: auto;
  }
}
.sub-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  flex-wrap: wrap;
  padding: 0.45rem 1rem;
  border-bottom: 1px solid var(--border);
  background: rgba(16, 21, 31, 0.75);
}
.sub-hint {
  font-size: 0.8rem;
}
</style>
