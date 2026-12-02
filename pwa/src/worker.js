// Drewzer per iPhone: API su Cloudflare Workers.
// I file dell'app (public/) li serve Cloudflare come asset statici; qui solo /api/*.
// Il Worker parla con YouTube Music al posto del telefono (il browser sarebbe bloccato dal CORS).
// L'audio il telefono lo scarica direttamente da googlevideo; /api/stream è la riserva.

const VOS = {
  ua: "com.google.visionos.youtube/1.02(RealityDevice14,1; U; CPU visionOS 25_6_0 like Mac OS X; IT)",
  client: {
    clientName: "VISIONOS", clientVersion: "1.02", clientScreen: "WATCH", platform: "MOBILE",
    deviceMake: "Apple", deviceModel: "RealityDevice14,1", osName: "visionOS", osVersion: "25.6.0.23O471",
    hl: "it", gl: "IT", utcOffsetMinutes: 0,
  },
};
const REMIX = { clientName: "WEB_REMIX", clientVersion: "1.20241127.01.00", hl: "it", gl: "IT" };
const cors = { "Access-Control-Allow-Origin": "*", "Access-Control-Allow-Headers": "*", "Access-Control-Expose-Headers": "*" };

const json = (o, s = 200, maxAge = 0) =>
  new Response(JSON.stringify(o), {
    status: s,
    headers: { "content-type": "application/json; charset=utf-8", ...cors, ...(maxAge ? { "cache-control": `public, max-age=${maxAge}` } : { "cache-control": "no-store" }) },
  });

// ------------------------------------------------------------------ utilità

const runs = (t) => (t?.runs || []).map((x) => x.text).join("") || t?.simpleText || "";
function bigThumb(u) {
  if (!u) return "";
  if (u.includes("googleusercontent.com") || u.includes("ggpht.com")) return u.replace(/=w\d+-h\d+[^&]*$/, "=w544-h544-l90-rj").replace(/=s\d+[^&]*$/, "=s544");
  return u.replace(/\/(default|mqdefault|hqdefault|sddefault|maxresdefault)\.jpg.*/, "/hqdefault.jpg");
}
function thumbOf(o) {
  const t = o?.musicThumbnailRenderer?.thumbnail?.thumbnails || o?.croppedSquareThumbnailRenderer?.thumbnail?.thumbnails || o?.thumbnail?.thumbnails || o?.thumbnails || [];
  return bigThumb(t[t.length - 1]?.url || "");
}
function parseDur(s) {
  const m = (s || "").match(/(\d+):(\d+)(?::(\d+))?\s*$/);
  if (!m) return 0;
  return m[3] ? +m[1] * 3600 + +m[2] * 60 + +m[3] : +m[1] * 60 + +m[2];
}
const yearOf = (s) => +((s || "").match(/\b(19|20)\d{2}\b/) || [0])[0] || 0;
function walk(o, fn) {
  if (!o || typeof o !== "object") return;
  if (fn(o) === false) return;
  if (Array.isArray(o)) for (const x of o) walk(x, fn);
  else for (const k in o) walk(o[k], fn);
}

// Tutte le richieste a YouTube saltano la cache di Cloudflare (cache: "no-store"): una risposta
// di blocco non deve mai essere riservita. Nota: cf.cacheTtl = 0 farebbe il contrario (forza la cache).
async function remix(endpoint, body) {
  const r = await fetch(`https://music.youtube.com/youtubei/v1/${endpoint}?prettyPrint=false`, {
    method: "POST",
    cache: "no-store",
    headers: { "content-type": "application/json", Origin: "https://music.youtube.com", Referer: "https://music.youtube.com/", "User-Agent": "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15" },
    body: JSON.stringify({ context: { client: REMIX }, ...body }),
  });
  if (!r.ok) throw new Error(`YouTube Music HTTP ${r.status}`);
  return r.json();
}

