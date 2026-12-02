"use strict";
// Drewzer per iPhone. Niente framework: pagine a pila stile iOS, player, libreria locale.

const $ = (s, el = document) => el.querySelector(s);
const $$ = (s, el = document) => [...el.querySelectorAll(s)];
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
const fmt = (s) => { s = Math.max(0, Math.floor(s || 0)); return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`; };
const firstArtist = (a) => (a || "").split(/,| & | e | feat\.? | x /i)[0].trim();
const au = $("#au");

// ------------------------------------------------------------------ icone
const P = {
  menu: "M3 6.5h18v2H3zm0 4.5h18v2H3zm0 4.5h18v2H3z",
  back: "M15.7 4.3a1 1 0 0 1 0 1.4L9.4 12l6.3 6.3a1 1 0 1 1-1.4 1.4l-7-7a1 1 0 0 1 0-1.4l7-7a1 1 0 0 1 1.4 0z",
  search: "M10.5 3a7.5 7.5 0 0 1 5.9 12.1l4.3 4.2a1 1 0 0 1-1.4 1.4l-4.2-4.3A7.5 7.5 0 1 1 10.5 3zm0 2a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11z",
  home: "M11.3 3.3a1 1 0 0 1 1.4 0l8 7.5A1 1 0 0 1 21 11.5V20a1 1 0 0 1-1 1h-5a1 1 0 0 1-1-1v-5h-4v5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-8.5a1 1 0 0 1 .3-.7l8-7.5z",
  lib: "M4 3h2v18H4zm5 0h2v18H9zm5.4.8 1.9-.6 5.4 17.1-1.9.6z",
  heart: "M12 20.6s-7.6-4.7-9.5-9.3C1.1 7.9 3.3 4 7.2 4c2 0 3.6 1.1 4.8 2.7C13.2 5.1 14.8 4 16.8 4c3.9 0 6.1 3.9 4.7 7.3-1.9 4.6-9.5 9.3-9.5 9.3z",
  plus: "M11 4h2v7h7v2h-7v7h-2v-7H4v-2h7z",
  play: "M8 5.1v13.8a1 1 0 0 0 1.5.9l11-6.9a1 1 0 0 0 0-1.8l-11-6.9A1 1 0 0 0 8 5.1z",
  pause: "M6.5 4.5h4v15h-4zm7 0h4v15h-4z",
  next: "M16.5 5h2v14h-2zM4.5 5.9v12.2a1 1 0 0 0 1.5.9l9-6.1a1 1 0 0 0 0-1.8L6 5a1 1 0 0 0-1.5.9z",
  prev: "M5.5 5h2v14h-2zM19.5 5.9v12.2a1 1 0 0 1-1.5.9l-9-6.1a1 1 0 0 1 0-1.8L18 5a1 1 0 0 1 1.5.9z",
  shuffle: "M17 3l4 4-4 4V8h-2.1a3 3 0 0 0-2.5 1.3l-5 7.4A5 5 0 0 1 3.2 19H2v-2h1.2a3 3 0 0 0 2.5-1.3l5-7.4A5 5 0 0 1 14.9 6H17zM2 5h1.2a5 5 0 0 1 4.2 2.3l.6.8-1.2 1.8-1-1.5A3 3 0 0 0 3.2 7H2zm15 8 4 4-4 4v-3h-2.1a5 5 0 0 1-4.2-2.3l-.6-.8 1.2-1.8 1 1.5a3 3 0 0 0 2.5 1.4H17z",
  repeat: "M7 7h10V4l4 4-4 4V9H7a2 2 0 0 0-2 2v1H3v-1a4 4 0 0 1 4-4zm10 10H7v3l-4-4 4-4v3h10a2 2 0 0 0 2-2v-1h2v1a4 4 0 0 1-4 4z",
  dots: "M5 10.2a1.8 1.8 0 1 1 0 3.6 1.8 1.8 0 0 1 0-3.6zm7 0a1.8 1.8 0 1 1 0 3.6 1.8 1.8 0 0 1 0-3.6zm7 0a1.8 1.8 0 1 1 0 3.6 1.8 1.8 0 0 1 0-3.6z",
  down: "M4.3 8.3a1 1 0 0 1 1.4 0L12 14.6l6.3-6.3a1 1 0 1 1 1.4 1.4l-7 7a1 1 0 0 1-1.4 0l-7-7a1 1 0 0 1 0-1.4z",
  clock: "M12 2a10 10 0 1 1 0 20 10 10 0 0 1 0-20zm0 2a8 8 0 1 0 0 16 8 8 0 0 0 0-16zm1 3v4.6l3.2 3.2-1.4 1.4-3.8-3.8V7z",
  gear: "M10.5 2h3l.5 2.6a7.9 7.9 0 0 1 1.9 1.1l2.5-.9 1.5 2.6-2 1.7a8 8 0 0 1 0 2.2l2 1.7-1.5 2.6-2.5-.9a7.9 7.9 0 0 1-1.9 1.1l-.5 2.6h-3l-.5-2.6a7.9 7.9 0 0 1-1.9-1.1l-2.5.9-1.5-2.6 2-1.7a8 8 0 0 1 0-2.2l-2-1.7 1.5-2.6 2.5.9A7.9 7.9 0 0 1 10 4.6zM12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z",
  trash: "M9 3h6l1 2h4v2H4V5h4zm-3 6h12l-1 12H7zm4 2v8h1.5v-8zm3.5 0v8H15v-8z",
  edit: "M4 17.3V20h2.7l9.9-9.9-2.7-2.7zM18.7 8l1.6-1.6a1 1 0 0 0 0-1.4l-1.3-1.3a1 1 0 0 0-1.4 0L16 5.3z",
  radio: "M12 9.5a2.5 2.5 0 1 1 0 5 2.5 2.5 0 0 1 0-5zM7.1 7.1l1.4 1.4a5 5 0 0 0 0 7l-1.4 1.4a7 7 0 0 1 0-9.8zm9.8 0a7 7 0 0 1 0 9.8l-1.4-1.4a5 5 0 0 0 0-7zM4.2 4.2l1.4 1.4a9 9 0 0 0 0 12.8l-1.4 1.4a11 11 0 0 1 0-15.6zm15.6 0a11 11 0 0 1 0 15.6l-1.4-1.4a9 9 0 0 0 0-12.8z",
  queue: "M3 5h13v2H3zm0 4h13v2H3zm0 4h8v2H3zm11 0 7 4-7 4z",
  playNext: "M3 5h13v2H3zm0 4h13v2H3zm11 2 7 4-7 4zM3 13h8v2H3z",
  album: "M12 2a10 10 0 1 1 0 20 10 10 0 0 1 0-20zm0 7a3 3 0 1 0 0 6 3 3 0 0 0 0-6zm0 2a1 1 0 1 1 0 2 1 1 0 0 1 0-2z",
  artist: "M12 3a4.5 4.5 0 1 1 0 9 4.5 4.5 0 0 1 0-9zm0 11c4.4 0 8 2 8 4.5V21H4v-2.5C4 16 7.6 14 12 14z",
  handle: "M4 8h16v2H4zm0 6h16v2H4z",
  listAdd: "M3 5h13v2H3zm0 4h13v2H3zm0 4h9v2H3zm15-1h2v3h3v2h-3v3h-2v-3h-3v-2h3z",
  minus: "M5 11h14v2H5z",
  note: "M9 18.5a3 3 0 1 1-2-2.8V5.5l12-2.5v12.5a3 3 0 1 1-2-2.8V7.6l-8 1.7z",
  save: "M5 3h11l3 3v13a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zm2 2v4h8V5zm5 8a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5z",
  download: "M11 3h2v9.2l3.3-3.3 1.4 1.4L12 16l-5.7-5.7 1.4-1.4 3.3 3.3zM5 18h14v2H5z",
  done: "M12 2a10 10 0 1 1 0 20 10 10 0 0 1 0-20zm-1.2 13.6 6.4-6.4-1.4-1.4-5 5-2.4-2.4-1.4 1.4z",
};
const ic = (n) => `<svg viewBox="0 0 24 24"><path d="${P[n]}"/></svg>`;

// ------------------------------------------------------------------ dati salvati sul telefono
const DB = {
  get(k, d) { try { const v = localStorage.getItem("dz." + k); return v === null ? d : JSON.parse(v); } catch { return d; } },
  set(k, v) { try { localStorage.setItem("dz." + k, JSON.stringify(v)); } catch {} },
};
const lib = {
  likes: DB.get("likes", []),
  playlists: DB.get("playlists", []),
  recent: DB.get("recent", []),
  plays: DB.get("plays", {}),
  searches: DB.get("searches", []),
  settings: Object.assign({ accent: 0, endMode: "similar", proxy: false }, DB.get("settings", {})),
};
const save = (k) => DB.set(k, lib[k]);
const slim = (t) => ({ id: t.id, title: t.title, artist: t.artist || "", album: t.album || "", albumId: t.albumId || "", duration: t.duration || 0, thumb: t.thumb || "" });
const isLiked = (id) => lib.likes.some((x) => x.id === id);

const ACCENTS = [
  ["Viola", "#A26BFF", "#C3A2FF", "#2A1748"], ["Blu", "#4F8CFF", "#9BBEFF", "#14254A"],
  ["Acqua", "#2EC4B6", "#8FE6DD", "#0F3532"], ["Verde", "#4ADE80", "#A7F0C2", "#12351F"],
  ["Rosa", "#F472B6", "#F9B8DA", "#3F1630"], ["Arancio", "#FB923C", "#FDC79A", "#43230D"],
  ["Rosso", "#F25F5C", "#F8A9A8", "#3F1414"], ["Oro", "#F5C451", "#FADF9E", "#3D300F"],
];
function applyAccent() {
  const a = ACCENTS[lib.settings.accent] || ACCENTS[0];
  const r = document.documentElement.style;
  r.setProperty("--a", a[1]); r.setProperty("--ah", a[2]); r.setProperty("--al", a[3]);
}

// ------------------------------------------------------------------ rete
const cache = new Map();
async function api(path, ttl = 300e3) {
  const c = cache.get(path);
  if (c && Date.now() - c.t < ttl) return c.v;
  const r = await fetch("/api/" + path);
  const v = await r.json();
  if (!r.ok) throw new Error(v.error || "errore " + r.status);
  cache.set(path, { v, t: Date.now() });
  return v;
}

// Ingressi: indirizzi da cui il telefono raggiunge il Worker. "" = questo stesso sito.
// Per avere strade davvero diverse aggiungi altri indirizzi dello STESSO Worker, ad esempio
// "https://musica.tuodominio.it" (un dominio tuo collegato al Worker): un nome diverso = una connessione nuova.
// Il Worker risponde già con CORS aperto, quindi funzionano anche da un altro dominio.
const INGRESSI = [""];
let ingresso = 0;
const base = () => INGRESSI[ingresso % INGRESSI.length];
const nomeIngresso = (b) => b || "questo sito";
// tentativo successivo: ingresso dopo, invece di ribattere sullo stesso
function cambiaIngresso() { ingresso = (ingresso + 1) % INGRESSI.length; return base(); }
const rnd = () => Math.random().toString(36).slice(2, 10);

// Su blocco (403, 429, "non sei un bot"): al massimo 5 tentativi, attese crescenti con un po' di caso
// (circa 4, 8, 16, 32 s, ±30%), così i tentativi non arrivano a YouTube a ritmo fisso.
const MAX_TENTATIVI = 5;
const attesa = (n) => Math.round(4000 * 2 ** n * (0.7 + Math.random() * 0.6));

// Registro di cosa ha provato l'app (Impostazioni → Registro di rete), ultimi 80 eventi.
const netLog = {
  m: DB.get("netlog", []),
  add(e) {
    e.t = Date.now();
    this.m.unshift(e);
    if (this.m.length > 80) this.m.length = 80;
    DB.set("netlog", this.m);
    console.info("[drewzer rete]", e);
    for (const p of nav.stack) if (p.name === "netlog") p.refresh();
  },
  clear() { this.m = []; DB.set("netlog", this.m); },
};

// ------------------------------------------------------------------ avvisi
let toastT;
function toast(m) {
  const t = $("#toast");
  t.textContent = m; t.classList.add("on");
  clearTimeout(toastT); toastT = setTimeout(() => t.classList.remove("on"), 2000);
}

// ------------------------------------------------------------------ elementi comuni
// Ogni pagina tiene i suoi elenchi in page.lists: le righe puntano lì con data-l / data-i.
function trackRows(page, key, list, opts = {}) {
  page.lists[key] = list;
  const cid = player.cur()?.id;
  return `<div class="list">${list.map((t, i) => `
    <div class="row${t.id === cid ? " cur" : ""}" data-l="${key}" data-i="${i}" role="button">
      ${opts.num ? `<span class="num">${i + 1}</span>` : `<img class="cv" loading="lazy" src="${esc(t.thumb)}" alt="">`}
      <div class="tx"><div class="t1">${esc(t.title)}</div><div class="t2">${esc([t.artist, opts.num ? "" : t.album].filter(Boolean).join(" · "))}</div></div>
      <span class="eq"><i></i><i></i><i></i></span>
      ${isLiked(t.id) ? `<svg class="heartS" viewBox="0 0 24 24"><path d="${P.heart}"/></svg>` : ""}
      ${dlBadge(t.id)}
      ${t.duration ? `<span class="dur">${fmt(t.duration)}</span>` : ""}
      <button class="dots" data-more="${key}" data-i="${i}" aria-label="Altro">${ic("dots")}</button>
    </div>`).join("")}</div>`;
}
function cards(page, key, items) {
  page.lists[key] = items;
  return `<div class="car">${items.map((c, i) => {
    if (c.kind === "liked") return `<button class="card" data-c="${key}" data-i="${i}"><div class="tileLiked">${ic("heart")}</div><div class="t1">Preferiti</div><div class="t2">${lib.likes.length} brani</div></button>`;
    if (c.kind === "new") return `<button class="card" data-c="${key}" data-i="${i}"><div class="tileNew">${ic("plus")}</div><div class="t1">Nuova playlist</div><div class="t2">Crea</div></button>`;
    if (c.kind === "mix") return `<button class="card" data-c="${key}" data-i="${i}"><div class="mixCv"><img loading="lazy" src="${esc(c.thumb)}" alt=""><i></i><span>${esc(c.title)}</span></div><div class="t2" style="margin-top:8px">${esc(c.subtitle)}</div></button>`;
    const t2 = c.kind === "track" ? c.artist : c.subtitle;
    return `<button class="card${c.kind === "artist" ? " round" : ""}" data-c="${key}" data-i="${i}"><img class="cv" loading="lazy" src="${esc(c.thumb)}" alt=""><div class="t1">${esc(c.title)}</div><div class="t2">${esc(t2 || "")}</div></button>`;
  }).join("")}</div>`;
}
// sezioni di YouTube Music: caroselli di card oppure riquadri colorati (mood, generi)
function sections(page, list) {
  return list.map((s, i) => {
    if (s.tiles) {
      page.lists["t" + i] = s.tiles;
      return sec(s.title) + `<div class="tiles">${s.tiles.map((t, j) => `<button class="tile" data-tile="t${i}" data-i="${j}" style="--tc:${esc(t.color)}"><span>${esc(t.title)}</span></button>`).join("")}</div>`;
    }
    return sec(s.title) + cards(page, "r" + i, s.items);
  }).join("");
}
const spinner = () => `<div class="spin"></div>`;
const emptyBox = (icon, title, text) => `<div class="empty">${ic(icon)}<b>${esc(title)}</b>${esc(text)}</div>`;
const sec = (title, action) => `<div class="sec"><h2>${esc(title)}</h2>${action ? `<button data-sec="${action[1]}">${esc(action[0])}</button>` : ""}</div>`;

// clic su card: apre la pagina giusta
function openCard(c, list) {
  if (c.kind === "track") return player.play(list.filter((x) => x.kind === "track").map(cardToTrack), list.filter((x) => x.kind === "track").indexOf(c));
  if (c.kind === "album") return nav.push("album", { id: c.id, title: c.title });
  if (c.kind === "artist") return nav.push("artist", { id: c.id, title: c.title });
  if (c.kind === "playlist") return nav.push("ytplaylist", { id: c.id, title: c.title });
  if (c.kind === "liked") return nav.push("likes");
  if (c.kind === "new") return newPlaylist();
  if (c.kind === "local") return nav.push("playlist", { id: c.id });
  if (c.kind === "mix") return nav.push("mix", { mix: c });
}
const cardToTrack = (c) => (c.kind === "track" ? { id: c.id, title: c.title, artist: c.artist || c.subtitle || "", album: c.album || "", albumId: c.albumId || "", duration: c.duration || 0, thumb: c.thumb } : c);

// ------------------------------------------------------------------ navigazione a pagine
const PAGES = {};
const nav = {
  stack: [],
  root(name, params = {}) {
    for (const p of this.stack) p.el.remove();
    this.stack = [];
    this._open(name, params, "fade");
  },
  push(name, params = {}) {
    closeDrawer();
    if (player.open) player.hide();
    this._open(name, params, "enter");
  },
  pop() {
    if (this.stack.length < 2) return;
    const top = this.stack.pop();
    top.el.classList.add("leave");
    const below = this.stack[this.stack.length - 1];
    below.el.classList.remove("under");
    setTimeout(() => top.el.remove(), 380);
    below.refresh?.();
    this._chrome();
  },
  _open(name, params, anim) {
    const def = PAGES[name];
    const el = document.createElement("div");
    el.className = "page p-" + name + " " + anim;
    const page = { name, params, el, lists: {}, title: def.title?.(params) || "" };
    el.addEventListener("scroll", () => { $("#nav").classList.toggle("solid", el.scrollTop > 40); if (name === "home") $("#statusFade").classList.toggle("on", el.scrollTop > 10); }, { passive: true });
    el.addEventListener("click", (e) => onPageClick(e, page));
    $("#pages").appendChild(el);
    const prev = this.stack[this.stack.length - 1];
    this.stack.push(page);
    page.refresh = () => def.render(page);
    def.render(page);
    requestAnimationFrame(() => requestAnimationFrame(() => {
      el.classList.remove("enter", "fade");
      if (prev && anim === "enter") prev.el.classList.add("under");
    }));
    this._chrome();
  },
  top() { return this.stack[this.stack.length - 1]; },
  _chrome() {
    const top = this.top();
    const deep = this.stack.length > 1;
    $("#navLeft").innerHTML = ic(deep ? "back" : "menu");
    $("#navLeft").setAttribute("aria-label", deep ? "Indietro" : "Menu");
    $("#navTitle").textContent = top?.title || "";
    $("#nav").classList.toggle("solid", (top?.el.scrollTop || 0) > 40);
    $("#navRight").style.visibility = top?.name === "search" ? "hidden" : "visible";
    $("#nav").classList.toggle("hidden", top?.name === "home");
    $("#statusFade").classList.toggle("on", top?.name === "home" && top.el.scrollTop > 10);
    drawerMark();
  },
};
$("#navLeft").onclick = () => (nav.stack.length > 1 ? nav.pop() : openDrawer());
$("#navRight").innerHTML = ic("search");
$("#navRight").onclick = () => nav.push("search");

// scorrimento dal bordo sinistro per tornare indietro (come iOS)
(() => {
  let sx = 0, sy = 0, on = false, dx = 0;
  const pages = $("#pages");
  pages.addEventListener("touchstart", (e) => {
    const t = e.touches[0];
    on = nav.stack.length > 1 && t.clientX < 24;
    sx = t.clientX; sy = t.clientY; dx = 0;
  }, { passive: true });
  pages.addEventListener("touchmove", (e) => {
    if (!on) return;
    const t = e.touches[0];
    dx = Math.max(0, t.clientX - sx);
    if (Math.abs(t.clientY - sy) > 40 && dx < 30) { on = false; nav.top().el.style.transform = ""; return; }
    const top = nav.top().el;
    top.style.transition = "none";
    top.style.transform = `translateX(${dx}px)`;
  }, { passive: true });
  pages.addEventListener("touchend", () => {
    if (!on) return;
    on = false;
    const top = nav.top().el;
    top.style.transition = ""; top.style.transform = "";
    if (dx > window.innerWidth * 0.3) nav.pop();
  });
})();

// clic dentro le pagine (righe, card, menu "⋯")
function onPageClick(e, page) {
  const more = e.target.closest("[data-more]");
  if (more) { e.stopPropagation(); const l = page.lists[more.dataset.more]; trackSheet(l[+more.dataset.i], { page, key: more.dataset.more, index: +more.dataset.i }); return; }
  const row = e.target.closest(".row[data-l]");
  if (row) { const l = page.lists[row.dataset.l]; const i = +row.dataset.i; const t = l[i]; if (t.kind && t.kind !== "track") return openCard(t, l); player.play(l, i); return; }
  const tile = e.target.closest("[data-tile]");
  if (tile) { const t = page.lists[tile.dataset.tile][+tile.dataset.i]; nav.push("category", { params: t.params, title: t.title, color: t.color }); return; }
  const card = e.target.closest("[data-c]");
  if (card) { const l = page.lists[card.dataset.c]; openCard(l[+card.dataset.i], l); return; }
  const act = e.target.closest("[data-act]");
  if (act) page.actions?.[act.dataset.act]?.(act);
  const s = e.target.closest("[data-sec]");
  if (s) page.actions?.[s.dataset.sec]?.(s);
}

// ------------------------------------------------------------------ menu laterale
const DRAWER = [
  ["home", "Home", "home"], ["search", "Cerca", "search"], ["library", "Libreria", "lib"],
  ["likes", "Preferiti", "heart"], ["playlists", "Playlist", "queue"], ["downloads", "Scaricati", "download"], ["recent", "Ascoltati di recente", "clock"],
  null, ["settings", "Impostazioni", "gear"],
];
function buildDrawer() {
  $("#dItems").innerHTML = DRAWER.map((d) => (d ? `<button class="di" data-go="${d[0]}">${ic(d[2])}<span>${d[1]}</span></button>` : `<div class="dSep"></div>`)).join("");
  $$("#dItems [data-go]").forEach((b) => (b.onclick = () => {
    const g = b.dataset.go;
    closeDrawer();
    if (g === "home") nav.root("home"); else { nav.root("home"); nav.push(g); }
  }));
}
function drawerMark() {
  const top = nav.stack[1]?.name || nav.stack[0]?.name;
  $$("#dItems [data-go]").forEach((b) => b.classList.toggle("on", b.dataset.go === top));
}
function openDrawer() { $("#drawer").classList.add("on"); $("#scrim").classList.add("on"); }
function closeDrawer() { $("#drawer").classList.remove("on"); $("#scrim").classList.remove("on"); }
$("#scrim").onclick = closeDrawer;
$("#dNow").onclick = () => { closeDrawer(); player.show(); };
(() => {
  let sx = 0, open = false;
  const d = $("#drawer");
  d.addEventListener("touchstart", (e) => { sx = e.touches[0].clientX; open = true; }, { passive: true });
  d.addEventListener("touchmove", (e) => {
    if (!open) return;
    const dx = Math.min(0, e.touches[0].clientX - sx);
    d.style.transition = "none"; d.style.transform = `translateX(${dx}px)`;
  }, { passive: true });
  d.addEventListener("touchend", (e) => {
    open = false; d.style.transition = ""; d.style.transform = "";
    if (e.changedTouches[0].clientX - sx < -70) closeDrawer();
  });
})();

// ------------------------------------------------------------------ pagine
const greet = () => { const h = new Date().getHours(); return h < 5 ? "Buonanotte" : h < 13 ? "Buongiorno" : h < 18 ? "Buon pomeriggio" : "Buonasera"; };

// mix personali dai tuoi ascolti (come la versione PC/TV)
function mixDefs() {
  const by = new Map();
  for (const { t, n } of Object.values(lib.plays)) {
    const k = firstArtist(t.artist).toLowerCase();
    if (!k) continue;
    const e = by.get(k) || { name: firstArtist(t.artist), n: 0, seed: t, best: 0 };
    e.n += n;
    if (n > e.best) { e.best = n; e.seed = t; }
    by.set(k, e);
  }
  for (const t of lib.likes) { const e = by.get(firstArtist(t.artist).toLowerCase()); if (e) e.n += 2; }
  const top = [...by.values()].filter((e) => e.n >= 2).sort((a, b) => b.n - a.n).slice(0, 4);
  const mixes = top.map((e, i) => ({ kind: "mix", id: "a" + i, title: `Il tuo mix ${i + 1}`, subtitle: `${e.name} e artisti simili`, thumb: e.seed.thumb, seed: e.seed, artist: e.name.toLowerCase() }));
  if (lib.likes.length >= 3) {
    const s = lib.likes[Math.floor(Math.random() * Math.min(lib.likes.length, 10))];
    mixes.push({ kind: "mix", id: "fav", title: "Mix preferiti", subtitle: "I tuoi cuori e brani simili", thumb: s.thumb, seed: s, artist: "" });
  }
  return mixes;
}

PAGES.home = {
  render(page) {
    const mixes = mixDefs();
    const libCards = [{ kind: "liked" }, ...lib.playlists.map((p) => ({ kind: "local", id: p.id, title: p.name, subtitle: `${p.tracks.length} brani`, thumb: p.tracks[0]?.thumb || "" })), { kind: "new" }];
    const recent = lib.recent.slice(0, 20).map((t) => ({ ...t, kind: "track" }));
    let h = `<div class="homeBar"><button class="nb" data-act="menu" aria-label="Menu">${ic("menu")}</button><button class="nb" data-act="search" aria-label="Cerca">${ic("search")}</button></div><div class="lt">${greet()}</div>`;
    if (!lib.recent.length && !lib.likes.length) h += `<div class="lsub">Cerca un brano per iniziare: tocca la lente in alto.</div>`;
    if (mixes.length) h += sec("I tuoi mix") + cards(page, "mix", mixes);
    if (recent.length) h += sec("Ascoltati di recente", ["Vedi tutti", "recent"]) + cards(page, "recent", recent);
    h += sec("La tua libreria", ["Apri", "library"]) + cards(page, "lib", libCards);
    h += `<div id="homeRemote">${spinner()}</div>`;
    page.el.innerHTML = h;
    page.actions = { recent: () => nav.push("recent"), library: () => nav.push("library"), menu: () => openDrawer(), search: () => nav.push("search") };
    const saved = DB.get("home", null);
    const show = (d) => { const box = $("#homeRemote", page.el); if (box) box.innerHTML = sections(page, d.sections || []); };
    if (saved?.d) show(saved.d);
    if (!saved || Date.now() - saved.t > 30 * 60e3) {
      api("home", 1800e3).then((d) => { DB.set("home", { t: Date.now(), d }); show(d); })
        .catch(() => { if (!saved) { const box = $("#homeRemote", page.el); if (box) box.innerHTML = ""; } });
    }
  },
};

const SCOPES = [["songs", "Brani"], ["videos", "Video"], ["albums", "Album"], ["artists", "Artisti"]];
PAGES.search = {
  title: () => "Cerca",
  render(page) {
    page.scope = page.scope || "songs";
    page.el.innerHTML = `<div class="lt">Cerca</div>
      <div class="sbox" id="sbox">${ic("search")}<input id="sq" type="search" placeholder="Brani, artisti, album, video" enterkeyhint="search" autocomplete="off" autocorrect="off" autocapitalize="off" spellcheck="false"><button class="clr" id="sclr">✕</button></div>
      <div class="scopes">${SCOPES.map(([k, l]) => `<button class="scope${k === page.scope ? " on" : ""}" data-scope="${k}">${l}</button>`).join("")}</div>
      <div id="sres"></div>`;
    const inp = $("#sq", page.el), box = $("#sbox", page.el);
    inp.value = page.q || "";
    box.classList.toggle("has", !!inp.value);
    let t;
    inp.addEventListener("input", () => { box.classList.toggle("has", !!inp.value); clearTimeout(t); t = setTimeout(() => this.run(page), 380); });
    inp.addEventListener("keydown", (e) => { if (e.key === "Enter") { inp.blur(); clearTimeout(t); this.run(page, true); } });
    $("#sclr", page.el).onclick = () => { inp.value = ""; box.classList.remove("has"); inp.focus(); this.run(page); };
    $$("[data-scope]", page.el).forEach((b) => (b.onclick = () => {
      page.scope = b.dataset.scope;
      $$("[data-scope]", page.el).forEach((x) => x.classList.toggle("on", x === b));
      this.run(page);
    }));
    this.run(page);
    if (!page.q) setTimeout(() => inp.focus(), 420);
  },
  async run(page, remember) {
    const q = ($("#sq", page.el)?.value || "").trim();
    page.q = q;
    const out = $("#sres", page.el);
    if (!q) {
      out.innerHTML = lib.searches.length
        ? sec("Ricerche recenti", ["Cancella", "clear"]) + `<div class="hist">${lib.searches.map((s) => `<button data-q="${esc(s)}">${ic("clock")}<span>${esc(s)}</span></button>`).join("")}</div>`
        : emptyBox("search", "Cosa vuoi ascoltare?", "Cerca tra brani, video (anche inediti e fan upload), album e artisti.");
      $$("[data-q]", out).forEach((b) => (b.onclick = () => { $("#sq", page.el).value = b.dataset.q; $("#sbox", page.el).classList.add("has"); this.run(page, true); }));
      page.actions = { clear: () => { lib.searches = []; save("searches"); this.run(page); } };
      return;
    }
    if (remember) { lib.searches = [q, ...lib.searches.filter((x) => x.toLowerCase() !== q.toLowerCase())].slice(0, 12); save("searches"); }
    out.innerHTML = spinner();
    const scope = page.scope;
    try {
      const r = await api(`search?kind=${scope}&q=${encodeURIComponent(q)}`);
      if (page.q !== q || page.scope !== scope) return;
      if (!r.length) { out.innerHTML = emptyBox("search", "Nessun risultato", `Nessun risultato per "${q}".`); return; }
      if (scope === "songs" || scope === "videos") out.innerHTML = trackRows(page, "res", r);
      else out.innerHTML = `<div class="list">${r.map((c, i) => `<div class="row${c.kind === "artist" ? " round" : ""}" data-l="res" data-i="${i}" role="button"><img class="cv" loading="lazy" src="${esc(c.thumb)}" alt=""><div class="tx"><div class="t1">${esc(c.title)}</div><div class="t2">${esc(c.subtitle)}</div></div></div>`).join("")}</div>`, (page.lists.res = r);
      if (remember === undefined && q.length > 2) { lib.searches = [q, ...lib.searches.filter((x) => x.toLowerCase() !== q.toLowerCase())].slice(0, 12); save("searches"); }
    } catch (e) {
      out.innerHTML = emptyBox("search", "Ricerca non riuscita", String(e.message || e));
    }
  },
};

function detailHeader(cover, title, by, meta, byAct) {
  return `<div class="hero"><img class="cv" src="${esc(cover)}" alt=""><h1>${esc(title)}</h1>${by ? `<button class="by" ${byAct ? `data-act="${byAct}"` : ""}>${esc(by)}</button>` : ""}${meta ? `<div class="meta">${esc(meta)}</div>` : ""}</div>`;
}
function playButtons(extra = "") {
  return `<div class="acts"><button class="btn pri" data-act="play">${ic("play")}Riproduci</button><button class="btn" data-act="shuffle">${ic("shuffle")}Casuale</button>${extra}</div>`;
}
function stdActions(page, getList) {
  return {
    play: () => { const l = getList(); if (l.length) { player.shuffle = false; player.play(l, 0); } },
    shuffle: () => { const l = getList(); if (l.length) player.playShuffled(l); },
  };
}

PAGES.category = {
  title: (p) => p.title,
  async render(page) {
    page.el.innerHTML = `<div class="catHero" style="--tc:${esc(page.params.color)}"><h1>${esc(page.params.title)}</h1></div>${spinner()}`;
    try {
      const d = await api("category?params=" + encodeURIComponent(page.params.params), 3600e3);
      page.el.innerHTML = `<div class="catHero" style="--tc:${esc(page.params.color)}"><h1>${esc(d.title || page.params.title)}</h1></div>` + sections(page, d.sections);
    } catch (e) { page.el.innerHTML += emptyBox("queue", "Categoria non disponibile", String(e.message || e)); }
  },
};

PAGES.album = {
  title: (p) => p.title || "Album",
  async render(page) {
    page.el.innerHTML = spinner();
    try {
      const a = await api("album?id=" + encodeURIComponent(page.params.id), 3600e3);
      page.title = a.title; nav._chrome();
      page.el.innerHTML = detailHeader(a.thumb, a.title, a.artist, [a.subtitle, a.tracks.length ? `${a.tracks.length} brani` : ""].filter(Boolean).join(" · "), a.artistId ? "artist" : "") +
        playButtons() + `<div class="acts" style="padding-top:0"><button class="btn" data-act="save">${ic("save")}Salva</button><button class="btn" data-act="dl">${ic("download")}Scarica</button></div>` + trackRows(page, "tracks", a.tracks, { num: true, dur: true });
      page.actions = { ...stdActions(page, () => a.tracks), save: () => saveAsPlaylist(a.title, a.tracks), dl: () => dl.add(a.tracks), artist: () => a.artistId && nav.push("artist", { id: a.artistId, title: a.artist }) };
    } catch (e) { page.el.innerHTML = emptyBox("album", "Album non disponibile", String(e.message || e)); }
  },
};

PAGES.ytplaylist = {
  title: (p) => p.title || "Playlist",
  async render(page) {
    page.el.innerHTML = spinner();
    try {
      const a = await api("playlist?id=" + encodeURIComponent(page.params.id), 1800e3);
      page.title = a.title || page.params.title; nav._chrome();
      page.el.innerHTML = detailHeader(a.thumb, a.title || page.params.title, "", a.subtitle) + playButtons() +
        `<div class="acts" style="padding-top:0"><button class="btn" data-act="save">${ic("save")}Salva</button><button class="btn" data-act="dl">${ic("download")}Scarica</button></div>` + trackRows(page, "tracks", a.tracks, { dur: true });
      page.actions = { ...stdActions(page, () => a.tracks), save: () => saveAsPlaylist(a.title || page.params.title, a.tracks), dl: () => dl.add(a.tracks) };
    } catch (e) { page.el.innerHTML = emptyBox("queue", "Playlist non disponibile", String(e.message || e)); }
  },
};

PAGES.artist = {
  title: (p) => p.title || "Artista",
  async render(page) {
    page.el.innerHTML = spinner();
    try {
      const a = await api("artist?id=" + encodeURIComponent(page.params.id), 3600e3);
      page.title = a.name; nav._chrome();
      page.el.innerHTML = `<div class="artHero"><img src="${esc(a.thumb)}" alt=""><h1>${esc(a.name)}</h1><p>${esc(a.subtitle)}</p></div>` +
        `<div class="acts" style="padding-top:26px"><button class="btn pri" data-act="radio">${ic("radio")}Radio artista</button><button class="btn" data-act="shuffle">${ic("shuffle")}Casuale</button></div>` +
        (a.songs.length ? sec("Brani popolari") + trackRows(page, "songs", a.songs) : "") +
        a.shelves.map((s, i) => sec(s.title) + cards(page, "s" + i, s.items)).join("");
      page.actions = {
        radio: () => a.songs[0] && player.radioFrom(a.songs[0]),
        shuffle: () => a.songs.length && player.playShuffled(a.songs),
      };
    } catch (e) { page.el.innerHTML = emptyBox("artist", "Artista non disponibile", String(e.message || e)); }
  },
};

PAGES.mix = {
  title: (p) => p.mix.title,
  async render(page) {
    const m = page.params.mix;
    page.el.innerHTML = detailHeader(m.thumb, m.title, "", m.subtitle) + playButtons() + `<div id="mixT">${spinner()}</div>`;
    try {
      const tracks = page.tracks || (page.tracks = await blendMix(m));
      $("#mixT", page.el).innerHTML = trackRows(page, "tracks", tracks);
      page.actions = stdActions(page, () => tracks);
    } catch (e) { $("#mixT", page.el).innerHTML = emptyBox("radio", "Mix non disponibile", String(e.message || e)); }
  },
};
async function blendMix(m) {
  const radio = await api("radio?v=" + m.seed.id, 600e3);
  let mine = m.artist ? [...Object.values(lib.plays).map((x) => x.t), ...lib.likes].filter((t) => firstArtist(t.artist).toLowerCase() === m.artist) : lib.likes.slice();
  mine = shuffled(mine.filter((t) => t.id !== m.seed.id));
  const out = [m.seed], seen = new Set([m.seed.id]);
  let k = 0;
  for (const t of radio) {
    if (seen.has(t.id)) continue;
    out.push(t); seen.add(t.id); k++;
    if (k % 3 === 0) { const x = mine.find((y) => !seen.has(y.id)); if (x) { out.push(x); seen.add(x.id); } }
    if (out.length >= 60) break;
  }
  return out;
}
const shuffled = (a) => { a = a.slice(); for (let i = a.length - 1; i > 0; i--) { const j = Math.floor(Math.random() * (i + 1)); [a[i], a[j]] = [a[j], a[i]]; } return a; };

PAGES.library = {
  title: () => "Libreria",
  render(page) {
    const pl = lib.playlists;
    page.el.innerHTML = `<div class="lt">Libreria</div>
      <div class="group">
        <button class="gi" data-act="likes"><b>Preferiti</b><span>${lib.likes.length} ›</span></button>
        <button class="gi" data-act="downloads"><b>Scaricati</b><span>${Object.keys(dl.index).length} ›</span></button>
        <button class="gi" data-act="recent"><b>Ascoltati di recente</b><span>${lib.recent.length} ›</span></button>
      </div>
      <div class="gl">Playlist</div>
      <div class="list">${pl.map((p, i) => `<div class="row" data-act="open" data-i="${i}" role="button"><img class="cv" src="${esc(p.tracks[0]?.thumb || "/icon.svg")}" alt=""><div class="tx"><div class="t1">${esc(p.name)}</div><div class="t2">${p.tracks.length} brani</div></div></div>`).join("")}
      <button class="row" data-act="new"><div class="cv tileNew" style="width:50px;height:50px;border-radius:8px">${ic("plus")}</div><div class="tx"><div class="t1" style="color:var(--a)">Nuova playlist</div></div></button></div>`;
    page.actions = {
      likes: () => nav.push("likes"), recent: () => nav.push("recent"), downloads: () => nav.push("downloads"), new: () => newPlaylist(),
      open: (el) => nav.push("playlist", { id: pl[+el.dataset.i].id }),
    };
  },
};
PAGES.playlists = { title: () => "Playlist", render: (p) => PAGES.library.render(p) };

PAGES.likes = {
  title: () => "Preferiti",
  render(page) {
    const l = lib.likes;
    page.el.innerHTML = `<div class="hero"><div class="tileLiked" style="width:min(50vw,200px);height:min(50vw,200px);border-radius:16px">${ic("heart")}</div><h1>Preferiti</h1><div class="meta">${l.length} brani</div></div>` +
      (l.length ? playButtons(`<button class="btn" data-act="dl" style="flex:0 0 50px" aria-label="Scarica">${ic("download")}</button>`) + trackRows(page, "tracks", l) : emptyBox("heart", "Ancora nessun brano", "Tocca il cuore nel player o «Aggiungi ai Preferiti» dal menu di un brano."));
    page.actions = { ...stdActions(page, () => lib.likes), dl: () => dl.add(lib.likes) };
  },
};

PAGES.recent = {
  title: () => "Ascoltati di recente",
  render(page) {
    page.el.innerHTML = `<div class="lt">Recenti</div>` + (lib.recent.length ? playButtons() + trackRows(page, "tracks", lib.recent) : emptyBox("clock", "Niente ancora", "I brani che ascolti compariranno qui."));
    page.actions = stdActions(page, () => lib.recent);
  },
};

PAGES.playlist = {
  title: (p) => lib.playlists.find((x) => x.id === p.id)?.name || "Playlist",
  render(page) {
    const pl = lib.playlists.find((x) => x.id === page.params.id);
    if (!pl) { page.el.innerHTML = emptyBox("queue", "Playlist eliminata", ""); return; }
    page.title = pl.name;
    page.el.innerHTML = detailHeader(pl.tracks[0]?.thumb || "/icon.svg", pl.name, "", `${pl.tracks.length} brani`) +
      playButtons(`<button class="btn" data-act="more" style="flex:0 0 50px">${ic("dots")}</button>`) +
      (pl.tracks.length ? trackRows(page, "tracks", pl.tracks) : emptyBox("note", "Playlist vuota", "Aggiungi brani dal menu ⋯ di un brano: «Aggiungi a playlist»."));
    page.playlistId = pl.id;
    page.actions = {
      ...stdActions(page, () => pl.tracks),
      more: () => sheet([
        { icon: "download", label: "Scarica tutta la playlist", fn: () => dl.add(pl.tracks) },
        { icon: "edit", label: "Rinomina", fn: () => renamePlaylist(pl) },
        { icon: "trash", label: "Elimina playlist", red: true, fn: () => deletePlaylist(pl) },
      ], { title: pl.name }),
    };
  },
};

PAGES.settings = {
  title: () => "Impostazioni",
  render(page) {
    const s = lib.settings;
    page.el.innerHTML = `<div class="lt">Impostazioni</div>
      <div class="gl">Colore</div>
      <div class="group"><div class="swatches">${ACCENTS.map((a, i) => `<button class="swatch${i === s.accent ? " on" : ""}" data-act="accent" data-i="${i}" style="background:linear-gradient(135deg,${a[2]},${a[1]})" aria-label="${a[0]}"></button>`).join("")}</div></div>
      <div class="gl">Riproduzione</div>
      <div class="group">
        <button class="gi" data-act="end"><b>Quando la coda finisce</b><span>${{ restart: "Ricomincia", similar: "Brani simili", stop: "Fermati" }[s.endMode]} ›</span></button>
        <button class="gi" data-act="proxy"><div><b>Audio tramite Cloudflare</b><div style="color:var(--m);font-size:13px;margin-top:2px">Usalo solo se i brani non partono</div></div><div class="sw${s.proxy ? " on" : ""}"></div></button>
      </div>
      <div class="gl">Dati</div>
      <div class="group">
        <button class="gi" data-act="downloads"><b>Brani scaricati</b><span>${Object.keys(dl.index).length} · ${fmtSize(dl.totalSize())} ›</span></button>
        <button class="gi" data-act="netlog"><b>Registro di rete</b><span>${netLog.m.length} ›</span></button>
        <button class="gi" data-act="clearRecent"><b>Svuota «Ascoltati di recente»</b></button>
        <button class="gi red" data-act="reset"><b>Cancella tutta la libreria</b></button>
      </div>
      <div class="about">Drewzer per iPhone · 0.4.2<br>Libreria salvata solo su questo telefono.<br>Per installarla: Condividi → «Aggiungi alla schermata Home».</div>`;
    page.actions = {
      accent: (el) => { s.accent = +el.dataset.i; save("settings"); applyAccent(); this.render(page); },
      end: () => sheet([["restart", "Ricomincia"], ["similar", "Brani simili"], ["stop", "Fermati"]].map(([k, l]) => ({ label: (s.endMode === k ? "✓  " : "") + l, fn: () => { player.setEnd(k); this.render(page); } })), { title: "Quando la coda finisce" }),
      proxy: () => { s.proxy = !s.proxy; save("settings"); this.render(page); },
      downloads: () => nav.push("downloads"),
      netlog: () => nav.push("netlog"),
      clearRecent: () => { lib.recent = []; lib.plays = {}; save("recent"); save("plays"); toast("Cronologia svuotata"); },
      reset: () => sheet([{ label: "Cancella tutto", red: true, icon: "trash", fn: () => { for (const k of ["likes", "playlists", "recent", "plays", "searches"]) { lib[k] = Array.isArray(lib[k]) ? [] : {}; save(k); } toast("Libreria cancellata"); } }], { title: "Cancellare preferiti, playlist e cronologia?" }),
    };
  },
};

// ------------------------------------------------------------------ playlist locali
function newPlaylist(withTrack) {
  const n = lib.playlists.length + 1;
  prompt2("Nuova playlist", n === 1 ? "La mia playlist" : `La mia playlist ${n}`, "Crea", (name) => {
    const pl = { id: "p" + Date.now().toString(36), name, tracks: withTrack ? [slim(withTrack)] : [] };
    lib.playlists.push(pl); save("playlists");
    toast(withTrack ? `Creata «${name}» con il brano` : `Creata «${name}»`);
    refreshPages();
  });
}
function renamePlaylist(pl) {
  prompt2("Rinomina playlist", pl.name, "Salva", (name) => { pl.name = name; save("playlists"); toast("Rinominata"); refreshPages(); });
}
function deletePlaylist(pl) {
  sheet([{ label: "Elimina", red: true, icon: "trash", fn: () => {
    lib.playlists = lib.playlists.filter((x) => x !== pl); save("playlists"); toast("Playlist eliminata");
    if (nav.top().name === "playlist") nav.pop(); refreshPages();
  } }], { title: `Eliminare «${pl.name}»?` });
}
function addToPlaylist(t, pl) {
  if (pl.tracks.some((x) => x.id === t.id)) return toast(`Già in «${pl.name}»`);
  pl.tracks.push(slim(t)); save("playlists"); toast(`Aggiunto a «${pl.name}»`); refreshPages();
}
function saveAsPlaylist(name, tracks) {
  if (!tracks.length) return;
  lib.playlists.push({ id: "p" + Date.now().toString(36), name, tracks: tracks.map(slim) }); save("playlists");
  toast(`Salvata «${name}» (${tracks.length} brani)`); refreshPages();
}
function refreshPages() { for (const p of nav.stack) if (p.name !== "search" && ["home", "library", "playlists", "likes", "playlist", "recent"].includes(p.name)) p.refresh(); }

// ------------------------------------------------------------------ fogli (action sheet iOS)
function sheet(items, opts = {}) {
  const head = opts.track
    ? `<div class="sh"><img src="${esc(opts.track.thumb)}" alt=""><div class="tx"><div class="t1">${esc(opts.track.title)}</div><div class="t2">${esc(opts.track.artist)}</div></div></div>`
    : opts.title ? `<div class="sh"><div class="tx"><div class="t1" style="white-space:normal">${esc(opts.title)}</div></div></div>` : "";
  $("#sheet").innerHTML = `<div class="sg">${head}${items.map((x, i) => `<button class="so${x.red ? " red" : ""}" data-s="${i}">${x.icon ? ic(x.icon) : ""}<span>${esc(x.label)}</span></button>`).join("")}</div><div class="sg"><button class="so cancel" data-s="x">Annulla</button></div>`;
  openSheet();
  $$("#sheet [data-s]").forEach((b) => (b.onclick = () => { closeSheet(); if (b.dataset.s !== "x") setTimeout(() => items[+b.dataset.s].fn(), 180); }));
}
function prompt2(title, value, ok, fn) {
  $("#sheet").innerHTML = `<div class="sg prompt"><h3>${esc(title)}</h3><input id="pIn" maxlength="60" autocomplete="off"><div class="row2"><button data-p="x">Annulla</button><button class="pri" data-p="ok">${esc(ok)}</button></div></div>`;
  const inp = $("#pIn"); inp.value = value;
  openSheet();
  setTimeout(() => { inp.focus(); inp.select(); }, 350);
  const done = () => { const v = inp.value.trim(); if (!v) return; closeSheet(); fn(v); };
  inp.onkeydown = (e) => { if (e.key === "Enter") done(); };
  $("#sheet [data-p=ok]").onclick = done;
  $("#sheet [data-p=x]").onclick = closeSheet;
}
function openSheet() { $("#sheet").classList.add("on"); $("#sheetScrim").classList.add("on"); }
function closeSheet() { $("#sheet").classList.remove("on"); $("#sheetScrim").classList.remove("on"); document.activeElement?.blur?.(); }
$("#sheetScrim").onclick = closeSheet;

function trackSheet(t, ctx = {}) {
  if (!t) return;
  if (t.kind && t.kind !== "track") return openCard(t, []);
  const items = [
    { icon: "playNext", label: "Riproduci dopo", fn: () => player.playNext(t) },
    { icon: "queue", label: "Aggiungi alla coda", fn: () => player.enqueue(t) },
    { icon: "heart", label: isLiked(t.id) ? "Rimuovi dai Preferiti" : "Aggiungi ai Preferiti", fn: () => toggleLike(t) },
    { icon: "listAdd", label: "Aggiungi a playlist…", fn: () => pickPlaylist(t) },
    dl.has(t.id)
      ? { icon: "trash", label: "Rimuovi dai download", fn: () => dl.remove(t.id) }
      : dl.queued(t.id) ? { icon: "download", label: "Download in corso…", fn: () => {} } : { icon: "download", label: "Scarica per ascoltarla offline", fn: () => dl.add([t]) },
    { icon: "radio", label: "Radio dal brano", fn: () => player.radioFrom(t) },
  ];
  if (t.albumId) items.push({ icon: "album", label: "Vai all'album", fn: () => nav.push("album", { id: t.albumId, title: t.album }) });
  if (t.artist) items.push({ icon: "artist", label: "Cerca l'artista", fn: () => { const p = nav.stack.find((x) => x.name === "search"); nav.push("search"); const s = nav.top(); s.q = firstArtist(t.artist); s.scope = "artists"; s.refresh(); } });
  const top = ctx.page;
  if (top?.name === "playlist" && ctx.key === "tracks") {
    const pl = lib.playlists.find((x) => x.id === top.playlistId);
    if (pl) items.push({ icon: "minus", label: "Togli dalla playlist", red: true, fn: () => { pl.tracks.splice(ctx.index, 1); save("playlists"); refreshPages(); } });
  }
  if (ctx.queue !== undefined && ctx.queue !== player.pos) items.push({ icon: "minus", label: "Togli dalla coda", red: true, fn: () => player.remove(ctx.queue) });
  sheet(items, { track: t });
}
function pickPlaylist(t) {
  sheet([{ icon: "plus", label: "Nuova playlist", fn: () => newPlaylist(t) }, ...lib.playlists.map((pl) => ({ icon: "queue", label: pl.name, fn: () => addToPlaylist(t, pl) }))], { title: "Aggiungi a playlist" });
}
function toggleLike(t) {
  if (isLiked(t.id)) { lib.likes = lib.likes.filter((x) => x.id !== t.id); toast("Rimosso dai Preferiti"); }
  else { lib.likes.unshift(slim(t)); toast("Aggiunto ai Preferiti"); }
  save("likes"); player.ui(); refreshPages();
}

// ------------------------------------------------------------------ player
// ------------------------------------------------------------------ download per l'ascolto offline
// L'audio passa da Cloudflare (googlevideo non permette di scaricarlo dal browser) a pezzi da 1 MB
// e finisce nella Cache Storage della PWA, che iOS non cancella per le app aggiunte alla Home.
const OFFLINE = "drewzer-offline";
const fmtSize = (b) => (b > 1e9 ? (b / 1e9).toFixed(1) + " GB" : Math.max(0, Math.round(b / 1e6)) + " MB");
function dlBadge(id) {
  if (dl.has(id)) return `<svg class="dlS" viewBox="0 0 24 24"><path d="${P.done}"/></svg>`;
  if (dl.queued(id)) return `<span class="dlP" data-dlp="${id}" style="--p:${Math.round((dl.progress[id] || 0) * 100)}%"></span>`;
  return "";
}
const dl = {
  index: DB.get("downloads", {}),
  queue: [],
  progress: {},
  busy: false,
  has(id) { return !!this.index[id]; },
  queued(id) { return this.queue.some((t) => t.id === id); },
  totalSize() { return Object.values(this.index).reduce((s, x) => s + (x.size || 0), 0); },
  add(tracks) {
    const todo = tracks.filter((t) => t && t.id && !this.has(t.id) && !this.queued(t.id)).map(slim);
    if (!todo.length) return toast(tracks.length > 1 ? "Già tutto scaricato" : "Già scaricato");
    this.queue.push(...todo);
    toast(todo.length > 1 ? `Scarico ${todo.length} brani…` : "Download avviato");
    try { navigator.storage?.persist?.(); } catch {}
    this.changed();
    this.run();
  },
  async run() {
    if (this.busy) return;
    this.busy = true;
    let ok = 0, ko = 0;
    while (this.queue.length) {
      const t = this.queue[0];
      try { await this.fetchTrack(t); ok++; }
      catch (e) {
        ko++;
        // YouTube blocca il server: inutile continuare adesso
        if (e.blocked || /LOGIN_REQUIRED|bot/i.test(String(e.message))) { toast("YouTube sta bloccando il server: riprova a scaricare più tardi"); this.queue = []; break; }
      }
      this.queue.shift();
      delete this.progress[t.id];
      this.changed();
    }
    this.busy = false;
    if (ok || ko) toast(ko ? `Scaricati ${ok} brani, ${ko} non riusciti` : ok > 1 ? `Scaricati ${ok} brani` : "Brano scaricato");
  },
  async fetchTrack(t) {
    const CH = 1 << 20;
    const parts = [];
    let pos = 0, total = 0;
    do {
      const r = await fetch(`/api/stream?v=${t.id}`, { headers: { Range: `bytes=${pos}-${pos + CH - 1}` } });
      if (r.status !== 206 && r.status !== 200) {
        let m = "HTTP " + r.status, blocked = r.status === 403 || r.status === 429;
        try { const j = await r.json(); m = j.error || m; blocked = blocked || !!j.blocked; } catch {}
        throw Object.assign(new Error(m), { blocked });
      }
      const b = await r.arrayBuffer();
      if (!b.byteLength) throw new Error("vuoto");
      parts.push(b);
      pos += b.byteLength;
      const cr = r.headers.get("content-range");
      total = cr ? +cr.split("/")[1] : pos;
      if (r.status === 200) break;
      this.progress[t.id] = pos / total;
      this.paintProgress(t.id);
    } while (pos < total);
    const blob = new Blob(parts, { type: "audio/mp4" });
    const c = await caches.open(OFFLINE);
    await c.put("/offline/" + t.id, new Response(blob, { headers: { "content-type": "audio/mp4" } }));
    // copertina e testo, così sono disponibili anche senza rete
    try { const ic = await caches.open("drewzer-img"); if (t.thumb && !(await ic.match(t.thumb))) await ic.put(t.thumb, await fetch(t.thumb, { mode: "no-cors", referrerPolicy: "no-referrer" })); } catch {}
    let lyrics = null;
    try { lyrics = await api(`lyrics?artist=${encodeURIComponent(t.artist)}&title=${encodeURIComponent(t.title)}&dur=${t.duration || ""}`, 86400e3); } catch {}
    this.index[t.id] = { t, size: blob.size, at: Date.now(), dur: urlCache.get(t.id)?.dur || t.duration || 0, lyrics };
    DB.set("downloads", this.index);
  },
  async blobUrl(id) {
    try { const c = await caches.open(OFFLINE); const r = await c.match("/offline/" + id); return r ? URL.createObjectURL(await r.blob()) : null; } catch { return null; }
  },
  async remove(id, quiet) {
    try { const c = await caches.open(OFFLINE); await c.delete("/offline/" + id); } catch {}
    delete this.index[id];
    DB.set("downloads", this.index);
    if (!quiet) toast("Rimosso dai download");
    this.changed();
  },
  async clear() {
    try { await caches.delete(OFFLINE); } catch {}
    this.index = {}; DB.set("downloads", this.index); this.queue = [];
    toast("Download eliminati"); this.changed();
  },
  paintProgress(id) { $$(`[data-dlp="${id}"]`).forEach((e) => e.style.setProperty("--p", Math.round((this.progress[id] || 0) * 100) + "%")); },
  changed() {
    for (const p of nav.stack) {
      if (p.name === "downloads" || p.name === "settings" || p.name === "library") { p.refresh(); continue; }
      $$(".row[data-l]", p.el).forEach((r) => {
        const t = p.lists[r.dataset.l]?.[+r.dataset.i];
        if (!t) return;
        r.querySelector(".dlS, .dlP")?.remove();
        const b = dlBadge(t.id);
        if (b) r.querySelector(".eq").insertAdjacentHTML("afterend", b);
      });
    }
  },
};

PAGES.netlog = {
  title: () => "Registro di rete",
  render(page) {
    const t2 = (t) => new Date(t).toLocaleString("it-IT", { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit" });
    page.el.innerHTML = `<div class="lt">Registro di rete</div><div class="lsub">Cosa ha provato l'app quando YouTube bloccava o l'audio non partiva.</div>` +
      (netLog.m.length
        ? `<div class="group">${netLog.m.map((e) => `<div class="gi logr${e.ok ? " ok" : ""}"><div><b>${esc(e.title || e.id)}${e.n ? ` · tentativo ${e.n}/${MAX_TENTATIVI}` : ""}</b>
            <div class="lg">${esc(e.step)} · ${esc(e.via)}${e.colo ? " · " + esc(e.colo) : ""}</div><div class="lg">${esc(e.esito)}</div></div><span>${t2(e.t)}</span></div>`).join("")}</div>
          <div class="group" style="margin-top:16px"><button class="gi red" data-act="clear"><b>Svuota registro</b></button></div>`
        : emptyBox("clock", "Nessun problema registrato", "Qui compariranno i tentativi quando YouTube blocca."));
    page.actions = { clear: () => { netLog.clear(); page.refresh(); } };
  },
};

PAGES.downloads = {
  title: () => "Scaricati",
  render(page) {
    const items = Object.values(dl.index).sort((a, b) => b.at - a.at).map((x) => x.t);
    const busy = dl.queue.length;
    page.el.innerHTML = `<div class="lt">Scaricati</div><div class="lsub">${items.length} brani · ${fmtSize(dl.totalSize())}${busy ? ` · ${busy} in download` : ""}<br>Si ascoltano anche senza internet.</div>` +
      (items.length ? playButtons(`<button class="btn" data-act="more" style="flex:0 0 50px" aria-label="Altro">${ic("dots")}</button>`) + trackRows(page, "tracks", items) : "") +
      (busy ? sec("In download") + trackRows(page, "q", dl.queue) : "") +
      (!items.length && !busy ? emptyBox("download", "Nessun brano scaricato", "Dal menu ⋯ di un brano tocca «Scarica», oppure «Scarica» su un album o una playlist.") : "");
    page.actions = {
      ...stdActions(page, () => items),
      more: () => sheet([{ icon: "trash", label: "Elimina tutti i download", red: true, fn: () => sheet([{ icon: "trash", label: "Elimina", red: true, fn: () => dl.clear() }], { title: `Eliminare ${items.length} brani scaricati (${fmtSize(dl.totalSize())})?` }) }], { title: "Scaricati" }),
    };
  },
};

// Link audio salvati sul telefono (anche chiudendo l'app) finché YouTube li considera validi:
// meno richieste a YouTube = meno blocchi.
const urlCache = {
  m: DB.get("urls", {}),
  get(id) { const e = this.m[id]; return e && e.exp * 1000 - Date.now() > 10 * 60e3 ? e : null; },
  set(id, e) {
    this.m[id] = e;
    const now = Date.now() / 1000;
    for (const k of Object.keys(this.m)) if (this.m[k].exp < now) delete this.m[k];
    const ks = Object.keys(this.m); if (ks.length > 150) for (const k of ks.slice(0, ks.length - 150)) delete this.m[k];
    DB.set("urls", this.m);
  },
  delete(id) { delete this.m[id]; DB.set("urls", this.m); },
  clear() { this.m = {}; DB.set("urls", this.m); },
};
// fresh: tentativo dopo un errore → niente link salvato, ingresso successivo, URL unico, niente cache,
// e il Worker chiede a YouTube un link nuovo invece di ridare quello di prima.
async function resolve(id, fresh = false, log = null) {
  if (!fresh) { const c = urlCache.get(id); if (c) return c; }
  else urlCache.delete(id);
  const b = fresh ? cambiaIngresso() : base();
  const r = await fetch(`${b}/api/player?v=${id}` + (fresh ? `&fresh=1&r=${rnd()}` : ""), { cache: "no-store" });
  const j = await r.json().catch(() => ({}));
  if (!j.url) {
    const err = new Error(j.reason || j.status || "HTTP " + r.status);
    // YouTube a volte blocca i server di Cloudflare (403, 429, "conferma di non essere un bot"): non è colpa del brano
    err.blocked = !!j.blocked || j.status === "LOGIN_REQUIRED" || r.status === 403 || r.status === 429;
    err.status = j.status || "HTTP " + r.status;
    err.colo = j.colo || "";
    err.ingresso = b;
    throw err;
  }
  if (log) netLog.add({ ...log, step: fresh ? "link nuovo" : "link", via: nomeIngresso(b), colo: j.colo || "", ok: true, esito: "ok" });
  const exp = Number(new URL(j.url).searchParams.get("expire") || 0) || Date.now() / 1000 + 3 * 3600;
  const e = { url: j.url, dur: j.duration || 0, exp };
  urlCache.set(id, e);
  return e;
}

// Audio passato dal Worker; fresh: tentativo dopo un errore (ingresso dopo, link nuovo, URL unico).
function streamUrl(id, fresh) {
  return fresh ? `${cambiaIngresso()}/api/stream?v=${id}&fresh=1&r=${rnd()}` : `${base()}/api/stream?v=${id}`;
}

const player = {
  queue: [], pos: -1, shuffle: false, repeatOne: false, open: false, radioFor: "", pane: "song", lyr: null, lyrFor: "", gen: 0,
  cur() { return this.queue[this.pos]; },

  play(list, i) { this.queue = list.map(slim); this.pos = Math.max(0, i); this.radioFor = ""; this.blockedTries = 0; this.start(); },
  playShuffled(list) { this.shuffle = true; this.queue = shuffled(list.map(slim)); this.pos = 0; this.radioFor = ""; this.start(); this.ui(); },
  playNext(t) { if (!this.cur()) return this.play([t], 0); this.queue.splice(this.pos + 1, 0, slim(t)); toast("Riproduco dopo questo brano"); this.renderQueue(); },
  enqueue(t) { if (!this.cur()) return this.play([t], 0); this.queue.push(slim(t)); toast("Aggiunto alla coda"); this.renderQueue(); },
  remove(i) { this.queue.splice(i, 1); if (i < this.pos) this.pos--; this.renderQueue(); },
  async radioFrom(t) {
    toast("Radio da «" + t.title + "»");
    this.play([t], 0);
    try { const r = await api("radio?v=" + t.id, 600e3); this.queue.push(...r.filter((x) => x.id !== t.id).map(slim)); this.radioFor = t.id; this.renderQueue(); } catch {}
  },

  async start() {
    const t = this.cur();
    if (!t) return;
    const gen = ++this.gen;
    // cronologia e conteggi (per i mix)
    lib.recent = [slim(t), ...lib.recent.filter((x) => x.id !== t.id)].slice(0, 60); save("recent");
    const p = lib.plays[t.id] || { t: slim(t), n: 0 }; p.n++; p.t = slim(t); lib.plays[t.id] = p;
    const keys = Object.keys(lib.plays); if (keys.length > 400) delete lib.plays[keys.sort((a, b) => lib.plays[a].n - lib.plays[b].n)[0]];
    save("plays");
    this.ui(); this.loadLyrics(t); this.media();
    this.via = "";
    this.knownDur = t.duration || 0;
    this.endFired = false;
    // scaricato: suona dal telefono, senza internet e senza chiedere niente a YouTube
    if (dl.has(t.id)) {
      const u = await dl.blobUrl(t.id);
      if (gen !== this.gen) return;
      if (u) {
        this.knownDur = dl.index[t.id].dur || t.duration || 0;
        this.load(u, "offline", gen);
        this.maybeRadio(false);
        return;
      }
    }
    if (!navigator.onLine) {
      // senza rete: passa al prossimo brano scaricato della coda
      const k = this.queue.findIndex((x, i) => i > this.pos && dl.has(x.id));
      if (k > 0) { toast("Sei offline: suono i brani scaricati"); this.pos = k; this.start(); }
      else { au.pause(); this.ui(); toast("Sei offline: puoi ascoltare solo i brani scaricati"); this.retryOnPlay = true; }
      return;
    }
    // tentativi contati per brano; dal secondo in poi si cambia strada (vedi resolve)
    if (this.blockedFor !== t.id) { this.blockedFor = t.id; this.blockedTries = 0; }
    const n = this.blockedTries || 0;
    const fresh = n > 0 || this.forceFresh;
    this.forceFresh = false;
    const log = n > 0 ? { id: t.id, title: t.title, n: n + 1 } : null;
    try {
      if (lib.settings.proxy) this.load(streamUrl(t.id, fresh), "proxy", gen);
      else {
        const r = await resolve(t.id, fresh, log);
        if (gen !== this.gen) return;
        if (r.dur) { this.knownDur = r.dur; t.duration = Math.round(r.dur); }
        this.load(r.url, "direct", gen);
      }
    } catch (e) {
      if (gen !== this.gen) return;
      if (e.blocked) {
        // inutile saltare: falliscono tutti i brani finché il blocco non passa.
        // Riprova da solo lo stesso brano cambiando strada, con attese crescenti e un tetto.
        au.pause();
        this.ui();
        clearTimeout(this.blockedTimer);
        const entry = { id: t.id, title: t.title, n: n + 1, step: fresh ? "link nuovo" : "link", via: nomeIngresso(e.ingresso), colo: e.colo, esito: e.status };
        if (n + 1 < MAX_TENTATIVI) {
          const w = attesa(n);
          this.blockedTries = n + 1;
          netLog.add({ ...entry, esito: `${e.status} → riprovo tra ${(w / 1000).toFixed(1)} s` });
          toast(`YouTube blocca: provo un'altra strada tra ${Math.round(w / 1000)} s (${n + 2}/${MAX_TENTATIVI})`);
          this.retryOnPlay = true;
          this.blockedTimer = setTimeout(() => { if (gen === this.gen) this.start(); }, w);
        } else {
          this.blockedTries = 0;
          this.retryOnPlay = true;
          netLog.add({ ...entry, esito: `${e.status} → mi fermo dopo ${MAX_TENTATIVI} tentativi` });
          toast(`YouTube blocca ancora dopo ${MAX_TENTATIVI} tentativi: tocca ▶ per riprovare`);
        }
        return;
      }
      this.fallback(gen);
    }
    this.maybeRadio(false);
  },
  // carica una sorgente e si ricorda quale: gli errori di sorgenti vecchie vengono ignorati
  load(url, via, gen) {
    if (this.blob && this.blob !== url) { URL.revokeObjectURL(this.blob); this.blob = null; }
    if (via === "offline") this.blob = url;
    this.via = via;
    au.src = url;
    this.src = au.src;
    this.srcGen = gen;
    au.play().catch(() => {});
  },
  // link diretto fallito → riprova passando da Cloudflare → se fallisce anche così, brano successivo
  fallback(gen = this.gen) {
    const t = this.cur();
    if (!t || gen !== this.gen) return;
    if (this.via === "offline") {
      // file scaricato rovinato: lo tolgo e provo dalla rete
      dl.remove(t.id, true);
      this.start();
      return;
    }
    // audio rifiutato (spesso 403 di googlevideo): link nuovo chiesto dal Worker, da un altro ingresso, URL unico
    if (this.via !== "proxy2") {
      urlCache.delete(t.id);
      const u = streamUrl(t.id, true);
      netLog.add({ id: t.id, title: t.title, step: this.via === "direct" ? "audio diretto fallito → via Cloudflare con link nuovo" : "audio via Cloudflare fallito → link nuovo", via: nomeIngresso(base()), esito: "in prova" });
      this.load(u, "proxy2", gen);
      return;
    }
    netLog.add({ id: t.id, title: t.title, step: "audio via Cloudflare con link nuovo", via: nomeIngresso(base()), esito: "fallito anche così" });
    // troppi errori di fila: è la rete, non i brani. Fermati invece di saltare all'infinito.
    this.fails = (this.fails || 0) + 1;
    if (this.fails >= 3) {
      this.fails = 0;
      au.pause();
      toast("Problema di connessione: tocca ▶ per riprovare");
      this.retryOnPlay = true;
      return;
    }
    toast("Non riesco a riprodurre «" + t.title + "»");
    setTimeout(() => { if (gen === this.gen) this.next(true); }, 1200);
  },
  prefetch() {
    const n = this.queue[this.pos + 1];
    if (n && !lib.settings.proxy) setTimeout(() => resolve(n.id).catch(() => {}), 4000);
  },
  next(auto) {
    if (auto && this.repeatOne) { au.currentTime = 0; au.play(); this.endFired = false; return; }
    if (this.pos + 1 < this.queue.length) { this.pos++; this.start(); return; }
    const m = lib.settings.endMode;
    if (m === "restart" && this.queue.length) { this.pos = 0; this.start(); }
    else if (m === "similar") this.maybeRadio(true);
    else { if (!auto) toast("Fine della coda"); au.pause(); }
  },
  prev() {
    if (au.currentTime > 3 || this.pos === 0) { au.currentTime = 0; return; }
    this.pos--; this.start();
  },
  async maybeRadio(force) {
    const t = this.cur();
    if (!t || lib.settings.endMode !== "similar") return;
    if (!force && this.queue.length - this.pos > 3) return;
    if (this.radioFor === t.id && !force) return;
    this.radioFor = t.id;
    try {
      const r = await api("radio?v=" + t.id, 600e3);
      const have = new Set(this.queue.map((x) => x.id));
      // come su PC: qualche brano dai tuoi preferiti dello stesso artista
      const mine = shuffled(lib.likes.filter((x) => firstArtist(x.artist) === firstArtist(t.artist) && !have.has(x.id)));
      const add = [];
      for (const x of r) { if (have.has(x.id)) continue; add.push(slim(x)); have.add(x.id); if (add.length % 4 === 3 && mine.length) { const m = mine.pop(); if (!have.has(m.id)) { add.push(m); have.add(m.id); } } }
      if (add.length) {
        this.queue.push(...add);
        this.renderQueue();
        if (force) { this.pos++; this.start(); }
      } else if (force) toast("Fine della coda");
    } catch { if (force) toast("Fine della coda"); }
  },
  toggle() {
    if (!this.cur()) return;
    if (au.paused && this.retryOnPlay) { this.retryOnPlay = false; clearTimeout(this.blockedTimer); urlCache.clear(); this.forceFresh = true; this.start(); return; }
    au.paused ? au.play() : au.pause();
  },
  setEnd(m) { lib.settings.endMode = m; save("settings"); this.ui(); toast({ restart: "A fine coda: ricomincia", similar: "A fine coda: brani simili", stop: "A fine coda: fermati" }[m]); if (m === "similar") this.maybeRadio(false); },

  // ---- interfaccia
  ui() {
    const t = this.cur();
    $("#mini").classList.toggle("on", !!t);
    $("#dNow").classList.toggle("on", !!t);
    const playing = !au.paused;
    document.body.classList.toggle("paused", !playing);
    $("#player").classList.toggle("paused", !playing);
    $("#miniPlay").innerHTML = ic(playing ? "pause" : "play");
    $("#bPlay").innerHTML = ic(playing ? "pause" : "play");
    $("#bShuf").classList.toggle("on", this.shuffle);
    $("#bRep").classList.toggle("on", this.repeatOne);
    $("#bRep").innerHTML = this.repeatOne ? `<svg viewBox="0 0 24 24"><path d="${P.repeat}"/><text x="12" y="15.2" font-size="7" font-weight="900" text-anchor="middle" fill="currentColor">1</text></svg>` : ic("repeat");
    $$("#endChips button").forEach((b) => b.classList.toggle("on", b.dataset.m === lib.settings.endMode));
    if (!t) return;
    if ($("#miniImg").dataset.id !== t.id) {
      $("#miniImg").src = $("#pCover").src = t.thumb || "/icon.svg";
      $("#miniImg").dataset.id = t.id;
      $("#dNow").innerHTML = `<img src="${esc(t.thumb)}" alt=""><div class="tx"><div class="t1">${esc(t.title)}</div><div class="t2">${esc(t.artist)}</div></div>`;
      this.glow(t.thumb);
    }
    $("#miniT").textContent = $("#pTitle").textContent = t.title;
    $("#miniA").textContent = t.artist;
    $("#pArtist").textContent = [t.artist, t.album].filter(Boolean).join(" · ");
    $("#pLike").classList.toggle("on", isLiked(t.id));
    $("#tDur").textContent = fmt(trackDur());
    for (const p of nav.stack) $$(".row[data-l]", p.el).forEach((r) => { const l = p.lists[r.dataset.l]; r.classList.toggle("cur", l?.[+r.dataset.i]?.id === t.id); });
    this.renderQueue();
  },
  glow(src) {
    if (!src) return;
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      try {
        const c = document.createElement("canvas"); c.width = c.height = 12;
        const x = c.getContext("2d"); x.drawImage(img, 0, 0, 12, 12);
        const d = x.getImageData(0, 0, 12, 12).data;
        let r = 0, g = 0, b = 0, n = 0;
        for (let i = 0; i < d.length; i += 4) { const s = Math.max(d[i], d[i + 1], d[i + 2]) - Math.min(d[i], d[i + 1], d[i + 2]); const w = 1 + s / 40; r += d[i] * w; g += d[i + 1] * w; b += d[i + 2] * w; n += w; }
        document.documentElement.style.setProperty("--glow", `rgb(${r / n | 0},${g / n | 0},${b / n | 0})`);
      } catch {}
    };
    // passa dal Worker: le immagini di Google non permettono di leggerne i colori (CORS)
    img.src = "/api/img?u=" + encodeURIComponent(src.replace(/=w\d+-h\d+.*$/, "=w60-h60-l90-rj"));
  },
  show() { if (!this.cur()) return; this.open = true; $("#player").classList.add("on"); this.renderQueue(); this.drawLyrics(); },
  hide() { this.open = false; $("#player").classList.remove("on"); },
  setPane(p) {
    this.pane = p;
    $$("#pSeg button").forEach((b) => b.classList.toggle("on", b.dataset.p === p));
    $("#paneSong").classList.toggle("on", p === "song");
    $("#paneLyrics").classList.toggle("on", p === "lyrics");
    $("#paneQueue").classList.toggle("on", p === "queue");
    $("#player").classList.toggle("compact", p !== "song");
    if (p === "queue") this.renderQueue(true);
    if (p === "lyrics") { this.lyrIdx = -2; this.syncLyrics(au.currentTime || 0); }
  },
  renderQueue(scroll) {
    const el = $("#qList");
    if (!this.open && !scroll) return;
    const q = this.queue, cur = this.pos;
    el.innerHTML = q.map((t, i) => (i === cur + 1 ? `<div class="lab">Prossimi</div>` : "") + `
      <div class="row${i === cur ? " cur" : ""}" data-q="${i}" style="${i < cur ? "opacity:.45" : ""}">
        <img class="cv" loading="lazy" src="${esc(t.thumb)}" alt=""><div class="tx"><div class="t1">${esc(t.title)}</div><div class="t2">${esc(t.artist)}</div></div>
        <span class="eq"><i></i><i></i><i></i></span>
        <button class="dots" data-qm="${i}">${ic("dots")}</button>
        <span class="handle" data-h="${i}">${ic("handle")}</span>
      </div>`).join("");
    if (scroll) { const c = $(".row.cur", el); if (c) el.scrollTop = c.offsetTop - 60; }
  },

  // ---- testo sincronizzato
  async loadLyrics(t) {
    this.lyr = null; this.lyrFor = t.id; this.drawLyrics();
    try {
      const saved = dl.index[t.id]?.lyrics;
      const j = saved || await api(`lyrics?artist=${encodeURIComponent(t.artist)}&title=${encodeURIComponent(t.title)}&dur=${t.duration || ""}`, 86400e3);
      if (this.lyrFor !== t.id) return;
      if (j.synced) this.lyr = { synced: true, lines: j.synced.split("\n").map((l) => { const m = l.match(/^\[(\d+):(\d+(?:\.\d+)?)\]\s*(.*)$/); return m ? { t: +m[1] * 60 + +m[2], x: m[3] || "♪" } : null; }).filter(Boolean) };
      else if (j.plain) this.lyr = { synced: false, lines: j.plain.split("\n").map((x) => ({ t: 0, x })) };
      else this.lyr = { none: true };
    } catch { if (this.lyrFor === t.id) this.lyr = { none: true }; }
    this.drawLyrics();
  },
  drawLyrics() {
    const el = $("#lyr");
    this.lyrIdx = -2;
    if (!this.lyr) { el.innerHTML = spinner(); return; }
    if (this.lyr.none) { el.className = ""; el.innerHTML = `<div class="none">Testo non disponibile</div>`; return; }
    el.className = this.lyr.synced ? "" : "plain";
    el.innerHTML = this.lyr.lines.map((l, i) => `<p data-li="${i}">${esc(l.x)}</p>`).join("");
    this.syncLyrics(au.currentTime || 0);
  },
  syncLyrics(pos) {
    if (!this.lyr?.synced || this.pane !== "lyrics" || !this.open) return;
    let i = -1;
    for (let k = 0; k < this.lyr.lines.length; k++) { if (this.lyr.lines[k].t <= pos + 0.3) i = k; else break; }
    if (i === this.lyrIdx) return;
    this.lyrIdx = i;
    const ps = $$("#lyr p");
    ps.forEach((p, k) => { p.classList.toggle("on", k === i); p.classList.toggle("past", k < i); });
    const c = ps[Math.max(0, i)];
    if (c) { const el = $("#lyr"); el.scrollTo({ top: c.offsetTop - el.clientHeight * 0.38, behavior: "smooth" }); }
  },

  // ---- schermata di blocco, cuffie, CarPlay
  media() {
    if (!("mediaSession" in navigator)) return;
    const t = this.cur();
    if (!t) return;
    navigator.mediaSession.metadata = new MediaMetadata({ title: t.title, artist: t.artist, album: t.album || "Drewzer", artwork: t.thumb ? [{ src: t.thumb, sizes: "544x544", type: "image/jpeg" }] : [] });
    const h = (a, f) => { try { navigator.mediaSession.setActionHandler(a, f); } catch {} };
    h("play", () => this.toggle()); h("pause", () => au.pause());
    // iOS mostra ±10 s se esistono i gestori di "seek": li togliamo, così compaiono ⏮ ⏭
    h("seekbackward", null); h("seekforward", null);
    h("nexttrack", () => this.next()); h("previoustrack", () => this.prev());
    h("seekto", (d) => { au.currentTime = d.seekTime; });
  },
};

