//! Buffer di streaming: il downloader lo riempie a blocchi (HTTP Range),
//! il decoder lo legge come un file normale (Read + Seek). Le letture oltre
//! i dati già scaricati attendono, oppure falliscono se il buffer è annullato.
//! Gli stream molto grandi (mix di ore) finiscono in un file temporaneo invece che in RAM.

use parking_lot::{Condvar, Mutex};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Dopo quanto tempo senza nuovi dati una lettura rinuncia. Più lungo dell'attesa del
/// downloader (`yt::Inner::fill`, 60 s senza progressi): è lui a decidere quando la rete è
/// persa; questo è solo il paracadute se il download muore senza dirlo. Un'interruzione di
/// rete breve (es. telefono che passa dal Wi-Fi ai dati) non deve far saltare il brano.
const STALL_TIMEOUT: Duration = Duration::from_secs(75);

/// Oltre questa dimensione lo stream va su disco (una canzone normale è 3-10 MB,
/// un video di 24 ore ~1.4 GB).
pub const LARGE: u64 = 128 << 20;

static SPILL_DIR: OnceLock<PathBuf> = OnceLock::new();
static SPILL_SEQ: AtomicU64 = AtomicU64::new(0);

/// Cartella per i file temporanei degli stream grandi. Ripulisce gli avanzi di sessioni precedenti.
pub fn set_spill_dir(dir: PathBuf) {
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("stream-") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let _ = SPILL_DIR.set(dir);
}

pub struct StreamBuf {
    inner: Mutex<Inner>,
    cv: Condvar,
    total: u64,
    cancelled: AtomicBool,
}

enum Store {
    Mem(Vec<u8>),
    // Arc: letture e scritture del file avvengono fuori dal lock (il disco può essere lento)
    Disk { file: Arc<std::fs::File>, path: PathBuf, len: u64 },
}

struct Inner {
    store: Store,
    complete: bool,
    failed: Option<String>,
}

impl Inner {
    fn len(&self) -> u64 {
        match &self.store {
            Store::Mem(v) => v.len() as u64,
            Store::Disk { len, .. } => *len,
        }
    }
}

fn spill_file() -> Option<(std::fs::File, PathBuf)> {
    let dir = SPILL_DIR.get()?;
    let n = SPILL_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("stream-{}-{n}.part", std::process::id()));
    let file = std::fs::OpenOptions::new().create(true).truncate(true).read(true).write(true).open(&path).ok()?;
    Some((file, path))
}

#[cfg(windows)]
fn read_at(f: &std::fs::File, buf: &mut [u8], off: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(f, buf, off)
}
#[cfg(unix)]
fn read_at(f: &std::fs::File, buf: &mut [u8], off: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(f, buf, off)
}

/// Scrittura completa a un offset esplicito (su Windows `seek_read` sposta il cursore del file).
fn write_all_at(f: &std::fs::File, mut buf: &[u8], mut off: u64) -> io::Result<()> {
    while !buf.is_empty() {
        #[cfg(windows)]
        let n = std::os::windows::fs::FileExt::seek_write(f, buf, off)?;
        #[cfg(unix)]
        let n = std::os::unix::fs::FileExt::write_at(f, buf, off)?;
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        buf = &buf[n..];
        off += n as u64;
    }
    Ok(())
}

impl StreamBuf {
    pub fn new(total: u64) -> Arc<Self> {
        let store = match (total > LARGE).then(spill_file).flatten() {
            Some((file, path)) => Store::Disk { file: Arc::new(file), path, len: 0 },
            None => Store::Mem(Vec::with_capacity(total.min(LARGE) as usize)),
        };
        Arc::new(Self {
            inner: Mutex::new(Inner { store, complete: false, failed: None }),
            cv: Condvar::new(),
            total,
            cancelled: AtomicBool::new(false),
        })
    }

    /// Buffer già completo (es. file in cache letto in memoria).
    pub fn from_bytes(data: Vec<u8>) -> Arc<Self> {
        let total = data.len() as u64;
        Arc::new(Self {
            inner: Mutex::new(Inner { store: Store::Mem(data), complete: true, failed: None }),
            cv: Condvar::new(),
            total,
            cancelled: AtomicBool::new(false),
        })
    }

    pub fn total(&self) -> u64 {
        self.total
    }

    /// Stream grande: niente cache audio né forma d'onda (decodificare ore di audio).
    pub fn is_large(&self) -> bool {
        self.total > LARGE
    }

