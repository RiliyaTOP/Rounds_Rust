use web_sys::{AudioContext, AudioContextState, GainNode, OscillatorType};

/// Звуковые эффекты: синтез через Web Audio API, без внешних файлов.
/// Цепочка: осциллятор → огибающий gain → мастер-gain → destination.
pub struct Sound {
    ctx: Option<AudioContext>,
    master: Option<GainNode>,
}

impl Sound {
    pub fn new() -> Self {
        let ctx = match AudioContext::new() {
            Ok(c) => c,
            Err(_) => return Sound { ctx: None, master: None },
        };
        let master = match ctx.create_gain() {
            Ok(g) => g,
            Err(_) => return Sound { ctx: Some(ctx), master: None },
        };
        let _ = master.gain().set_value(0.7);
        let _ = master.connect_with_audio_node(&ctx.destination());
        Sound { ctx: Some(ctx), master: Some(master) }
    }

    /// Браузеры держат AudioContext в состоянии "suspended" до первого
    /// действия пользователя — возобновляем по клику/клавише.
    pub fn resume(&self) {
        if let Some(ctx) = &self.ctx {
            if ctx.state() == AudioContextState::Suspended {
                let _ = ctx.resume();
            }
        }
    }

    #[allow(dead_code)]
    pub fn set_volume(&mut self, v: f32) {
        if let Some(master) = &self.master {
            let _ = master.gain().set_value(v.clamp(0.0, 1.0));
        }
    }

    fn tone(&self, when: f64, start_freq: f32, end_freq: f32, dur: f64, wave: OscillatorType, vol: f32) {
        let (ctx, master) = match (&self.ctx, &self.master) {
            (Some(c), Some(m)) => (c, m),
            _ => return,
        };
        let osc = match ctx.create_oscillator() {
            Ok(o) => o,
            Err(_) => return,
        };
        let gain = match ctx.create_gain() {
            Ok(g) => g,
            Err(_) => return,
        };
        osc.set_type(wave);
        let freq = osc.frequency();
        let _ = freq.set_value_at_time(start_freq, when);
        let _ = freq.linear_ramp_to_value_at_time(end_freq, when + dur);
        let g = gain.gain();
        let _ = g.set_value_at_time(0.0, when);
        let _ = g.linear_ramp_to_value_at_time(vol, when + 0.008);
        let _ = g.linear_ramp_to_value_at_time(0.0, when + dur);
        let _ = osc.connect_with_audio_node(&gain);
        let _ = gain.connect_with_audio_node(master);
        let _ = osc.start_with_when(when);
        let _ = osc.stop_with_when(when + dur + 0.05);
    }

    fn now(&self) -> f64 {
        self.ctx.as_ref().map(|c| c.current_time()).unwrap_or(0.0)
    }

    pub fn shoot(&self) {
        let t = self.now();
        self.tone(t, 750.0, 220.0, 0.07, OscillatorType::Square, 0.12);
    }

    pub fn hit(&self) {
        let t = self.now();
        self.tone(t, 320.0, 140.0, 0.06, OscillatorType::Square, 0.16);
    }

    pub fn death(&self) {
        let t = self.now();
        self.tone(t, 420.0, 60.0, 0.4, OscillatorType::Sawtooth, 0.22);
        self.tone(t + 0.05, 300.0, 45.0, 0.45, OscillatorType::Square, 0.15);
    }

    pub fn explode(&self) {
        let t = self.now();
        self.tone(t, 150.0, 28.0, 0.5, OscillatorType::Sawtooth, 0.3);
        self.tone(t, 90.0, 22.0, 0.55, OscillatorType::Square, 0.22);
    }

    pub fn shield(&self) {
        let t = self.now();
        self.tone(t, 880.0, 1400.0, 0.12, OscillatorType::Sine, 0.2);
    }

    pub fn dash(&self) {
        let t = self.now();
        self.tone(t, 280.0, 900.0, 0.14, OscillatorType::Sine, 0.14);
    }

    pub fn pick(&self) {
        let t = self.now();
        self.tone(t, 620.0, 980.0, 0.09, OscillatorType::Square, 0.15);
    }

    pub fn round_start(&self) {
        let t = self.now();
        let notes = [392.0, 523.25, 659.25];
        for (i, f) in notes.iter().enumerate() {
            self.tone(t + i as f64 * 0.09, *f, *f, 0.12, OscillatorType::Square, 0.16);
        }
    }

    pub fn round_win(&self) {
        let t = self.now();
        let notes = [523.25, 659.25, 783.99, 1046.5];
        for (i, f) in notes.iter().enumerate() {
            self.tone(t + i as f64 * 0.1, *f, *f, 0.14, OscillatorType::Square, 0.18);
        }
    }

    pub fn match_end(&self) {
        let t = self.now();
        let notes = [659.25, 523.25, 392.0, 261.6];
        for (i, f) in notes.iter().enumerate() {
            self.tone(t + i as f64 * 0.14, *f, *f, 0.2, OscillatorType::Triangle, 0.2);
        }
    }
}