//! Rounds 3D — нативный клиент: GPU-рендер (macroquad) + встроенный WebSocket.
//! Управляет окном, экранами (меню/лобби/бой/итог), 3D-сценой и HUD.
//! Сетевой слой и оффлайн-сервер — в `net`, звук — в `sfx`.

// В release-сборке под Windows не показывать консольное окно.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod net;
mod shop;
mod sfx;

use macroquad::prelude::*;
use rounds_common::*;

use net::{Net, NetStatus};
use shop::Profile;
use sfx::Sfx;

/// Шрифт с кириллицей (встраивается в бинарник).
const FONT: &[u8] = include_bytes!("../fonts/AdwaitaSans-Regular.ttf");

// ============================ ЦВЕТА ============================

fn rgb(c: [u8; 3]) -> Color {
    Color::new(c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0)
}
fn rgba(c: [u8; 3], a: f32) -> Color {
    Color::new(c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, a)
}
fn shade(c: [u8; 3], k: f32) -> [u8; 3] {
    [
        (c[0] as f32 * k).min(255.0) as u8,
        (c[1] as f32 * k).min(255.0) as u8,
        (c[2] as f32 * k).min(255.0) as u8,
    ]
}

const BG: [u8; 3] = [10, 12, 22];
const PANEL: [u8; 3] = [22, 26, 44];
const PANEL2: [u8; 3] = [32, 38, 62];
const NEON: [u8; 3] = [90, 200, 250];
const NEON2: [u8; 3] = [120, 220, 255];
const ACCENT: [u8; 3] = [255, 138, 101];

// ============================ НАСТРОЙКА ОКНА ============================

fn window_conf() -> Conf {
    Conf {
        window_title: "Rounds 3D".to_owned(),
        window_width: 1280,
        window_height: 720,
        window_resizable: true,
        high_dpi: false,
        ..Default::default()
    }
}

// ============================ СОСТОЯНИЕ ============================

#[derive(PartialEq, Clone, Copy)]
enum Screen {
    Menu,
    Shop,
    Lobby,
    Game,
    Over,
}

/// Игрок для отрисовки (интерполированный).
struct RPlayer {
    x: f32,
    z: f32,
    /// Высота над полом (прыжок).
    y: f32,
    angle: f32,
    hp: f32,
    color: [u8; 3],
    dead: bool,
    shield: u8,
    name: String,
    me: bool,
    flash: bool,
}

/// Пуля для отрисовки.
struct RBullet {
    x: f32,
    z: f32,
    r: f32,
    kind: u8,
    color: [u8; 3],
}

/// Частица для «сока».
struct Particle {
    x: f32,
    y: f32,
    z: f32,
    vx: f32,
    vy: f32,
    vz: f32,
    life: f32,
    max: f32,
    size: f32,
    color: [u8; 3],
}

struct App {
    font: Font,
    sfx: Sfx,
    net: Option<Net>,
    id: u32,
    screen: Screen,
    phase: String,
    status: String,
    connecting: bool,

    // данные лобби
    lobby_players: Vec<PubPlayer>,
    mode: String,
    bot_diff: u8,
    bot_fill: bool,
    bot_vote: bool,
    votes: [u32; 4],
    my_vote: i8,

    // поля меню
    name: String,
    addr: String,
    focus_name: bool,
    focus_addr: bool,

    // состояние матча
    /// (время получения, снапшот) — последние ~12
    snaps: Vec<(f64, StateMsg)>,
    card_offers: Vec<CardOffer>,
    over_text: String,

    // эффекты
    particles: Vec<Particle>,
    shake: f32,
    toasts: Vec<(String, f64)>,

    // ввод/время
    last_time: f64,
    send_acc: f32,

    // магазин/профиль
    profile: Profile,

    // вид от первого лица
    fps: bool,
    yaw: f32,
    pitch: f32,
    last_mouse: (f32, f32),
    /// Состояние захвата курсора (чтобы не дёргать каждый кадр).
    grabbed: bool,
    /// Аккумулятор частиц следа.
    trail_acc: f32,

    // тестовый режим (ROUNDS_TEST=1): автоматическая последовательность
    test_mode: bool,
    test_t: f64,
    test_play_t: f64,
    test_stage: u8,
}

impl App {
    fn new(font: Font, sfx: Sfx) -> App {
        App {
            font,
            sfx,
            net: None,
            id: 0,
            screen: Screen::Menu,
            phase: String::new(),
            status: String::new(),
            connecting: false,
            lobby_players: Vec::new(),
            mode: "ffa2".into(),
            bot_diff: 1,
            bot_fill: true,
            bot_vote: true,
            votes: [0; 4],
            my_vote: -1,
            name: format!("Игрок-{}", rand_suffix()),
            addr: "127.0.0.1:8790".into(),
            focus_name: false,
            focus_addr: false,
            snaps: Vec::new(),
            card_offers: Vec::new(),
            over_text: String::new(),
            particles: Vec::new(),
            shake: 0.0,
            toasts: Vec::new(),
            last_time: get_time(),
            send_acc: 0.0,
            profile: Profile::load(),
            fps: false,
            yaw: 0.0,
            pitch: 0.0,
            last_mouse: (0.0, 0.0),
            grabbed: false,
            trail_acc: 0.0,
            test_mode: std::env::var("ROUNDS_TEST").is_ok(),
            test_t: get_time(),
            test_play_t: 0.0,
            test_stage: 0,
        }
    }

    // ---------- текст ----------

    fn text(&self, s: &str, x: f32, y: f32, size: u16, color: Color) {
        draw_text_ex(
            s,
            x,
            y,
            TextParams {
                font: Some(&self.font),
                font_size: size,
                font_scale: 1.0,
                font_scale_aspect: 1.0,
                color,
                rotation: 0.0,
            },
        );
    }

    fn measure(&self, s: &str, size: u16) -> TextDimensions {
        measure_text(s, Some(&self.font), size, 1.0)
    }

    // ---------- кнопки ----------

    fn button(&self, label: &str, x: f32, y: f32, w: f32, h: f32, base: [u8; 3], active: bool) -> bool {
        let (mx, my) = mouse_position();
        let hover = mx >= x && mx <= x + w && my >= y && my <= y + h;
        let fill = if active {
            rgba(NEON, 0.9)
        } else if hover {
            rgb(shade(base, 1.5))
        } else {
            rgb(base)
        };
        let text_col = if active { rgb([10, 12, 22]) } else { WHITE };
        draw_rectangle(x, y, w, h, fill);
        draw_rectangle_lines(x, y, w, h, 1.5, rgba(NEON2, if active { 1.0 } else { 0.5 }));
        let td = self.measure(label, 18);
        self.text(label, x + (w - td.width) / 2.0, y + h / 2.0 + td.height / 2.0 - td.offset_y, 18, text_col);
        hover && is_mouse_button_pressed(MouseButton::Left)
    }

    // ---------- подключение ----------

    fn start_game(&mut self, offline: bool) {
        let name = if self.name.trim().is_empty() {
            "Игрок".to_string()
        } else {
            self.name.trim().to_string()
        };
        // сброс старого состояния
        self.snaps.clear();
        self.card_offers.clear();
        self.over_text.clear();
        self.particles.clear();
        self.toasts.clear();
        self.phase.clear();
        self.lobby_players.clear();
        self.id = 0;

        let host = if offline {
            self.status = "Запуск локального сервера...".into();
            let port = net::start_local_server();
            format!("127.0.0.1:{}", port)
        } else {
            self.status = "Подключение...".into();
            self.addr.trim().to_string()
        };
        self.net = Some(net::connect(host, name));
        self.connecting = true;
        self.screen = Screen::Menu;
        self.focus_name = false;
        self.focus_addr = false;
    }

    fn to_menu(&mut self) {
        self.net = None;
        self.connecting = false;
        self.snaps.clear();
        self.card_offers.clear();
        self.over_text.clear();
        self.particles.clear();
        self.phase.clear();
        self.lobby_players.clear();
        self.id = 0;
        self.fps = false;
        self.screen = Screen::Menu;
    }

    fn send(&self, msg: ClientMsg) {
        if let Some(n) = &self.net {
            n.send(msg);
        }
    }

    fn toast(&mut self, text: String) {
        self.toasts.push((text, get_time() + 2.6));
    }

