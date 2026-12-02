//! Mix personali dai tuoi ascolti (usati dall'interfaccia TV).

use crate::db::Db;
use crate::model::Track;
use std::collections::HashSet;

/// Generatore pseudo-casuale semplice.
pub struct Rng(pub u64);
impl Rng {
    pub fn new() -> Self {
        let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7);
        Rng(s | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }
}

pub struct MixDef {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub seed: Track,
    pub mine: Vec<Track>,
}

fn first(a: &str) -> String {
    a.split([',', '&']).next().unwrap_or("").trim().to_lowercase()
}

pub fn mix_defs(db: &Db, rng: &mut Rng) -> Vec<MixDef> {
    let played = db.played_with_counts(400);
    let liked = db.liked_tracks().unwrap_or_default();
    let mut by_artist: Vec<(String, String, i64, Track)> = Vec::new();
    for (t, n) in &played {
        if t.is_video || t.artists.is_empty() {
            continue;
        }
        let key = first(&t.artists);
        if key.is_empty() {
            continue;
        }
        match by_artist.iter_mut().find(|x| x.0 == key) {
            Some(x) => x.2 += n,
            None => by_artist.push((key, t.artists.split(',').next().unwrap_or("").trim().to_string(), *n, t.clone())),
        }
    }
    for t in &liked {
        let key = first(&t.artists);
        if let Some(x) = by_artist.iter_mut().find(|x| x.0 == key) {
            x.2 += 2;
        }
    }
    by_artist.sort_by(|a, b| b.2.cmp(&a.2));
    let mut out = Vec::new();
    for (i, (key, name, total, seed)) in by_artist.into_iter().take(3).enumerate() {
        if total < 2 {
            break;
        }
        let mine: Vec<Track> = played.iter().map(|x| &x.0).chain(liked.iter()).filter(|t| first(&t.artists) == key).cloned().collect();
        out.push(MixDef {
            id: format!("a{i}:{}", seed.id),
            title: tf!("Your Mix {}", "Il tuo mix {}", i + 1),
            subtitle: tf!("{name} and similar artists", "{name} e artisti simili"),
            seed,
            mine,
        });
    }
    if liked.len() >= 3 {
        let i = (rng.next() % liked.len() as u64) as usize;
        let seed = liked[i].clone();
        out.push(MixDef {
            id: format!("f:{}", seed.id),
            title: crate::i18n::t("Favorites Mix", "Mix preferiti").to_string(),
            subtitle: crate::i18n::t("Your hearts and songs like them", "I tuoi cuori e brani simili").to_string(),
            seed,
            mine: liked,
        });
    }
    out
}

/// Radio dal brano seme + i tuoi brani mescolati dentro (uno ogni 3).
pub fn blend(seed: &Track, radio: Vec<Track>, mine: &[Track], rng_seed: u64) -> Vec<Track> {
    let mut rng = Rng(rng_seed | 1);
    let mut out: Vec<Track> = vec![seed.clone()];
    let mut seen: HashSet<String> = HashSet::from([seed.id.clone()]);
    let mut mine: Vec<Track> = mine.iter().filter(|t| t.id != seed.id).cloned().collect();
    rng.shuffle(&mut mine);
    let mut mi = mine.into_iter();
    let mut k = 0;
    for t in radio {
        if !seen.insert(t.id.clone()) {
            continue;
        }
        out.push(t);
        k += 1;
        if k % 3 == 0 {
            for m in mi.by_ref() {
                if seen.insert(m.id.clone()) {
                    out.push(m);
                    break;
                }
            }
        }
        if out.len() >= 60 {
            break;
        }
    }
    out
}
