// Service worker: l'app si apre anche senza rete (guscio in cache), le copertine dei brani
// scaricati vengono dalla cache. I brani scaricati stanno in "drewzer-offline" e NON vanno mai
// cancellati qui: agli aggiornamenti si eliminano solo le vecchie versioni del guscio (drewzer-vN).
const CACHE = "drewzer-v10";
const SHELL = ["/", "/app.css", "/app.js", "/icon.svg", "/icon-180.png", "/manifest.webmanifest"];

self.addEventListener("install", (e) => {
  e.waitUntil(caches.open(CACHE).then((c) => c.addAll(SHELL)).then(() => self.skipWaiting()));
});
self.addEventListener("activate", (e) => {
  e.waitUntil(
    caches.keys()
      .then((ks) => Promise.all(ks.filter((k) => /^drewzer-v\d+$/.test(k) && k !== CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim())
  );
});
self.addEventListener("fetch", (e) => {
  const req = e.request;
  if (req.method !== "GET") return;
  const u = new URL(req.url);
  // copertine: prima la cache dei download, poi la rete
  if (req.destination === "image" && u.origin !== location.origin) {
    e.respondWith(caches.open("drewzer-img").then((c) => c.match(req.url)).then((r) => r || fetch(req)));
    return;
  }
  if (u.origin !== location.origin || u.pathname.startsWith("/api/")) return;
  // app: rete prima, cache se offline
  e.respondWith(
    fetch(req)
      .then((r) => { const copy = r.clone(); caches.open(CACHE).then((c) => c.put(req, copy)); return r; })
      .catch(() => caches.match(req).then((r) => r || caches.match("/")))
  );
});
