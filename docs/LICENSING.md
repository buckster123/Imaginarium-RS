# Licensing

## Headless Stack, Audio Forge &amp; Visual Forge (Default)

All twelve headless studio, Audio Forge, and Visual Forge crates — `audio-core`,
`audio-analyze`, `audio-sample-forge`, `audio-synths`, `audio-clap`,
`visual-core`, `visual-engine`, `visual-io`, `imaginarium-core`,
`imaginarium-cli`, `imaginarium-mcp`, `imaginarium-server` — plus the Vue 3
Studio+ / Audio Forge / Visual Forge VJ Deck / Screening Room assets embedded by
the server are dual-licensed under:

- **MIT** ([`LICENSE-MIT`](../LICENSE-MIT))
- **Apache-2.0** ([`LICENSE-APACHE`](../LICENSE-APACHE))

You may choose either license.

### Commercial License Firewall (Audio Forge + Visual Forge)
All `audio-*` and `visual-*` crates enforce a strict permissive-only dependency
policy via [`deny.toml`](../deny.toml) (MIT / Apache-2.0 / BSD / ISC / Zlib /
CC0 / Unlicense — **zero GPL/LGPL/AGPL**, explicitly banning copyleft/proprietary
VJ traps like `ableton-link`, `ndi`, `hydra-synth`, `ghost-arcade`, and
unmaintained `isf`), ensuring commercial music, visuals, and lighting workflows
built with Imaginarium-RS remain clean.

## Native Slint App

`crates/imaginarium-slint` (`imaginarium-app`) is **GPL-3.0-only**
(text: [`LICENSE-GPL`](../LICENSE-GPL)).

Distributing the native GUI binary carries GPL-3.0 compliance obligations.
Distributing only the headless stack (`imaginarium` CLI / MCP / HTTP server /
Audio Forge without `imaginarium-slint`) does **not** pull GPL obligations, as
`imaginarium-slint` is excluded from default workspace members.

## Third-Party APIs &amp; Optional Open-Weight Models

- **Cloud APIs (BYOK):** Usage of xAI Imagine, Google Gemini, or `fal.ai` is
  governed by your own API keys and each provider's terms of service.
  Imaginarium-RS is an independent client and is not affiliated with xAI, Google,
  fal.ai, or MiniMax.
- **Optional Self-Hosted Open-Weight Audio/Video Models:** Downloaded and run
  separately by the user under each upstream model's license (e.g., **ACE-Step
  1.5/XL**: MIT; **MiniMax-Music3**: MiniMax Community License free `<$20M/yr`;
  **[ACE Music](https://acemusic.ai) v1 Flash**: ACE Music Community License
  free `<$500k/yr` with attribution; **Stable Audio 3.0**: Stability Community
  License free `<$1M/yr`).
