const CACHE_NAME = "astral-clash-v54";

const PRECACHE_URLS = [
  "./",
  "./index.html",
  "./manifest.webmanifest",
  "./icons/icon-192.png",
  "./icons/icon-512.png",
  "./icons/favicon.png",
  "./pkg/arena.js",
  "./pkg/arena_bg.wasm",
  "./assets/fighters.json",
  "./assets/clips/idle.mclip",
  "./assets/clips/walk.mclip",
  "./assets/clips/walk_to_run.mclip",
  "./assets/clips/run.mclip",
  "./assets/clips/jump.mclip",
  "./assets/clips/double_jump.mclip",
  "./assets/clips/fall.mclip",
  "./assets/clips/land.mclip",
  "./assets/clips/crouch.mclip",
  "./assets/clips/jab.mclip",
  "./assets/clips/jab2.mclip",
  "./assets/clips/smash.mclip",
  "./assets/clips/ftilt.mclip",
  "./assets/clips/nair.mclip",
  "./assets/clips/fair.mclip",
  "./assets/clips/bair.mclip",
  "./assets/clips/up_atk.mclip",
  "./assets/clips/down_atk.mclip",
  "./assets/clips/dair.mclip",
  "./assets/clips/dodge.mclip",
  "./assets/clips/shield.mclip",
  "./assets/clips/grab.mclip",
  "./assets/clips/throw.mclip",
  "./assets/clips/crouch_walk.mclip",
  "./assets/clips/special_n.mclip",
  "./assets/clips/special_u.mclip",
  "./assets/clips/dash_atk.mclip",
  "./assets/clips/slide.mclip",
  "./assets/clips/ledge_grab.mclip",
  "./assets/clips/ledge_hang.mclip",
  "./assets/clips/ledge_climb.mclip",
  "./assets/clips/dive.mclip",
  "./assets/clips/hitstun.mclip",
  "./assets/clips/tumble.mclip",
  "./assets/clips/win.mclip",
  "./assets/clips/defeat.mclip",
  "./assets/avatars/aethra.vrm",
  "./assets/avatars/kitsaki.vrm",
  "./assets/avatars/solaris.vrm",
  "./assets/avatars/astryx.vrm"
];

self.addEventListener("install", (event) => {
  self.skipWaiting();
  event.waitUntil(
    caches.open(CACHE_NAME).then((cache) =>
      Promise.allSettled(
        PRECACHE_URLS.map((url) =>
          cache.add(new Request(url, { cache: "reload" })).catch(() => null)
        )
      )
    )
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) =>
        Promise.all(
          keys
            .filter((key) => key !== CACHE_NAME)
            .map((key) => caches.delete(key))
        )
      )
      .then(() => self.clients.claim())
  );
});

self.addEventListener("fetch", (event) => {
  if (event.request.method !== "GET") return;
  const url = new URL(event.request.url);
  if (url.origin !== self.location.origin) return;

  // Network-first for HTML navigation, wasm/js bundle, and fighter manifest so deployments update immediately while staying offline-capable.
  if (event.request.mode === "navigate") {
    event.respondWith(
      fetch(event.request)
        .then((resp) => {
          if (resp && resp.status === 200) {
            const clone = resp.clone();
            caches.open(CACHE_NAME).then((c) => c.put(event.request, clone));
          }
          return resp;
        })
        .catch(() => caches.match(event.request).then((c) => c || caches.match("./index.html")))
    );
    return;
  }

  if (
    url.pathname.includes("/pkg/") ||
    url.pathname.endsWith("/assets/fighters.json")
  ) {
    event.respondWith(
      fetch(event.request)
        .then((resp) => {
          if (resp && resp.status === 200) {
            const clone = resp.clone();
            caches.open(CACHE_NAME).then((c) => c.put(event.request, clone));
          }
          return resp;
        })
        .catch(() => caches.match(event.request))
    );
    return;
  }

  event.respondWith(
    caches.match(event.request).then((cached) => {
      if (cached) return cached;
      return fetch(event.request).then((resp) => {
        if (resp && resp.status === 200) {
          const clone = resp.clone();
          caches.open(CACHE_NAME).then((c) => c.put(event.request, clone));
        }
        return resp;
      });
    })
  );
});