// Riga di elenco (brano, album, artista, video) dei risultati / degli album.
function listItem(m) {
  const cols = (m.flexColumns || []).map((c) => runs(c.musicResponsiveListItemFlexColumnRenderer?.text));
  const fixed = (m.fixedColumns || []).map((c) => runs(c.musicResponsiveListItemFixedColumnRenderer?.text));
  const vid = m.playlistItemData?.videoId || m.overlay?.musicItemThumbnailOverlayRenderer?.content?.musicPlayButtonRenderer?.playNavigationEndpoint?.watchEndpoint?.videoId;
  const be = m.navigationEndpoint?.browseEndpoint;
  const parts = (cols[1] || "").split(" • ").map((x) => x.trim()).filter(Boolean);
  // id dell'album dalla colonna "artista • album"
  let albumId = "";
  for (const c of m.flexColumns || []) for (const r of c.musicResponsiveListItemFlexColumnRenderer?.text?.runs || []) {
    const id = r.navigationEndpoint?.browseEndpoint?.browseId || "";
    if (id.startsWith("MPRE")) albumId = id;
  }
  return { vid, browseId: be?.browseId || "", pageType: be?.browseEndpointContextSupportedConfigs?.browseEndpointContextMusicConfig?.pageType || "", title: cols[0] || "", parts, cols, fixed, thumb: thumbOf(m.thumbnail), albumId };
}

function asTrack(it, fallbackArtist = "", fallbackAlbum = "", fallbackThumb = "") {
  // risultati "Brani": [artista, album, durata]; "Video": [artista, visualizzazioni, durata]
  const p = it.parts.filter((x) => !/^(Brano|Video|Song|Episodio)$/i.test(x));
  const dur = parseDur(it.fixed[0] || p[p.length - 1] || "");
  const noDur = p.filter((x) => !/^\d+:\d+(:\d+)?$/.test(x));
  const isViews = (x) => /visualizzazion|views|riproduzion|plays/i.test(x);
  return {
    id: it.vid,
    title: it.title,
    artist: noDur[0] && !isViews(noDur[0]) ? noDur[0] : fallbackArtist,
    album: noDur[1] && !isViews(noDur[1]) ? noDur[1] : fallbackAlbum,
    albumId: it.albumId || "",
    duration: dur,
    thumb: it.thumb || fallbackThumb,
  };
}

// Card (album, singolo, playlist, artista) dei caroselli.
function twoRow(r) {
  const be = r.navigationEndpoint?.browseEndpoint;
  const watch = r.navigationEndpoint?.watchEndpoint;
  const sub = runs(r.subtitle);
  return {
    kind: watch ? "track" : (be?.browseId || "").startsWith("UC") ? "artist" : (be?.browseId || "").startsWith("MPRE") ? "album" : "playlist",
    id: watch?.videoId || be?.browseId || "",
    title: runs(r.title),
    subtitle: sub.replace(/ • /g, " · "),
    year: yearOf(sub),
    thumb: thumbOf(r.thumbnailRenderer),
  };
}

// ------------------------------------------------------------------ InnerTube

let visitorCache = { v: "", t: 0 };
const CKEY = (k) => new Request("https://cache.drewzer.internal/" + k);
// Memoria dell'istanza (sempre disponibile) + cache di Cloudflare (attiva sui domini propri, non su workers.dev).
const MEM = new Map();
async function cacheGet(k) {
  const m = MEM.get(k);
  if (m) { if (m.exp > Date.now()) return m.v; MEM.delete(k); }
  try { const r = await caches.default.match(CKEY(k)); return r ? await r.json() : null; } catch { return null; }
}
async function cachePut(k, v, ttl) {
  MEM.set(k, { v, exp: Date.now() + ttl * 1000 });
  if (MEM.size > 500) MEM.delete(MEM.keys().next().value);
  try { await caches.default.put(CKEY(k), new Response(JSON.stringify(v), { headers: { "content-type": "application/json", "cache-control": `max-age=${Math.max(1, Math.floor(ttl))}` } })); } catch {}
}
async function cacheDel(k) {
  MEM.delete(k);
  try { await caches.default.delete(CKEY(k)); } catch {}
}
// Header uguali per visitor_id, player e audio: sempre lo stesso "dispositivo" visionOS.
const vosHeaders = (vd) => ({ "User-Agent": VOS.ua, "X-Goog-Api-Format-Version": "2", "content-type": "application/json", ...(vd ? { "X-Goog-Visitor-Id": vd } : {}) });

// Visitor id stabile (6 ore): cambiarlo a ogni errore sembra più un bot, non meno.
async function visitor() {
  if (visitorCache.v && Date.now() - visitorCache.t < 6 * 3600e3) return visitorCache.v;
  const shared = await cacheGet("visitor");
  if (shared?.v) { visitorCache = { v: shared.v, t: Date.now() }; return shared.v; }
  const r = await fetch("https://www.youtube.com/youtubei/v1/visitor_id?prettyPrint=false", {
    method: "POST",
    cache: "no-store",
    headers: vosHeaders(""),
    body: JSON.stringify({ context: { client: VOS.client } }),
  }).catch(() => null);
  const v = (r?.ok && (await r.json().catch(() => null))?.responseContext?.visitorData) || "";
  if (v) { visitorCache = { v, t: Date.now() }; await cachePut("visitor", { v }, 6 * 3600); }
  return v;
}

