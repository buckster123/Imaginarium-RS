## What

<!-- one paragraph: what landed -->

## Why

<!-- the hole this closes, or the surface it adds -->

## Verify

Ran locally the same gates CI runs:

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets --locked -- -D warnings`
- [ ] `cargo clippy -p imaginarium-cli --features midi --all-targets --locked -- -D warnings`
- [ ] `cargo test --workspace --locked`
- [ ] `cd ui-web && npm run build && git diff --exit-code dist/`

## Notes

<!-- follow-ups, deliberately out of scope, merge order -->