// eventi audio
au.addEventListener("play", () => { player.ui(); if ("mediaSession" in navigator) navigator.mediaSession.playbackState = "playing"; });
au.addEventListener("pause", () => { player.ui(); if ("mediaSession" in navigator) navigator.mediaSession.playbackState = "paused"; });
// durata vera del brano: quella di YouTube; quella calcolata da Safari a volte è sbagliata (più lunga)
function trackDur() {
  if (player.knownDur) return player.knownDur;
  if (au.duration && isFinite(au.duration)) return au.duration;
  return player.cur()?.duration || 0;
}
function trackEnded() {
  if (player.endFired) return;
  player.endFired = true;
  player.next(true);
}
au.addEventListener("ended", trackEnded);
au.addEventListener("error", () => {
  // solo errori della sorgente attuale (non di quelle appena sostituite)
  if (!player.cur() || !player.src || au.src !== player.src) return;
  player.fallback(player.srcGen);
});
au.addEventListener("playing", () => {
  if (player.via === "proxy2" && player.loggedOk !== player.src) { player.loggedOk = player.src; const t = player.cur(); netLog.add({ id: t?.id, title: t?.title, step: "audio via Cloudflare con link nuovo", via: nomeIngresso(base()), ok: true, esito: "ok, riparte" }); }
  player.fails = 0; player.blockedTries = 0; player.retryOnPlay = false; clearTimeout(player.blockedTimer); player.media(); });
