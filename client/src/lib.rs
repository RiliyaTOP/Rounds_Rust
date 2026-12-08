//! Rounds 3D — браузерный клиент: WebSocket + программный 3D-рендер + DOM-HUD.

mod audio;
mod render;

use std::cell::RefCell;

use js_sys::Reflect;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::*;

use render::{Particle, RP, RB, Renderer, W, H};
use rounds_common::*;

thread_local! {
    static FRAME_CB: RefCell<Option<&'static Closure<dyn FnMut()>>> = const { RefCell::new(None) };
}

struct App {
    ws: Option<WebSocket>,
    id: u32,
    connected: bool,
    renderer: &'static mut Renderer,
    image_data: ImageData,
    ctx: CanvasRenderingContext2d,
    sound: audio::Sound,
    /// (время получения, снапшот) — последние ~12
    snaps: Vec<(f64, StateMsg)>,
    // ввод
    kw: bool,
    ka: bool,
    ks: bool,
    kd: bool,
    dash_key: bool,
    jump_key: bool,
    fire: bool,
    mouse_x: f32,
    mouse_y: f32,
    mouse_on: bool,
    // время
    last: f64,
    send_acc: f64,
    // эффекты
    particles: Vec<Particle>,
    shake: f32,
    phase: String,
    my_cards: Vec<CardId>,
}

