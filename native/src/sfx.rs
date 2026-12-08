//! Процедурные звуковые эффекты: генерируются как WAV в памяти,
//! без внешних файлов. Звук — через macroquad (miniaudio).

use macroquad::audio::{load_sound_from_bytes, play_sound_once, Sound};

const SR: u32 = 44100;

#[derive(Clone, Copy)]
enum Wave {
    Sine,
    Square,
    Saw,
    Triangle,
}

fn wave_sample(w: Wave, ph: f32) -> f32 {
    let t = ph.rem_euclid(1.0);
    match w {
        Wave::Sine => (t * std::f32::consts::TAU).sin(),
        Wave::Square => if t < 0.5 { 1.0 } else { -1.0 },
        Wave::Saw => 2.0 * t - 1.0,
        Wave::Triangle => {
            if t < 0.25 {
                4.0 * t
            } else if t < 0.75 {
                2.0 - 4.0 * t
            } else {
                4.0 * t - 4.0
            }
        }
    }
}

/// Один тон: частота линейно ползёт от f0 к f1, огибающая — атака 8 мс + спад.
fn tone(samples: &mut Vec<i16>, f0: f32, f1: f32, dur: f32, w: Wave, vol: f32) {
    let n = (dur * SR as f32) as usize;
    let attack = (0.008 * SR as f32) as usize;
    let mut ph = 0.0f32;
    for i in 0..n {
        let t = i as f32 / n as f32;
        let f = f0 + (f1 - f0) * t;
        ph += f / SR as f32;
        let env = if i < attack {
            i as f32 / attack as f32
        } else {
            1.0 - (i - attack) as f32 / (n - attack).max(1) as f32
        };
        let s = wave_sample(w, ph) * vol * env;
        samples.push((s.clamp(-1.0, 1.0) * 32767.0) as i16);
    }
}

fn silence(samples: &mut Vec<i16>, dur: f32) {
    let n = (dur * SR as f32) as usize;
    samples.extend(std::iter::repeat(0).take(n));
}

/// Собирает PCM в WAV (mono 16-bit).
fn to_wav(samples: &[i16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    let data_size = (samples.len() * 2) as u32;
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_size).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&SR.to_le_bytes());
    out.extend_from_slice(&(SR * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_size.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// Готовый набор эффектов, загруженный в память.
pub struct Sfx {
    shoot: Sound,
    hit: Sound,
    death: Sound,
    explode: Sound,
    shield: Sound,
    dash: Sound,
    pick: Sound,
    round_start: Sound,
    round_win: Sound,
    match_end: Sound,
}

impl Sfx {
    /// Генерирует и загружает все эффекты (асинхронно, как требует macroquad).
    pub async fn load() -> Sfx {
        let g = Gen::new();

        let shoot = g.tones(&[(750.0, 220.0, 0.07, Wave::Square, 0.12)]);
        let hit = g.tones(&[(320.0, 140.0, 0.06, Wave::Square, 0.16)]);
        let death = g.tones(&[
            (420.0, 60.0, 0.4, Wave::Saw, 0.22),
            (300.0, 45.0, 0.45, Wave::Square, 0.15),
        ]);
        let explode = g.tones(&[
            (150.0, 28.0, 0.5, Wave::Saw, 0.3),
            (90.0, 22.0, 0.55, Wave::Square, 0.22),
        ]);
        let shield = g.tones(&[(880.0, 1400.0, 0.12, Wave::Sine, 0.2)]);
        let dash = g.tones(&[(280.0, 900.0, 0.14, Wave::Sine, 0.14)]);
        let pick = g.tones(&[(620.0, 980.0, 0.09, Wave::Square, 0.15)]);
        let round_start = g.tones(&[
            (392.0, 392.0, 0.12, Wave::Square, 0.16),
            (523.25, 523.25, 0.12, Wave::Square, 0.16),
            (659.25, 659.25, 0.12, Wave::Square, 0.16),
        ]);
        let round_win = g.tones(&[
            (523.25, 523.25, 0.14, Wave::Square, 0.18),
            (659.25, 659.25, 0.14, Wave::Square, 0.18),
            (783.99, 783.99, 0.14, Wave::Square, 0.18),
            (1046.5, 1046.5, 0.14, Wave::Square, 0.18),
        ]);
        let match_end = g.tones(&[
            (659.25, 659.25, 0.2, Wave::Triangle, 0.2),
            (523.25, 523.25, 0.2, Wave::Triangle, 0.2),
            (392.0, 392.0, 0.2, Wave::Triangle, 0.2),
            (261.6, 261.6, 0.2, Wave::Triangle, 0.2),
        ]);

        Sfx {
            shoot: load_sound_from_bytes(&shoot).await.unwrap(),
            hit: load_sound_from_bytes(&hit).await.unwrap(),
            death: load_sound_from_bytes(&death).await.unwrap(),
            explode: load_sound_from_bytes(&explode).await.unwrap(),
            shield: load_sound_from_bytes(&shield).await.unwrap(),
            dash: load_sound_from_bytes(&dash).await.unwrap(),
            pick: load_sound_from_bytes(&pick).await.unwrap(),
            round_start: load_sound_from_bytes(&round_start).await.unwrap(),
            round_win: load_sound_from_bytes(&round_win).await.unwrap(),
            match_end: load_sound_from_bytes(&match_end).await.unwrap(),
        }
    }

    pub fn shoot(&self) {
        play_sound_once(&self.shoot);
    }
    pub fn hit(&self) {
        play_sound_once(&self.hit);
    }
    pub fn death(&self) {
        play_sound_once(&self.death);
    }
    pub fn explode(&self) {
        play_sound_once(&self.explode);
    }
    pub fn shield(&self) {
        play_sound_once(&self.shield);
    }
    pub fn dash(&self) {
        play_sound_once(&self.dash);
    }
    pub fn pick(&self) {
        play_sound_once(&self.pick);
    }
    pub fn round_start(&self) {
        play_sound_once(&self.round_start);
    }
    pub fn round_win(&self) {
        play_sound_once(&self.round_win);
    }
    pub fn match_end(&self) {
        play_sound_once(&self.match_end);
    }
}

/// Промежуточный билдер: склеивает тона (с паузами 50 мс между ними).
struct Gen;

impl Gen {
    fn new() -> Gen {
        Gen
    }

    fn tones(&self, list: &[(f32, f32, f32, Wave, f32)]) -> Vec<u8> {
        let mut samples: Vec<i16> = Vec::new();
        for (i, &(f0, f1, dur, w, vol)) in list.iter().enumerate() {
            if i > 0 {
                silence(&mut samples, 0.05);
            }
            tone(&mut samples, f0, f1, dur, w, vol);
        }
        to_wav(&samples)
    }
}