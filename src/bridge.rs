//! Ponte per l'iPhone (PWA): quando YouTube blocca il server Cloudflare, la PWA collegata
//! fa passare l'audio da questo PC.
//!
//! Sicurezza: il PC non apre porte né ascolta niente. Apre lui una WebSocket cifrata (wss)
//! verso il Worker della PWA, con una chiave casuale da 32 byte che conosce solo chi ha
//! inquadrato il QR. Dall'altra parte possono arrivare solo due richieste: "info" e "stream"
//! di un ID video di YouTube (11 caratteri, controllato qui). Niente file, comandi o rete di casa.
//! Parte solo dopo "Collega iPhone" nelle impostazioni; "Scollega" la ferma e cancella la chiave.

use crate::app::Svc;
use anyhow::{Result, anyhow, bail};
use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const SERVER: &str = "wss://drewzer.arct1cx.workers.dev/api/bridge/pc";
/// Testo del QR: la PWA accetta solo questo formato.
pub const QR_PREFIX: &str = "DREWZER-PC:";
/// Byte massimi per risposta (il telefono chiede il resto con un altro Range).
const CAP: u64 = 4 << 20;
/// Pezzo letto da googlevideo per volta e pezzo mandato nella WebSocket.
const FETCH: u64 = 1 << 20;
const FRAME: usize = 128 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Connecting,
    Online,
    Retrying,
}

/// Nuova chiave: 32 byte casuali in base64url senza "=" (43 caratteri).
pub fn new_key() -> Result<String> {
    use base64::Engine as _;
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).map_err(|e| anyhow!("{e}"))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b))
}

pub fn valid_key(k: &str) -> bool {
    k.len() == 43 && k.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

fn valid_id(v: &str) -> bool {
    v.len() == 11 && v.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

/// QR (con margine) come immagine RGBA, `scale` pixel per modulo.
pub fn qr_pixels(text: &str, scale: u32) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M).ok()?;
    let w = code.width() as u32;
    let colors = code.to_colors();
    let quiet = 4u32;
    let side = (w + quiet * 2) * scale;
    let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(side, side);
    let px = buf.make_mut_slice();
    for y in 0..side {
        for x in 0..side {
            let (mx, my) = ((x / scale) as i64 - quiet as i64, (y / scale) as i64 - quiet as i64);
            let dark = mx >= 0 && my >= 0 && (mx as u32) < w && (my as u32) < w && colors[(my as u32 * w + mx as u32) as usize] == qrcode::Color::Dark;
            let c = if dark { 0u8 } else { 255u8 };
            px[(y * side + x) as usize] = slint::Rgba8Pixel { r: c, g: c, b: c, a: 255 };
        }
    }
    Some(buf)
}

/// Link audio già risolti (scadono dopo qualche ora: li teniamo 2 ore).
#[derive(Clone)]
struct Info {
    url: String,
    size: u64,
    duration: u32,
    at: Instant,
}

struct Shared {
    svc: Arc<Svc>,
    infos: Mutex<HashMap<String, Info>>,
}

impl Shared {
    async fn info(&self, v: &str, fresh: bool) -> Result<Info> {
        if !fresh {
            if let Some(i) = self.infos.lock().get(v) {
                if i.at.elapsed() < Duration::from_secs(2 * 3600) {
                    return Ok(i.clone());
                }
            }
        }
        let s = self.svc.yt.stream(v).await?;
        if s.size == 0 {
            bail!("dimensione sconosciuta");
        }
        let i = Info { url: s.url, size: s.size, duration: s.duration, at: Instant::now() };
        let mut m = self.infos.lock();
        if m.len() > 200 {
            m.clear();
        }
        m.insert(v.to_string(), i.clone());
        Ok(i)
    }
}