// "blocked": YouTube rifiuta il server (403, 429 o "conferma di non essere un bot"), non il brano.
async function player(id) {
  const vd = await visitor();
  const r = await fetch(`https://youtubei.googleapis.com/youtubei/v1/player?prettyPrint=false&id=${id}`, {
    method: "POST",
    cache: "no-store",
    headers: vosHeaders(vd),
    body: JSON.stringify({ context: { client: { ...VOS.client, visitorData: vd } }, videoId: id, contentCheckOk: true, racyCheckOk: true }),
  });
  const p = await r.json().catch(() => null);
  const status = (r.ok && p?.playabilityStatus?.status) || `HTTP ${r.status}`;
  const blocked = status === "LOGIN_REQUIRED" || r.status === 403 || r.status === 429;
  const fmts = (p?.streamingData?.adaptiveFormats || []).filter((f) => (f.mimeType || "").startsWith("audio/mp4") && f.url);
  fmts.sort((a, b) => (b.bitrate || 0) - (a.bitrate || 0));
  // durata esatta dell'audio (approxDurationMs); Safari su iPhone a volte ne calcola una sbagliata
  const exact = Number(fmts[0]?.approxDurationMs || 0) / 1000;
  return { status, blocked, reason: p?.playabilityStatus?.reason || "", url: fmts[0]?.url || "", duration: exact || Number(p?.videoDetails?.lengthSeconds || 0) };
}

// Link audio riusati finché sono validi; dopo un blocco, una breve pausa senza disturbare YouTube.
// fresh: l'app ha già provato e fallito → niente link vecchio né pausa, chiedi un link nuovo.
async function playerCached(id, fresh = false) {
  if (fresh) await cacheDel("player/" + id);
  else {
    const hit = await cacheGet("player/" + id);
    if (hit) return hit;
    const blocked = await cacheGet("blocked");
    if (blocked) return { status: "LOGIN_REQUIRED", blocked: true, reason: "attesa dopo un blocco", url: "", duration: 0, wait: true };
  }
  const p = await player(id);
  if (p.url) {
    const exp = Number(new URL(p.url).searchParams.get("expire") || 0);
    const ttl = exp ? exp - Date.now() / 1000 - 15 * 60 : 3 * 3600;
    if (ttl > 60) await cachePut("player/" + id, p, ttl);
  } else if (p.blocked) {
    await cachePut("blocked", { t: Date.now() }, 20);
  }
  return p;
}

const FILTERS = {
  songs: "EgWKAQIIAWoKEAoQCRADEAQQBQ==",
  videos: "EgWKAQIQAWoKEAoQCRADEAQQBQ==",
  albums: "EgWKAQIYAWoKEAoQCRADEAQQBQ==",
  artists: "EgWKAQIgAWoKEAoQCRADEAQQBQ==",
};

async function search(q, kind) {
  const data = await remix("search", { query: q, params: FILTERS[kind] || FILTERS.songs });
  const out = [];
  walk(data, (o) => {
    if (out.length >= 40) return false;
    if (!o.musicResponsiveListItemRenderer) return;
    const it = listItem(o.musicResponsiveListItemRenderer);
    if (kind === "albums" && it.browseId.startsWith("MPRE")) {
      const p = it.parts.filter((x) => !/^(Album|Singolo|EP|Single)$/i.test(x));
      const y = yearOf(it.parts.join(" "));
      out.push({ kind: "album", id: it.browseId, title: it.title, subtitle: [p[0], y || ""].filter(Boolean).join(" · "), year: y, thumb: it.thumb });
    } else if (kind === "artists" && it.browseId.startsWith("UC")) {
      out.push({ kind: "artist", id: it.browseId, title: it.title, subtitle: it.parts.slice(1).join(" · "), thumb: it.thumb });
    } else if ((kind === "songs" || kind === "videos") && it.vid) {
      out.push(asTrack(it));
    }
    return false;
  });
  return out;
}