    pub fn push(&self, bytes: &[u8]) {
        let mut g = self.inner.lock();
        let disk = match &mut g.store {
            Store::Mem(v) => {
                v.extend_from_slice(bytes);
                None
            }
            Store::Disk { file, len, .. } => Some((file.clone(), *len)),
        };
        let mut res = Ok(());
        if let Some((file, off)) = disk {
            // un solo scrittore (il downloader): si scrive oltre `len`, dove nessuno legge
            drop(g);
            res = write_all_at(&file, bytes, off);
            g = self.inner.lock();
            if res.is_ok() {
                if let Store::Disk { len, .. } = &mut g.store {
                    *len += bytes.len() as u64;
                }
            }
        }
        if let Err(e) = res {
            g.failed = Some(format!("scrittura file temporaneo: {e}"));
        }
        drop(g);
        self.cv.notify_all();
    }

    pub fn finish(&self) {
        self.inner.lock().complete = true;
        self.cv.notify_all();
    }

    pub fn fail(&self, msg: String) {
        let mut g = self.inner.lock();
        g.failed = Some(msg);
        drop(g);
        self.cv.notify_all();
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.cv.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn is_complete(&self) -> bool {
        self.inner.lock().complete
    }

    pub fn downloaded(&self) -> u64 {
        self.inner.lock().len()
    }

    pub fn error(&self) -> Option<String> {
        self.inner.lock().failed.clone()
    }

    /// Copia dei dati (solo quando completo e in memoria): per cache su disco e forma d'onda.
    pub fn snapshot(&self) -> Option<Vec<u8>> {
        let g = self.inner.lock();
        match &g.store {
            Store::Mem(v) if g.complete => Some(v.clone()),
            _ => None,
        }
    }

    /// Salva lo stream completo in `dest` (anche se su disco).
    pub fn save_to(&self, dest: &Path) -> io::Result<()> {
        let g = self.inner.lock();
        if !g.complete {
            return Err(io::Error::other("download incompleto"));
        }
        match &g.store {
            Store::Mem(v) => std::fs::write(dest, v),
            Store::Disk { file, path, .. } => {
                file.sync_data().ok();
                std::fs::copy(path, dest).map(|_| ())
            }
        }
    }

    pub fn reader(self: &Arc<Self>) -> StreamReader {
        StreamReader { buf: self.clone(), pos: 0, seekable: Arc::new(AtomicBool::new(true)) }
    }
}

impl Drop for StreamBuf {
    fn drop(&mut self) {
        let store = std::mem::replace(&mut self.inner.get_mut().store, Store::Mem(Vec::new()));
        if let Store::Disk { file, path, .. } = store {
            drop(file);
            let _ = std::fs::remove_file(path);
        }
    }
}

pub struct StreamReader {
    buf: Arc<StreamBuf>,
    pos: u64,
    /// Falso durante l'apertura: symphonia con una sorgente "seekable" scorre TUTTI gli
    /// atom dell'MP4 frammentato (moof/mdat fino alla fine) = attende l'intero download.
    /// Per un video di 24 ore vuol dire non partire mai.
    seekable: Arc<AtomicBool>,
}

impl StreamReader {
    pub fn seekable_flag(&self) -> Arc<AtomicBool> {
        self.seekable.clone()
    }
}

impl Read for StreamReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let mut g = self.buf.inner.lock();
        // download fermo da troppo: errore invece di bloccare il motore audio per sempre
        let mut last_have = g.len();
        let mut stalled_since = std::time::Instant::now();
        loop {
            if self.buf.cancelled.load(Ordering::SeqCst) {
                // NON `Interrupted`: std e symphonia riproverebbero all'infinito
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "annullato"));
            }
            let have = g.len();
            if have != last_have {
                last_have = have;
                stalled_since = std::time::Instant::now();
            } else if stalled_since.elapsed() > STALL_TIMEOUT {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "download bloccato"));
            }
            if self.pos < have {
                let n = ((have - self.pos) as usize).min(out.len());
                let disk = match &g.store {
                    Store::Mem(v) => {
                        let start = self.pos as usize;
                        out[..n].copy_from_slice(&v[start..start + n]);
                        None
                    }
                    Store::Disk { file, .. } => Some(file.clone()),
                };
                let got = match disk {
                    None => n,
                    Some(f) => {
                        drop(g);
                        read_at(&f, &mut out[..n], self.pos)?
                    }
                };
                self.pos += got as u64;
                return Ok(got);
            }
            if g.complete || self.pos >= self.buf.total {
                return Ok(0);
            }
            if let Some(e) = &g.failed {
                return Err(io::Error::other(e.clone()));
            }
            self.buf.cv.wait_for(&mut g, Duration::from_millis(250));
        }
    }
}

impl Seek for StreamReader {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let total = self.buf.total as i64;
        let np = match pos {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::End(o) => total + o,
            SeekFrom::Current(o) => self.pos as i64 + o,
        };
        if np < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek negativo"));
        }
        self.pos = np as u64;
        Ok(self.pos)
    }
}

impl symphonia::core::io::MediaSource for StreamReader {
    fn is_seekable(&self) -> bool {
        self.seekable.load(Ordering::Relaxed) || self.buf.is_complete()
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.buf.total)
    }
}