#[wasm_bindgen(start)]
pub fn start_app() {
    // Разрастаем память wasm заранее: чтобы последующие аллокации не «оторвали»
    // JS-представление фреймбуфера (ArrayBuffer view.detach при memory.grow).
    {
        let mut big = vec![0u8; 48 * 1024 * 1024];
        big[0] = 1;
        std::hint::black_box(&big);
        drop(big);
    }

    let window = web_sys::window().expect("нет window");
    let document = window.document().expect("нет document");
    let canvas = document
        .get_element_by_id("canvas")
        .and_then(|e| e.dyn_into::<HtmlCanvasElement>().ok())
        .expect("нет canvas");
    let ctx = canvas
        .get_context("2d")
        .ok()
        .flatten()
        .and_then(|c| c.dyn_into::<CanvasRenderingContext2d>().ok())
        .expect("нет контекста 2d");

    let renderer: &'static mut Renderer = Box::leak(Box::new(Renderer::new()));
    let image_data = ImageData::new_with_u8_clamped_array_and_sh(
        wasm_bindgen::Clamped(&renderer.fb),
        W,
        H,
    )
    .expect("ImageData не создана");

    // имя из localStorage или по умолчанию
    let name = window
        .local_storage()
        .ok()
        .flatten()
        .and_then(|s| s.get_item("rounds_name").ok().flatten())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| format!("Игрок-{}", rand_suffix()));
    if let Some(el) = document.get_element_by_id("pname") {
        if let Ok(inp) = el.dyn_into::<HtmlInputElement>() {
            inp.set_value(&name);
        }
    }

    let app = Box::leak(Box::new(App {
        ws: None,
        id: 0,
        connected: false,
        renderer,
        image_data,
        ctx,
        sound: audio::Sound::new(),
        snaps: Vec::new(),
        kw: false,
        ka: false,
        ks: false,
        kd: false,
        dash_key: false,
        jump_key: false,
        fire: false,
        mouse_x: W as f32 / 2.0,
        mouse_y: H as f32 / 2.0,
        mouse_on: false,
        last: window.performance().map(|p| p.now() / 1000.0).unwrap_or(0.0),
        send_acc: 0.0,
        particles: Vec::new(),
        shake: 0.0,
        phase: String::new(),
        my_cards: Vec::new(),
    }));
    let ap = app as *mut App;

    // ---- WebSocket ----
    let loc = window.location();
    let protocol = loc.protocol().unwrap_or_else(|_| "http:".into());
    let host = loc.host().unwrap_or_else(|_| "localhost:8790".into());
    let secure = protocol == "https:";
    let url = format!("{}://{}/ws", if secure { "wss" } else { "ws" }, host);
    let ws = WebSocket::new(&url).expect("websocket не создан");

    let ap2 = ap;
    let msg_cb = Closure::wrap(Box::new(move |ev: MessageEvent| {
        unsafe {
            let data = js_sys::Reflect::get(&ev, &JsValue::from_str("data"))
                .unwrap_or(JsValue::NULL);
            if let Some(text) = data.as_string() {
                (*ap2).on_message(&text);
            }
        }
    }) as Box<dyn FnMut(MessageEvent)>);
    ws.set_onmessage(Some(msg_cb.as_ref().unchecked_ref()));
    msg_cb.forget();

    let ap3 = ap;
    let open_cb = Closure::wrap(Box::new(move || {
        unsafe {
            let name = (*ap3).player_name();
            (*ap3).connected = true;
            (*ap3).send(ClientMsg::Join { name });
        }
    }) as Box<dyn FnMut()>);
    ws.set_onopen(Some(open_cb.as_ref().unchecked_ref()));
    open_cb.forget();

    let ap4 = ap;
    let close_cb = Closure::wrap(Box::new(move || {
        unsafe {
            (*ap4).connected = false;
            set_status("соединение потеряно — обнови страницу");
        }
    }) as Box<dyn FnMut()>);
    ws.set_onclose(Some(close_cb.as_ref().unchecked_ref()));
    close_cb.forget();

    unsafe {
        (*ap).ws = Some(ws);
    }

    // ---- клавиатура ----
    let ap5 = ap;
    let key_cb = Closure::wrap(Box::new(move |ev: KeyboardEvent| {
        unsafe {
            let down = ev.type_() == "keydown";
            let k = ev.key().to_lowercase();
            let a = &mut *ap5;
            match k.as_str() {
                "w" | "ц" | "arrowup" => a.kw = down,
                "a" | "ф" | "arrowleft" => a.ka = down,
                "s" | "ы" | "arrowdown" => a.ks = down,
                "d" | "в" | "arrowright" => a.kd = down,
                " " => a.jump_key = down,
                "shift" => a.dash_key = down,
                _ => {}
            }
            if matches!(k.as_str(), " " | "arrowup" | "arrowdown" | "arrowleft" | "arrowright") {
                ev.prevent_default();
            }
            a.sound.resume();
        }
    }) as Box<dyn FnMut(KeyboardEvent)>);
    let _ = window.add_event_listener_with_callback("keydown", key_cb.as_ref().unchecked_ref());
    let _ = window.add_event_listener_with_callback("keyup", key_cb.as_ref().unchecked_ref());
    key_cb.forget();

    // ---- мышь ----
    let cv1 = canvas.clone();
    let ap6 = ap;
    let move_cb = Closure::wrap(Box::new(move |ev: MouseEvent| {
        unsafe {
            let a = &mut *ap6;
            let rect = cv1.get_bounding_client_rect();
            a.mouse_x = ((ev.client_x() as f32 - rect.left() as f32) / rect.width() as f32) * W as f32;
            a.mouse_y = ((ev.client_y() as f32 - rect.top() as f32) / rect.height() as f32) * H as f32;
            a.mouse_on = true;
        }
    }) as Box<dyn FnMut(MouseEvent)>);
    let _ = canvas.add_event_listener_with_callback("mousemove", move_cb.as_ref().unchecked_ref());
    move_cb.forget();

    let ap7 = ap;
    let down_cb = Closure::wrap(Box::new(move |ev: MouseEvent| {
        unsafe {
            if ev.button() == 0 {
                (*ap7).fire = true;
            }
            (*ap7).sound.resume();
        }
    }) as Box<dyn FnMut(MouseEvent)>);
    let _ = canvas.add_event_listener_with_callback("mousedown", down_cb.as_ref().unchecked_ref());
    down_cb.forget();

    let ap8 = ap;
    let up_cb = Closure::wrap(Box::new(move |ev: MouseEvent| {
        unsafe {
            if ev.button() == 0 {
                (*ap8).fire = false;
            }
        }
    }) as Box<dyn FnMut(MouseEvent)>);
    let _ = window.add_event_listener_with_callback("mouseup", up_cb.as_ref().unchecked_ref());
    up_cb.forget();

    let ctxmenu_cb = Closure::wrap(Box::new(move |ev: MouseEvent| {
        ev.prevent_default();
    }) as Box<dyn FnMut(MouseEvent)>);
    let _ = canvas.add_event_listener_with_callback("contextmenu", ctxmenu_cb.as_ref().unchecked_ref());
    ctxmenu_cb.forget();

    // ---- кнопки лобби ----
    wire_button(&document, "startbtn", move || unsafe { (*ap).send(ClientMsg::Start) });
    wire_button(&document, "restartbtn", move || unsafe { (*ap).send(ClientMsg::Restart) });
    for i in 0..4 {
        let apc = ap;
        let cb = Closure::wrap(Box::new(move || unsafe {
            (*apc).send(ClientMsg::Vote { pick: i as u8 });
        }) as Box<dyn FnMut()>);
        if let Some(el) = document.get_element_by_id(&format!("vote{}", i)) {
            let _ = el.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref());
            cb.forget();
        }
    }
    // селекты/чекбоксы
    wire_select(&document, "mode", move |v| unsafe {
        (*ap).send(ClientMsg::Mode { mode: v })
    });
    wire_select(&document, "bdiff", move |v| unsafe {
        (*ap).send(ClientMsg::BotDiff { level: v.parse().unwrap_or(1) })
    });
    wire_check(&document, "bfill", move |on| unsafe {
        (*ap).send(ClientMsg::BotFill { on })
    });
    wire_check(&document, "bvote", move |on| unsafe {
        (*ap).send(ClientMsg::BotVote { on })
    });
    // сохранение имени
    let name_cb = Closure::wrap(Box::new(move || {
        if let Some(ws) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
            if let Some(el) = web_sys::window().unwrap().document().unwrap().get_element_by_id("pname") {
                if let Ok(inp) = el.dyn_into::<HtmlInputElement>() {
                    let _ = ws.set_item("rounds_name", &inp.value());
                }
            }
        }
    }) as Box<dyn FnMut()>);
    if let Some(el) = document.get_element_by_id("pname") {
        let _ = el.add_event_listener_with_callback("change", name_cb.as_ref().unchecked_ref());
        name_cb.forget();
    }

    // ---- игровой цикл ----
    let frame_cb = Closure::wrap(Box::new(move || {
        frame(ap);
    }) as Box<dyn FnMut()>);
    let frame_ref: &'static Closure<dyn FnMut()> = Box::leak(Box::new(frame_cb));
    FRAME_CB.with(|c| *c.borrow_mut() = Some(frame_ref));
    let _ = window.request_animation_frame(frame_ref.as_ref().unchecked_ref());
}