    // ---------- тестовый режим ----------

    fn test_tick(&mut self, dt: f32) {
        let t = get_time() - self.test_t;
        if self.phase == "play" {
            self.test_play_t += dt as f64;
        }
        // шаг 1: через 1.5 c запустить оффлайн-матч
        if self.test_stage == 0 && t > 1.5 && self.screen == Screen::Menu && !self.connecting {
            self.test_stage = 1;
            eprintln!("[test] старт оффлайн-матча");
            self.start_game(true);
        }
        // шаг 2: в лобби — запросить старт матча
        if self.test_stage == 1 && self.screen == Screen::Lobby && self.lobby_players.len() >= 2 {
            self.test_stage = 2;
            eprintln!("[test] лобби собрано ({} игроков), запрошен старт", self.lobby_players.len());
            self.send(ClientMsg::Start);
        }
        // шаг 4: после 8 c боя (или конца матча) — выйти в меню
        if self.test_stage >= 3
            && (self.screen == Screen::Game || self.screen == Screen::Over)
            && (self.test_play_t > 8.0 || self.phase == "over")
        {
            self.test_stage = 5;
            eprintln!("[test] выход в меню (Esc)");
            self.to_menu();
        }
    }

    // ---------- обработка сообщений ----------

    fn handle_messages(&mut self) {
        let msgs: Vec<ServerMsg> = match &self.net {
            Some(n) => n.drain(),
            None => Vec::new(),
        };
        for msg in msgs {
            match msg {
                ServerMsg::Joined { id } => {
                    self.id = id;
                    self.connecting = false;
                    self.status = "в лобби".into();
                    // отправляем выбранный цвет из магазина (косметика)
                    self.send(ClientMsg::SetColor { rgb: self.profile.color_rgb() });
                    if std::env::var("ROUNDS_DEBUG").is_ok() {
                        eprintln!("[debug] подключён, id={}", id);
                    }
                }
                ServerMsg::Lobby {
                    players,
                    mode,
                    phase,
                    bot_diff,
                    bot_fill,
                    bot_vote,
                    votes,
                    my_vote,
                    ..
                } => {
                    self.lobby_players = players;
                    self.mode = mode;
                    self.phase = phase.clone();
                    self.bot_diff = bot_diff;
                    self.bot_fill = bot_fill;
                    self.bot_vote = bot_vote;
                    self.votes = votes;
                    self.my_vote = my_vote;
                    self.connecting = false;
                    if phase == "lobby" {
                        self.screen = Screen::Lobby;
                    }
                }
                ServerMsg::State(s) => {
                    let now = get_time();
                    self.snaps.push((now, *s));
                    if self.snaps.len() > 12 {
                        self.snaps.remove(0);
                    }
                    self.handle_state();
                }
                ServerMsg::Cards { offers, .. } => {
                    self.card_offers = offers;
                    self.sfx.pick();
                    if std::env::var("ROUNDS_DEBUG").is_ok() {
                        eprintln!("[debug] получены карты: {} шт.", self.card_offers.len());
                    }
                    if self.test_mode {
                        // тест: сразу берём первую карту
                        eprintln!("[test] выбор первой карты");
                        self.send(ClientMsg::Card { pick: 0 });
                        self.card_offers.clear();
                        self.test_stage = 3;
                    }
                }
                ServerMsg::Picked { name, card, .. } => {
                    self.toast(format!("{} → {}", name, card.name()));
                    self.sfx.pick();
                }
                ServerMsg::Over { winner, win_team, scores, rounds } => {
                    self.sfx.match_end();
                    // монеты за победу в матче
                    let my_team = self
                        .snaps
                        .last()
                        .and_then(|(_, s)| s.players.iter().find(|p| p.id == self.id))
                        .map(|p| p.team);
                    let won = match win_team {
                        Some(t) => my_team == Some(t),
                        None => winner == self.id,
                    };
                    if won {
                        let n = shop::coins_match(self.bot_diff);
                        self.profile.add_coins(n);
                        self.toast(format!("+{} монет за матч!", n));
                    }
                    let text = if let Some(t) = win_team {
                        let team_name = if t == 0 { "Синие победили!" } else { "Оранжевые победили!" };
                        format!(
                            "{}  Счёт {}:{}  Раундов: {}",
                            team_name,
                            scores[0],
                            scores.get(1).copied().unwrap_or(0),
                            rounds
                        )
                    } else {
                        let name = self
                            .snaps
                            .last()
                            .and_then(|(_, s)| s.players.iter().find(|p| p.id == winner))
                            .map(|p| p.name.clone())
                            .unwrap_or_else(|| "—".into());
                        format!("Победил {}!  Раундов: {}", name, rounds)
                    };
                    self.over_text = text;
                    self.screen = Screen::Over;
                }
                ServerMsg::Err { text } => {
                    self.status = text.clone();
                    self.toast(text);
                }
            }
        }
    }

    fn handle_state(&mut self) {
        // фаза + переключение экрана
        let (phase, events, players) = {
            let s = &mut self.snaps.last_mut().unwrap().1;
            (s.phase.clone(), std::mem::take(&mut s.events), s.players.clone())
        };
        let dbg = std::env::var("ROUNDS_DEBUG").is_ok();
        if dbg && phase != self.phase {
            eprintln!("[debug] фаза: {} → {} (раунд {}, игроков {})", self.phase, phase, {
                self.snaps.last().map(|(_, s)| s.round).unwrap_or(0)
            }, players.len());
        }
        self.phase = phase.clone();
        match phase.as_str() {
            "lobby" => self.screen = Screen::Lobby,
            "over" => self.screen = Screen::Over,
            _ => self.screen = Screen::Game,
        }
        if phase != "pick" {
            self.card_offers.clear();
        }

        // события → частицы/звук/тряска
        for ev in events {
            let color = players
                .iter()
                .find(|p| p.id == ev.owner)
                .map(|p| p.color)
                .unwrap_or([255, 255, 255]);
            match ev.e.as_str() {
                "hit" => {
                    self.burst(ev.x, 1.0, ev.z, 6, [255, 230, 150], 3.0, 0.25);
                    self.sfx.hit();
                }
                "death" => {
                    self.burst(ev.x, 1.0, ev.z, 22, color, 5.0, 0.6);
                    self.shake = 0.5;
                    self.sfx.death();
                }
                "explode" => {
                    self.burst(ev.x, 1.0, ev.z, 20, [255, 150, 60], 6.0, 0.5);
                    self.shake = 0.8;
                    self.sfx.explode();
                }
                "shield" => {
                    self.ring(ev.x, ev.z, 12, [120, 220, 255]);
                    self.sfx.shield();
                }
                "dash" => {
                    self.burst(ev.x, 0.6, ev.z, 8, color, 3.0, 0.3);
                    self.sfx.dash();
                }
                "spawn" => {
                    self.ring(ev.x, ev.z, 10, [255, 255, 255]);
                }
                "shoot" => {
                    self.sfx.shoot();
                }
                "start" => {
                    self.sfx.round_start();
                }
                "roundwin" => {
                    self.sfx.round_win();
                    // монеты за выигранный раунд (больше — за более сложных ботов)
                    if ev.owner == self.id {
                        let n = shop::coins_round(self.bot_diff);
                        self.profile.add_coins(n);
                        self.toast(format!("+{} монет!", n));
                    }
                }
                _ => {}
            }
        }
    }

    // ---------- частицы ----------

    fn burst(&mut self, x: f32, y: f32, z: f32, n: i32, color: [u8; 3], speed: f32, life: f32) {
        for i in 0..n {
            let a = i as f32 * 2.399 + (x + z) as f32;
            let sp = speed * (0.4 + ((i * 37) as f32 % 10.0) / 10.0);
            self.particles.push(Particle {
                x,
                y,
                z,
                vx: a.cos() * sp,
                vy: 2.0 + ((i * 53) as f32 % 40.0) / 10.0,
                vz: a.sin() * sp,
                life,
                max: life,
                size: 0.10 + ((i * 29) as f32 % 10.0) / 60.0,
                color,
            });
        }
    }

