# `<khmer-tinyasr>` — Offline Browser WebAssembly Component

Drop-in, zero-backend Khmer speech-to-text Web Component powered by [`tinyasr.wasm`](https://github.com/dkaraush/tinyasr) + `en-km.tzf` + Silero VAD, with automatic **IndexedDB offline caching** and Shadow DOM style isolation.

Works in **plain HTML, React, Vue, Svelte, Next.js, and static sites** — no backend server, no GPU, and no `COOP`/`COEP` headers required.

---

## Quickstart (3 Lines of HTML)

```html
<script type="module" src="./sdk/wasm/src/index.js"></script>

<khmer-tinyasr lang="km" beam="1" theme="dark"></khmer-tinyasr>
```

Listen to transcript events in JavaScript (or React/Vue):

```js
const el = document.querySelector("khmer-tinyasr");
el.addEventListener("khmer-partial", (e) => console.log("LIVE:", e.detail.openText));
el.addEventListener("khmer-commit", (e) => console.log("FINAL:", e.detail.fullText));
el.addEventListener("khmer-done", (e) => console.log("DONE:", e.detail.text));
```

---

## Attributes

| Attribute | Default | Description |
|---|---|---|
| `lang` | `km` | Recognition language: `km` (Khmer) or `en` (English) |
| `beam` | `1` | Beam width (`1` greedy fastest in WASM, or `4` higher accuracy) |
| `theme` | `dark` | `dark` or `light` |
| `autoload` | *(off)* | If present, downloads/caches models immediately on mount instead of on first click |
| `wasm-url` | jsDelivr pinned `tinyasr.wasm` | Override with your own self-hosted `tinyasr.wasm` URL |
| `model-url` | Hugging Face `en-km.tzf.gz` | Override with your own self-hosted `en-km.tzf.gz` (or unpacked `.tzf`) |
| `vad-url` | Hugging Face `silero_vad.onnx.gz` | Override with your own self-hosted `silero_vad.onnx.gz` (or `.onnx`) |

## Custom DOM Events

| Event | `event.detail` |
|---|---|
| `khmer-progress` | `{ stage, loaded, total, pct, cached }` |
| `khmer-ready` | `{ cached, loadMs }` |
| `khmer-partial` | `{ open, tail, openText, tailText }` |
| `khmer-commit` | `{ words, text, fullText }` |
| `khmer-done` | `{ text, words, elapsed?, rtf?, duration? }` |
| `khmer-error` | `{ message }` |

## Programmatic Headless Engine

You can also use `KhmerWasmEngine` directly without the UI element:

```js
import { KhmerWasmEngine } from "./sdk/wasm/src/index.js";

const engine = new KhmerWasmEngine();
await engine.init((p) => console.log(p.stage, p.pct + "%"));
const res = await engine.transcribePcm(pcm16kFloat32, { lang: "km", beam: 1 });
console.log(res.text);
```

## Local Demo

Serve `sdk/wasm` from any static HTTP server (e.g. `python -m http.server 8080`) and open `http://localhost:8080/demo.html`.
