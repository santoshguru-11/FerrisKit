const CACHE_NAME = "ferriskit-offline-v0.4";
const PRECACHE_URLS = ["./", "./index.html", "./manifest.json", "./icon-192.png", "./icon-512.png"];

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches
      .open(CACHE_NAME)
      .then((cache) => cache.addAll(PRECACHE_URLS))
      .then(() => self.skipWaiting())
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) =>
        Promise.all(keys.filter((k) => k !== CACHE_NAME).map((k) => caches.delete(k)))
      )
      .then(() => self.clients.claim())
  );
});

// The same file from any build: `app-1a2b3c4d5e6f7a8b.js` and `worker.js?v=123` change name with every build.
const family = (url) => new URL(url).pathname.replace(/-[0-9a-f]{16}(?=[._])/, "");

// Keeps only the newest build of each file, so old ones do not pile up on the device.
async function store(request, response) {
  const cache = await caches.open(CACHE_NAME);
  for (const old of await cache.keys()) {
    if (old.url !== request.url && family(old.url) === family(request.url)) await cache.delete(old);
  }
  await cache.put(request, response);
}

self.addEventListener("fetch", (event) => {
  if (event.request.method !== "GET") return;
  const url = new URL(event.request.url);
  if (url.origin !== self.location.origin) return;

  // Network-first for HTML navigations so new deployments update immediately; cache fallback when offline.
  if (event.request.mode === "navigate") {
    event.respondWith(
      // Asks the server even when the browser kept a copy, which can be up to ten minutes old.
      fetch(event.request.url, { cache: "no-cache" })
        .then((resp) => {
          if (resp.ok) {
            const copy = resp.clone();
            caches.open(CACHE_NAME).then((c) => c.put(event.request, copy));
          }
          return resp;
        })
        .catch(() => caches.match(event.request).then((r) => r || caches.match("./index.html")))
    );
    return;
  }

  // Cache-first for hashed or versioned WASM, JS, CSS, and icon assets.
  event.respondWith(
    caches.match(event.request).then((cached) => {
      if (cached) return cached;
      return fetch(event.request).then((resp) => {
        if (resp.ok) {
          const copy = resp.clone();
          event.waitUntil(store(event.request, copy));
        }
        return resp;
      });
    })
  );
});