    fn ring(&mut self, x: f32, z: f32, n: i32, color: [u8; 3]) {
        for i in 0..n {
            let a = i as f32 / n as f32 * std::f32::consts::PI * 2.0;
            self.particles.push(Particle {
                x: x + a.cos() * 0.4,
                y: 0.8,
                z: z + a.sin() * 0.4,
                vx: a.cos() * 3.0,
                vy: 1.5,
                vz: a.sin() * 3.0,
                life: 0.4,
                max: 0.4,
                size: 0.12,
                color,
            });
        }
    }

    fn update_particles(&mut self, dt: f32) {
        for p in self.particles.iter_mut() {
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            p.z += p.vz * dt;
            p.vy -= 6.0 * dt;
            if p.y < 0.05 {
                p.y = 0.05;
                p.vy = 0.0;
            }
            p.life -= dt;
        }
        self.particles.retain(|p| p.life > 0.0);
        if self.particles.len() > 400 {
            self.particles.drain(..self.particles.len() - 400);
        }
    }

    /// Косметический след за игроком (купленный в магазине).
    fn update_trail(&mut self, dt: f32) {
        let item = match shop::TRAILS.get(self.profile.trail) {
            Some(t) if t.size > 0.0 => t,
            _ => return,
        };
        if self.screen != Screen::Game || self.phase != "play" {
            return;
        }
        let me = match self.snaps.last().and_then(|(_, s)| s.players.iter().find(|p| p.id == self.id)) {
            Some(p) => p,
            None => return,
        };
        self.trail_acc += dt;
        while self.trail_acc > 0.06 {
            self.trail_acc -= 0.06;
            let jx = (get_time() * 37.0) as i32;
            let jz = (get_time() * 53.0) as i32;
            self.particles.push(Particle {
                x: me.x + ((jx % 10) as f32 - 5.0) * 0.04,
                y: me.y + 0.25,
                z: me.z + ((jz % 10) as f32 - 5.0) * 0.04,
                vx: 0.0,
                vy: 0.4,
                vz: 0.0,
                life: 0.5,
                max: 0.5,
                size: item.size,
                color: item.rgb,
            });
        }
    }

    // ---------- ввод ----------

    fn poll_input(&mut self, dt: f32) {
        if self.screen != Screen::Game || self.phase != "play" {
            return;
        }
        let (mx, mz, fire, dash, jump, ax, az) = if self.test_mode {
            // скриптованный ввод для автотеста: вперёд → вправо → назад, огонь очередями
            let t = self.test_play_t;
            let (mx, mz) = if t < 2.5 {
                (0.0, -1.0)
            } else if t < 5.0 {
                (1.0, 0.0)
            } else {
                (0.0, 1.0)
            };
            let fire = (t * 1.5) % 1.0 < 0.35;
            let dash = t > 6.0 && t < 6.2;
            (mx, mz, fire, dash, false, 0.0, -5.0)
        } else {
            // движение: в FPS-режиме — относительно взгляда
            let (mx, mz) = if self.fps {
                let mut fw = 0.0f32; // вперёд (W) минус назад (S)
                if is_key_down(KeyCode::W) || is_key_down(KeyCode::Up) {
                    fw += 1.0;
                }
                if is_key_down(KeyCode::S) || is_key_down(KeyCode::Down) {
                    fw -= 1.0;
                }
                let mut sd = 0.0f32; // вправо (D) минус влево (A)
                if is_key_down(KeyCode::D) || is_key_down(KeyCode::Right) {
                    sd += 1.0;
                }
                if is_key_down(KeyCode::A) || is_key_down(KeyCode::Left) {
                    sd -= 1.0;
                }
                let (cy, sy) = (self.yaw.cos(), self.yaw.sin());
                // вперёд = (cos yaw, sin yaw), вправо = (-sin yaw, cos yaw)
                (fw * cy - sd * sy, fw * sy + sd * cy)
            } else {
                let mut mx = 0.0f32;
                let mut mz = 0.0f32;
                if is_key_down(KeyCode::D) || is_key_down(KeyCode::Right) {
                    mx += 1.0;
                }
                if is_key_down(KeyCode::A) || is_key_down(KeyCode::Left) {
                    mx -= 1.0;
                }
                if is_key_down(KeyCode::S) || is_key_down(KeyCode::Down) {
                    mz += 1.0;
                }
                if is_key_down(KeyCode::W) || is_key_down(KeyCode::Up) {
                    mz -= 1.0;
                }
                (mx, mz)
            };
            let fire = is_mouse_button_down(MouseButton::Left);
            let dash = is_key_down(KeyCode::LeftShift);
            let jump = is_key_down(KeyCode::Space);

            // прицел
            let me = self
                .snaps
                .last()
                .and_then(|(_, s)| s.players.iter().find(|p| p.id == self.id));
            let (px, pz) = me.map_or((0.0, 0.0), |p| (p.x, p.z));
            let (ax, az) = if self.fps {
                // в FPS: центр экрана → луч в плоскость прицеливания;
                // если луч уходит вверх — точка на расстоянии вперёд
                let cam = self.fps_cam(me.map(|p| (p.x, p.y, p.z)).unwrap_or((px, 0.0, pz)));
                match cam.unproject_ground(screen_width() / 2.0, screen_height() / 2.0, AIM_Y) {
                    Some(p) => (p[0], p[2]),
                    None => {
                        let (cy, sy, cp) = (self.yaw.cos(), self.yaw.sin(), self.pitch.cos());
                        (px + cy * cp * 12.0, pz + sy * cp * 12.0)
                    }
                }
            } else {
                let cam = self.cam();
                let (mxp, myp) = mouse_position();
                match cam.unproject_ground(mxp, myp, AIM_Y) {
                    Some(p) => (p[0], p[2]),
                    None => (px, pz - 5.0),
                }
            };
            (mx, mz, fire, dash, jump, ax, az)
        };

        self.send_acc += dt;
        let mut guard = 0;
        while self.send_acc >= 1.0 / 30.0 && guard < 4 {
            self.send_acc -= 1.0 / 30.0;
            guard += 1;
            self.send(ClientMsg::Input { mx, mz, ax, az, fire, dash, jump });
        }
    }

    fn cam(&self) -> Cam {
        Cam::new(
            [0.0, 16.0, 20.5],
            [0.0, 0.0, -0.5],
            56.0,
            screen_width() as u32,
            screen_height() as u32,
        )
    }

    /// Камера от первого лица: глаза игрока + направление взгляда (yaw/pitch).
    fn fps_cam(&self, me: (f32, f32, f32)) -> Cam {
        let (px, py, pz) = me;
        let pos = [px, py + EYE_H, pz];
        let cy = self.yaw.cos();
        let sy = self.yaw.sin();
        let cp = self.pitch.cos();
        let sp = self.pitch.sin();
        let target = [pos[0] + cy * cp, pos[1] + sp, pos[2] + sy * cp];
        Cam::new(pos, target, 80.0, screen_width() as u32, screen_height() as u32)
    }

    // ---------- интерполяция ----------

