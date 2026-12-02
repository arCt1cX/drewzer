# Drewzer for iPhone (PWA)

The same Drewzer, as a web app you add to the iPhone home screen. It runs on Cloudflare Workers:

- `public/`: the app (HTML/CSS/JS, icons, manifest), served as static assets.
- `src/worker.js`: the `/api/*` bridge to YouTube Music (search, albums, artists, radio, lyrics, stream URLs).
  The browser can't call YouTube directly (CORS), the Worker can. Audio is played straight from
  googlevideo by the phone; `/api/stream` proxies it only as a fallback.

The library (favorites, playlists, history) is stored on the phone (localStorage).

## Deploy

**From GitHub (Cloudflare dashboard):** Workers & Pages → Create → Import a repository → this repo.
Project name `drewzer`, root directory `pwa`, no build command, deploy command `npx wrangler deploy`.

**From the PC:** `cd pwa` then `npx wrangler deploy`.

Local test: `npx wrangler dev`, then open http://localhost:8787.
