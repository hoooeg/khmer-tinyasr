## Summary

<!-- Briefly describe what this PR changes and why. -->

Fixes #<!-- issue number, if applicable -->

## Type of Change

- [ ] Bug fix (non-breaking change that fixes an issue)
- [ ] New feature (non-breaking change that adds functionality)
- [ ] Breaking change (fix or feature that changes existing API/CLI behavior)
- [ ] Documentation / Examples / CI

## Affected Components

- [ ] Rust core (`crates/khmer-tinyasr-core`)
- [ ] Server / WebSocket (`crates/khmer-tinyasr-server`)
- [ ] Embedded Studio UI (`web/index.html`)
- [ ] TypeScript / JS SDK (`sdk/js`)
- [ ] Python SDK (`sdk/python`)
- [ ] Browser WASM Component (`sdk/wasm`)
- [ ] Examples / Docs / CI

## Verification

- [ ] `cargo test --workspace` passes
- [ ] `cargo clippy --workspace --all-targets` passes without warnings
- [ ] Affected SDK unit tests pass (`sdk/js`, `sdk/wasm`, `sdk/python`)
- [ ] End-to-end smoke test (`python tests/smoke_test.py`) verified (if server/core changed)
- [ ] Documentation (`README.md`, `docs/api.md`, or `CHANGELOG.md`) updated where relevant

## Notes for Reviewers

<!-- Optional: benchmarks, screenshots (for UI changes), or design tradeoffs. -->
