const TOKEN_KEY = 'imaginarium_token'

export function getToken() {
  return sessionStorage.getItem(TOKEN_KEY) || ''
}

export function setToken(t) {
  if (t) sessionStorage.setItem(TOKEN_KEY, t)
  else sessionStorage.removeItem(TOKEN_KEY)
}

export function clearToken() {
  sessionStorage.removeItem(TOKEN_KEY)
}

async function request(path, opts = {}) {
  const headers = { ...(opts.headers || {}) }
  const token = getToken()
  if (token) headers['Authorization'] = `Bearer ${token}`
  if (opts.body && !(opts.body instanceof FormData)) {
    headers['Content-Type'] = 'application/json'
  }
  const res = await fetch(path, { ...opts, headers })
  const text = await res.text()
  let data
  try {
    data = text ? JSON.parse(text) : null
  } catch {
    data = { raw: text }
  }
  if (!res.ok) {
    if (res.status === 401 && token && !opts.skipAuthRedirect) {
      clearToken()
      window.dispatchEvent(new CustomEvent('imaginarium-unauthorized'))
    }
    let msg = data?.error || data?.message || res.statusText || `HTTP ${res.status}`
    if (res.status === 413 || /payload too large/i.test(String(msg))) {
      msg =
        'Payload too large (server body limit). Rebuild/restart imaginarium serve if you just upgraded — craft PNG imports need >2MB.'
    }
    const err = new Error(msg)
    err.status = res.status
    err.data = data
    throw err
  }
  return data
}