fn rand_suffix() -> u32 {
    // псевдослучайный суффикс без зависимостей
    static mut X: u32 = 0;
    unsafe {
        if X == 0 {
            X = 12345;
        }
        X = X.wrapping_mul(1664525).wrapping_add(1013904223);
        (X >> 16) % 1000
    }
}

impl App {
    fn player_name(&self) -> String {
        let document = web_sys::window().unwrap().document().unwrap();
        document
            .get_element_by_id("pname")
            .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
            .map(|i| i.value())
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "Игрок".into())
    }

    fn send(&mut self, msg: ClientMsg) {
        if let Some(ws) = &self.ws {
            if ws.ready_state() == 1 {
                let _ = ws.send_with_str(&serde_json::to_string(&msg).unwrap());
            }
        }
    }

    fn on_message(&mut self, text: &str) {
        let msg: ServerMsg = match serde_json::from_str(text) {
            Ok(m) => m,
            Err(_) => return,
        };
        match msg {
            ServerMsg::Joined { id } => {
                self.id = id;
                set_status("в лобби");
            }
            ServerMsg::Lobby { players, mode, phase, you, bot_diff, bot_fill, bot_vote, votes, my_vote } => {
                self.update_lobby(&players, &mode, &phase, you, bot_diff, bot_fill, bot_vote, &votes, my_vote);
            }
            ServerMsg::State(s) => {
                let now = web_sys::window().unwrap().performance().map(|p| p.now() / 1000.0).unwrap_or(0.0);
                self.snaps.push((now, *s));
                if self.snaps.len() > 12 {
                    self.snaps.remove(0);
                }
                self.handle_state();
            }
            ServerMsg::Cards { offers, .. } => {
                self.show_cards(&offers);
            }
            ServerMsg::Picked { name, card, .. } => {
                toast(&format!("{} → {}", name, card.name()));
                self.sound.pick();
            }
            ServerMsg::Over { winner, win_team, scores, rounds } => {
                self.sound.match_end();
                let text = if let Some(t) = win_team {
                    let team_name = if t == 0 { "Синие победили!" } else { "Оранжевые победили!" };
                    format!("{}  Счёт {}:{}  Раундов: {}", team_name, scores[0], scores.get(1).copied().unwrap_or(0), rounds)
                } else {
                    let name = self
                        .snaps
                        .last()
                        .map(|(_, s)| s.players.iter().find(|p| p.id == winner).map(|p| p.name.clone()))
                        .flatten()
                        .unwrap_or_else(|| "—".into());
                    format!("Победил {}!  Раундов: {}", name, rounds)
                };
                set_over_text(&text);
                show("over", true);
            }
            ServerMsg::Err { text } => {
                set_status(&text);
            }
        }
    }

    // ---------- лобби ----------

    #[allow(clippy::too_many_arguments)]
    fn update_lobby(
        &mut self,
        players: &[PubPlayer],
        mode: &str,
        phase: &str,
        _you: u32,
        bot_diff: u8,
        bot_fill: bool,
        bot_vote: bool,
        votes: &[u32; 4],
        my_vote: i8,
    ) {
        let document = web_sys::window().unwrap().document().unwrap();
        // список игроков
        if let Some(el) = document.get_element_by_id("plist") {
            let mut html = String::new();
            for p in players {
                let me = if p.you { " class=\"me\"" } else { "" };
                let bot = if p.bot { " 🤖" } else { "" };
                let you = if p.you { " (ты)" } else { "" };
                html.push_str(&format!("<li{}>{}{}{}</li>", me, escape(&p.name), bot, you));
            }
            el.set_inner_html(&html);
        }
        // режим/настройки
        set_select("mode", mode);
        set_select("bdiff", &bot_diff.to_string());
        set_check("bfill", bot_fill);
        set_check("bvote", bot_vote);
        // голоса
        for i in 0..4 {
            if let Some(el) = document.get_element_by_id(&format!("vote{}", i)) {
                let cnt = votes[i];
                let label = VOTE_OPTS[i];
                el.set_text_content(Some(&format!("{} · {}", label, cnt)));
                let _ = el.dyn_into::<HtmlElement>().map(|e| {
                    if my_vote == i as i8 {
                        let _ = e.class_list().add_1("active");
                    } else {
                        let _ = e.class_list().remove_1("active");
                    }
                });
            }
        }
        // старт
        if let Some(el) = document.get_element_by_id("startbtn") {
            let ok = players.len() >= 2 && phase == "lobby";
            let _ = el.dyn_into::<HtmlButtonElement>().map(|b| b.set_disabled(!ok));
        }
        // видимость: в лобби — меню, иначе игра
        let in_lobby = phase == "lobby" || phase.is_empty();
        show("menu", in_lobby);
        show("hud", !in_lobby);
        if in_lobby {
            show("over", false);
            show("cardpick", false);
        }
    }

    // ---------- состояние матча ----------

    fn handle_state(&mut self) {
        let (phase, events, players) = {
            let s = &mut self.snaps.last_mut().unwrap().1;
            (s.phase.clone(), std::mem::take(&mut s.events), s.players.clone())
        };
        // смена фазы → музыка/оверлеи
        if phase != self.phase {
            self.phase = phase.clone();
            let window = web_sys::window().unwrap();
            let init = CustomEventInit::new();
            init.set_detail(&JsValue::from_str(&phase));
            if let Ok(ev) = CustomEvent::new_with_event_init_dict("phasechange", &init) {
                let _ = window.dispatch_event(&ev);
            }
            // видимость панелей по фазе
            let in_lobby = phase == "lobby";
            show("menu", in_lobby);
            show("hud", !in_lobby);
            if in_lobby {
                show("over", false);
                show("cardpick", false);
            }
            if phase != "over" {
                show("over", false);
            }
            if phase != "pick" {
                show("cardpick", false);
            }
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
                    self.sound.hit();
                }
                "death" => {
                    self.burst(ev.x, 1.0, ev.z, 22, color, 5.0, 0.6);
                    self.shake = 0.5;
                    self.sound.death();
                }
                "explode" => {
                    self.burst(ev.x, 1.0, ev.z, 20, [255, 150, 60], 6.0, 0.5);
                    self.shake = 0.8;
                    self.sound.explode();
                }
                "shield" => {
                    self.ring(ev.x, ev.z, 12, [120, 220, 255]);
                    self.sound.shield();
                }
                "dash" => {
                    self.burst(ev.x, 0.6, ev.z, 8, color, 3.0, 0.3);
                    self.sound.dash();
                }
                "spawn" => {
                    self.ring(ev.x, ev.z, 10, [255, 255, 255]);
                }
                "shoot" => {
                    self.sound.shoot();
                }
                "start" => {
                    self.sound.round_start();
                }
                "roundwin" => {
                    self.sound.round_win();
                }
                _ => {}
            }
        }

        self.update_hud(&players);
    }

    fn update_hud(&mut self, players: &[SnapPlayer]) {
        let document = web_sys::window().unwrap().document().unwrap();
        // баннер
        let (_, s) = self.snaps.last().unwrap();
        if let Some(el) = document.get_element_by_id("banner") {
            el.set_text_content(Some(&s.banner));
            show("banner", !s.banner.is_empty());
        }
        if let Some(el) = document.get_element_by_id("sub") {
            el.set_text_content(Some(&s.sub));
        }
        if let Some(el) = document.get_element_by_id("roundinfo") {
            let tgt = if s.target == u32::MAX { "∞" } else { &s.target.to_string() };
            el.set_text_content(Some(&format!("Раунд {} · до {} побед", s.round, tgt)));
        }
        // свой игрок
        let me = players.iter().find(|p| p.id == self.id);
        if let Some(me) = me {
            self.my_cards = me.cards.clone();
            if let Some(el) = document.get_element_by_id("hpnum") {
                el.set_text_content(Some(&format!("{}", me.hp.ceil() as i32)));
            }
            if let Some(el) = document.get_element_by_id("hpbar") {
                let frac = (me.hp / HP_MAX * 100.0).clamp(0.0, 100.0);
                if let Ok(e) = el.dyn_into::<HtmlElement>() {
                    let _ = e.style().set_property("width", &format!("{}%", frac));
                }
            }
            if let Some(el) = document.get_element_by_id("shieldpips") {
                el.set_text_content(Some(&"⬡".repeat(me.shield as usize)));
            }
            // чипы карт
            if let Some(el) = document.get_element_by_id("chips") {
                let mut html = String::new();
                let mut ids: Vec<CardId> = Vec::new();
                for c in &me.cards {
                    if !ids.contains(c) {
                        ids.push(*c);
                    }
                }
                for c in ids {
                    let n = me.cards.iter().filter(|x| **x == c).count();
                    let suf = if n > 1 { format!(" ×{}", n) } else { String::new() };
                    html.push_str(&format!("<span class=\"chip\">{}{}</span>", c.name(), suf));
                }
                el.set_inner_html(&html);
            }
        }
        // счёт матча
        if let Some(el) = document.get_element_by_id("scores") {
            let mut html = String::new();
            if players.iter().any(|p| p.team == 1) {
                // командный
                let blue: u32 = s.scores.first().copied().unwrap_or(0);
                let orange: u32 = s.scores.get(1).copied().unwrap_or(0);
                html.push_str(&format!(
                    "<span class=\"sc blue\">Синие {}</span><span class=\"sep\">:</span><span class=\"sc orange\">{} Оранжевые</span>",
                    blue, orange
                ));
            } else {
                let mut sorted: Vec<&SnapPlayer> = players.iter().collect();
                sorted.sort_by_key(|p| p.id);
                for p in sorted {
                    let wins = s.scores.get(p.id as usize - 1).copied().unwrap_or(0);
                    let cls = if p.id == self.id { "sc me" } else { "sc" };
                    let style = format!("color: rgb({}, {}, {})", p.color[0], p.color[1], p.color[2]);
                    html.push_str(&format!("<span class=\"{}\" style=\"{}\">{} {}</span>", cls, style, escape(&p.name), wins));
                }
            }
            el.set_inner_html(&html);
        }
    }

    // ---------- выбор карт ----------

    fn show_cards(&mut self, offers: &[CardOffer]) {
        let document = web_sys::window().unwrap().document().unwrap();
        let opts = match document.get_element_by_id("cardopts") {
            Some(e) => e,
            None => return,
        };
        opts.set_inner_html("");
        for (i, off) in offers.iter().enumerate() {
            let b = match document.create_element("button") {
                Ok(b) => b,
                Err(_) => continue,
            };
            let _ = b.set_class_name("cardbtn");
            b.set_text_content(Some(&format!("{}\n{}", off.name, off.desc)));
            let ap = self as *mut App;
            let cb = Closure::wrap(Box::new(move || unsafe {
                (*ap).send(ClientMsg::Card { pick: i });
                show("cardpick", false);
            }) as Box<dyn FnMut()>);
            let _ = b.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref());
            cb.forget();
            let _ = opts.append_child(&b);
        }
        show("cardpick", true);
        self.sound.pick();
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

    // ---------- ввод и кадр ----------

    fn poll_input(&mut self, dt: f32) {
        // геймпад (JS-шим пишет window.__gp)
        let mut gp_mx = 0.0f32;
        let mut gp_mz = 0.0f32;
        let mut gp_rx: Option<f32> = None;
        let mut gp_ry: Option<f32> = None;
        let mut gp_fire = false;
        let mut gp_dash = false;
        if let Ok(gp) = js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("__gp")) {
            if gp.is_object() && !gp.is_null() {
                let get = |k: &str| Reflect::get(&gp, &JsValue::from_str(k)).ok()
                    .and_then(|v| v.as_f64())
                    .map(|v| v as f32);
                gp_mx = get("mx").unwrap_or(0.0);
                gp_mz = get("mz").unwrap_or(0.0);
                if let Some(v) = get("rx") {
                    if v.abs() > 0.25 {
                        gp_rx = Some(v);
                    }
                }
                if let Some(v) = get("ry") {
                    if v.abs() > 0.25 {
                        gp_ry = Some(v);
                    }
                }
                gp_fire = Reflect::get(&gp, &JsValue::from_str("fire")).map(|v| v.as_bool().unwrap_or(false)).unwrap_or(false);
                gp_dash = Reflect::get(&gp, &JsValue::from_str("dash")).map(|v| v.as_bool().unwrap_or(false)).unwrap_or(false);
            }
        }

        let mut mx = (if self.kd { 1.0 } else { 0.0 }) - (if self.ka { 1.0 } else { 0.0 });
        let mut mz = (if self.ks { 1.0 } else { 0.0 }) - (if self.kw { 1.0 } else { 0.0 });
        if gp_mx.abs() > 0.2 || gp_mz.abs() > 0.2 {
            mx = gp_mx;
            mz = gp_mz;
        }
        let fire = self.fire || gp_fire;
        let dash = self.dash_key || gp_dash;

        // прицел
        let (_, snap) = match self.snaps.last() {
            Some(x) => x,
            None => return,
        };
        let me = snap.players.iter().find(|p| p.id == self.id);
        let (px, pz) = me.map_or((0.0, 0.0), |p| (p.x, p.z));
        let ax;
        let az;
        if let (Some(rx), Some(ry)) = (gp_rx, gp_ry) {
            ax = px + rx * 12.0;
            az = pz + ry * 12.0;
        } else if self.mouse_on {
            let cam = render::cam();
            match cam.unproject_ground(self.mouse_x, self.mouse_y, AIM_Y) {
                Some(p) => {
                    ax = p[0];
                    az = p[2];
                }
                None => {
                    ax = px;
                    az = pz - 5.0;
                }
            }
        } else {
            ax = px;
            az = pz - 5.0;
        }

        self.send_acc += dt as f64;
        while self.send_acc >= 1.0 / 30.0 {
            self.send_acc -= 1.0 / 30.0;
            self.send(ClientMsg::Input { mx, mz, ax, az, fire, dash, jump: self.jump_key });
        }
    }

    fn interp(&self, t: f64) -> Option<(Vec<RP>, Vec<RB>)> {
        if self.snaps.is_empty() {
            return None;
        }
        // пара снапшотов вокруг t
        let mut i = self.snaps.len() - 1;
        while i > 0 && self.snaps[i].0 > t {
            i -= 1;
        }
        let (t0, s0) = &self.snaps[i];
        let (t1, s1) = self.snaps.get(i + 1).map_or((t0, s0), |(a, b)| (a, b));
        let span = (t1 - t0).max(1e-4);
        let alpha = ((t - t0) / span).clamp(0.0, 1.0);

        let mut rps = Vec::with_capacity(s1.players.len());
        for p in &s1.players {
            let (x, z, y, angle) = match s0.players.iter().find(|q| q.id == p.id) {
                Some(q) => (
                    lerp(q.x, p.x, alpha as f32),
                    lerp(q.z, p.z, alpha as f32),
                    lerp(q.y, p.y, alpha as f32),
                    lerp_angle(q.angle, p.angle, alpha as f32),
                ),
                None => (p.x, p.z, p.y, p.angle),
            };
            rps.push(RP {
                id: p.id,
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
            });
        }
        let color_of = |id: u32| -> [u8; 3] {
            s1.players.iter().find(|p| p.id == id).map(|p| p.color).unwrap_or([255, 255, 255])
        };
        let rbs: Vec<RB> = s1
            .bullets
            .iter()
            .map(|b| RB { x: b.x, z: b.z, r: b.r, kind: b.kind, color: color_of(b.owner) })
            .collect();
        Some((rps, rbs))
    }
}

