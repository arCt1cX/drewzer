//! Equalizzatore a 10 bande (filtri biquad RBJ cookbook) + limitatore + preset.
//! 31 Hz e 16 kHz sono shelf (spingono tutto il sotto / tutto il sopra),
//! le bande in mezzo sono peaking. Calcoli in f64: a 31 Hz i coefficienti
//! in f32 sono troppo imprecisi.

pub const BANDS: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
/// Escursione dei cursori (± dB). Tenere allineato con EqBand in ui/widgets.slint.
pub const MAX_DB: f32 = 15.0;

pub struct Preset {
    pub name: &'static str,
    pub en: &'static str,
    pub gains: [f32; 10],
}

/// L'ordine conta: nel DB si salva l'indice. Nuovi preset solo in fondo.
pub const PRESETS: &[Preset] = &[
    Preset { name: "Normale", en: "Flat", gains: [0.0; 10] },
    // centrati su 60-125 Hz: il "pugno" di cassa e 808, che anche le cuffiette riproducono
    Preset { name: "Bassi potenti", en: "Bass boost", gains: [5.0, 7.0, 6.0, 3.0, 0.5, 0.0, 0.0, 0.0, 0.5, 1.0] },
    Preset { name: "Rap / Trap", en: "Rap / Trap", gains: [6.0, 6.5, 4.0, 0.5, -1.0, 0.0, 1.5, 2.5, 2.0, 2.0] },
    Preset { name: "Voce", en: "Vocal", gains: [-2.0, -1.5, -0.5, 1.0, 3.0, 3.5, 3.0, 1.5, 0.0, -1.0] },
    Preset { name: "Acustico", en: "Acoustic", gains: [2.0, 1.5, 1.0, 0.5, 1.0, 1.0, 1.5, 2.0, 1.5, 1.0] },
    Preset { name: "Elettronica", en: "Electronic", gains: [4.5, 4.0, 1.5, 0.0, -2.0, 1.5, 0.5, 1.5, 4.0, 4.5] },
    Preset { name: "Rock", en: "Rock", gains: [4.5, 3.5, 2.0, 0.5, -1.0, -0.5, 1.0, 2.5, 3.5, 4.0] },
    Preset { name: "Notte (soft)", en: "Night (soft)", gains: [1.5, 1.0, 0.5, 0.0, 0.0, -0.5, -1.5, -2.5, -3.5, -4.0] },
    Preset { name: "Alti brillanti", en: "Bright treble", gains: [0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 1.5, 3.0, 4.5, 5.5] },
    Preset { name: "Bassi estremi", en: "Extreme bass", gains: [9.0, 11.0, 9.0, 4.5, 0.5, -0.5, 0.0, 0.5, 1.0, 1.5] },
];

/// Soglia del limitatore (≈ -0.3 dBFS).
const LIMIT: f64 = 0.966;
/// Rilascio del limitatore (s): abbastanza lento da non "pompare" sulla cassa.
const RELEASE_S: f64 = 0.2;
/// Quanta parte del boost massimo togliere a monte (il resto lo gestisce il limitatore).
/// Prima era 0.75 fisso senza limitatore: i bassi salivano poco e tutto il resto scendeva.
const PREGAIN_SHARE: f32 = 0.35;

#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

#[derive(Clone, Copy)]
enum Kind {
    LowShelf,
    Peak,
    HighShelf,
}

impl Biquad {
    const UNITY: Self = Self { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };

    fn new(kind: Kind, fs: f64, f0: f64, q: f64, gain_db: f64) -> Self {
        if gain_db.abs() < 0.01 {
            return Self::UNITY;
        }
        // shelf alti vicino a Nyquist (es. 16 kHz a 32 kHz): sposta la frequenza in basso
        let f0 = f0.min(fs * 0.42);
        let a = 10f64.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f64::consts::PI * f0 / fs;
        let (sn, cs) = w0.sin_cos();
        let (b0, b1, b2, a0, a1, a2) = match kind {
            Kind::Peak => {
                let alpha = sn / (2.0 * q);
                (1.0 + alpha * a, -2.0 * cs, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cs, 1.0 - alpha / a)
            }
            Kind::LowShelf | Kind::HighShelf => {
                // pendenza S = 1
                let alpha = sn / 2.0 * 2f64.sqrt();
                let k = 2.0 * a.sqrt() * alpha;
                if matches!(kind, Kind::LowShelf) {
                    (
                        a * ((a + 1.0) - (a - 1.0) * cs + k),
                        2.0 * a * ((a - 1.0) - (a + 1.0) * cs),
                        a * ((a + 1.0) - (a - 1.0) * cs - k),
                        (a + 1.0) + (a - 1.0) * cs + k,
                        -2.0 * ((a - 1.0) + (a + 1.0) * cs),
                        (a + 1.0) + (a - 1.0) * cs - k,
                    )
                } else {
                    (
                        a * ((a + 1.0) + (a - 1.0) * cs + k),
                        -2.0 * a * ((a - 1.0) + (a + 1.0) * cs),
                        a * ((a + 1.0) + (a - 1.0) * cs - k),
                        (a + 1.0) - (a - 1.0) * cs + k,
                        2.0 * ((a - 1.0) - (a + 1.0) * cs),
                        (a + 1.0) - (a - 1.0) * cs - k,
                    )
                }
            }
        };
        Self { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }
}

#[derive(Clone, Copy, Default)]
struct State {
    z1: f64,
    z2: f64,
}

pub struct Equalizer {
    fs: f32,
    channels: usize,
    filters: Vec<Biquad>,
    /// stati[banda][canale]
    states: Vec<Vec<State>>,
    active: bool,
    /// Pre-gain parziale (il limitatore evita il clipping).
    pregain: f64,
    gains: [f32; 10],
    /// guadagno attuale del limitatore (1 = non interviene)
    lim: f64,
    lim_release: f64,
}

impl Equalizer {
    pub fn new(fs: u32, channels: usize) -> Self {
        let mut e = Self {
            fs: fs as f32,
            channels,
            filters: vec![Biquad::UNITY; BANDS.len()],
            states: vec![vec![State::default(); channels]; BANDS.len()],
            active: false,
            pregain: 1.0,
            gains: [0.0; 10],
            lim: 1.0,
            lim_release: 1.0 - (-1.0 / (RELEASE_S * fs.max(1) as f64)).exp(),
        };
        e.set_gains(&[0.0; 10]);
        e
    }

