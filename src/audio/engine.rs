//! Motore audio: un thread "decoder" (symphonia → resampling → coda) e la
//! callback di uscita cpal (EQ + volume + dissolvenze). Supporta passaggio
//! gapless tra brani, seek, pausa con stream fermo (CPU ~0%).

use super::eq::Equalizer;
use super::stream::StreamBuf;
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use parking_lot::Mutex;
use ringbuf::HeapRb;
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use rubato::{FftFixedIn, Resampler};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, Decoder, DecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

type RbProd = <HeapRb<f32> as Split>::Prod;
type RbCons = <HeapRb<f32> as Split>::Cons;

pub enum Source {
    Stream(Arc<StreamBuf>),
    File(PathBuf),
}

enum Cmd {
    Load { key: u64, source: Source, start: f64, gapless: bool },
    Seek(f64),
    Stop,
    Wake,
    Shutdown(Sender<()>),
}

#[derive(Debug)]
pub enum Event {
    /// Il brano `key` è diventato udibile.
    Started { key: u64 },
    /// Durata reale letta dal file (se disponibile).
    Duration { key: u64, secs: f64 },
    /// Il decoder ha finito i dati di `key`: è il momento di accodare il prossimo (gapless).
    NearEnd { key: u64 },
    /// Uscita svuotata e nessun brano in coda.
    Finished { key: u64 },
    Error { key: u64, msg: String },
}

struct Seg {
    start: u64,
    key: u64,
    base: f64,
}

struct Shared {
    consumed: AtomicU64,
    volume: AtomicU32,
    target_gain: AtomicU32,
    cur_gain: AtomicU32,
    reset_gain: AtomicBool,
    hold: AtomicBool,
    paused: AtomicBool,
    segs: Mutex<VecDeque<Seg>>,
    out_rate: AtomicU32,
    eq: Mutex<Option<Equalizer>>,
    eq_gains: Mutex<[f32; 10]>,
    device_lost: AtomicBool,
    cons: Mutex<Option<RbCons>>,
    in_peak: AtomicU32,
    out_peak: AtomicU32,
    dev_info: Mutex<String>,
}

fn f32_load(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Ordering::Relaxed))
}
fn f32_store(a: &AtomicU32, v: f32) {
    a.store(v.to_bits(), Ordering::Relaxed)
}

#[derive(Clone)]
pub struct Engine {
    tx: Sender<Cmd>,
    sh: Arc<Shared>,
}

impl Engine {
    pub fn start(events: Sender<Event>) -> Self {
        let (tx, rx) = unbounded();
        let sh = Arc::new(Shared {
            consumed: AtomicU64::new(0),
            volume: AtomicU32::new(0.8f32.to_bits()),
            target_gain: AtomicU32::new(1.0f32.to_bits()),
            cur_gain: AtomicU32::new(0f32.to_bits()),
            reset_gain: AtomicBool::new(false),
            hold: AtomicBool::new(true),
            paused: AtomicBool::new(true),
            segs: Mutex::new(VecDeque::new()),
            out_rate: AtomicU32::new(48000),
            eq: Mutex::new(None),
            eq_gains: Mutex::new([0.0; 10]),
            device_lost: AtomicBool::new(false),
            cons: Mutex::new(None),
            in_peak: AtomicU32::new(0),
            out_peak: AtomicU32::new(0),
            dev_info: Mutex::new(String::new()),
        });
        let sh2 = sh.clone();
        std::thread::Builder::new()
            .name("drewzer-audio".into())
            .spawn(move || DecoderThread::new(sh2, rx, events).run())
            .expect("thread audio");
        Self { tx, sh }
    }

    pub fn load(&self, key: u64, source: Source, start: f64, gapless: bool) {
        let _ = self.tx.send(Cmd::Load { key, source, start, gapless });
    }

    pub fn seek(&self, secs: f64) {
        let _ = self.tx.send(Cmd::Seek(secs.max(0.0)));
    }

    /// Chiusura ordinata: ferma e rilascia il flusso audio (alcuni driver Bluetooth
    /// si bloccano se il processo esce con il flusso ancora aperto).
    pub fn shutdown(&self, timeout: Duration) {
        let (tx, rx) = crossbeam_channel::bounded(1);
        let _ = self.tx.send(Cmd::Shutdown(tx));
        let _ = rx.recv_timeout(timeout);
    }

    pub fn stop(&self) {
        let _ = self.tx.send(Cmd::Stop);
    }