    fn interp(&self, t: f64) -> (Vec<RPlayer>, Vec<RBullet>) {
        if self.snaps.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let mut i = self.snaps.len() - 1;
        while i > 0 && self.snaps[i].0 > t {
            i -= 1;
        }
        let (t0, s0) = &self.snaps[i];
        let (t1, s1) = self.snaps.get(i + 1).map_or((t0, s0), |(a, b)| (a, b));
        let span = (t1 - t0).max(1e-4);
        let alpha = ((t - t0) / span).clamp(0.0, 1.0);

        let rps: Vec<RPlayer> = s1
            .players
            .iter()
            .map(|p| {
                let (x, z, y, angle) = match s0.players.iter().find(|q| q.id == p.id) {
                    Some(q) => (
                        lerp(q.x, p.x, alpha as f32),
                        lerp(q.z, p.z, alpha as f32),
                        lerp(q.y, p.y, alpha as f32),
                        lerp_angle(q.angle, p.angle, alpha as f32),
                    ),
                    None => (p.x, p.z, p.y, p.angle),
                };
                RPlayer {
                    x,
                    z,
                    y,
                    angle,
                    hp: p.hp,
                    color: p.color,
                    dead: p.dead,
                    shield: p.shield,
                    name: p.name.clone(),
                    me: p.id == self.id,
                    flash: p.flash,
                }
            })
            .collect();
        let color_of = |id: u32| -> [u8; 3] {
            s1.players
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.color)
                .unwrap_or([255, 255, 255])
        };
        let rbs: Vec<RBullet> = s1
            .bullets
            .iter()
            .map(|b| RBullet { x: b.x, z: b.z, r: b.r, kind: b.kind, color: color_of(b.owner) })
            .collect();
        (rps, rbs)
    }

    // ---------- главный цикл ----------

    fn update(&mut self) {
        let now = get_time();
        let dt = (now - self.last_time).clamp(0.0, 0.1) as f32;
        self.last_time = now;

        // отладочный лог ввода (ROUNDS_DEBUG): проверяем доставку событий
        if std::env::var("ROUNDS_DEBUG").is_ok() {
            if is_key_pressed(KeyCode::F9) {
                eprintln!("[input] F9 нажат");
            }
            if is_mouse_button_pressed(MouseButton::Left) {
                let (mx, my) = mouse_position();
                eprintln!("[input] ЛКМ нажата на ({:.0},{:.0})", mx, my);
            }
        }

        // переключение вида от первого лица (V)
        if self.screen == Screen::Game && is_key_pressed(KeyCode::V) {
            self.fps = !self.fps;
            if self.fps {
                // стартуем с направлением игрока
                self.yaw = self
                    .snaps
                    .last()
                    .and_then(|(_, s)| s.players.iter().find(|p| p.id == self.id))
                    .map_or(0.0, |p| p.angle);
                self.pitch = 0.0;
                self.last_mouse = mouse_position();
            }
        }

        // ESC → в меню
        if is_key_pressed(KeyCode::Escape) && self.screen != Screen::Menu {
            self.to_menu();
            return;
        }

        // обзор мышью в FPS (при захваченном курсоре macroquad копит
        // относительные перемещения — берём дельту каждый кадр)
        if self.fps && self.grabbed {
            let (mx, my) = mouse_position();
            let dx = mx - self.last_mouse.0;
            let dy = my - self.last_mouse.1;
            self.last_mouse = (mx, my);
            let sens = 0.0025;
            self.yaw += dx * sens;
            // ось Y инвертирована: вверх мыши — вверх взгляду
            self.pitch = (self.pitch - dy * sens).clamp(-1.45, 1.45);
            if self.yaw > std::f32::consts::PI * 4.0 || self.yaw < -std::f32::consts::PI * 4.0 {
                // не даём yaw улетать в бесконечность
                self.yaw = self.yaw.rem_euclid(std::f32::consts::PI * 2.0);
            }
        }

        // ввод текста в меню
        if self.screen == Screen::Menu {
            self.menu_text_input();
        }

        self.handle_messages();

        // тестовый режим
        if self.test_mode {
            self.test_tick(dt);
        }

        // обрыв соединения
        if let Some(n) = &self.net {
            if let NetStatus::Down(reason) = n.status() {
                let reason = reason.clone();
                self.net = None;
                self.connecting = false;
                let was = self.screen;
                self.to_menu();
                self.status = if was == Screen::Menu {
                    format!("Ошибка: {}", reason)
                } else {
                    format!("Соединение закрыто: {}", reason)
                };
            }
        }

        // ввод в бою
        self.poll_input(dt);
        self.update_trail(dt);
        self.update_particles(dt);
        self.shake *= (-6.0 * dt).exp();
        if self.shake < 0.01 {
            self.shake = 0.0;
        }
        // тосты
        self.toasts.retain(|(_, t)| *t > now);
    }

    fn menu_text_input(&mut self) {
        let (sw, sh) = (screen_width(), screen_height());
        let (name_r, addr_r) = field_rects(sw, sh);
        let (mx, my) = mouse_position();
        if is_mouse_button_pressed(MouseButton::Left) {
            let in_name = mx >= name_r.0 && mx <= name_r.0 + name_r.2 && my >= name_r.1 && my <= name_r.1 + name_r.3;
            let in_addr = mx >= addr_r.0 && mx <= addr_r.0 + addr_r.2 && my >= addr_r.1 && my <= addr_r.1 + addr_r.3;
            self.focus_name = in_name;
            self.focus_addr = in_addr;
        }
        if let Some(c) = get_char_pressed() {
            if !c.is_control() {
                if self.focus_name {
                    if self.name.chars().count() < 16 {
                        self.name.push(c);
                    }
                } else if self.focus_addr {
                    if self.addr.chars().count() < 40 {
                        self.addr.push(c);
                    }
                }
            }
        }
        if is_key_pressed(KeyCode::Backspace) {
            if self.focus_name {
                self.name.pop();
            } else if self.focus_addr {
                self.addr.pop();
            }
        }
    }

    fn draw(&mut self) {
        let sw = screen_width();
        let sh = screen_height();
        clear_background(rgb(BG));

        // захват курсора: только в FPS-режиме в бою
        let want_grab = self.fps && self.screen == Screen::Game;
        if want_grab != self.grabbed {
            set_cursor_grab(want_grab);
            self.grabbed = want_grab;
            if want_grab {
                self.last_mouse = mouse_position();
            }
        }

        // курсор: скрыть в бою (кроме FPS, где его и так нет)
        let in_game = self.screen == Screen::Game;
        show_mouse(!in_game);

        match self.screen {
            Screen::Menu => self.draw_menu(sw, sh),
            Screen::Shop => self.draw_shop(sw, sh),
            Screen::Lobby => self.draw_lobby(sw, sh),
            Screen::Game => {
                self.draw_scene(sw, sh);
                self.draw_hud(sw, sh);
                if !self.card_offers.is_empty() {
                    self.draw_cardpick(sw, sh);
                }
            }
            Screen::Over => {
                self.draw_scene(sw, sh);
                self.draw_over(sw, sh);
            }
        }
        self.draw_toasts(sw, sh);
    }

    // ---------- 3D-сцена ----------

    fn draw_scene(&mut self, sw: f32, sh: f32) {
        let (rps, rbs) = self.interp(get_time() - INTERP_DELAY);

        let sx = if self.shake > 0.0 {
            ((get_time() * 61.7) as f32 % 2.0 - 1.0) * self.shake * 0.35
        } else {
            0.0
        };
        let sy = if self.shake > 0.0 {
            ((get_time() * 47.3) as f32 % 2.0 - 1.0) * self.shake * 0.25
        } else {
            0.0
        };

        // камера: обзорная или от первого лица
        let (cam_pos, cam_target) = if self.fps {
            let me = rps.iter().find(|p| p.me);
            let (px, py, pz) = me.map_or((0.0, 0.0, 8.0), |p| (p.x, p.y, p.z));
            let cy = self.yaw.cos();
            let syw = self.yaw.sin();
            let cp = self.pitch.cos();
            let sp = self.pitch.sin();
            let pos = vec3(px + sx, py + EYE_H + sy, pz);
            let tgt = vec3(pos.x + cy * cp, pos.y + sp, pos.z + syw * cp);
            (pos, tgt)
        } else {
            (vec3(0.0 + sx, 16.0 + sy, 20.5), vec3(0.0, 0.0, -0.5))
        };

        set_camera(&Camera3D {
            position: cam_pos,
            target: cam_target,
            up: vec3(0.0, 1.0, 0.0),
            fovy: if self.fps { 80.0_f32 } else { 56.0_f32 }.to_radians(),
            ..Default::default()
        });

        // ---- пол ----
        draw_cube(vec3(0.0, -0.05, 0.0), vec3(42.0, 0.1, 26.0), None, rgb([24, 28, 44]));
        // сетка
        let grid = rgb([34, 40, 62]);
        let mut gx = -ARENA_HW + 3.0;
        while gx < ARENA_HW {
            draw_line_3d(vec3(gx, 0.01, -ARENA_HD), vec3(gx, 0.01, ARENA_HD), grid);
            gx += 3.0;
        }
        let mut gz = -ARENA_HD + 3.0;
        while gz < ARENA_HD {
            draw_line_3d(vec3(-ARENA_HW, 0.01, gz), vec3(ARENA_HW, 0.01, gz), grid);
            gz += 3.0;
        }

        // ---- стены ----
        let wall = [40, 48, 74];
        let t = 0.6;
        // север/юг
        draw_cube(vec3(0.0, WALL_H / 2.0, -ARENA_HD - t / 2.0), vec3(2.0 * (ARENA_HW + t), WALL_H, t), None, rgb(shade(wall, 0.95)));
        draw_cube(vec3(0.0, WALL_H / 2.0, ARENA_HD + t / 2.0), vec3(2.0 * (ARENA_HW + t), WALL_H, t), None, rgb(shade(wall, 0.95)));
        // запад/восток
        draw_cube(vec3(-ARENA_HW - t / 2.0, WALL_H / 2.0, 0.0), vec3(t, WALL_H, 2.0 * ARENA_HD), None, rgb(shade(wall, 0.72)));
        draw_cube(vec3(ARENA_HW + t / 2.0, WALL_H / 2.0, 0.0), vec3(t, WALL_H, 2.0 * ARENA_HD), None, rgb(shade(wall, 0.72)));
        // неоновая кромка сверху
        let neon = [90, 200, 250];
        let ey = WALL_H;
        draw_cube(vec3(0.0, ey + 0.06, -ARENA_HD - t / 2.0), vec3(2.0 * (ARENA_HW + t), 0.12, t), None, rgb(neon));
        draw_cube(vec3(0.0, ey + 0.06, ARENA_HD + t / 2.0), vec3(2.0 * (ARENA_HW + t), 0.12, t), None, rgb(neon));
        draw_cube(vec3(-ARENA_HW - t / 2.0, ey + 0.06, 0.0), vec3(t, 0.12, 2.0 * ARENA_HD), None, rgb(neon));
        draw_cube(vec3(ARENA_HW + t / 2.0, ey + 0.06, 0.0), vec3(t, 0.12, 2.0 * ARENA_HD), None, rgb(neon));

        // ---- препятствия ----
        for (ox, oz, hx, hz, h) in OBSTACLES {
            let col = if h > 2.0 { [70, 62, 110] } else { [56, 74, 96] };
            draw_cube(vec3(ox, h / 2.0, oz), vec3(hx * 2.0, h, hz * 2.0), None, rgb(col));
            // неоновая полоса сверху
            draw_cube(vec3(ox, h + 0.03, oz), vec3(hx * 2.0, 0.06, hz * 2.0), None, rgb([120, 220, 255]));
        }

        // ---- игроки ----
        for p in &rps {
            if p.dead {
                continue;
            }
            // в FPS-режиме своё тело не рисуем (камера внутри)
            if self.fps && p.me {
                continue;
            }
            let col = if p.flash { [255, 255, 255] } else { p.color };
            let py = p.y;
            // тело
            draw_cube(vec3(p.x, 0.675 + py, p.z), vec3(0.84, 1.35, 0.84), None, rgb(shade(col, 0.9)));
            // голова
            draw_cube(vec3(p.x, 1.6 + py, p.z), vec3(0.52, 0.5, 0.52), None, rgb(shade(col, 1.15)));
            // ствол (смещён в сторону прицела)
            let ca = p.angle.cos();
            let sa = p.angle.sin();
            let gx = p.x + ca * 0.75;
            let gz = p.z + sa * 0.75;
            draw_cube(vec3(gx, 1.0 + py, gz), vec3(0.22, 0.18, 0.22), None, rgb([30, 32, 40]));
            // направление (тонкая линия-ствол)
            draw_line_3d(vec3(p.x, 1.0 + py, p.z), vec3(p.x + ca * 1.1, 1.0 + py, p.z + sa * 1.1), rgb([60, 64, 80]));
            // щит
            if p.shield > 0 {
                draw_sphere(vec3(p.x, 0.9 + py, p.z), 1.05, None, rgba([120, 220, 255], 0.22));
            }
        }

        // ---- пули ----
        for b in &rbs {
            let core: [u8; 3] = match b.kind {
                1 => [255, 150, 60],
                2 => [255, 70, 70],
                _ => b.color,
            };
            // свечение
            draw_sphere(vec3(b.x, 1.0, b.z), b.r * 2.2, None, rgba(shade(core, 0.6), 0.35));
            // ядро
            draw_sphere(vec3(b.x, 1.0, b.z), b.r, None, rgb(shade(core, 1.3)));
            // центр
            draw_sphere(vec3(b.x, 1.0, b.z), b.r * 0.45, None, WHITE);
        }

        // ---- частицы ----
        for pt in &self.particles {
            let a = (pt.life / pt.max).clamp(0.0, 1.0);
            let r = (pt.size * a).max(0.02);
            draw_sphere(vec3(pt.x, pt.y, pt.z), r, None, rgba(pt.color, a));
        }

        // ---- подписи над игроками (2D поверх) ----
        set_default_camera();
        let cam = if self.fps {
            let me = rps.iter().find(|p| p.me);
            self.fps_cam(me.map_or((0.0, 0.0, 8.0), |p| (p.x, p.y, p.z)))
        } else {
            self.cam()
        };
        let mut labels: Vec<(f32, &RPlayer, f32, f32)> = Vec::new();
        for p in &rps {
            if p.dead || (self.fps && p.me) {
                continue;
            }
            if let Some((px, py, z)) = cam.project([p.x, 2.35 + p.y, p.z]) {
                labels.push((z, p, px, py));
            }
        }
        // дальние — первыми
        labels.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        for (_, p, px, py) in labels {
            // полоса HP
            let w = 40.0;
            let h = 5.0;
            draw_rectangle(px - w / 2.0, py - 10.0, w, h, rgba([0, 0, 0], 0.55));
            let frac = (p.hp / HP_MAX).clamp(0.0, 1.0);
            let col = if frac > 0.55 {
                [126, 231, 135]
            } else if frac > 0.3 {
                [255, 215, 95]
            } else {
                [255, 95, 95]
            };
            draw_rectangle(px - w / 2.0, py - 10.0, w * frac, h, rgb(col));
            // щит
            if p.shield > 0 {
                draw_rectangle(px - w / 2.0, py - 15.0, 6.0 * p.shield as f32, 3.0, rgb([120, 220, 255]));
            }
            // имя
            let prefix = if p.me { "▶ " } else { "" };
            let name = format!("{}{}", prefix, p.name);
            let ncol = if p.me { WHITE } else { rgb(p.color) };
            let td = self.measure(&name, 13);
            // тень
            self.text(&name, px - td.width / 2.0 + 1.0, py - 18.0 + 1.0, 13, rgba([0, 0, 0], 0.85));
            self.text(&name, px - td.width / 2.0, py - 18.0, 13, ncol);
        }

        // прицел: у мыши (обзор) или по центру экрана (FPS)
        if self.screen == Screen::Game && self.phase == "play" {
            let (cx, cy) = if self.fps {
                (sw / 2.0, sh / 2.0)
            } else {
                mouse_position()
            };
            let c = rgba([255, 255, 255], 0.9);
            draw_line(cx - 9.0, cy, cx - 3.0, cy, 1.5, c);
            draw_line(cx + 3.0, cy, cx + 9.0, cy, 1.5, c);
            draw_line(cx, cy - 9.0, cx, cy - 3.0, 1.5, c);
            draw_line(cx, cy + 3.0, cx, cy + 9.0, 1.5, c);
            draw_circle(cx, cy, 1.5, c);

            // оружие от первого лица (2D-оверлей)
            if self.fps {
                let bob = (get_time() * 2.2).sin() * 4.0;
                let gx = sw * 0.60;
                let gy = sh * 0.66 + bob as f32;
                // ствол
                draw_rectangle(gx, gy, sw * 0.16, 30.0, rgb([35, 38, 50]));
                draw_rectangle(gx, gy, sw * 0.16, 5.0, rgb([90, 200, 250]));
                // рукоять
                draw_rectangle(gx + sw * 0.055, gy + 26.0, 40.0, sh * 0.12, rgb([28, 30, 40]));
                // «рука»
                draw_rectangle(gx + sw * 0.05, gy + 34.0, 52.0, sh * 0.14, rgb([52, 58, 76]));
            }
        }
    }

    // ---------- HUD ----------

    fn draw_hud(&mut self, sw: f32, sh: f32) {
        let last = match self.snaps.last() {
            Some((_, s)) => s,
            None => return,
        };
        // баннер + подзаголовок
        if !last.banner.is_empty() {
            let td = self.measure(&last.banner, 40);
            self.text(&last.banner, sw / 2.0 - td.width / 2.0, 50.0, 40, rgb(NEON2));
        }
        if !last.sub.is_empty() {
            let td = self.measure(&last.sub, 20);
            self.text(&last.sub, sw / 2.0 - td.width / 2.0, 95.0, 20, GRAY);
        }
        // инфо о раунде (справа вверху)
        let tgt = if last.target == u32::MAX { "∞".to_string() } else { last.target.to_string() };
        let ri = format!("Раунд {} · до {} побед", last.round, tgt);
        let td = self.measure(&ri, 18);
        self.text(&ri, sw - td.width - 20.0, 20.0, 18, GRAY);

        // счёт матча (слева вверху)
        let mut y = 20.0;
        if last.players.iter().any(|p| p.team == 1) {
            // командный
            let blue = last.scores.first().copied().unwrap_or(0);
            let orange = last.scores.get(1).copied().unwrap_or(0);
            let s = format!("Синие {} : {} Оранжевые", blue, orange);
            self.text(&s, 20.0, y, 20, rgb(NEON2));
        } else {
            let mut sorted: Vec<&SnapPlayer> = last.players.iter().collect();
            sorted.sort_by_key(|p| p.id);
            for p in sorted {
                let wins = last.scores.get(p.id as usize - 1).copied().unwrap_or(0);
                let s = format!("{} {}", p.name, wins);
                let col = if p.id == self.id { WHITE } else { rgb(p.color) };
                self.text(&s, 20.0, y, 16, col);
                y += 22.0;
            }
        }

        // свой игрок: HP/щит/карты (слева внизу)
        if let Some(me) = last.players.iter().find(|p| p.id == self.id) {
            let bx = 20.0;
            let by = sh - 70.0;
            // число HP
            self.text(&format!("{}", me.hp.ceil() as i32), bx, by - 8.0, 28, WHITE);
            // полоса HP
            let bw = 220.0;
            let bh = 16.0;
            draw_rectangle(bx, by, bw, bh, rgba([0, 0, 0], 0.5));
            let frac = (me.hp / HP_MAX).clamp(0.0, 1.0);
            let hcol = if frac > 0.55 {
                [126, 231, 135]
            } else if frac > 0.3 {
                [255, 215, 95]
            } else {
                [255, 95, 95]
            };
            draw_rectangle(bx, by, bw * frac, bh, rgb(hcol));
            draw_rectangle_lines(bx, by, bw, bh, 1.0, rgba(NEON2, 0.5));
            // щит
            if me.shield > 0 {
                let pips = "⬡".repeat(me.shield as usize);
                self.text(&pips, bx + bw + 12.0, by + 14.0, 20, rgb([120, 220, 255]));
            }
            // чипы карт
            let mut ids: Vec<CardId> = Vec::new();
            for c in &me.cards {
                if !ids.contains(c) {
                    ids.push(*c);
                }
            }
            let mut cx = bx;
            let cy = by + 26.0;
            for c in ids {
                let n = me.cards.iter().filter(|x| **x == c).count();
                let label = if n > 1 { format!("{} ×{}", c.name(), n) } else { c.name().to_string() };
                let td = self.measure(&label, 13);
                let w = td.width + 16.0;
                draw_rectangle(cx, cy, w, 22.0, rgb(PANEL2));
                draw_rectangle_lines(cx, cy, w, 22.0, 1.0, rgba(NEON2, 0.5));
                self.text(&label, cx + 8.0, cy + 16.0, 13, WHITE);
                cx += w + 6.0;
            }
        }
    }

    // ---------- выбор карт ----------

    fn draw_cardpick(&mut self, sw: f32, sh: f32) {
        // затемнение
        draw_rectangle(0.0, 0.0, sw, sh, rgba([0, 0, 0], 0.6));
        let title = "ВЫБОР КАРТЫ";
        let td = self.measure(title, 34);
        self.text(title, sw / 2.0 - td.width / 2.0, sh * 0.22, 34, rgb(NEON2));

        let n = self.card_offers.len();
        let cw = 260.0;
        let ch = 200.0;
        let gap = 24.0;
        let total = n as f32 * cw + (n.saturating_sub(1)) as f32 * gap;
        let x0 = sw / 2.0 - total / 2.0;
        let y0 = sh * 0.34;
        let mut pick: Option<usize> = None;
        for (i, off) in self.card_offers.iter().enumerate() {
            let x = x0 + i as f32 * (cw + gap);
            let (mx, my) = mouse_position();
            let hover = mx >= x && mx <= x + cw && my >= y0 && my <= y0 + ch;
            draw_rectangle(x, y0, cw, ch, rgb(if hover { PANEL2 } else { PANEL }));
            draw_rectangle_lines(x, y0, cw, ch, 2.0, rgba(NEON2, if hover { 1.0 } else { 0.5 }));
            // название
            let nd = self.measure(&off.name, 20);
            self.text(&off.name, x + cw / 2.0 - nd.width / 2.0, y0 + 40.0, 20, rgb(NEON));
            // описание (перенос по словам)
            self.wrap_text(&off.desc, x + 16.0, y0 + 70.0, cw - 32.0, 15, GRAY);
            if hover && is_mouse_button_pressed(MouseButton::Left) {
                pick = Some(i);
            }
        }
        if let Some(i) = pick {
            self.send(ClientMsg::Card { pick: i });
            self.card_offers.clear();
            self.sfx.pick();
        }
    }

    fn wrap_text(&self, s: &str, x: f32, y: f32, max_w: f32, size: u16, color: Color) {
        let mut line = String::new();
        let mut cy = y;
        for word in s.split_inclusive(' ') {
            let test = format!("{}{}", line, word);
            let td = self.measure(test.trim_end(), size);
            if td.width > max_w && !line.is_empty() {
                self.text(line.trim_end(), x, cy, size, color);
                cy += size as f32 * 1.3;
                line = word.to_string();
            } else {
                line = test;
            }
        }
        if !line.is_empty() {
            self.text(line.trim_end(), x, cy, size, color);
        }
    }

    // ---------- итог ----------

    fn draw_over(&mut self, sw: f32, sh: f32) {
        draw_rectangle(0.0, 0.0, sw, sh, rgba([0, 0, 0], 0.7));
        let title = "МАТЧ ОКОНЧЕН";
        let td = self.measure(title, 44);
        self.text(title, sw / 2.0 - td.width / 2.0, sh * 0.3, 44, rgb(NEON2));
        if !self.over_text.is_empty() {
            let td = self.measure(&self.over_text, 24);
            self.text(&self.over_text, sw / 2.0 - td.width / 2.0, sh * 0.3 + 60.0, 24, WHITE);
        }
        // кнопки
        let bw = 220.0;
        let bh = 48.0;
        let by = sh * 0.55;
        if self.button("Реванш", sw / 2.0 - bw - 12.0, by, bw, bh, PANEL2, false) {
            self.send(ClientMsg::Restart);
        }
        if self.button("В меню", sw / 2.0 + 12.0, by, bw, bh, PANEL2, false) {
            self.to_menu();
        }
    }

    // ---------- меню ----------

    fn draw_menu(&mut self, sw: f32, sh: f32) {
        // заголовок
        let title = "ROUNDS 3D";
        let td = self.measure(title, 64);
        self.text(title, sw / 2.0 - td.width / 2.0, sh * 0.22, 64, rgb(NEON2));
        let subtitle = "арена · карты · дуэли";
        let sd = self.measure(subtitle, 20);
        self.text(subtitle, sw / 2.0 - sd.width / 2.0, sh * 0.22 + 70.0, 20, GRAY);

        // имя
        let (name_r, addr_r) = field_rects(sw, sh);
        let (name, addr) = (self.name.clone(), self.addr.clone());
        self.field("Имя", &name, name_r, self.focus_name);
        self.field("Сервер", &addr, addr_r, self.focus_addr);

        // кнопки
        let bw = 300.0;
        let bh = 52.0;
        let by = addr_r.1 + addr_r.3 + 30.0;
        if self.button("Играть с ботами (оффлайн)", sw / 2.0 - bw / 2.0, by, bw, bh, PANEL2, false) {
            self.start_game(true);
        }
        if self.button("Подключиться (онлайн)", sw / 2.0 - bw / 2.0, by + 64.0, bw, bh, PANEL, false) {
            self.start_game(false);
        }
        if self.button("Магазин", sw / 2.0 - bw / 2.0, by + 128.0, bw, bh, PANEL, false) {
            self.screen = Screen::Shop;
        }

        // баланс монет
        let coins = format!("🪙 {}", self.profile.coins);
        let td = self.measure(&coins, 20);
        self.text(&coins, sw - td.width - 20.0, 16.0, 20, rgb([255, 213, 79]));

        // статус
        if !self.status.is_empty() {
            let td = self.measure(&self.status, 16);
            self.text(&self.status, sw / 2.0 - td.width / 2.0, by + 196.0, 16, rgb(ACCENT));
        }
        if self.connecting {
            let td = self.measure("Подключение...", 18);
            self.text("Подключение...", sw / 2.0 - td.width / 2.0, sh * 0.85, 18, rgb(NEON));
        }
    }

    fn field(&mut self, label: &str, value: &str, r: (f32, f32, f32, f32), focused: bool) {
        let (x, y, w, h) = r;
        // подпись слева
        let td = self.measure(label, 16);
        self.text(label, x - td.width - 12.0, y + h / 2.0 + td.height / 2.0 - td.offset_y, 16, GRAY);
        // поле
        draw_rectangle(x, y, w, h, rgb(PANEL));
        draw_rectangle_lines(x, y, w, h, if focused { 2.0 } else { 1.0 }, rgba(NEON2, if focused { 1.0 } else { 0.4 }));
        let shown = if focused {
            format!("{}|", value)
        } else {
            value.to_string()
        };
        self.text(&shown, x + 12.0, y + h / 2.0 + 6.0, 18, WHITE);
    }

    // ---------- магазин ----------

    fn draw_shop(&mut self, sw: f32, sh: f32) {
        // панель
        let pw = 860.0;
        let ph = 620.0;
        let px = sw / 2.0 - pw / 2.0;
        let py = sh / 2.0 - ph / 2.0;
        draw_rectangle(px, py, pw, ph, rgb(PANEL));
        draw_rectangle_lines(px, py, pw, ph, 2.0, rgba(NEON2, 0.6));

        let title = "МАГАЗИН";
        let td = self.measure(title, 32);
        self.text(title, sw / 2.0 - td.width / 2.0, py + 18.0, 32, rgb(NEON2));

        // баланс
        let coins = format!("🪙 {} монет", self.profile.coins);
        let td = self.measure(&coins, 20);
        self.text(&coins, sw / 2.0 - td.width / 2.0, py + 58.0, 20, rgb([255, 213, 79]));

        let mut lx = px + 30.0;
        let mut ly = py + 96.0;

        // --- цвета ---
        self.text("Цвета (косметика):", lx, ly, 18, GRAY);
        ly += 28.0;
        let cell = 92.0;
        let mut cx = lx;
        for (i, item) in shop::COLORS.iter().enumerate() {
            let owned = self.profile.owns_color(i);
            let selected = self.profile.color == i;
            let afford = self.profile.coins >= item.price;
            // плитка цвета
            let base = if owned { item.rgb } else { shade(item.rgb, 0.35) };
            draw_rectangle(cx, ly, cell - 20.0, 46.0, rgb(base));
            draw_rectangle_lines(
                cx,
                ly,
                cell - 20.0,
                46.0,
                if selected { 2.5 } else { 1.0 },
                if selected { rgb([255, 255, 255]) } else { rgba(NEON2, 0.4) },
            );
            // подпись: цена или отметка
            let label = if owned {
                if selected { "✓".to_string() } else { String::new() }
            } else {
                format!("🪙{}", item.price)
            };
            let lcol = if owned {
                rgb([10, 12, 22])
            } else if afford {
                WHITE
            } else {
                rgb([255, 95, 95])
            };
            let ltd = self.measure(&label, 12);
            self.text(&label, cx + (cell - 20.0 - ltd.width) / 2.0, ly + 30.0, 12, lcol);

            if is_mouse_button_pressed(MouseButton::Left) {
                let (mx, my) = mouse_position();
                if mx >= cx && mx <= cx + cell - 20.0 && my >= ly && my <= ly + 46.0 {
                    if owned {
                        // выбрать
                        self.profile.color = i;
                        self.profile.save();
                        self.send(ClientMsg::SetColor { rgb: item.rgb });
                    } else if afford {
                        // купить
                        self.profile.coins -= item.price;
                        self.profile.owned_colors.push(i);
                        self.profile.color = i;
                        self.profile.save();
                        self.send(ClientMsg::SetColor { rgb: item.rgb });
                        self.toast(format!("Куплено: {}!", item.name));
                        self.sfx.pick();
                    } else {
                        self.toast("Не хватает монет".to_string());
                    }
                }
            }
            cx += cell;
            if cx + cell > px + pw - 20.0 {
                cx = lx;
                ly += 54.0;
            }
        }
        ly += 62.0;

        // --- следы ---
        self.text("Следы:", lx, ly, 18, GRAY);
        ly += 28.0;
        for (i, item) in shop::TRAILS.iter().enumerate() {
            let owned = self.profile.owns_trail(i);
            let selected = self.profile.trail == i;
            let afford = self.profile.coins >= item.price;
            let bw = 190.0;
            let bh = 40.0;
            let label = if selected {
                format!("{} ✓", item.name)
            } else if owned {
                item.name.to_string()
            } else {
                format!("{} 🪙{}", item.name, item.price)
            };
            let base = if selected {
                PANEL2
            } else {
                PANEL
            };
            if self.button(&label, lx, ly, bw, bh, base, selected) {
                if owned {
                    self.profile.trail = i;
                    self.profile.save();
                } else if afford {
                    self.profile.coins -= item.price;
                    self.profile.owned_trails.push(i);
                    self.profile.trail = i;
                    self.profile.save();
                    self.toast(format!("Куплено: {}!", item.name));
                    self.sfx.pick();
                } else {
                    self.toast("Не хватает монет".to_string());
                }
            }
            // превью цвета следа
            if item.size > 0.0 {
                draw_circle(lx + bw + 16.0, ly + bh / 2.0, 6.0, rgb(item.rgb));
            }
            lx += bw + 44.0;
            if lx + bw > px + pw - 20.0 {
                lx = px + 30.0;
                ly += bh + 8.0;
            }
        }

        // --- превью выбранного стиля ---
        {
            let pvx = px + 30.0;
            let pvy = py + ph - 210.0;
            let pvw = 420.0;
            let pvh = 120.0;
            draw_rectangle(pvx, pvy, pvw, pvh, rgb(BG));
            draw_rectangle_lines(pvx, pvy, pvw, pvh, 1.0, rgba(NEON2, 0.4));
            self.text("Превью стиля:", pvx + 12.0, pvy + 24.0, 16, GRAY);

            let color_item = &shop::COLORS[self.profile.color.min(shop::COLORS.len() - 1)];
            let trail = shop::TRAILS.get(self.profile.trail.min(shop::TRAILS.len() - 1));

            // фигурка игрока в выбранном цвете
            let figx = pvx + pvw - 110.0;
            let figy = pvy + pvh - 26.0;
            // тень
            draw_ellipse(figx, figy + 4.0, 26.0, 7.0, 0.0, rgba([0, 0, 0], 0.4));
            // тело + голова
            draw_rectangle(figx - 13.0, figy - 40.0, 26.0, 40.0, rgb(shade(color_item.rgb, 0.9)));
            draw_rectangle(figx - 9.0, figy - 58.0, 18.0, 18.0, rgb(shade(color_item.rgb, 1.15)));
            // «ствол»
            draw_rectangle(figx + 10.0, figy - 30.0, 16.0, 5.0, rgb([60, 64, 80]));

            // анимированный след позади фигурки
            if let Some(t) = trail {
                if t.size > 0.0 {
                    for i in 0..10 {
                        let ph = get_time() * 2.0 + i as f64 * 0.35;
                        let fx = figx - 30.0 - i as f32 * 14.0;
                        let fy = figy - 20.0 - (ph.sin() * 8.0) as f32;
                        let a = 1.0 - i as f32 / 10.0;
                        draw_circle(fx, fy, t.size * 60.0 * a + 1.5, rgba(t.rgb, a * 0.85));
                    }
                }
            }

            // подписи
            let trail_name = trail.map_or("—", |t| t.name);
            self.text(
                &format!("Цвет: {}", color_item.name),
                pvx + 12.0,
                pvy + 58.0,
                15,
                rgb(color_item.rgb),
            );
            self.text(&format!("След: {}", trail_name), pvx + 12.0, pvy + 82.0, 15, GRAY);
        }

        // подсказка
        self.text(
            "Монеты даются за победы: +8…16 за раунд, +30…70 за матч (больше — за сложных ботов).",
            px + 30.0,
            py + ph - 66.0,
            14,
            GRAY,
        );

        // кнопка «Назад»
        if self.button("← Назад (Esc)", px + 30.0, py + ph - 40.0, 180.0, 32.0, PANEL2, false) {
            self.screen = Screen::Menu;
        }
    }

    // ---------- лобби ----------

    fn draw_lobby(&mut self, sw: f32, sh: f32) {
        // панель
        let pw = 720.0;
        let ph = 560.0;
        let px = sw / 2.0 - pw / 2.0;
        let py = sh / 2.0 - ph / 2.0;
        draw_rectangle(px, py, pw, ph, rgb(PANEL));
        draw_rectangle_lines(px, py, pw, ph, 2.0, rgba(NEON2, 0.6));

        let title = "ЛОББИ";
        let td = self.measure(title, 32);
        self.text(title, sw / 2.0 - td.width / 2.0, py + 40.0, 32, rgb(NEON2));

        let lx = px + 30.0;
        let mut ly = py + 70.0;

        // игроки
        self.text("Игроки:", lx, ly, 18, GRAY);
        ly += 26.0;
        for p in &self.lobby_players {
            let mut s = p.name.clone();
            if p.bot {
                s.push_str(" 🤖");
            }
            if p.you {
                s.push_str(" (ты)");
            }
            let col = if p.you { WHITE } else { LIGHTGRAY };
            self.text(&s, lx + 10.0, ly, 16, col);
            ly += 22.0;
        }
        ly += 4.0;

        // мой стиль (косметика из магазина)
        {
            let color_item = &shop::COLORS[self.profile.color.min(shop::COLORS.len() - 1)];
            let trail_name = shop::TRAILS
                .get(self.profile.trail.min(shop::TRAILS.len() - 1))
                .map_or("—", |t| t.name);
            draw_rectangle(lx, ly, 16.0, 16.0, rgb(color_item.rgb));
            draw_rectangle_lines(lx, ly, 16.0, 16.0, 1.0, rgba(NEON2, 0.6));
            let s = format!("Мой стиль: {} · след: {}", color_item.name, trail_name);
            self.text(&s, lx + 24.0, ly + 13.0, 14, GRAY);
            ly += 24.0;
        }
        ly += 6.0;

        // режим
        self.text("Режим:", lx, ly, 18, GRAY);
        ly += 26.0;
        let modes = ["ffa2", "ffa4", "ffa6", "ffa8", "t2", "t4", "t8"];
        let mw = 78.0;
        let mh = 34.0;
        let mut mx = lx;
        for m in modes {
            if self.button(m, mx, ly, mw, mh, PANEL2, self.mode == m) {
                self.send(ClientMsg::Mode { mode: m.to_string() });
            }
            mx += mw + 6.0;
            if mx + mw > px + pw - 20.0 {
                mx = lx;
                ly += mh + 6.0;
            }
        }
        ly += mh + 16.0;

        // сложность ботов
        self.text("Сложность ботов:", lx, ly, 18, GRAY);
        ly += 26.0;
        let diffs = ["Лёгкие", "Средние", "Сложные"];
        let dw = 110.0;
        let mut dx = lx;
        for (i, d) in diffs.iter().enumerate() {
            if self.button(d, dx, ly, dw, mh, PANEL2, self.bot_diff == i as u8) {
                self.send(ClientMsg::BotDiff { level: i as u8 });
            }
            dx += dw + 6.0;
        }
        ly += mh + 16.0;

        // автозаполнение / голоса ботами
        if self.button(
            if self.bot_fill { "Боты: ВКЛ" } else { "Боты: ВЫКЛ" },
            lx,
            ly,
            150.0,
            mh,
            PANEL2,
            self.bot_fill,
        ) {
            self.send(ClientMsg::BotFill { on: !self.bot_fill });
        }
        if self.button(
            if self.bot_vote { "Голоса ботов: ВКЛ" } else { "Голоса ботов: ВЫКЛ" },
            lx + 160.0,
            ly,
            200.0,
            mh,
            PANEL2,
            self.bot_vote,
        ) {
            self.send(ClientMsg::BotVote { on: !self.bot_vote });
        }
        // вид камеры: обзорный или от первого лица
        if self.button(
            if self.fps { "Вид: от 1-го лица" } else { "Вид: обзор" },
            lx + 370.0,
            ly,
            210.0,
            mh,
            PANEL2,
            self.fps,
        ) {
            self.fps = !self.fps;
            if self.fps {
                self.yaw = 0.0;
                self.pitch = 0.0;
            }
        }
        ly += mh + 20.0;

        // голоса за длину матча
        self.text("Длина матча:", lx, ly, 18, GRAY);
        ly += 26.0;
        let vw = 160.0;
        let mut vx = lx;
        for (i, opt) in VOTE_OPTS.iter().enumerate() {
            let label = format!("{} · {}", opt, self.votes[i]);
            if self.button(&label, vx, ly, vw, mh, PANEL2, self.my_vote == i as i8) {
                self.send(ClientMsg::Vote { pick: i as u8 });
            }
            vx += vw + 6.0;
            if vx + vw > px + pw - 20.0 {
                vx = lx;
                ly += mh + 6.0;
            }
        }

        // кнопки низа
        let can_start = self.lobby_players.len() >= 2;
        let bw = 200.0;
        let bh = 46.0;
        let by = py + ph - bh - 20.0;
        // «Начать» — справа
        if self.button("Начать матч", px + pw - bw - 20.0, by, bw, bh, if can_start { [40, 120, 70] } else { PANEL2 }, false) {
            if can_start {
                self.send(ClientMsg::Start);
            }
        }
        if self.button("В меню", px + 20.0, by, 140.0, bh, PANEL2, false) {
            self.to_menu();
        }
        // подсказка, если не хватает игроков
        if !can_start {
            let hint = "Нужно минимум 2 участника (включи ботов)";
            let td = self.measure(hint, 14);
            self.text(hint, sw / 2.0 - td.width / 2.0, by - 24.0, 14, rgb(ACCENT));
        }
    }

    // ---------- тосты ----------

    fn draw_toasts(&mut self, sw: f32, _sh: f32) {
        let now = get_time();
        let mut y = 60.0;
        for (text, end) in &self.toasts {
            let remain = (*end - now) as f32;
            let a = remain.clamp(0.0, 1.0);
            let td = self.measure(text, 16);
            let w = td.width + 20.0;
            let x = sw - w - 20.0;
            draw_rectangle(x, y, w, 26.0, rgba(PANEL2, 0.8 * a));
            draw_rectangle_lines(x, y, w, 26.0, 1.0, rgba(NEON2, 0.5 * a));
            self.text(text, x + 10.0, y + 18.0, 16, rgba([255, 255, 255], a));
            y += 32.0;
        }
    }
}

// ============================ ХЕЛПЕРЫ ============================

fn rand_suffix() -> u32 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(12345);
    n % 1000
}

/// Прямоугольники полей меню (используются и для ввода, и для отрисовки).
fn field_rects(sw: f32, sh: f32) -> ((f32, f32, f32, f32), (f32, f32, f32, f32)) {
    let fw = 320.0;
    let fh = 38.0;
    let cx = sw / 2.0;
    let nx = cx - fw / 2.0;
    let name_y = sh * 0.40;
    let addr_y = name_y + 64.0;
    ((nx, name_y, fw, fh), (nx, addr_y, fw, fh))
}

// ============================ ВХОД ============================

#[macroquad::main(window_conf)]
async fn main() {
    let font = load_ttf_font_from_bytes(FONT).expect("не удалось загрузить шрифт");
    let sfx = Sfx::load().await;
    let mut app = App::new(font, sfx);
    loop {
        app.update();
        app.draw();
        next_frame().await;
    }
}