fn frame(ap: *mut App) {
    let app = unsafe { &mut *ap };
    let window = web_sys::window().unwrap();
    let now = window.performance().map(|p| p.now() / 1000.0).unwrap_or(0.0);
    let dt = (now - app.last).clamp(0.0, 0.1) as f32;
    app.last = now;

    app.poll_input(dt);
    app.update_particles(dt);
    app.shake *= (-6.0 * dt).exp();
    if app.shake < 0.01 {
        app.shake = 0.0;
    }

    let (rps, rbs) = app.interp(now as f64 - INTERP_DELAY).unwrap_or((Vec::new(), Vec::new()));
    let sx = if app.shake > 0.0 { ((now * 61.7) as f32 % 2.0 - 1.0) * app.shake * 0.35 } else { 0.0 };
    let sy = if app.shake > 0.0 { ((now * 47.3) as f32 % 2.0 - 1.0) * app.shake * 0.25 } else { 0.0 };
    app.renderer.draw(&rps, &rbs, &app.particles, sx, sy);
    let _ = app.ctx.put_image_data(&app.image_data, 0.0, 0.0);
    draw_labels(app);

    // следующий кадр
    FRAME_CB.with(|c| {
        if let Some(cb) = *c.borrow() {
            let _ = window.request_animation_frame(cb.as_ref().unchecked_ref());
        }
    });
}

