# Licensing

## 100% Dual `MIT OR Apache-2.0` Repository

Every crate in `Imaginarium-RS` — `audio-core`, `audio-analyze`, `audio-sample-forge`,
`audio-synths`, `audio-clap`, `visual-core`, `visual-engine`, `visual-io`,
`imaginarium-core`, `imaginarium-cli`, `imaginarium-mcp`, and `imaginarium-server` —
together with the embedded zero-CDN Vue 3 Studio+, Audio Forge DAW, Visual Forge
VJ Deck, and LAN Screening Room (`ui-web/`) is dual-licensed under:

- **MIT** ([`LICENSE-MIT`](../LICENSE-MIT))
- **Apache-2.0** ([`LICENSE-APACHE`](../LICENSE-APACHE))

You may choose either license. Third-party permissive DSP and model attributions
are recorded in [`NOTICE`](../NOTICE).

*(Note: The early standalone GPL-3.0 `imaginarium-slint` desktop prototype was
retired in Dec 2026; native Slint kiosk/desktop integration lives in sibling
`ApexOS-RS` talking to Imaginarium over its HTTP API.)*

## Commercial License Firewall (`deny.toml`)

All 12 workspace crates (including optional `--all-features`) enforce a strict
permissive-only dependency policy via [`deny.toml`](../deny.toml) (`MIT`,
`Apache-2.0`, `BSD-2/3-Clause`, `ISC`, `Zlib`, `CC0-1.0`, `Unlicense`, `BSL-1.0`,
`Unicode-3.0`, `CDLA-Permissive-2.0` — **zero GPL, LGPL, AGPL, or MPL-2.0 crates**),
explicitly blocking copyleft or proprietary audio/VJ traps (`aubio`, `rubberband`,
`vst3-sys`, `pitch-core/pesto`, `ableton-link`, `ndi`, `hydra-synth`, `ghost-arcade`).

## 4-Tier Model `LicenseTier` Metadata & User Asset Responsibility

Models in `imaginarium-core::models` carry explicit `LicenseTier` tags filterable via
`imaginarium models --license-tier <tier>` and `GET /v1/models?license_tier=<tier>`:

1. **`apache2`:** Pure Apache-2.0 / MIT open-weight models (`Wan 2.2`, `Wan-VACE 14B`,
   `Wan-Animate-2`, `ACE-Step 1.5 / 1.5-XL`, local `Kokoro-82M` TTS, Blender, SVG).
2. **`indie-safe`:** Revenue-threshold commercial community licenses (`Lightricks LTX-2.5`
   `<$10M/yr`, `Stable Audio 3.0` `<$1M/yr`, `ACE Music v1 Flash` `<$500k/yr` w/ attribution).
3. **`custom-restricted`:** Custom community terms requiring review before commercial
   deployment (`MiniMax-H3` open weights, `MiniMax-Music3` `<$20M/yr`).
4. **`commercial-api`:** BYOK hosted cloud APIs (`xAI Grok Imagine`, `Google Gemini /
   Nano Banana 3 / Lyria 4`, `fal.ai`), governed by your own API keys and each
   provider's commercial terms of service.

User-loaded external plugins (`.clap`, `.vst3`), neural amp captures (`.nam`),
impulse responses (`.wav`), and sample banks (`.sfz`, `.sf2`) remain governed by
their respective asset authors' licenses.
