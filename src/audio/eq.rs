//! Equalizzatore a 10 bande (filtri biquad peaking, RBJ cookbook) + preset.

pub const BANDS: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
pub const MAX_DB: f32 = 12.0;

pub struct Preset {
    pub name: &'static str,
    pub en: &'static str,
    pub gains: [f32; 10],
}

pub const PRESETS: &[Preset] = &[
    Preset { name: "Normale", en: "Flat", gains: [0.0; 10] },
    Preset { name: "Bassi potenti", en: "Bass boost", gains: [6.5, 5.5, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.5, 1.0] },
    Preset { name: "Rap / Trap", en: "Rap / Trap", gains: [5.5, 5.0, 3.0, 0.5, -1.0, 0.0, 1.5, 2.5, 2.0, 2.0] },
    Preset { name: "Voce", en: "Vocal", gains: [-2.0, -1.5, -0.5, 1.0, 3.0, 3.5, 3.0, 1.5, 0.0, -1.0] },
    Preset { name: "Acustico", en: "Acoustic", gains: [2.0, 1.5, 1.0, 0.5, 1.0, 1.0, 1.5, 2.0, 1.5, 1.0] },
    Preset { name: "Elettronica", en: "Electronic", gains: [4.5, 4.0, 1.5, 0.0, -2.0, 1.5, 0.5, 1.5, 4.0, 4.5] },
    Preset { name: "Rock", en: "Rock", gains: [4.5, 3.5, 2.0, 0.5, -1.0, -0.5, 1.0, 2.5, 3.5, 4.0] },
    Preset { name: "Notte (soft)", en: "Night (soft)", gains: [1.5, 1.0, 0.5, 0.0, 0.0, -0.5, -1.5, -2.5, -3.5, -4.0] },
    Preset { name: "Alti brillanti", en: "Bright treble", gains: [0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 1.5, 3.0, 4.5, 5.5] },
];

#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Biquad {
    fn peaking(fs: f32, f0: f32, q: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 0.01 || f0 >= fs * 0.49 {
            return Self { b0: 1.0, ..Default::default() };
        }
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * f0 / fs;
        let (sn, cs) = w0.sin_cos();
        let alpha = sn / (2.0 * q);
        let a0 = 1.0 + alpha / a;
        Self {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cs) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cs) / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct State {
    z1: f32,
    z2: f32,
}

pub struct Equalizer {
    fs: f32,
    channels: usize,
    filters: Vec<Biquad>,
    /// stati[banda][canale]
    states: Vec<Vec<State>>,
    active: bool,
    /// Pre-gain per evitare clipping quando si alzano le bande.
    pregain: f32,
    gains: [f32; 10],
}

impl Equalizer {
    pub fn new(fs: u32, channels: usize) -> Self {
        let mut e = Self {
            fs: fs as f32,
            channels,
            filters: vec![Biquad { b0: 1.0, ..Default::default() }; BANDS.len()],
            states: vec![vec![State::default(); channels]; BANDS.len()],
            active: false,
            pregain: 1.0,
            gains: [0.0; 10],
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
        let q = 1.1;
        for (i, f) in BANDS.iter().enumerate() {
            self.filters[i] = Biquad::peaking(self.fs, *f, q, gains[i].clamp(-MAX_DB, MAX_DB));
        }
        let max_boost = gains.iter().cloned().fold(0.0f32, f32::max);
        self.pregain = 10f32.powf(-max_boost * 0.75 / 20.0);
    }

    /// Elabora in-place un buffer interleaved.
    pub fn process(&mut self, buf: &mut [f32]) {
        if !self.active {
            return;
        }
        let ch = self.channels;
        for frame in buf.chunks_exact_mut(ch) {
            for (c, s) in frame.iter_mut().enumerate() {
                let mut x = *s * self.pregain;
                for (b, f) in self.filters.iter().enumerate() {
                    let st = &mut self.states[b][c];
                    // Direct Form II transposta
                    let y = f.b0 * x + st.z1;
                    st.z1 = f.b1 * x - f.a1 * y + st.z2;
                    st.z2 = f.b2 * x - f.a2 * y;
                    x = y;
                }
                *s = x;
            }
        }
    }

    pub fn reset(&mut self) {
        for b in &mut self.states {
            for s in b.iter_mut() {
                *s = State::default();
            }
        }
    }
}