    pub fn play(&self) {
        self.sh.paused.store(false, Ordering::SeqCst);
        self.sh.hold.store(false, Ordering::SeqCst);
        f32_store(&self.sh.target_gain, 1.0);
        let _ = self.tx.send(Cmd::Wake);
    }

    pub fn pause(&self) {
        self.sh.paused.store(true, Ordering::SeqCst);
        f32_store(&self.sh.target_gain, 0.0);
        let _ = self.tx.send(Cmd::Wake);
    }

    pub fn is_paused(&self) -> bool {
        self.sh.paused.load(Ordering::SeqCst)
    }

    /// 0.0..=1.0 (curva percettiva applicata nella callback).
    pub fn set_volume(&self, v: f32) {
        f32_store(&self.sh.volume, v.clamp(0.0, 1.0));
    }

    pub fn set_eq(&self, gains: [f32; 10]) {
        *self.sh.eq_gains.lock() = gains;
        if let Some(eq) = self.sh.eq.lock().as_mut() {
            eq.set_gains(&gains);
        }
    }

    /// Diagnostica: stato interno della callback.
    pub fn debug_state(&self) -> String {
        format!(
            "vol={:.2} gain={:.2} target={:.2} hold={} paused={} lost={}",
            f32_load(&self.sh.volume),
            f32_load(&self.sh.cur_gain),
            f32_load(&self.sh.target_gain),
            self.sh.hold.load(Ordering::Relaxed),
            self.sh.paused.load(Ordering::Relaxed),
            self.sh.device_lost.load(Ordering::Relaxed)
        )
    }

    /// Diagnostica: (picco ingresso, picco uscita, dispositivo). Azzera i picchi.
    pub fn levels(&self) -> (f32, f32, String) {
        let i = f32::from_bits(self.sh.in_peak.swap(0, Ordering::Relaxed));
        let o = f32::from_bits(self.sh.out_peak.swap(0, Ordering::Relaxed));
        (i, o, self.sh.dev_info.lock().clone())
    }

    /// (chiave del brano udibile, posizione in secondi).
    pub fn position(&self) -> Option<(u64, f64)> {
        position_of(&self.sh)
    }
}

fn position_of(sh: &Shared) -> Option<(u64, f64)> {
    let c = sh.consumed.load(Ordering::Relaxed);
    let rate = sh.out_rate.load(Ordering::Relaxed).max(1) as f64;
    let segs = sh.segs.lock();
    segs.iter().rev().find(|s| s.start <= c).map(|s| (s.key, s.base + (c - s.start) as f64 / rate))
}

// ---------------------------------------------------------------------------
// Uscita cpal
// ---------------------------------------------------------------------------

struct Output {
    stream: cpal::Stream,
    rate: u32,
    channels: usize,
    playing: bool,
    /// Nome del dispositivo su cui è aperto il flusso (per seguire il predefinito).
    dev_name: String,
}

/// Nome del dispositivo di uscita predefinito attuale del sistema.
fn default_device_name() -> Option<String> {
    use cpal::traits::{DeviceTrait, HostTrait};
    cpal::default_host().default_output_device()?.name().ok()
}

fn build_output(sh: &Arc<Shared>) -> anyhow::Result<(Output, RbProd)> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let dev = host.default_output_device().ok_or_else(|| anyhow::anyhow!("nessun dispositivo audio"))?;
    let supported = dev.default_output_config()?;
    let fmt = supported.sample_format();
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut config: cpal::StreamConfig = supported.into();
    let rate = config.sample_rate.0;
    let channels = config.channels as usize;

    // ~2 s di buffer stereo tra decoder e uscita: il decoder può restare fermo a lungo
    // (PC sotto carico) senza che si senta nulla
    let cap = (rate as usize * 2) * 2;
    let rb = HeapRb::<f32>::new(cap);
    let (prod, cons) = rb.split();
    *sh.cons.lock() = Some(cons);
    *sh.eq.lock() = Some({
        let mut e = Equalizer::new(rate, 2);
        e.set_gains(&sh.eq_gains.lock());
        e
    });
    sh.out_rate.store(rate, Ordering::SeqCst);
    let dev_name = dev.name().unwrap_or_default();
    *sh.dev_info.lock() = format!("{} | {:?} {} Hz {} ch", dev_name, fmt, rate, channels);
    log::info!("uscita audio: {}", sh.dev_info.lock());

    let build = |config: &cpal::StreamConfig| -> anyhow::Result<cpal::Stream> {
        let err_sh = sh.clone();
        let err_fn = move |e: cpal::StreamError| {
            log::warn!("errore uscita audio: {e}");
            err_sh.device_lost.store(true, Ordering::SeqCst);
        };
        Ok(match fmt {
            cpal::SampleFormat::F32 => build_typed::<f32>(&dev, config, sh.clone(), channels, err_fn)?,
            cpal::SampleFormat::I16 => build_typed::<i16>(&dev, config, sh.clone(), channels, err_fn)?,
            cpal::SampleFormat::U16 => build_typed::<u16>(&dev, config, sh.clone(), channels, err_fn)?,
            cpal::SampleFormat::I32 => build_typed::<i32>(&dev, config, sh.clone(), channels, err_fn)?,
            other => anyhow::bail!("formato audio non supportato: {other:?}"),
        })
    };
    // Buffer WASAPI di ~80 ms invece del minimo (~10 ms): se Windows ritarda il thread
    // audio (programmi che si aprono) c'è margine prima che si senta un buco.
    #[cfg(windows)]
    {
        config.buffer_size = cpal::BufferSize::Fixed(rate * 8 / 100);
    }
    let stream = match build(&config) {
        Ok(s) => s,
        Err(e) if config.buffer_size != cpal::BufferSize::Default => {
            log::warn!("buffer audio fisso non accettato ({e}): uso quello predefinito");
            config.buffer_size = cpal::BufferSize::Default;
            build(&config)?
        }
        Err(e) => return Err(e),
    };
    Ok((Output { stream, rate, channels, playing: false, dev_name }, prod))
}