fn draw_labels(app: &mut App) {
    let labels = std::mem::take(&mut app.renderer.labels);
    let ctx = &app.ctx;
    ctx.set_font("bold 11px monospace");
    ctx.set_text_align("center");
    ctx.set_line_width(2.5);
    let mut sorted = labels;
    sorted.sort_by(|a, b| b.depth.partial_cmp(&a.depth).unwrap_or(std::cmp::Ordering::Equal));
    for l in sorted {
        let x = l.sx as f64;
        let y = l.sy as f64;
        // полоса HP
        let w = 34.0;
        let h = 4.0;
        ctx.set_fill_style_str("rgba(0,0,0,0.55)");
        ctx.fill_rect(x - w / 2.0, y - 8.0, w, h);
        let frac = (l.hp / HP_MAX).clamp(0.0, 1.0);
        let col = if frac > 0.55 {
            "#7ee787".to_string()
        } else if frac > 0.3 {
            "#ffd75f".to_string()
        } else {
            "#ff5f5f".to_string()
        };
        ctx.set_fill_style_str(&col);
        ctx.fill_rect(x - w / 2.0, y - 8.0, w * frac as f64, h);
        // щит
        if l.shield > 0 {
            ctx.set_fill_style_str("#78dcff");
            ctx.fill_rect(x - w / 2.0, y - 12.0, 5.0 * l.shield as f64, 3.0);
        }
        // имя
        ctx.set_stroke_style_str("rgba(0,0,0,0.85)");
        let _ = ctx.stroke_text(&l.name, x, y - 12.0);
        let rgb = format!("rgb({}, {}, {})", l.color[0], l.color[1], l.color[2]);
        ctx.set_fill_style_str(if l.me { "#ffffff" } else { &rgb });
        let prefix = if l.me { "▶ " } else { "" };
        let _ = ctx.fill_text(&format!("{}{}", prefix, l.name), x, y - 12.0);
    }
    // прицел
    if app.mouse_on {
        ctx.set_stroke_style_str("rgba(255,255,255,0.9)");
        ctx.set_line_width(1.5);
        let x = app.mouse_x as f64;
        let y = app.mouse_y as f64;
        ctx.begin_path();
        ctx.move_to(x - 7.0, y);
        ctx.line_to(x - 2.0, y);
        ctx.move_to(x + 2.0, y);
        ctx.line_to(x + 7.0, y);
        ctx.move_to(x, y - 7.0);
        ctx.line_to(x, y - 2.0);
        ctx.move_to(x, y + 2.0);
        ctx.line_to(x, y + 7.0);
        ctx.stroke();
    }
}