async function album(id) {
  const data = await remix("browse", { browseId: id });
  let title = "", artist = "", sub = "", thumb = "", artistId = "";
  walk(data, (o) => {
    const h = o.musicResponsiveHeaderRenderer || o.musicDetailHeaderRenderer;
    if (!h) return;
    title = runs(h.title);
    for (const r of [...(h.straplineTextOne?.runs || []), ...(h.subtitle?.runs || [])]) {
      const id = r.navigationEndpoint?.browseEndpoint?.browseId || "";
      if (id.startsWith("UC") && !artistId) artistId = id;
    }
    artist = runs(h.straplineTextOne) || runs(h.subtitle).split(" • ").slice(-2, -1)[0] || "";
    sub = runs(h.subtitle);
    thumb = thumbOf(h.thumbnail?.musicThumbnailRenderer ? h.thumbnail : h.thumbnail?.croppedSquareThumbnailRenderer ? h.thumbnail : h.thumbnail);
    return false;
  });
  const tracks = [];
  walk(data, (o) => {
    if (!o.musicResponsiveListItemRenderer) return;
    const it = listItem(o.musicResponsiveListItemRenderer);
    if (it.vid) {
      const t = asTrack(it, artist, title, thumb);
      // negli album la seconda colonna è vuota o contiene i featuring
      t.artist = it.cols[1] || artist;
      t.album = title;
      t.albumId = id;
      t.thumb = thumb || it.thumb;
      tracks.push(t);
    }
    return false;
  });
  return { id, title, artist, artistId, subtitle: sub.replace(/ • /g, " · "), year: yearOf(sub), thumb, tracks };
}

async function artist(id) {
  const data = await remix("browse", { browseId: id });
  let name = "", thumb = "", subs = "";
  walk(data, (o) => {
    const h = o.musicImmersiveHeaderRenderer || o.musicVisualHeaderRenderer || o.musicResponsiveHeaderRenderer;
    if (!h) return;
    name = runs(h.title);
    thumb = thumbOf(h.thumbnail) || thumbOf(h.foregroundThumbnail);
    subs = runs(h.subscriptionButton?.subscribeButtonRenderer?.subscriberCountText) || runs(h.subtitle);
    return false;
  });
  const songs = [];
  const shelves = [];
  walk(data, (o) => {
    if (o.musicShelfRenderer && !songs.length) {
      walk(o.musicShelfRenderer, (x) => {
        if (!x.musicResponsiveListItemRenderer) return;
        const it = listItem(x.musicResponsiveListItemRenderer);
        if (it.vid) songs.push(asTrack(it, name));
        return false;
      });
      return false;
    }
    if (o.musicCarouselShelfRenderer) {
      const c = o.musicCarouselShelfRenderer;
      const t = runs(c.header?.musicCarouselShelfBasicHeaderRenderer?.title);
      const items = (c.contents || []).map((x) => x.musicTwoRowItemRenderer && twoRow(x.musicTwoRowItemRenderer)).filter((x) => x && x.id && x.kind !== "track");
      if (items.length) shelves.push({ title: t, items });
      return false;
    }
  });
  if (subs && /^\d/.test(subs) && !/[a-z]{4}/i.test(subs)) subs += " iscritti";
  return { id, name, thumb: thumb.replace(/=w\d+-h\d+.*$/, "=w800-h800-p-l90-rj"), subtitle: subs, songs: songs.slice(0, 15), shelves };
}

async function playlist(id) {
  const data = await remix("browse", { browseId: id.startsWith("VL") ? id : "VL" + id });
  let title = "", sub = "", thumb = "";
  walk(data, (o) => {
    const h = o.musicResponsiveHeaderRenderer || o.musicDetailHeaderRenderer || o.musicEditablePlaylistDetailHeaderRenderer;
    if (!h) return;
    title = runs(h.title);
    sub = runs(h.subtitle) || runs(h.straplineTextOne);
    thumb = thumbOf(h.thumbnail);
    return false;
  });
  const tracks = [];
  walk(data, (o) => {
    if (tracks.length >= 100) return false;
    if (!o.musicResponsiveListItemRenderer) return;
    const it = listItem(o.musicResponsiveListItemRenderer);
    if (it.vid) tracks.push(asTrack(it));
    return false;
  });
  return { id, title, subtitle: sub.replace(/ • /g, " · "), thumb: thumb || tracks[0]?.thumb || "", tracks };
}

// Elemento di un carosello in formato "riga" (es. "Mix brani", "Artisti più ascoltati").
function rowCard(m) {
  const it = listItem(m);
  if (it.vid) return { ...asTrack(it), kind: "track" };
  const id = it.browseId;
  if (!id) return null;
  const kind = id.startsWith("UC") ? "artist" : id.startsWith("MPRE") ? "album" : "playlist";
  return { kind, id, title: it.title, subtitle: it.parts.join(" · "), year: yearOf(it.parts.join(" ")), thumb: it.thumb };
}