fn build_typed<T>(
    dev: &cpal::Device,
    config: &cpal::StreamConfig,
    sh: Arc<Shared>,
    channels: usize,
    err_fn: impl FnMut(cpal::StreamError) + Send + 'static,
) -> anyhow::Result<cpal::Stream>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    use cpal::traits::DeviceTrait;
    let rate = config.sample_rate.0 as f32;
    // rampa di ~12 ms per le dissolvenze
    let step = 1.0 / (rate * 0.012);
    // niente allocazioni nella callback: 1 s stereo basta per qualsiasi buffer
    let mut scratch: Vec<f32> = Vec::with_capacity(config.sample_rate.0 as usize * 2);
    let mut boosted = false;
    let stream = dev.build_output_stream(
        config,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            if !boosted {
                // cpal 0.15 prova ad alzare la priorità ma passa un thread id come handle:
                // non funziona. Lo facciamo noi, come i browser (MMCSS "Pro Audio").
                boosted = true;
                boost_thread(ThreadKind::Output);
            }
            let frames = data.len() / channels;
            scratch.clear();
            scratch.resize(frames * 2, 0.0);

            if sh.reset_gain.swap(false, Ordering::SeqCst) {
                f32_store(&sh.cur_gain, 0.0);
            }
            let mut g = f32_load(&sh.cur_gain);
            let target = f32_load(&sh.target_gain);
            let hold = sh.hold.load(Ordering::Relaxed);

            // Se in pausa e già a volume zero: non consumare nulla (posizione ferma).
            let mut got = 0;
            if !(hold || (target == 0.0 && g <= 0.0001)) {
                if let Some(mut lock) = sh.cons.try_lock() {
                    if let Some(cons) = lock.as_mut() {
                        got = cons.pop_slice(&mut scratch[..]);
                    }
                }
            }
            let got_frames = got / 2;
            if got_frames > 0 {
                sh.consumed.fetch_add(got_frames as u64, Ordering::Relaxed);
                if let Some(mut eq) = sh.eq.try_lock() {
                    if let Some(eq) = eq.as_mut() {
                        eq.process(&mut scratch[..got_frames * 2]);
                    }
                }
            }

            let vol = f32_load(&sh.volume);
            let vgain = vol * vol;
            let mut peak = 0.0f32;
            for (i, frame) in data.chunks_mut(channels).enumerate() {
                if g < target {
                    g = (g + step).min(target);
                } else if g > target {
                    g = (g - step).max(target);
                }
                let (l, r) = if i < got_frames { (scratch[i * 2], scratch[i * 2 + 1]) } else { (0.0, 0.0) };
                let k = g * vgain;
                for (c, s) in frame.iter_mut().enumerate() {
                    let src = if c % 2 == 0 { l } else { r };
                    let v = (src * k).clamp(-1.0, 1.0);
                    // picco prima del volume: la diagnostica funziona anche a volume zero
                    peak = peak.max((src * g).abs());
                    *s = T::from_sample(v);
                }
            }
            f32_store(&sh.cur_gain, g);
            sh.out_peak.fetch_max(peak.to_bits(), Ordering::Relaxed);
        },
        err_fn,
        None,
    )?;
    Ok(stream)
}