// ============================ DOM-хелперы ============================

fn show(id: &str, visible: bool) {
    let document = match web_sys::window().and_then(|w| w.document()) {
        Some(d) => d,
        None => return,
    };
    if let Some(el) = document.get_element_by_id(id) {
        if let Ok(e) = el.dyn_into::<HtmlElement>() {
            let _ = if visible {
                e.class_list().remove_1("hidden")
            } else {
                e.class_list().add_1("hidden")
            };
        }
    }
}

fn set_status(text: &str) {
    if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("status")) {
        el.set_text_content(Some(text));
    }
}

fn set_over_text(text: &str) {
    if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("overtext")) {
        el.set_text_content(Some(text));
    }
}

fn set_select(id: &str, value: &str) {
    if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(id)) {
        if let Ok(s) = el.dyn_into::<HtmlSelectElement>() {
            if s.value() != value {
                s.set_value(value);
            }
        }
    }
}

fn set_check(id: &str, on: bool) {
    if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(id)) {
        if let Ok(c) = el.dyn_into::<HtmlInputElement>() {
            c.set_checked(on);
        }
    }
}

fn wire_button(document: &Document, id: &str, f: impl Fn() + 'static) {
    if let Some(el) = document.get_element_by_id(id) {
        let cb = Closure::wrap(Box::new(move || f()) as Box<dyn FnMut()>);
        let _ = el.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref());
        cb.forget();
    }
}