au.addEventListener("loadedmetadata", () => player.ui());
let seeking = false;
au.addEventListener("timeupdate", () => {
  const t = player.cur();
  const d = trackDur();
  // fine vera del brano: non aspettare il silenzio in fondo al file
  if (player.knownDur && au.currentTime >= player.knownDur - 0.25 && !au.paused) { trackEnded(); return; }
  const p = au.currentTime || 0;
  const f = d ? Math.min(1, p / d) : 0;
  $("#miniBar").style.width = f * 100 + "%";
  if (!seeking) { $("#seekFill").style.width = f * 100 + "%"; $("#seekKnob").style.left = f * 100 + "%"; $("#tPos").textContent = fmt(p); }
  player.syncLyrics(p);
  if (d && "mediaSession" in navigator && navigator.mediaSession.setPositionState) { try { navigator.mediaSession.setPositionState({ duration: d, position: Math.min(p, d), playbackRate: 1 }); } catch {} }
  if (d && d - p < 25 && !player._pref) { player._pref = true; player.prefetch(); }
  if (d - p > 25) player._pref = false;
});

// comandi
$("#miniPlay").onclick = (e) => { e.stopPropagation(); player.toggle(); };
$("#miniNext").innerHTML = ic("next");
$("#miniNext").onclick = (e) => { e.stopPropagation(); player.next(); };
$("#mini").onclick = () => player.show();
$("#bPlay").onclick = () => player.toggle();
$("#bNext").innerHTML = ic("next"); $("#bNext").onclick = () => player.next();
$("#bPrev").innerHTML = ic("prev"); $("#bPrev").onclick = () => player.prev();
$("#bShuf").innerHTML = ic("shuffle");
$("#bShuf").onclick = () => {
  player.shuffle = !player.shuffle;
  if (player.shuffle && player.queue.length > player.pos + 2) { const rest = player.queue.splice(player.pos + 1); player.queue.push(...shuffled(rest)); }
  player.ui(); toast(player.shuffle ? "Casuale attivo" : "Casuale disattivato");
};
$("#bRep").onclick = () => { player.repeatOne = !player.repeatOne; player.ui(); toast(player.repeatOne ? "Ripeti il brano" : "Ripetizione disattivata"); };
$$("#endChips button").forEach((b) => (b.onclick = () => player.setEnd(b.dataset.m)));
$("#pDown").innerHTML = ic("down"); $("#pDown").onclick = () => player.hide();
$("#pMore").innerHTML = ic("dots"); $("#pMore").onclick = () => trackSheet(player.cur());
$("#pLike").innerHTML = `<svg viewBox="0 0 24 24"><path d="${P.heart}"/></svg>`;
$("#pLike").onclick = () => { const t = player.cur(); if (t) toggleLike(t); };
$("#pArtist").onclick = () => { const t = player.cur(); if (t?.albumId) nav.push("album", { id: t.albumId, title: t.album }); };
$$("#pSeg button").forEach((b) => (b.onclick = () => player.setPane(b.dataset.p)));
$("#lyr").addEventListener("click", (e) => { const p = e.target.closest("[data-li]"); if (p && player.lyr?.synced) { au.currentTime = player.lyr.lines[+p.dataset.li].t; au.play(); } });

