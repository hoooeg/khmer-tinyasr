# Deploy Free Live Demo on Cloudflare Pages

Host the 100% browser-based Khmer TinyASR demo on **Cloudflare Pages** for **$0/month** with a free permanent HTTPS URL (`https://khmer-tinyasr.pages.dev`) — no custom domain and no backend server required.

## Option 1: Connect GitHub Repository (Recommended — Auto-Deploys on Push)

1. Sign in to the [Cloudflare Dashboard](https://dash.cloudflare.com/) (free account).
2. Go to **Workers & Pages** → **Create** → **Pages** → **Connect to Git**.
3. Select your repository: **`hoooeg/khmer-tinyasr`**.
4. Configure build settings:
   - **Project name:** `khmer-tinyasr` *(gives you `https://khmer-tinyasr.pages.dev`)*
   - **Production branch:** `main`
   - **Framework preset:** `None`
   - **Build command:** *(leave empty)*
   - **Build output directory:** `site`
5. Click **Save and Deploy**.

Your site goes live in ~10 seconds and stays online 24/7. Every future push to `main` automatically updates it.

## Option 2: Direct CLI Deploy (Wrangler)

```powershell
npx wrangler pages deploy site --project-name=khmer-tinyasr
```

## How It Works

- Static files in `site/` are served globally from Cloudflare's edge CDN.
- When a visitor opens the page and clicks **Start Offline Dictation** or **Upload Audio**, their browser downloads `tinyasr.wasm`, `en-km.tzf.gz`, and `silero_vad.onnx.gz` once (~32 MB total) and caches them permanently in **IndexedDB**.
- All Khmer transcription runs privately inside the visitor's browser Web Worker — zero server CPU, zero audio uploads, and zero monthly hosting bill.