fn wire_select(document: &Document, id: &str, f: impl Fn(String) + 'static) {
    if let Some(el) = document.get_element_by_id(id) {
        if let Ok(s) = el.dyn_into::<HtmlSelectElement>() {
            let s2 = s.clone();
            let cb = Closure::wrap(Box::new(move || {
                f(s2.value());
            }) as Box<dyn FnMut()>);
            let _ = s.add_event_listener_with_callback("change", cb.as_ref().unchecked_ref());
            cb.forget();
        }
    }
}

fn wire_check(document: &Document, id: &str, f: impl Fn(bool) + 'static) {
    if let Some(el) = document.get_element_by_id(id) {
        if let Ok(c) = el.dyn_into::<HtmlInputElement>() {
            let c2 = c.clone();
            let cb = Closure::wrap(Box::new(move || {
                f(c2.checked());
            }) as Box<dyn FnMut()>);
            let _ = c.add_event_listener_with_callback("change", cb.as_ref().unchecked_ref());
            cb.forget();
        }
    }
}

fn toast(text: &str) {
    let document = match web_sys::window().and_then(|w| w.document()) {
        Some(d) => d,
        None => return,
    };
    let box_el = match document.get_element_by_id("toasts") {
        Some(b) => b,
        None => return,
    };
    if let Ok(div) = document.create_element("div") {
        let _ = div.set_class_name("toast");
        div.set_text_content(Some(text));
        if box_el.append_child(&div).is_ok() {
            let window = web_sys::window().unwrap();
            let cb = Closure::once_into_js(move || {
                let _ = div.remove();
            });
            let f = cb.dyn_ref::<js_sys::Function>();
            if let Some(f) = f {
                let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(f, 2600);
            }
        }
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}