enum ThreadKind {
    /// callback di uscita: tempo reale
    Output,
    /// decoder: sopra il normale (ha 2 s di margine)
    Decoder,
}

#[cfg(windows)]
fn boost_thread(kind: ThreadKind) {
    use windows::Win32::System::Threading::{
        AvSetMmThreadCharacteristicsW, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL, THREAD_PRIORITY_TIME_CRITICAL,
    };
    unsafe {
        match kind {
            ThreadKind::Output => {
                let mut idx = 0u32;
                if let Err(e) = AvSetMmThreadCharacteristicsW(windows::core::w!("Pro Audio"), &mut idx) {
                    log::warn!("MMCSS non disponibile: {e}");
                }
                if let Err(e) = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) {
                    log::warn!("priorità thread audio: {e}");
                }
            }
            ThreadKind::Decoder => {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
            }
        }
    }
}

#[cfg(not(windows))]
fn boost_thread(_kind: ThreadKind) {}

// ---------------------------------------------------------------------------
// Decodifica
// ---------------------------------------------------------------------------

struct Track {
    key: u64,
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    time_base: Option<symphonia::core::units::TimeBase>,
    src_rate: u32,
    resampler: Option<FftFixedIn<f32>>,
    in_l: Vec<f32>,
    in_r: Vec<f32>,
    skip_out: usize,
    sbuf: Option<SampleBuffer<f32>>,
    stream: Option<Arc<StreamBuf>>,
}

fn open_track(key: u64, source: &Source, out_rate: u32) -> anyhow::Result<(Track, Option<f64>)> {
    fn probe(ms: Box<dyn MediaSource>) -> symphonia::core::errors::Result<Box<dyn FormatReader>> {
        let mss = MediaSourceStream::new(ms, Default::default());
        let mut hint = Hint::new();
        hint.with_extension("m4a");
        let probed = symphonia::default::get_probe().format(
            &hint,
            mss,
            &FormatOptions { enable_gapless: true, ..Default::default() },
            &MetadataOptions::default(),
        )?;
        Ok(probed.format)
    }
    let (format, stream) = match source {
        Source::Stream(b) => {
            // Apertura "in avanti" (si ferma al primo frammento): parte appena arrivano i
            // primi KB invece di aspettare tutto il file. Dopo, seek di nuovo permesso.
            let r = b.reader();
            let flag = r.seekable_flag();
            flag.store(false, Ordering::SeqCst);
            let f = match probe(Box::new(r)) {
                Ok(f) => {
                    flag.store(true, Ordering::SeqCst);
                    f
                }
                Err(e) if !b.is_cancelled() && b.error().is_none() => {
                    // es. moov in fondo al file: serve la scansione completa
                    log::info!("apertura progressiva fallita ({e}): scansione completa");
                    probe(Box::new(b.reader()))?
                }
                Err(e) => return Err(e.into()),
            };
            (f, Some(b.clone()))
        }
        Source::File(p) => (probe(Box::new(std::fs::File::open(p)?))?, None),
    };
    let tr = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| anyhow::anyhow!("nessuna traccia audio"))?;
    let params = tr.codec_params.clone();
    let track_id = tr.id;
    let decoder = symphonia::default::get_codecs().make(&params, &DecoderOptions::default())?;
    let src_rate = params.sample_rate.unwrap_or(44100);
    let duration = match (params.time_base, params.n_frames) {
        (Some(tb), Some(n)) => {
            let t = tb.calc_time(n);
            Some(t.seconds as f64 + t.frac)
        }
        _ => None,
    };
    let resampler = make_resampler(src_rate, out_rate)?;
    let skip_out = resampler.as_ref().map(|r| r.output_delay()).unwrap_or(0);
    Ok((
        Track {
            key,
            format,
            decoder,
            track_id,
            time_base: params.time_base,
            src_rate,
            resampler,
            in_l: Vec::with_capacity(4096),
            in_r: Vec::with_capacity(4096),
            skip_out,
            sbuf: None,
            stream,
        },
        duration,
    ))
}

fn make_resampler(src: u32, dst: u32) -> anyhow::Result<Option<FftFixedIn<f32>>> {
    if src == dst {
        return Ok(None);
    }
    Ok(Some(FftFixedIn::<f32>::new(src as usize, dst as usize, 1024, 2, 2)?))
}

enum Step {
    /// Campioni interleaved stereo prodotti (possono essere vuoti).
    Data,
    Eof,
    Err(String),
}