// barra di avanzamento trascinabile
(() => {
  const s = $("#seek");
  const at = (x) => { const r = s.getBoundingClientRect(); const f = Math.min(1, Math.max(0, (x - r.left) / r.width)); const d = trackDur(); $("#seekFill").style.width = f * 100 + "%"; $("#seekKnob").style.left = f * 100 + "%"; $("#tPos").textContent = fmt(f * d); return f * d; };
  s.addEventListener("pointerdown", (e) => { seeking = true; s.classList.add("active"); s.setPointerCapture(e.pointerId); at(e.clientX); });
  s.addEventListener("pointermove", (e) => { if (seeking) at(e.clientX); });
  const end = (e) => { if (!seeking) return; seeking = false; s.classList.remove("active"); au.currentTime = at(e.clientX); };
  s.addEventListener("pointerup", end); s.addEventListener("pointercancel", end);
})();

// coda: tocca per suonare, ⋯ per il menu, trascina ≡ per riordinare
(() => {
  const el = $("#qList");
  el.addEventListener("click", (e) => {
    const m = e.target.closest("[data-qm]");
    if (m) { const i = +m.dataset.qm; trackSheet(player.queue[i], { queue: i }); return; }
    if (e.target.closest("[data-h]")) return;
    const r = e.target.closest("[data-q]");
    if (r) { player.pos = +r.dataset.q; player.start(); }
  });
  let drag = null;
  el.addEventListener("pointerdown", (e) => {
    const h = e.target.closest("[data-h]");
    if (!h) return;
    e.preventDefault();
    const row = h.closest(".row");
    drag = { from: +h.dataset.h, row, y0: e.clientY, h: row.offsetHeight, to: +h.dataset.h };
    row.classList.add("dragging");
    h.setPointerCapture(e.pointerId);
  });
  el.addEventListener("pointermove", (e) => {
    if (!drag) return;
    const dy = e.clientY - drag.y0;
    drag.row.style.transform = `translateY(${dy}px)`;
    drag.to = Math.max(0, Math.min(player.queue.length - 1, drag.from + Math.round(dy / drag.h)));
    // scorrimento automatico vicino ai bordi
    const r = el.getBoundingClientRect();
    if (e.clientY < r.top + 50) el.scrollTop -= 8; else if (e.clientY > r.bottom - 50) el.scrollTop += 8;
  });
  const drop = () => {
    if (!drag) return;
    const { from, to } = drag; drag = null;
    if (from !== to) {
      const q = player.queue, curId = q[player.pos]?.id;
      const [t] = q.splice(from, 1); q.splice(to, 0, t);
      player.pos = q.findIndex((x) => x.id === curId);
    }
    player.renderQueue();
  };
  el.addEventListener("pointerup", drop); el.addEventListener("pointercancel", drop);
})();

