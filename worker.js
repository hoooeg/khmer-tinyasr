const UPSTREAM_REV = "c2e03f26442ab2e4b9e14c3919a85eede2f86d84";

const MODEL_ROUTES = {
  "/models/tinyasr.wasm": {
    contentType: "application/wasm",
    urls: [
      `https://cdn.jsdelivr.net/gh/dkaraush/tinyasr@${UPSTREAM_REV}/web/tinyasr.wasm`,
      `https://raw.githubusercontent.com/dkaraush/tinyasr/${UPSTREAM_REV}/web/tinyasr.wasm`,
    ],
  },
  "/models/en-km.tzf.gz": {
    contentType: "application/gzip",
    urls: [
      "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/en-km.tzf.gz",
    ],
  },
  "/models/silero_vad.onnx.gz": {
    contentType: "application/gzip",
    urls: [
      "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/silero_vad.onnx.gz",
      `https://raw.githubusercontent.com/dkaraush/tinyasr/${UPSTREAM_REV}/models/silero_vad.onnx`,
    ],
  },
};

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const route = MODEL_ROUTES[url.pathname];

    if (route) {
      if (request.method === "OPTIONS") {
        return new Response(null, {
          status: 204,
          headers: {
            "Access-Control-Allow-Origin": "*",
            "Access-Control-Allow-Methods": "GET, HEAD, OPTIONS",
          },
        });
      }
      if (request.method !== "GET" && request.method !== "HEAD") {
        return new Response("Method Not Allowed", { status: 405 });
      }

      let lastErr = "upstream unavailable";
      for (const upstreamUrl of route.urls) {
        try {
          const upstream = await fetch(upstreamUrl, {
            method: request.method,
            redirect: "follow",
            headers: { "User-Agent": "khmer-tinyasr-worker/0.3" },
            cf: { cacheEverything: true, cacheTtl: 86400 },
          });
          if (!upstream.ok) {
            lastErr = `${upstream.status} ${upstream.statusText}`;
            continue;
          }

          const headers = new Headers();
          headers.set("Content-Type", upstream.headers.get("Content-Type") || route.contentType);
          const len = upstream.headers.get("Content-Length");
          if (len) headers.set("Content-Length", len);
          headers.set("Cache-Control", "public, max-age=86400, immutable");
          headers.set("Access-Control-Allow-Origin", "*");
          headers.set("X-Content-Type-Options", "nosniff");

          return new Response(request.method === "HEAD" ? null : upstream.body, {
            status: 200,
            headers,
          });
        } catch (err) {
          lastErr = String(err && err.message || err);
        }
      }

      return new Response(`Failed to fetch model upstream: ${lastErr}`, { status: 502 });
    }

    return env.ASSETS.fetch(request);
  },
};