impl Track {
    /// Decodifica un pacchetto e aggiunge l'output (stereo, out_rate) a `out`.
    fn step(&mut self, out: &mut VecDeque<f32>) -> Step {
        let packet = match self.format.next_packet() {
            Ok(p) => p,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                self.flush_resampler(out);
                return Step::Eof;
            }
            Err(SymError::IoError(e)) if matches!(e.kind(), std::io::ErrorKind::Interrupted | std::io::ErrorKind::ConnectionAborted) => {
                return Step::Err("annullato".into());
            }
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::TimedOut => {
                return Step::Err(e.to_string());
            }
            Err(SymError::ResetRequired) => {
                self.decoder.reset();
                return Step::Data;
            }
            Err(e) => {
                // Fine stream "sporca" (comune in MP4 frammentati): trattala come fine.
                if let Some(b) = &self.stream {
                    if let Some(err) = b.error() {
                        return Step::Err(err);
                    }
                }
                log::debug!("fine/errore formato: {e}");
                self.flush_resampler(out);
                return Step::Eof;
            }
        };
        if packet.track_id() != self.track_id {
            return Step::Data;
        }
        let decoded = match self.decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymError::DecodeError(e)) => {
                log::debug!("pacchetto corrotto: {e}");
                return Step::Data;
            }
            Err(e) => return Step::Err(e.to_string()),
        };
        let spec = *decoded.spec();
        let cap = decoded.capacity() as u64;
        if self.sbuf.as_ref().map(|b| b.capacity() < cap as usize).unwrap_or(true) {
            self.sbuf = Some(SampleBuffer::<f32>::new(cap, spec));
        }
        let sbuf = self.sbuf.as_mut().unwrap();
        sbuf.copy_interleaved_ref(decoded);
        let ch = spec.channels.count().max(1);
        let s = sbuf.samples();
        for f in s.chunks_exact(ch) {
            let l = f[0];
            let r = if ch > 1 { f[1] } else { f[0] };
            self.in_l.push(l);
            self.in_r.push(r);
        }
        self.run_resampler(out, false);
        Step::Data
    }

    fn run_resampler(&mut self, out: &mut VecDeque<f32>, _final: bool) {
        match self.resampler.as_mut() {
            None => {
                for (l, r) in self.in_l.drain(..).zip(self.in_r.drain(..)) {
                    out.push_back(l);
                    out.push_back(r);
                }
            }
            Some(rs) => loop {
                let need = rs.input_frames_next();
                if self.in_l.len() < need {
                    break;
                }
                let res = rs.process(&[&self.in_l[..need], &self.in_r[..need]], None);
                self.in_l.drain(..need);
                self.in_r.drain(..need);
                if let Ok(o) = res {
                    push_planar(out, &o, &mut self.skip_out);
                }
            },
        }
    }

    fn flush_resampler(&mut self, out: &mut VecDeque<f32>) {
        self.run_resampler(out, true);
        if let Some(rs) = self.resampler.as_mut() {
            if !self.in_l.is_empty() {
                if let Ok(o) = rs.process_partial(Some(&[&self.in_l[..], &self.in_r[..]]), None) {
                    push_planar(out, &o, &mut self.skip_out);
                }
                self.in_l.clear();
                self.in_r.clear();
            }
            if let Ok(o) = rs.process_partial::<&[f32]>(None, None) {
                push_planar(out, &o, &mut self.skip_out);
            }
        }
    }

    fn seek(&mut self, secs: f64) -> f64 {
        let t = Time::new(secs.trunc() as u64, secs.fract());
        let res = self.format.seek(SeekMode::Accurate, SeekTo::Time { time: t, track_id: Some(self.track_id) });
        self.decoder.reset();
        self.in_l.clear();
        self.in_r.clear();
        if let Some(rs) = self.resampler.as_mut() {
            rs.reset();
            self.skip_out = rs.output_delay();
        }
        match (res, self.time_base) {
            (Ok(s), Some(tb)) => {
                let t = tb.calc_time(s.actual_ts);
                t.seconds as f64 + t.frac
            }
            _ => secs,
        }
    }
}

fn push_planar(out: &mut VecDeque<f32>, o: &[Vec<f32>], skip: &mut usize) {
    if o.len() < 2 {
        return;
    }
    let n = o[0].len().min(o[1].len());
    let start = (*skip).min(n);
    *skip -= start;
    for i in start..n {
        out.push_back(o[0][i]);
        out.push_back(o[1][i]);
    }
}