// trascina giù il player per chiuderlo
(() => {
  const pl = $("#player");
  let y0 = 0, dy = 0, on = false;
  pl.addEventListener("touchstart", (e) => {
    const inScroll = e.target.closest("#lyr, #qList, #seek, .chips");
    on = !inScroll || (player.pane === "song" && !e.target.closest("#seek, .chips"));
    if (e.target.closest(".grab, .pTop")) on = true;
    y0 = e.touches[0].clientY; dy = 0;
  }, { passive: true });
  pl.addEventListener("touchmove", (e) => {
    if (!on) return;
    dy = Math.max(0, e.touches[0].clientY - y0);
    if (dy > 4) { pl.classList.add("drag"); pl.style.transform = `translateY(${dy}px)`; }
  }, { passive: true });
  pl.addEventListener("touchend", () => {
    if (!on) return;
    on = false; pl.classList.remove("drag"); pl.style.transform = "";
    if (dy > 130) player.hide();
  });
})();

// ------------------------------------------------------------------ avvio
applyAccent();
buildDrawer();
nav.root("home");
player.ui();
if ("serviceWorker" in navigator) navigator.serviceWorker.register("/sw.js").catch(() => {});
document.addEventListener("visibilitychange", () => { if (!document.hidden) player.ui(); });