// Tutti i caroselli di una pagina (card o righe), come sezioni {title, items}.
function carousels(data, max = 20) {
  const out = [];
  walk(data, (o) => {
    if (!o.musicCarouselShelfRenderer) return;
    const c = o.musicCarouselShelfRenderer;
    const title = runs(c.header?.musicCarouselShelfBasicHeaderRenderer?.title);
    const items = (c.contents || [])
      .map((x) => (x.musicTwoRowItemRenderer ? twoRow(x.musicTwoRowItemRenderer) : x.musicResponsiveListItemRenderer ? rowCard(x.musicResponsiveListItemRenderer) : null))
      .filter((x) => x && x.id)
      .slice(0, max);
    if (items.length) out.push({ title, items });
    return false;
  });
  return out;
}

// Riquadri colorati di mood e generi.
function tiles(data) {
  const out = [];
  walk(data, (o) => {
    if (!o.gridRenderer) return;
    const g = o.gridRenderer;
    const items = (g.items || [])
      .map((x) => x.musicNavigationButtonRenderer)
      .filter((b) => b?.clickCommand?.browseEndpoint?.params)
      .map((b) => ({ title: runs(b.buttonText), params: b.clickCommand.browseEndpoint.params, color: "#" + ((b.solid?.leftStripeColor >>> 0) & 0xffffff).toString(16).padStart(6, "0") }));
    if (items.length) out.push({ title: runs(g.header?.gridHeaderRenderer?.title), tiles: items });
    return false;
  });
  return out;
}

// Home come sulla TV: novità, consigli di YouTube Music, classifiche, mood e generi.
async function home() {
  const [releases, feed, charts, moods] = await Promise.all([
    remix("browse", { browseId: "FEmusic_new_releases_albums" }).catch(() => null),
    remix("browse", { browseId: "FEmusic_home" }).catch(() => null),
    remix("browse", { browseId: "FEmusic_charts", formData: { selectedValues: ["IT"] } }).catch(() => null),
    remix("browse", { browseId: "FEmusic_moods_and_genres" }).catch(() => null),
  ]);
  const rel = [];
  walk(releases, (o) => {
    if (rel.length >= 20) return false;
    if (o.musicTwoRowItemRenderer) {
      const c = twoRow(o.musicTwoRowItemRenderer);
      if (c.id) rel.push(c);
      return false;
    }
  });
  const sections = [];
  if (rel.length) sections.push({ title: "Nuove uscite", items: rel });
  const seen = new Set(["Nuove uscite"]);
  for (const s of [...carousels(feed), ...carousels(charts, 30)]) {
    if (seen.has(s.title)) continue;
    seen.add(s.title);
    sections.push(s);
  }
  // mood e generi in fondo, come riquadri colorati
  sections.push(...tiles(moods));
  return { sections };
}

async function category(params) {
  const data = await remix("browse", { browseId: "FEmusic_moods_and_genres_category", params });
  let title = "";
  walk(data, (o) => {
    const h = o.musicHeaderRenderer || o.musicResponsiveHeaderRenderer;
    if (!h) return;
    title = runs(h.title);
    return false;
  });
  return { title, sections: carousels(data, 30) };
}

async function radio(id) {
  const data = await remix("next", { videoId: id, playlistId: "RDAMVM" + id, isAudioOnly: true, enablePersistentPlaylistPanel: true });
  const out = [];
  walk(data, (o) => {
    if (out.length >= 50) return false;
    const v = o.playlistPanelVideoRenderer;
    if (!v) return;
    if (v.videoId) {
      const by = runs(v.longBylineText || v.shortBylineText).split(" • ");
      let albumId = "";
      for (const r of v.longBylineText?.runs || []) if ((r.navigationEndpoint?.browseEndpoint?.browseId || "").startsWith("MPRE")) albumId = r.navigationEndpoint.browseEndpoint.browseId;
      out.push({ id: v.videoId, title: runs(v.title), artist: by[0] || "", album: by.length > 2 ? by[1] : "", albumId, duration: parseDur(runs(v.lengthText)), thumb: thumbOf(v.thumbnail) });
    }
    return false;
  });
  return out;
}