struct DecoderThread {
    sh: Arc<Shared>,
    rx: Receiver<Cmd>,
    ev: Sender<Event>,
    out: Option<Output>,
    prod: Option<RbProd>,
    cur: Option<Track>,
    /// Campioni pronti ma non ancora entrati nel ring buffer.
    pending: VecDeque<f32>,
    /// Frame totali prodotti (ring + pending), stessa scala di `consumed`.
    produced: u64,
    last_key: u64,
    finished_sent: bool,
    started_sent: u64,
    tmp: Vec<f32>,
    quit: bool,
    /// Punto da cui ripartire dopo la ricostruzione dell'uscita (cambio dispositivo).
    resume: Option<(u64, f64)>,
    last_dev_check: Instant,
}

impl DecoderThread {
    fn new(sh: Arc<Shared>, rx: Receiver<Cmd>, ev: Sender<Event>) -> Self {
        Self {
            sh,
            rx,
            ev,
            out: None,
            prod: None,
            cur: None,
            pending: VecDeque::with_capacity(32768),
            produced: 0,
            last_key: 0,
            finished_sent: true,
            started_sent: 0,
            tmp: Vec::with_capacity(16384),
            quit: false,
            resume: None,
            last_dev_check: Instant::now(),
        }
    }

    /// Le altre app seguono il dispositivo predefinito (es. cuffie appena collegate):
    /// cpal invece resta sul vecchio finché questo esiste ancora. Controllo ogni secondo.
    fn check_default_device(&mut self) {
        if self.last_dev_check.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last_dev_check = Instant::now();
        let Some(o) = self.out.as_ref() else { return };
        if let Some(name) = default_device_name() {
            if name != o.dev_name {
                log::info!("dispositivo predefinito cambiato: {} → {}", o.dev_name, name);
                self.sh.device_lost.store(true, Ordering::SeqCst);
            }
        }
    }

    fn ensure_output(&mut self) -> bool {
        if self.sh.device_lost.swap(false, Ordering::SeqCst) {
            log::info!("dispositivo audio cambiato: ricostruisco l'uscita");
            // punto udibile attuale: il nuovo flusso riparte da qui
            if self.resume.is_none() {
                self.resume = position_of(&self.sh);
            }
            self.set_stream_playing(false);
            self.out = None;
            self.prod = None;
            *self.sh.cons.lock() = None;
        }
        if self.out.is_some() {
            return true;
        }
        match build_output(&self.sh) {
            Ok((o, p)) => {
                let new_rate = o.rate;
                self.out = Some(o);
                self.prod = Some(p);
                self.pending.clear();
                self.last_dev_check = Instant::now();
                let c = self.sh.consumed.load(Ordering::SeqCst);
                self.produced = c;
                let resume = self.resume.take();
                // resampler del brano corrente per il nuovo rate
                if let Some(cur) = self.cur.as_mut() {
                    cur.resampler = make_resampler(cur.src_rate, new_rate).ok().flatten();
                    cur.skip_out = cur.resampler.as_ref().map(|r| r.output_delay()).unwrap_or(0);
                    let mut segs = self.sh.segs.lock();
                    segs.clear();
                    match resume {
                        Some((key, pos)) if key == cur.key => {
                            let actual = cur.seek(pos);
                            segs.push_back(Seg { start: c, key, base: actual });
                        }
                        // il brano udibile era già finito di decodificare: si prosegue col corrente
                        _ => {
                            let actual = cur.seek(0.0);
                            segs.push_back(Seg { start: c, key: cur.key, base: actual });
                        }
                    }
                } else {
                    self.sh.segs.lock().clear();
                }
                true
            }
            Err(e) => {
                log::error!("audio non disponibile: {e}");
                false
            }
        }
    }

    fn set_stream_playing(&mut self, on: bool) {
        use cpal::traits::StreamTrait;
        if let Some(o) = self.out.as_mut() {
            if o.playing != on {
                let r = if on { o.stream.play().map_err(|e| e.to_string()) } else { o.stream.pause().map_err(|e| e.to_string()) };
                match r {
                    Ok(()) => o.playing = on,
                    Err(e) if on => {
                        // es. cuffie collegate/scollegate mentre era in pausa: dispositivo non più valido
                        log::warn!("avvio uscita audio fallito: {e}");
                        self.sh.device_lost.store(true, Ordering::SeqCst);
                    }
                    Err(_) => {}
                }
            }
        }
    }

