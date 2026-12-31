# Contributing to Khmer TinyASR

Thank you for your interest in contributing to **Khmer TinyASR**! Contributions of all kinds — bug fixes, Khmer accuracy evaluations, SDK improvements, documentation, and examples — are welcome.

## Ways to Contribute

- **Report bugs or edge cases** (audio codecs, WebSocket streaming, Khmer word segmentation/subtitles, Windows/Linux/macOS builds) using the [Bug Report template](.github/ISSUE_TEMPLATE/bug_report.yml).
- **Suggest features** using the [Feature Request template](.github/ISSUE_TEMPLATE/feature_request.yml).
- **Improve code & SDKs:**
  - Rust core & server (`crates/khmer-tinyasr-core`, `crates/khmer-tinyasr-server`)
  - Embedded Web Studio UI (`web/index.html`)
  - Zero-dependency SDKs (`sdk/js`, `sdk/python`, `sdk/wasm`)
  - Examples & bots (`examples/`)
- **Share Khmer benchmarks & test feedback:** CER results, noisy audio edge cases, and Khmer subtitle formatting improvements.

---

## Development Setup

### Prerequisites

- **Rust** (stable toolchain via [rustup](https://rustup.rs)) — on Windows, install Visual Studio Build Tools with *Desktop development with C++*
- **Node.js 22+** (optional, for `sdk/js` and `sdk/wasm` unit tests)
- **Python 3.9+** (optional, for `sdk/python` unit tests and `tests/smoke_test.py`)

### Build & Run Locally

```bash
git clone https://github.com/hoooeg/khmer-tinyasr.git
cd khmer-tinyasr

# Run Rust unit tests
cargo test --workspace

# Run Clippy lints
cargo clippy --workspace --all-targets

# Build release binary
cargo build --release --bin khmer-tinyasr

# Start the server (models auto-download on first run)
./target/release/khmer-tinyasr serve --port 8000
```

### Run SDK & Integration Tests

```bash
# JS/TS SDK + WASM component tests
node --test sdk/js/test/sdk.test.mjs sdk/wasm/test/wasm.test.mjs

# Python SDK tests
PYTHONPATH=sdk/python/src python -m unittest discover -s sdk/python/tests -v

# End-to-end integration test (requires models downloaded)
python tests/smoke_test.py
```

---

## Design Principles

Please keep these core goals in mind when submitting changes:

1. **Single lightweight binary:** Avoid adding heavy native runtime dependencies (such as `ffmpeg` or external C++ libraries) unless strictly necessary and discussed first.
2. **Zero-dependency SDKs:** Keep `sdk/js`, `sdk/python`, and `sdk/wasm` free of third-party runtime dependencies so developers can drop them into any project cleanly.
3. **Khmer-first quality:** Never split Khmer words mid-syllable in subtitle/text outputs, and use neutral, everyday Khmer text in docs and tests.
4. **Clean `stdout`/`stderr` separation:** CLI commands emit machine-readable output (`JSON`, `JSONL`, `SRT`, `VTT`) on `stdout` and all logs on `stderr`.

---

## Pull Request Process

1. Fork the repository and create a branch from `main` (e.g. `fix/opus-channel-fallback` or `feat/custom-subtitle-width`).
2. Follow [Conventional Commits](https://www.conventionalcommits.org/) for commit messages (`feat:`, `fix:`, `docs:`, `test:`, `chore:`, `ci:`).
3. Ensure `cargo test --workspace`, `cargo clippy --workspace --all-targets`, and any affected SDK tests pass.
4. Update documentation (`README.md`, `docs/api.md`, or `CHANGELOG.md`) if you change flags, endpoints, or SDK signatures.
5. Open a Pull Request and complete the checklist in the PR template.

---

## Licensing

By contributing to Khmer TinyASR, you agree that your contributions will be licensed under the **Apache License 2.0** (see [LICENSE](LICENSE)).