export const api = {
  health: () => request('/health'),
  models: () => request('/v1/models'),
  estimate: (body) => request('/v1/estimate', { method: 'POST', body: JSON.stringify(body) }),
  imageGen: (body) =>
    request('/v1/images/generations', { method: 'POST', body: JSON.stringify(body) }),
  imageEdit: (body) =>
    request('/v1/images/edits', { method: 'POST', body: JSON.stringify(body) }),
  imageDecompose: (body) =>
    request('/v1/images/decompose', { method: 'POST', body: JSON.stringify(body) }),
  imageUpscale: (body) =>
    request('/v1/images/upscale', { method: 'POST', body: JSON.stringify(body) }),
  videoGen: (body) =>
    request('/v1/videos/generations', { method: 'POST', body: JSON.stringify(body) }),
  videoEdit: (body) =>
    request('/v1/videos/edits', { method: 'POST', body: JSON.stringify(body) }),
  videoExtend: (body) =>
    request('/v1/videos/extensions', { method: 'POST', body: JSON.stringify(body) }),
  speechGen: (body) =>
    request('/v1/audio/speech', { method: 'POST', body: JSON.stringify(body) }),
  musicGen: (body) =>
    request('/v1/audio/music', { method: 'POST', body: JSON.stringify(body) }),
  sfxGen: (body) =>
    request('/v1/audio/sfx', { method: 'POST', body: JSON.stringify(body) }),
  audioAnalyze: (body) =>
    request('/v1/audio/analyze', { method: 'POST', body: JSON.stringify(body) }),
  audioSlice: (body) =>
    request('/v1/audio/slice', { method: 'POST', body: JSON.stringify(body) }),
  jobs: (limit = 30) => request(`/v1/jobs?limit=${limit}`),
  job: (id) => request(`/v1/jobs/${encodeURIComponent(id)}`),
  jobWait: (id) => request(`/v1/jobs/${encodeURIComponent(id)}/wait`, { method: 'POST', body: '{}' }),
  libraryContentUrl: (id, index = 0) =>
    `/v1/library/${encodeURIComponent(id)}/content${index > 0 ? `?i=${index}` : ''}`,
  libraryThumbUrl: (id) => `/v1/library/${encodeURIComponent(id)}/thumb`,
  libraryImport: (body) =>
    request('/v1/library/import', { method: 'POST', body: JSON.stringify(body) }),
  craftVideoRender: (body) =>
    request('/v1/craft/video/render', { method: 'POST', body: JSON.stringify(body) }),
  craftBlenderPresets: () => request('/v1/craft/blender/presets'),
  craftBlenderRender: (body, noWait = false) =>
    request(`/v1/craft/blender/render${noWait ? '?no_wait=true' : ''}`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  tokensList: () => request('/v1/tokens'),
  tokenCreate: (body) => request('/v1/tokens', { method: 'POST', body: JSON.stringify(body) }),
  tokenRevoke: (id) => request(`/v1/tokens/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  reviews: (limit = 30) => request(`/v1/reviews?limit=${limit}`),
  review: (id) => request(`/v1/reviews/${encodeURIComponent(id)}`),
  reviewDecide: (id, body) =>
    request(`/v1/reviews/${encodeURIComponent(id)}/decide`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  reviewEventsUrl: () => {
    const t = getToken()
    return t ? `/v1/reviews/events?token=${encodeURIComponent(t)}` : '/v1/reviews/events'
  },
  reviewCreate: (body) =>
    request('/v1/reviews', { method: 'POST', body: JSON.stringify(body) }),

  // Imaginarium Audio Forge (Phases 1–6)
  forgeProjects: () => request('/v1/audio-forge/projects'),
  forgeCreateProject: (body) =>
    request('/v1/audio-forge/projects', { method: 'POST', body: JSON.stringify(body) }),
  forgeProject: (id) => request(`/v1/audio-forge/projects/${encodeURIComponent(id)}`),
  forgeCommands: (id, body) =>
    request(`/v1/audio-forge/projects/${encodeURIComponent(id)}/commands`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  forgeCheckpoints: (id) =>
    request(`/v1/audio-forge/projects/${encodeURIComponent(id)}/checkpoints`),
  forgeCreateCheckpoint: (id, label) =>
    request(`/v1/audio-forge/projects/${encodeURIComponent(id)}/checkpoints`, {
      method: 'POST',
      body: JSON.stringify({ label }),
    }),
  forgeRollbackCheckpoint: (id, chkId) =>
    request(
      `/v1/audio-forge/projects/${encodeURIComponent(id)}/checkpoints/${encodeURIComponent(chkId)}/rollback`,
      { method: 'POST', body: '{}' }
    ),
  forgeRender: (id, body) =>
    request(`/v1/audio-forge/projects/${encodeURIComponent(id)}/render`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  forgeAnalyze: (id, body) =>
    request(`/v1/audio-forge/projects/${encodeURIComponent(id)}/analyze`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  forgeAudition: (id, body) =>
    request(`/v1/audio-forge/projects/${encodeURIComponent(id)}/audition`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  forgeEvents: (id, unreadOnly = false, markRead = false) =>
    request(
      `/v1/audio-forge/projects/${encodeURIComponent(id)}/events?unread_only=${unreadOnly}&mark_read=${markRead}`
    ),
  forgeSynths: () => request('/v1/audio-forge/synths'),
  forgeSynthManifest: (modelId) =>
    request(`/v1/audio-forge/synths/${encodeURIComponent(modelId)}/manifest`),
  forgeSynthPresets: (modelId) =>
    request(`/v1/audio-forge/synths/${encodeURIComponent(modelId)}/presets`),
  forgeSynthMorph: (id, body) =>
    request(`/v1/audio-forge/projects/${encodeURIComponent(id)}/synths/morph`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  forgeSynthEvalDsp: (id, body) =>
    request(`/v1/audio-forge/projects/${encodeURIComponent(id)}/synths/eval-dsp`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  forgeClapScan: (dirs = []) => {
    const qs = dirs.length ? `?dirs=${encodeURIComponent(dirs.join(','))}` : ''
    return request(`/v1/audio-forge/clap/scan${qs}`)
  },
  forgeClapInspect: (plugin_path, plugin_id) =>
    request('/v1/audio-forge/clap/inspect', {
      method: 'POST',
      body: JSON.stringify({ plugin_path, plugin_id }),
    }),
  forgeSampleIngest: (id, body) =>
    request(`/v1/audio-forge/projects/${encodeURIComponent(id)}/samples/ingest`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  forgeSampleUploadMic: (id, body) =>
    request(`/v1/audio-forge/projects/${encodeURIComponent(id)}/samples/upload-mic`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  forgeSampleInspect: (id, sampleId) =>
    request(
      `/v1/audio-forge/projects/${encodeURIComponent(id)}/samples/${encodeURIComponent(sampleId)}/inspect`
    ),
  forgeSampleRecipe: (id, sampleId, body) =>
    request(
      `/v1/audio-forge/projects/${encodeURIComponent(id)}/samples/${encodeURIComponent(sampleId)}/recipe`,
      { method: 'POST', body: JSON.stringify(body) }
    ),
  forgeSampleSlice: (id, sampleId, body) =>
    request(
      `/v1/audio-forge/projects/${encodeURIComponent(id)}/samples/${encodeURIComponent(sampleId)}/slice`,
      { method: 'POST', body: JSON.stringify(body) }
    ),
  forgeSamplePitchToMidi: (id, sampleId, body) =>
    request(
      `/v1/audio-forge/projects/${encodeURIComponent(id)}/samples/${encodeURIComponent(sampleId)}/pitch-to-midi`,
      { method: 'POST', body: JSON.stringify(body) }
    ),
  forgeSampleBounce: (id, body) =>
    request(`/v1/audio-forge/projects/${encodeURIComponent(id)}/samples/bounce`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  forgeSampleAudioUrl: (id, sampleId) => {
    const base = `/v1/audio-forge/projects/${encodeURIComponent(id)}/samples/${encodeURIComponent(sampleId)}/audio`
    const t = getToken()
    return t ? `${base}?token=${encodeURIComponent(t)}` : base
  },
  forgeWsUrl: (id) => {
    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:'
    const t = getToken()
    const base = `${proto}//${window.location.host}/ws/audio/${encodeURIComponent(id)}`
    return t ? `${base}?token=${encodeURIComponent(t)}` : base
  },
  // Visual Forge Mk2 (/v1/visual-forge/* + /ws/visual/{id})
  visualPresets: () => request('/v1/visual-forge/presets'),
  visualProjects: () => request('/v1/visual-forge/projects'),
  visualCreateProject: (body) =>
    request('/v1/visual-forge/projects', { method: 'POST', body: JSON.stringify(body) }),
  visualGetProject: (id) => request(`/v1/visual-forge/projects/${encodeURIComponent(id)}`),
  visualCommands: (id, body) =>
    request(`/v1/visual-forge/projects/${encodeURIComponent(id)}/commands`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  visualEvalWgsl: (id, body) =>
    request(`/v1/visual-forge/projects/${encodeURIComponent(id)}/eval-wgsl`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  visualLoadIsf: (id, body) =>
    request(`/v1/visual-forge/projects/${encodeURIComponent(id)}/isf`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  visualCheckpoints: (id) =>
    request(`/v1/visual-forge/projects/${encodeURIComponent(id)}/checkpoints`),
  visualCreateCheckpoint: (id, label) =>
    request(`/v1/visual-forge/projects/${encodeURIComponent(id)}/checkpoints`, {
      method: 'POST',
      body: JSON.stringify({ label }),
    }),
  visualRollbackCheckpoint: (id, chkId) =>
    request(
      `/v1/visual-forge/projects/${encodeURIComponent(id)}/checkpoints/${encodeURIComponent(chkId)}/rollback`,
      { method: 'POST', body: JSON.stringify({}) }
    ),
  visualCapture: (id, body = {}) =>
    request(`/v1/visual-forge/projects/${encodeURIComponent(id)}/capture`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  visualRender: (id, body = {}) =>
    request(`/v1/visual-forge/projects/${encodeURIComponent(id)}/render`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  visualEvolve: (id, body = {}) =>
    request(`/v1/visual-forge/projects/${encodeURIComponent(id)}/evolve`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  visualIoStatus: () => request('/v1/visual-forge/io/status'),
  visualIoOsc: (body) =>
    request('/v1/visual-forge/io/osc', { method: 'POST', body: JSON.stringify(body) }),
  visualIoDmx: (body) =>
    request('/v1/visual-forge/io/dmx', { method: 'POST', body: JSON.stringify(body) }),
  visualSyncLights: (id, body) =>
    request(`/v1/visual-forge/projects/${encodeURIComponent(id)}/sync-lights`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  visualEvents: (id, unreadOnly = false, markRead = false) =>
    request(
      `/v1/visual-forge/projects/${encodeURIComponent(id)}/events?unread_only=${unreadOnly}&mark_read=${markRead}`
    ),
  visualShaderBundle: (id) =>
    request(`/v1/visual-forge/projects/${encodeURIComponent(id)}/shader-bundle`),
  visualAudioUrl: (id) => {
    const base = `/v1/visual-forge/projects/${encodeURIComponent(id)}/audio`
    const t = getToken()
    return t ? `${base}?token=${encodeURIComponent(t)}` : base
  },
  visualWsUrl: (id) => {
    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:'
    const t = getToken()
    const base = `${proto}//${window.location.host}/ws/visual/${encodeURIComponent(id)}`
    return t ? `${base}?token=${encodeURIComponent(t)}` : base
  },

  // Pure-Rust Video-Forge (/v1/video-forge/*)
  videoForgeLoras: () => request('/v1/video-forge/loras'),
  videoForgeLoraInspect: (filename) =>
    request('/v1/video-forge/loras/inspect', {
      method: 'POST',
      body: JSON.stringify({ filename }),
    }),
  videoForgeLoraExport: (body) =>
    request('/v1/video-forge/loras/export', {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  videoForgeLoraCompose: (body) =>
    request('/v1/video-forge/loras/compose', {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  videoForgeTimelinePlan: (body) =>
    request('/v1/video-forge/timeline/plan', {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  videoForgeAudioEnvelope: (body) =>
    request('/v1/video-forge/audio-envelope', {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  videoForgeMaskProfile: (body) =>
    request('/v1/video-forge/mask-profile', {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  videoForgeAutoprompt: (body) =>
    request('/v1/video-forge/autoprompt', {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  videoForgeProjects: () => request('/v1/video-forge/projects'),
  videoForgeCreateProject: (body) =>
    request('/v1/video-forge/projects', {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  videoForgeGetProject: (id) =>
    request(`/v1/video-forge/projects/${encodeURIComponent(id)}`),
  videoForgeProjectAutoprompt: (id, body = {}) =>
    request(`/v1/video-forge/projects/${encodeURIComponent(id)}/autoprompt`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  videoForgeProjectReroll: (id, body = {}) =>
    request(`/v1/video-forge/projects/${encodeURIComponent(id)}/reroll`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  videoForgeProjectRender: (id, body = { assemble_master: true }) =>
    request(`/v1/video-forge/projects/${encodeURIComponent(id)}/render`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  videoForgePublishReview: (id, body = {}) =>
    request(`/v1/video-forge/projects/${encodeURIComponent(id)}/publish-review`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  videoForgeCheckpoints: (id) =>
    request(`/v1/video-forge/projects/${encodeURIComponent(id)}/checkpoints`),
  videoForgeCreateCheckpoint: (id, label = '') =>
    request(`/v1/video-forge/projects/${encodeURIComponent(id)}/checkpoints`, {
      method: 'POST',
      body: JSON.stringify({ label }),
    }),
  videoForgeRollbackCheckpoint: (id, chkId) =>
    request(
      `/v1/video-forge/projects/${encodeURIComponent(id)}/checkpoints/${encodeURIComponent(chkId)}/rollback`,
      { method: 'POST', body: '{}' }
    ),
}

/** Build an authenticated library content URL with optional multi-asset index. */
export function authedContentUrl(id, index = 0) {
  const base = api.libraryContentUrl(id, index)
  const t = getToken()
  if (!t) return base
  return base + (base.includes('?') ? '&' : '?') + `token=${encodeURIComponent(t)}`
}

/** Build an authenticated 480px thumbnail URL for a library job. */
export function authedThumbUrl(id) {
  const base = api.libraryThumbUrl(id)
  const t = getToken()
  if (!t) return base
  return base + `?token=${encodeURIComponent(t)}`
}

/** Build an authenticated URL for any review item media endpoint. */
export function authedReviewUrl(contentUrl) {
  if (!contentUrl) return ''
  const t = getToken()
  if (!t) return contentUrl
  return contentUrl + (contentUrl.includes('?') ? '&' : '?') + `token=${encodeURIComponent(t)}`
}

/** Read a File as data URL for local API upload. */
export function fileToDataUrl(file) {
  return new Promise((resolve, reject) => {
    const r = new FileReader()
    r.onload = () => resolve(r.result)
    r.onerror = reject
    r.readAsDataURL(file)
  })
}