    /// Svuota tutto ciò che è in attesa di essere suonato (dopo una breve dissolvenza).
    fn flush(&mut self) {
        let playing = self.out.as_ref().map(|o| o.playing).unwrap_or(false);
        if playing && !self.sh.paused.load(Ordering::SeqCst) {
            f32_store(&self.sh.target_gain, 0.0);
            let t0 = Instant::now();
            while f32_load(&self.sh.cur_gain) > 0.001 && t0.elapsed() < Duration::from_millis(40) {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        self.sh.hold.store(true, Ordering::SeqCst);
        if let Some(c) = self.sh.cons.lock().as_mut() {
            c.clear();
        }
        self.pending.clear();
        self.produced = self.sh.consumed.load(Ordering::SeqCst);
        self.sh.segs.lock().clear();
        self.sh.reset_gain.store(true, Ordering::SeqCst);
        if !self.sh.paused.load(Ordering::SeqCst) {
            f32_store(&self.sh.target_gain, 1.0);
        }
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Wake => {}
            Cmd::Shutdown(ack) => {
                self.set_stream_playing(false);
                self.cur = None;
                self.out = None;
                self.prod = None;
                *self.sh.cons.lock() = None;
                let _ = ack.send(());
                self.quit = true;
            }
            Cmd::Stop => {
                self.flush();
                if let Some(c) = self.cur.take() {
                    if let Some(b) = c.stream {
                        let _ = b;
                    }
                }
                self.finished_sent = true;
                self.set_stream_playing(false);
            }
            Cmd::Seek(secs) => {
                if self.cur.is_none() {
                    return;
                }
                self.flush();
                let cur = self.cur.as_mut().unwrap();
                let actual = cur.seek(secs);
                let key = cur.key;
                self.sh.segs.lock().push_back(Seg { start: self.produced, key, base: actual });
                self.finished_sent = false;
                self.started_sent = key;
            }
            Cmd::Load { key, source, start, gapless } => {
                if !self.ensure_output() {
                    let _ = self.ev.send(Event::Error { key, msg: "Nessun dispositivo audio".into() });
                    return;
                }
                let rate = self.out.as_ref().map(|o| o.rate).unwrap_or(48000);
                if !gapless {
                    self.flush();
                }
                match open_track(key, &source, rate) {
                    Ok((mut t, dur)) => {
                        let base = if start > 0.5 { t.seek(start) } else { 0.0 };
                        if let Some(d) = dur {
                            let _ = self.ev.send(Event::Duration { key, secs: d });
                        }
                        self.sh.segs.lock().push_back(Seg { start: self.produced, key, base });
                        // rimuovi segmenti vecchi già superati
                        {
                            let c = self.sh.consumed.load(Ordering::SeqCst);
                            let mut segs = self.sh.segs.lock();
                            while segs.len() > 1 && segs[1].start <= c {
                                segs.pop_front();
                            }
                        }
                        self.cur = Some(t);
                        self.last_key = key;
                        self.finished_sent = false;
                        if !gapless {
                            self.started_sent = key;
                            let _ = self.ev.send(Event::Started { key });
                        }
                    }
                    Err(e) => {
                        let msg = format!("{e}");
                        log::warn!("apertura brano fallita: {msg}");
                        self.cur = None;
                        let _ = self.ev.send(Event::Error { key, msg });
                    }
                }
            }
        }
    }

    fn run(mut self) {
        boost_thread(ThreadKind::Decoder);
        loop {
            // 1) comandi
            let busy = self.cur.is_some() || !self.pending.is_empty();
            let wait = if busy { Duration::from_millis(0) } else { Duration::from_millis(100) };
            match self.rx.recv_timeout(wait) {
                Ok(cmd) => {
                    self.handle(cmd);
                    while let Ok(c) = self.rx.try_recv() {
                        self.handle(c);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if self.quit {
                return;
            }

            self.check_default_device();
            if self.sh.device_lost.load(Ordering::SeqCst) {
                self.ensure_output();
            }

            // 2) stato play/pausa dello stream (fermo = niente CPU)
            let paused = self.sh.paused.load(Ordering::SeqCst);
            let faded = f32_load(&self.sh.cur_gain) <= 0.0001;
            if paused && faded {
                self.set_stream_playing(false);
            } else if !paused && (self.cur.is_some() || !self.pending.is_empty()) {
                if self.out.is_none() {
                    self.ensure_output();
                }
                self.sh.hold.store(false, Ordering::SeqCst);
                self.set_stream_playing(true);
            }

            // 3) sposta pending → ring
            self.drain_pending();

            // 4) decodifica se c'è spazio
            let vacant = self.prod.as_ref().map(|p| p.vacant_len()).unwrap_or(0);
            let mut did_work = false;
            if self.cur.is_some() && self.pending.len() < 8192 && vacant > 0 {
                let r = self.cur.as_mut().unwrap().step(&mut self.pending);
                did_work = true;
                let added = self.pending.len() as u64;
                let _ = added;
                match r {
                    Step::Data => {}
                    Step::Eof => {
                        let key = self.cur.as_ref().unwrap().key;
                        self.cur = None;
                        let _ = self.ev.send(Event::NearEnd { key });
                    }
                    Step::Err(msg) => {
                        let key = self.cur.as_ref().unwrap().key;
                        self.cur = None;
                        if msg != "annullato" {
                            let _ = self.ev.send(Event::Error { key, msg });
                        }
                    }
                }
            }

            // 5) cambio brano udibile (gapless) e fine coda
            if let Some((key, _)) = position_of(&self.sh) {
                if key != self.started_sent {
                    self.started_sent = key;
                    let _ = self.ev.send(Event::Started { key });
                }
            }
            // senza lock: la callback non deve mai trovare il ring occupato (= silenzio)
            let ring_empty = self.sh.consumed.load(Ordering::SeqCst) >= self.produced;
            if self.cur.is_none() && self.pending.is_empty() && ring_empty && !self.finished_sent {
                self.finished_sent = true;
                let _ = self.ev.send(Event::Finished { key: self.last_key });
            }

            if !did_work {
                // niente da fare subito: attendi un po' (il ring è pieno o siamo in pausa)
                if self.cur.is_some() || !self.pending.is_empty() {
                    match self.rx.recv_timeout(Duration::from_millis(15)) {
                        Ok(cmd) => self.handle(cmd),
                        Err(RecvTimeoutError::Disconnected) => return,
                        Err(_) => {}
                    }
                }
            }
        }
    }

    fn drain_pending(&mut self) {
        let Some(prod) = self.prod.as_mut() else { return };
        let vac = prod.vacant_len() & !1;
        let n = vac.min(self.pending.len());
        if n == 0 {
            return;
        }
        self.tmp.clear();
        self.tmp.extend(self.pending.drain(..n));
        let pk = self.tmp.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        self.sh.in_peak.fetch_max(pk.to_bits(), Ordering::Relaxed);
        let pushed = prod.push_slice(&self.tmp);
        self.produced += (pushed / 2) as u64;
        if pushed < self.tmp.len() {
            // non dovrebbe succedere: rimetti in testa
            for v in self.tmp[pushed..].iter().rev() {
                self.pending.push_front(*v);
            }
        }
    }
}

/// Picchi normalizzati (0..1) per la forma d'onda, calcolati da un file audio completo.
pub fn compute_peaks(data: Vec<u8>, bins: usize) -> Option<Vec<f32>> {
    let mss = MediaSourceStream::new(Box::new(std::io::Cursor::new(data)), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("m4a");
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .ok()?;
    let mut format = probed.format;
    let tr = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL)?.clone();
    let mut dec = symphonia::default::get_codecs().make(&tr.codec_params, &DecoderOptions::default()).ok()?;
    let mut rms: Vec<f32> = Vec::with_capacity(4096);
    let mut acc = 0.0f32;
    let mut n = 0usize;
    let block = 2048usize;
    let mut sbuf: Option<SampleBuffer<f32>> = None;
    loop {
        let p = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if p.track_id() != tr.id {
            continue;
        }
        let Ok(d) = dec.decode(&p) else { continue };
        let spec = *d.spec();
        let cap = d.capacity();
        if sbuf.as_ref().map(|b| b.capacity() < cap).unwrap_or(true) {
            sbuf = Some(SampleBuffer::<f32>::new(cap as u64, spec));
        }
        let sb = sbuf.as_mut().unwrap();
        sb.copy_interleaved_ref(d);
        let ch = spec.channels.count().max(1);
        for f in sb.samples().chunks_exact(ch) {
            let v = f[0];
            acc += v * v;
            n += 1;
            if n == block {
                rms.push((acc / n as f32).sqrt());
                acc = 0.0;
                n = 0;
            }
        }
    }
    if rms.is_empty() {
        return None;
    }
    let per = (rms.len() as f32 / bins as f32).max(1.0);
    let mut out = Vec::with_capacity(bins);
    for b in 0..bins {
        let a = (b as f32 * per) as usize;
        let e = (((b + 1) as f32 * per) as usize).min(rms.len()).max(a + 1);
        let v = rms[a.min(rms.len() - 1)..e.min(rms.len())].iter().cloned().fold(0.0f32, f32::max);
        out.push(v);
    }
    let max = out.iter().cloned().fold(0.0f32, f32::max).max(1e-6);
    for v in &mut out {
        // compressione leggera: barre più leggibili
        *v = (*v / max).powf(0.7).clamp(0.06, 1.0);
    }
    Some(out)
}