    pub fn gains(&self) -> [f32; 10] {
        self.gains
    }

    pub fn set_gains(&mut self, gains: &[f32; 10]) {
        self.gains = *gains;
        self.active = gains.iter().any(|g| g.abs() > 0.01);
        let last = BANDS.len() - 1;
        for (i, f) in BANDS.iter().enumerate() {
            // shelf con l'angolo spostato di ~mezza ottava: a 31 Hz / 16 kHz il boost è già quasi pieno
            let (kind, f0) = match i {
                0 => (Kind::LowShelf, *f as f64 * 1.5),
                i if i == last => (Kind::HighShelf, *f as f64 / 1.5),
                _ => (Kind::Peak, *f as f64),
            };
            let g = gains[i].clamp(-MAX_DB, MAX_DB) as f64;
            self.filters[i] = Biquad::new(kind, self.fs as f64, f0, 1.1, g);
        }
        let max_boost = gains.iter().cloned().fold(0.0f32, f32::max).min(MAX_DB);
        self.pregain = 10f64.powf((-max_boost * PREGAIN_SHARE / 20.0) as f64);
    }

    /// Elabora in-place un buffer interleaved.
    pub fn process(&mut self, buf: &mut [f32]) {
        if !self.active {
            return;
        }
        let ch = self.channels;
        let mut out = [0f64; 8];
        for frame in buf.chunks_exact_mut(ch) {
            let mut peak = 0f64;
            for (c, s) in frame.iter().enumerate() {
                let mut x = *s as f64 * self.pregain;
                for (b, f) in self.filters.iter().enumerate() {
                    let st = &mut self.states[b][c];
                    // Direct Form II transposta
                    let y = f.b0 * x + st.z1;
                    st.z1 = f.b1 * x - f.a1 * y + st.z2;
                    st.z2 = f.b2 * x - f.a2 * y;
                    x = y;
                }
                if c < out.len() {
                    out[c] = x;
                }
                peak = peak.max(x.abs());
            }
            // limitatore: scende subito sul picco, risale piano
            let need = if peak > LIMIT { LIMIT / peak } else { 1.0 };
            if need < self.lim {
                self.lim = need;
            } else {
                self.lim += (need - self.lim) * self.lim_release;
            }
            for (c, s) in frame.iter_mut().enumerate() {
                let x = if c < out.len() { out[c] } else { *s as f64 };
                *s = (x * self.lim) as f32;
            }
        }
    }

    pub fn reset(&mut self) {
        for b in &mut self.states {
            for s in b.iter_mut() {
                *s = State::default();
            }
        }
        self.lim = 1.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// guadagno a regime di un seno a frequenza f (dB)
    fn gain_at(eq: &mut Equalizer, f: f64) -> f64 {
        let fs = 48_000.0;
        let n = 48_000;
        let mut buf: Vec<f32> = (0..n).flat_map(|i| {
            let v = (0.05 * (2.0 * std::f64::consts::PI * f * i as f64 / fs).sin()) as f32;
            [v, v]
        }).collect();
        eq.reset();
        eq.process(&mut buf);
        let tail = &buf[buf.len() / 2..];
        let peak = tail.iter().fold(0f32, |m, v| m.max(v.abs())) as f64;
        20.0 * (peak / 0.05).log10()
    }

    #[test]
    fn bass_really_goes_up() {
        let mut eq = Equalizer::new(48_000, 2);
        eq.set_gains(&PRESETS[1].gains);
        let bass = gain_at(&mut eq, 80.0);
        let mid = gain_at(&mut eq, 1000.0);
        // bassi su davvero, voci quasi intatte (prima: +1 / -5 dB)
        assert!(bass > 4.0, "bassi {bass:.1} dB");
        assert!(mid > -3.0, "medi {mid:.1} dB");
    }

    #[test]
    fn limiter_never_clips() {
        let mut eq = Equalizer::new(48_000, 2);
        eq.set_gains(&[15.0; 10]);
        let mut buf: Vec<f32> = (0..96_000).map(|i| if (i / 2) % 200 < 100 { 0.99 } else { -0.99 }).collect();
        eq.process(&mut buf);
        let peak = buf.iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!(peak <= LIMIT as f32 + 1e-4, "picco {peak}");
    }

    #[test]
    fn shelf_low_lifts_sub() {
        let mut eq = Equalizer::new(44_100, 2);
        let mut g = [0.0; 10];
        g[0] = 10.0;
        eq.set_gains(&g);
        let sub = gain_at(&mut eq, 25.0);
        let mid = gain_at(&mut eq, 1000.0);
        assert!(sub - mid > 7.0, "sub {sub:.1} mid {mid:.1}");
    }
}