async function lyrics(artistName, title, dur) {
  const ua = { "User-Agent": "Drewzer (https://github.com/arCt1cX/drewzer)" };
  const a = artistName.split(/,| & | e | feat\.? | x /i)[0].trim();
  const t = title.replace(/\s*[\(\[][^)\]]*(feat|ft\.|with|con|prod)[^)\]]*[\)\]]/gi, "").replace(/\s*-\s*(official|lyric|audio|video).*$/i, "").trim();
  const u = new URL("https://lrclib.net/api/get");
  u.searchParams.set("artist_name", a);
  u.searchParams.set("track_name", t);
  if (dur) u.searchParams.set("duration", String(dur));
  const r = await fetch(u, { headers: ua });
  if (r.ok) {
    const j = await r.json();
    if (j.syncedLyrics || j.plainLyrics) return { synced: j.syncedLyrics || "", plain: j.plainLyrics || "" };
  }
  const s = new URL("https://lrclib.net/api/search");
  s.searchParams.set("q", `${a} ${t}`);
  const l = (await (await fetch(s, { headers: ua })).json()) || [];
  const close = l.filter((x) => !dur || Math.abs((x.duration || 0) - dur) < 6);
  const hit = close.find((x) => x.syncedLyrics) || close[0] || l.find((x) => x.syncedLyrics);
  return { synced: hit?.syncedLyrics || "", plain: hit?.plainLyrics || "" };
}

async function stream(req, id, fresh) {
  const range = req.headers.get("range") || "bytes=0-";
  const audio = (url) => fetch(url, { cache: "no-store", headers: { "User-Agent": VOS.ua, Range: range } });
  let p = await playerCached(id, fresh);
  let up = p.url ? await audio(p.url) : null;
  // link già usato e rifiutato da googlevideo: uno nuovo, una volta sola
  if (up && (up.status === 403 || up.status === 429) && !fresh) {
    p = await playerCached(id, true);
    up = p.url ? await audio(p.url) : null;
  }
  if (!up) return json({ error: p.reason || p.status || "non disponibile", status: p.status, blocked: !!p.blocked }, 502);
  const h = new Headers(cors);
  for (const k of ["content-type", "content-length", "content-range", "accept-ranges"]) {
    const v = up.headers.get(k);
    if (v) h.set(k, v);
  }
  h.set("cache-control", "no-store");
  return new Response(up.body, { status: up.status, headers: h });
}

// Immagine di Google ripassata dal Worker (con CORS), solo per leggerne il colore nel player.
async function img(u) {
  const host = (() => { try { return new URL(u).hostname; } catch { return ""; } })();
  if (!/(googleusercontent|ggpht|ytimg)\.com$/.test(host)) return json({ error: "host" }, 400);
  const r = await fetch(u, { cf: { cacheTtl: 86400, cacheEverything: true } });
  const h = new Headers(cors);
  h.set("content-type", r.headers.get("content-type") || "image/jpeg");
  h.set("cache-control", "public, max-age=86400");
  return new Response(r.body, { status: r.status, headers: h });
}

// ------------------------------------------------------------------ router

export default {
  async fetch(req, env) {
    const u = new URL(req.url);
    const q = (k) => u.searchParams.get(k) || "";
    if (req.method === "OPTIONS") return new Response(null, { headers: cors });
    if (!u.pathname.startsWith("/api/")) return env.ASSETS.fetch(req);
    try {
      switch (u.pathname) {
        case "/api/search": return json(await search(q("q"), q("kind") || "songs"), 200, 600);
        case "/api/album": return json(await album(q("id")), 200, 3600);
        case "/api/artist": return json(await artist(q("id")), 200, 3600);
        case "/api/playlist": return json(await playlist(q("id")), 200, 1800);
        case "/api/home": return json(await home(), 200, 1800);
        case "/api/category": return json(await category(q("params")), 200, 3600);
        case "/api/radio": return json(await radio(q("v")), 200, 600);
        // fresh=1: tentativo dopo un errore; r=… (casuale) lo ignora il Worker, serve solo a rendere unico l'URL
        case "/api/player": return json({ ...(await playerCached(q("v"), q("fresh") === "1")), colo: req.cf?.colo || "" });
        case "/api/stream": return await stream(req, q("v"), q("fresh") === "1");
        case "/api/img": return await img(q("u"));
        case "/api/lyrics": return json(await lyrics(q("artist"), q("title"), +q("dur") || 0), 200, 86400);
        default: return json({ error: "not found" }, 404);
      }
    } catch (e) {
      return json({ error: String((e && e.message) || e) }, 500);
    }
  },
};