/// Gira finché il task non viene fermato (abort): si ricollega da solo se cade la rete.
pub async fn run(svc: Arc<Svc>, key: String, report: impl Fn(Status) + Send + Sync + 'static) {
    let sh = Arc::new(Shared { svc, infos: Mutex::new(HashMap::new()) });
    let mut wait = 2u64;
    loop {
        report(Status::Connecting);
        let t0 = Instant::now();
        match session(&sh, &key, &report).await {
            Ok(()) => log::info!("ponte iPhone: connessione chiusa"),
            Err(e) => log::warn!("ponte iPhone: {e}"),
        }
        report(Status::Retrying);
        if t0.elapsed() > Duration::from_secs(120) {
            wait = 2;
        }
        tokio::time::sleep(Duration::from_secs(wait)).await;
        wait = (wait * 2).min(60);
    }
}

#[derive(serde::Deserialize)]
struct Req {
    id: u32,
    op: String,
    #[serde(default)]
    v: String,
    #[serde(default)]
    range: String,
}

async fn session(sh: &Arc<Shared>, key: &str, report: &(impl Fn(Status) + Send + Sync)) -> Result<()> {
    // DREWZER_BRIDGE_URL: solo per le prove (wrangler dev in locale)
    let url = std::env::var("DREWZER_BRIDGE_URL").unwrap_or_else(|_| SERVER.to_string());
    let mut req = url.into_client_request()?;
    req.headers_mut().insert("Authorization", format!("Bearer {key}").parse()?);
    req.headers_mut().insert("User-Agent", "Drewzer-PC".parse()?);
    let (ws, _) = tokio::time::timeout(Duration::from_secs(20), tokio_tungstenite::connect_async(req)).await??;
    report(Status::Online);
    let (mut sink, mut stream) = ws.split();
    let (tx, mut rx) = mpsc::channel::<Message>(32);
    let writer = tokio::spawn(async move {
        while let Some(m) = rx.recv().await {
            if sink.send(m).await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });
    let mut jobs: HashMap<u32, tokio::task::AbortHandle> = HashMap::new();
    let mut ping = tokio::time::interval(Duration::from_secs(30));
    let mut last = Instant::now();
    let res = loop {
        tokio::select! {
            _ = ping.tick() => {
                if last.elapsed() > Duration::from_secs(100) {
                    break Err(anyhow!("nessuna risposta dal server"));
                }
                if tx.send(Message::Text("ping".into())).await.is_err() {
                    break Err(anyhow!("connessione chiusa"));
                }
            }
            m = stream.next() => {
                let m = match m {
                    None => break Ok(()),
                    Some(Err(e)) => break Err(e.into()),
                    Some(Ok(m)) => m,
                };
                last = Instant::now();
                let text = match m {
                    Message::Text(t) => t.as_str().to_string(),
                    Message::Close(_) => break Ok(()),
                    _ => continue,
                };
                if text == "pong" {
                    continue;
                }
                let Ok(r) = serde_json::from_str::<Req>(&text) else { continue };
                jobs.retain(|_, h| !h.is_finished());
                if r.op == "cancel" {
                    if let Some(h) = jobs.remove(&r.id) {
                        h.abort();
                    }
                    continue;
                }
                if !valid_id(&r.v) || (r.op != "info" && r.op != "stream") || jobs.len() >= 8 {
                    let _ = tx.send(err(r.id, "richiesta non valida")).await;
                    continue;
                }
                let (sh, tx, rid) = (sh.clone(), tx.clone(), r.id);
                let h = tokio::spawn(async move {
                    let id = r.id;
                    let out = if r.op == "info" { info(&sh, &tx, &r).await } else { stream_audio(&sh, &tx, &r).await };
                    if let Err(e) = out {
                        let _ = tx.send(err(id, &e.to_string())).await;
                    }
                });
                jobs.insert(rid, h.abort_handle());
            }
        }
    };
    for h in jobs.values() {
        h.abort();
    }
    drop(tx);
    writer.abort();
    res
}

fn err(id: u32, msg: &str) -> Message {
    Message::Text(serde_json::json!({"id": id, "type": "error", "msg": msg}).to_string().into())
}

async fn info(sh: &Shared, tx: &mpsc::Sender<Message>, r: &Req) -> Result<()> {
    let i = sh.info(&r.v, false).await?;
    let m = serde_json::json!({"id": r.id, "type": "info", "duration": i.duration, "size": i.size});
    tx.send(Message::Text(m.to_string().into())).await.map_err(|_| anyhow!("chiuso"))
}

/// "bytes=a-b" / "bytes=a-" / "" → (inizio, fine compresa, era un Range?)
fn parse_range(s: &str, size: u64) -> Option<(u64, u64, bool)> {
    if s.is_empty() {
        return Some((0, size - 1, false));
    }
    let (a, b) = s.strip_prefix("bytes=")?.split_once('-')?;
    let a: u64 = a.parse().ok()?;
    let b: u64 = if b.is_empty() { size - 1 } else { b.parse().ok()? };
    if a >= size || b < a {
        return None;
    }
    Some((a, b.min(size - 1), true))
}

async fn stream_audio(sh: &Shared, tx: &mpsc::Sender<Message>, r: &Req) -> Result<()> {
    let mut i = sh.info(&r.v, false).await?;
    let Some((start, end, ranged)) = parse_range(&r.range, i.size) else {
        let m = serde_json::json!({"id": r.id, "type": "head", "status": 416, "size": i.size, "start": 0, "end": 0});
        tx.send(Message::Text(m.to_string().into())).await.map_err(|_| anyhow!("chiuso"))?;
        return Ok(());
    };
    let end = end.min(start + CAP - 1);
    let full = !ranged && start == 0 && end == i.size - 1;
    // primo pezzo prima dell'intestazione: se il link è scaduto lo si rinnova senza che il telefono se ne accorga
    let first_end = end.min(start + FETCH - 1);
    let first = match fetch(sh, &i.url, start, first_end).await {
        Ok(b) => b,
        Err(_) => {
            i = sh.info(&r.v, true).await?;
            fetch(sh, &i.url, start, first_end).await?
        }
    };
    let head = serde_json::json!({"id": r.id, "type": "head", "status": if full { 200 } else { 206 }, "size": i.size, "start": start, "end": end});
    tx.send(Message::Text(head.to_string().into())).await.map_err(|_| anyhow!("chiuso"))?;
    send_bytes(tx, r.id, &first).await?;
    let mut pos = first_end + 1;
    while pos <= end {
        let e = end.min(pos + FETCH - 1);
        let b = fetch(sh, &i.url, pos, e).await?;
        send_bytes(tx, r.id, &b).await?;
        pos = e + 1;
    }
    let m = serde_json::json!({"id": r.id, "type": "end"});
    tx.send(Message::Text(m.to_string().into())).await.map_err(|_| anyhow!("chiuso"))
}

async fn fetch(sh: &Shared, url: &str, a: u64, b: u64) -> Result<Vec<u8>> {
    let r = sh.svc.http.get(url).header("User-Agent", crate::yt::VOS_UA).header("Range", format!("bytes={a}-{b}")).send().await?;
    if !r.status().is_success() {
        bail!("googlevideo HTTP {}", r.status());
    }
    let bytes = r.bytes().await?;
    if bytes.len() as u64 != b - a + 1 {
        bail!("risposta incompleta");
    }
    Ok(bytes.to_vec())
}

async fn send_bytes(tx: &mpsc::Sender<Message>, id: u32, data: &[u8]) -> Result<()> {
    for part in data.chunks(FRAME) {
        let mut f = Vec::with_capacity(part.len() + 4);
        f.extend_from_slice(&id.to_be_bytes());
        f.extend_from_slice(part);
        tx.send(Message::Binary(f.into())).await.map_err(|_| anyhow!("chiuso"))?;
    }
    Ok(())
}
