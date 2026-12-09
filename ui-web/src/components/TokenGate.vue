<template>
  <div class="gate-wrap">
    <div class="gate card">
      <div class="gate-head">
        <span class="gate-mark">◆</span>
        <div>
          <h2>Unlock Imaginarium Studio+</h2>
          <p class="muted sub">Local-first xAI Imagine &amp; Google Nano Banana 3 workstation</p>
        </div>
      </div>

      <p class="muted desc">
        Paste a LAN bearer token from the fat node
        (<span class="mono">imaginarium token create</span> or
        <span class="mono">IMAGINARIUM_TOKEN</span>). Stored in
        <span class="mono">sessionStorage</span> only.
      </p>

      <div class="field">
        <label>Bearer Token</label>
        <input
          v-model="token"
          type="password"
          autocomplete="off"
          placeholder="img_… or node secret"
          @keydown.enter="submit"
        />
      </div>

      <p v-if="error" class="err">{{ error }}</p>

      <div class="row">
        <button class="btn btn-primary grow" :disabled="busy" @click="submit">
          {{ busy ? 'Checking…' : 'Unlock Studio' }}
        </button>
        <button class="btn" :disabled="busy" @click="tryOpen">Try without token</button>
      </div>

      <p class="muted tip mono">Node health: {{ health }}</p>
    </div>
  </div>
</template>

<script setup>
import { ref, onMounted } from 'vue'
import { api, setToken } from '../api'

const emit = defineEmits(['unlocked'])
const token = ref('')
const error = ref('')
const busy = ref(false)
const health = ref('…')

onMounted(async () => {
  try {
    const h = await api.health()
    health.value = `${h.product} ${h.version} · ok`
  } catch (e) {
    health.value = `unreachable (${e.message})`
  }
})

async function submit() {
  error.value = ''
  if (!token.value.trim()) {
    error.value = 'Token required (or try without on loopback no-auth)'
    return
  }
  busy.value = true
  try {
    setToken(token.value.trim())
    await api.models()
    emit('unlocked')
  } catch (e) {
    setToken('')
    error.value = e.message || String(e)
  } finally {
    busy.value = false
  }
}

async function tryOpen() {
  error.value = ''
  busy.value = true
  try {
    setToken('')
    await api.models()
    emit('unlocked')
  } catch (e) {
    error.value = e.message || 'Auth required on this node'
  } finally {
    busy.value = false
  }
}
</script>

<style scoped>
.gate-wrap {
  min-height: calc(100vh - 110px);
  display: flex;
  align-items: center;
  justify-content: center;
}
.gate {
  width: 100%;
  max-width: 460px;
  padding: 1.5rem 1.6rem;
  box-shadow: 0 20px 60px rgba(0, 0, 0, 0.45);
}
.gate-head {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  margin-bottom: 1rem;
}
.gate-mark {
  width: 38px;
  height: 38px;
  border-radius: 10px;
  background: linear-gradient(135deg, #e7bd62, #9e6f1e);
  color: #161005;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 1.15rem;
  font-weight: 800;
}
.gate h2 {
  margin: 0;
  font-size: 1.15rem;
  color: var(--text);
}
.sub {
  margin: 0.1rem 0 0;
  font-size: 0.82rem;
}
.desc {
  font-size: 0.85rem;
  margin: 0 0 1rem;
}
.grow {
  flex: 1;
}
.tip {
  margin: 1.15rem 0 0;
  font-size: 0.78rem;
}
</style>
