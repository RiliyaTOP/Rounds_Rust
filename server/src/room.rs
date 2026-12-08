//! Игровая комната Rounds 3D: лобби, авторитарная симуляция 30 Гц, боты, драфт карт.

use std::collections::HashMap;
use tokio::sync::mpsc;
use rounds_common::*;

#[derive(Clone, Copy, Default)]
pub struct Inp {
    pub mx: f32,
    pub mz: f32,
    pub ax: f32,
    pub az: f32,
    pub fire: bool,
    pub dash: bool,
    pub jump: bool,
}

pub struct ClientIn {
    pub id: u32,
    pub name: String,
    /// None — бот.
    pub tx: Option<mpsc::UnboundedSender<String>>,
    pub bot: bool,
    pub vote: i8,
    pub input: Inp,
    /// Выбранный игроком цвет (косметика); None — цвет палитры/команды.
    pub color: Option<[u8; 3]>,
    /// Предложенные карты (фаза выбора) и флаг выбора.
    pub offers: Vec<CardId>,
    pub picked: bool,
}

pub struct Ps {
    pub id: u32,
    pub name: String,
    pub team: u8,
    pub bot: bool,
    pub color: [u8; 3],
    pub x: f32,
    pub z: f32,
    /// Высота над полом и вертикальная скорость (прыжок).
    pub y: f32,
    pub vy: f32,
    pub angle: f32,
    pub hp: f32,
    pub dead: bool,
    pub shield: u8,
    pub slow_t: f32,
    pub flash_t: f32,
    pub cards: Vec<CardId>,
    pub cd: f32,
    pub shots: u32,
    pub dash_cd: f32,
    pub dash_t: f32,
    pub inp: Inp,
    // память бота
    pub bot_strafe: f32,
    pub bot_switch: f32,
    pub bot_err_x: f32,
    pub bot_err_z: f32,
    pub bot_err_t: f32,
}

pub struct Bullet {
    pub x: f32,
    pub z: f32,
    pub vx: f32,
    pub vz: f32,
    pub owner: u32,
    pub r: f32,
    pub dmg: f32,
    pub life: f32,
    /// 0 — обычная, 1 — ракета, 2 — крит.
    pub kind: u8,
    pub rico: u8,
    pub freeze: u8,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Phase {
    Lobby,
    Pick,
    Inter,
    Play,
    Over,
}

impl Phase {
    pub fn as_str(&self) -> &'static str {
        match self {
            Phase::Lobby => "lobby",
            Phase::Pick => "pick",
            Phase::Inter => "inter",
            Phase::Play => "play",
            Phase::Over => "over",
        }
    }
}

pub struct Room {
    pub clients: HashMap<u32, ClientIn>,
    /// Порядокjoin-а (слоты).
    pub order: Vec<u32>,
    next_id: u32,
    bot_ctr: u32,
    pub mode: String,
    pub phase: Phase,
    pub bot_diff: u8,
    pub bot_fill: bool,
    pub bot_vote: bool,
    pub votes: [u32; 4],
    pub ps: HashMap<u32, Ps>,
    pub bullets: Vec<Bullet>,
    events: Vec<SnapEvent>,
    pub tick: u64,
    pub round: u32,
    pub target: u32,
    pub scores: Vec<u32>,
    pub timer: f32,
    /// Победитель прошлого раунда (FFA: id игрока; команды: Some(команда)).
    pub last_winner: Option<u32>,
    pub last_win_team: Option<u8>,
    pub rng: Rng,
}

fn stack(cards: &[CardId], c: CardId) -> u32 {
    cards.iter().filter(|x| **x == c).count() as u32
}

impl Room {
    pub fn new(seed: u64) -> Room {
        Room {
            clients: HashMap::new(),
            order: Vec::new(),
            next_id: 1,
            bot_ctr: 0,
            mode: "ffa2".into(),
            phase: Phase::Lobby,
            bot_diff: 1,
            bot_fill: true,
            bot_vote: true,
            votes: [0; 4],
            ps: HashMap::new(),
            bullets: Vec::new(),
            events: Vec::new(),
            tick: 0,
            round: 0,
            target: 3,
            scores: Vec::new(),
            timer: 0.0,
            last_winner: None,
            last_win_team: None,
            rng: Rng::new(seed),
        }
    }

    fn team_mode(&self) -> bool {
        self.mode.starts_with('t')
    }

    /// Вместимость матча.
    pub fn capacity(&self) -> usize {
        let digits: String = self.mode.chars().skip_while(|c| !c.is_ascii_digit()).collect();
        let n: usize = digits.parse().unwrap_or(2);
        if self.team_mode() { n * 2 } else { n.clamp(2, 8) }
    }

    // ============================ ЛОББИ ============================

    pub fn add_client(&mut self, name: String, tx: mpsc::UnboundedSender<String>) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let name = name.trim().chars().take(16).collect::<String>();
        let name = if name.is_empty() { format!("Игрок{}", id) } else { name };
        self.clients.insert(
            id,
            ClientIn { id, name, tx: Some(tx), bot: false, vote: -1, input: Inp::default(), color: None, offers: vec![], picked: false },
        );
        self.order.push(id);
        self.refill();
        self.recount_votes();
        id
    }

    pub fn remove_client(&mut self, id: u32) {
        if let Some(c) = self.clients.remove(&id) {
            if !c.bot {
                // В матче заменяем выбывшего человека ботом, чтобы матч жил.
                if self.phase != Phase::Lobby && self.phase != Phase::Over {
                    let mut bot = c;
                    bot.bot = true;
                    bot.tx = None;
                    self.clients.insert(id, bot);
                } else {
                    self.order.retain(|x| *x != id);
                }
            } else {
                self.order.retain(|x| *x != id);
            }
        }
        self.refill();
        self.recount_votes();
    }

    fn add_bot(&mut self) {
        self.bot_ctr += 1;
        let id = self.next_id;
        self.next_id += 1;
        let name = format!("Бот-{}", self.bot_ctr);
        let vote = if self.bot_vote { self.rng.idx(4) as i8 } else { -1 };
        self.clients.insert(
            id,
            ClientIn { id, name, tx: None, bot: true, vote, input: Inp::default(), color: None, offers: vec![], picked: false },
        );
        self.order.push(id);
    }

    /// Заполняет/урезает слоты ботами до вместимости режима.
    fn refill(&mut self) {
        let cap = self.capacity();
        // лишние боты — убираем с конца
        while self.clients.len() > cap {
            let victim = self
                .order
                .iter()
                .rev()
                .copied()
                .find(|id| self.clients.get(id).map_or(false, |c| c.bot));
            match victim {
                Some(id) => {
                    self.clients.remove(&id);
                    self.order.retain(|x| *x != id);
                }
                None => break,
            }
        }
        if self.bot_fill {
            while self.clients.len() < cap {
                self.add_bot();
            }
        }
    }

    pub fn set_mode(&mut self, mode: String) {
        let ok = matches!(
            mode.as_str(),
            "ffa2" | "ffa4" | "ffa6" | "ffa8" | "t2" | "t4" | "t8"
        );
        if !ok {
            return;
        }
        self.mode = mode;
        self.refill();
    }

    pub fn set_bot_diff(&mut self, level: u8) {
        self.bot_diff = level.min(2);
    }

    pub fn set_bot_fill(&mut self, on: bool) {
        self.bot_fill = on;
        self.refill();
    }

    pub fn set_bot_vote(&mut self, on: bool) {
        self.bot_vote = on;
        if !on {
            for c in self.clients.values_mut() {
                if c.bot {
                    c.vote = -1;
                }
            }
        }
        self.recount_votes();
    }

    pub fn vote(&mut self, id: u32, pick: u8) {
        if self.phase != Phase::Lobby {
            return;
        }
        if let Some(c) = self.clients.get_mut(&id) {
            if c.vote == pick as i8 {
                c.vote = -1; // повторный клик — отмена голоса
            } else {
                c.vote = pick as i8;
            }
            self.recount_votes();
        }
    }

    fn recount_votes(&mut self) {
        self.votes = [0; 4];
        for c in self.clients.values() {
            if c.vote >= 0 {
                self.votes[c.vote as usize] += 1;
            }
        }
    }

    fn slot_of(&self, id: u32) -> usize {
        self.order.iter().position(|x| *x == id).unwrap_or(0)
    }

    pub fn lobby_players(&self, you: u32) -> Vec<PubPlayer> {
        self.order
            .iter()
            .filter_map(|id| self.clients.get(id))
            .map(|c| PubPlayer {
                id: c.id,
                name: c.name.clone(),
                team: self.ps.get(&c.id).map_or(0, |p| p.team),
                bot: c.bot,
                you: c.id == you,
            })
            .collect()
    }

    pub fn lobby_json(&self, you: u32) -> String {
        let m = ServerMsg::Lobby {
            players: self.lobby_players(you),
            mode: self.mode.clone(),
            phase: self.phase.as_str().to_string(),
            you,
            bot_diff: self.bot_diff,
            bot_fill: self.bot_fill,
            bot_vote: self.bot_vote,
            votes: self.votes,
            my_vote: self.clients.get(&you).map_or(-1, |c| c.vote),
        };
        serde_json::to_string(&m).unwrap()
    }

    pub fn broadcast_lobby(&mut self) {
        let ids: Vec<u32> = self.order.clone();
        for id in ids {
            if let Some(tx) = self.clients.get(&id).and_then(|c| c.tx.clone()) {
                let _ = tx.send(self.lobby_json(id));
            }
        }
    }

    fn err(&mut self, id: u32, text: &str) {
        if let Some(tx) = self.clients.get(&id).and_then(|c| c.tx.clone()) {
            let _ = tx.send(serde_json::to_string(&ServerMsg::Err { text: text.into() }).unwrap());
        }
    }

    // ============================ МАТЧ ============================

    pub fn start(&mut self, id: u32) {
        if self.phase != Phase::Lobby {
            return;
        }
        if self.clients.len() < 2 {
            self.err(id, "Нужно минимум 2 участника (включи ботов)");
            return;
        }
        // цель матча — по голосам
        let mut best = 0usize;
        for i in 1..4 {
            if self.votes[i] > self.votes[best] {
                best = i;
            }
        }
        let voted = self.votes.iter().any(|v| *v > 0);
        self.target = if voted { VOTE_TARGETS[best] } else { 3 };

        self.scores = if self.team_mode() { vec![0, 0] } else { vec![0; self.clients.len()] };
        self.round = 0;
        self.last_winner = None;
        self.last_win_team = None;
        self.bullets.clear();
        self.events.clear();

        // расстановка по слотам
        self.ps.clear();
        for (slot, cid) in self.order.iter().enumerate() {
            let c = &self.clients[cid];
            let team = if self.team_mode() { (slot % 2) as u8 } else { 0 };
            // Кастомный цвет (магазин) — только в FFA; в командных режимах
            // сохраняется цвет команды, чтобы стороны не путались.
            let color = if self.team_mode() {
                let (r, g, b) = TEAM_COLORS[team as usize];
                [r, g, b]
            } else if let Some(cc) = c.color {
                cc
            } else {
                let (r, g, b) = PALETTE[slot % 8];
                [r, g, b]
            };
            self.ps.insert(
                *cid,
                Ps {
                    id: *cid,
                    name: c.name.clone(),
                    team,
                    bot: c.bot,
                    color,
                    x: 0.0,
                    z: 0.0,
                    y: 0.0,
                    vy: 0.0,
                    angle: 0.0,
                    hp: HP_MAX,
                    dead: false,
                    shield: 0,
                    slow_t: 0.0,
                    flash_t: 0.0,
                    cards: Vec::new(),
                    cd: 0.0,
                    shots: 0,
                    dash_cd: 0.0,
                    dash_t: 0.0,
                    inp: Inp::default(),
                    bot_strafe: if self.rng.f() > 0.5 { 1.0 } else { -1.0 },
                    bot_switch: self.rng.range(0.5, 2.0),
                    bot_err_x: 0.0,
                    bot_err_z: 0.0,
                    bot_err_t: 0.0,
                },
            );
        }
        self.begin_pick();
    }

    /// Кто выбирает карты в этом раунде.
    fn pickers(&self) -> Vec<u32> {
        match self.last_win_team {
            Some(t) => self
                .order
                .iter()
                .filter(|id| self.ps.get(id).map_or(false, |p| p.team != t))
                .copied()
                .collect(),
            None => match self.last_winner {
                Some(w) => self.order.iter().filter(|id| **id != w).copied().collect(),
                None => self.order.clone(),
            },
        }
    }

    fn begin_pick(&mut self) {
        self.phase = Phase::Pick;
        self.timer = 0.0;
        let pickers = self.pickers();
        for id in self.order.clone() {
            let c = self.clients.get_mut(&id).unwrap();
            c.offers = Vec::new();
            c.picked = false;
            if !pickers.contains(&id) {
                continue;
            }
            // 3 различные карты
            let mut offers = Vec::new();
            let mut guard = 0;
            while offers.len() < 3 && guard < 60 {
                guard += 1;
                let cnd = CardId::ALL[self.rng.idx(CardId::ALL.len())];
                if !offers.contains(&cnd) {
                    offers.push(cnd);
                }
            }
            c.offers = offers.clone();
            if c.bot {
                // бот выбирает сразу (случайно, с лёгким приоритетом защитных)
                let pick = self.rng.idx(offers.len());
                self.take_card(id, pick);
            } else if let Some(tx) = c.tx.clone() {
                let co: Vec<CardOffer> = offers
                    .iter()
                    .map(|cnd| CardOffer {
                        id: *cnd,
                        name: cnd.name().into(),
                        desc: cnd.desc().into(),
                    })
                    .collect();
                let _ = tx.send(
                    serde_json::to_string(&ServerMsg::Cards { round: self.round + 1, offers: co }).unwrap(),
                );
            }
        }
    }

    pub fn take_card(&mut self, id: u32, pick: usize) {
        if self.phase != Phase::Pick {
            return;
        }
        let offers = match self.clients.get(&id) {
            Some(c) => c.offers.clone(),
            None => return,
        };
        let card = match offers.get(pick) {
            Some(c) => *c,
            None => return,
        };
        let owned = stack(self.ps.get(&id).map_or(&[], |p| &p.cards), card);
        if owned >= card.max_stack() {
            return;
        }
        if let Some(p) = self.ps.get_mut(&id) {
            p.cards.push(card);
        }
        let name = self.clients.get(&id).map(|c| c.name.clone()).unwrap_or_default();
        if let Some(c) = self.clients.get_mut(&id) {
            c.picked = true;
        }
        // тост всем
        let msg = serde_json::to_string(&ServerMsg::Picked { who: id, name, card }).unwrap();
        for cid in self.order.clone() {
            if let Some(tx) = self.clients.get(&cid).and_then(|c| c.tx.clone()) {
                let _ = tx.send(msg.clone());
            }
        }
        if self.pickers().iter().all(|pid| self.clients.get(pid).map_or(true, |c| c.picked)) {
            self.phase = Phase::Inter;
            self.timer = 1.4;
        }
    }

    fn spawn_pos(&self, p: &Ps) -> (f32, f32) {
        let enemies: Vec<&Ps> = self
            .ps
            .values()
            .filter(|o| o.id != p.id && !o.dead && (self.team_mode() && o.team != p.team || !self.team_mode()))
            .collect();
        let cands: &[(f32, f32)] = if self.team_mode() {
            &TEAM_SPAWNS[p.team as usize]
        } else {
            &FFA_SPAWNS
        };
        let mut best = cands[0];
        let mut best_score = -1.0f32;
        for (i, sp) in cands.iter().enumerate() {
            let mut d = 99.0f32;
            for e in &enemies {
                let dd = dist2d(sp.0, sp.1, e.x, e.z);
                if dd < d {
                    d = dd;
                }
            }
            // чем дальше от врагов, тем лучше; небольшой детерминированный сдвиг по слоту
            let score = d + (i as f32) * 0.01;
            if score > best_score {
                best_score = score;
                best = *sp;
            }
        }
        (best.0, best.1)
    }

    fn respawn_all(&mut self) {
        let ids: Vec<u32> = self.order.clone();
        for id in ids {
            let (x, z) = match self.ps.get(&id) {
                Some(p) => self.spawn_pos(p),
                None => continue,
            };
            if let Some(p) = self.ps.get_mut(&id) {
                p.x = x;
                p.z = z;
                p.y = 0.0;
                p.vy = 0.0;
                p.hp = HP_MAX;
                p.dead = false;
                p.shield = stack(&p.cards, CardId::Shield).min(3) as u8;
                p.slow_t = 0.0;
                p.flash_t = 0.0;
                p.cd = 0.0;
                p.shots = 0;
                p.dash_cd = 0.0;
                p.dash_t = 0.0;
                p.angle = (0.0 - z).atan2(0.0 - x) + std::f32::consts::PI; // к центру
                p.inp = Inp::default();
                self.events.push(SnapEvent { e: "spawn".into(), x, z, owner: id, v: 0.0 });
            }
        }
        self.bullets.clear();
    }

    // ============================ СИМУЛЯЦИЯ ============================

    pub fn tick(&mut self, dt: f32) {
        self.tick += 1;
        match self.phase {
            Phase::Pick => {
                self.timer += dt;
                //timeout 15 c — автовыбор
                if self.timer > 15.0 {
                    for id in self.pickers() {
                        if !self.clients.get(&id).map_or(false, |c| c.picked) {
                            self.take_card(id, 0);
                        }
                    }
                }
            }
            Phase::Inter => {
                self.timer -= dt;
                if self.timer <= 0.0 {
                    self.round += 1;
                    self.respawn_all();
                    self.phase = Phase::Play;
                    self.events.push(SnapEvent {
                        e: "start".into(),
                        x: 0.0,
                        z: 0.0,
                        owner: 0,
                        v: self.round as f32,
                    });
                }
            }
            Phase::Play => self.sim_play(dt),
            _ => {}
        }
    }

    fn sim_play(&mut self, dt: f32) {
        // 1. Синхронизация ввода + боты
        for id in self.order.clone() {
            let is_bot = self.clients.get(&id).map_or(false, |c| c.bot);
            if is_bot {
                self.bot_update(id, dt);
            } else if let (Some(c), Some(p)) = (self.clients.get(&id), self.ps.get_mut(&id)) {
                p.inp = c.input;
            }
        }

        // 2. Движение и стрельба
        let ids: Vec<u32> = self.order.clone();
        for id in ids {
            self.update_player(id, dt);
        }

        // 3. Пули
        self.update_bullets(dt);

        // 4. Конец раунда?
        let alive: Vec<u32> = self.ps.values().filter(|p| !p.dead).map(|p| p.id).collect();
        if self.phase == Phase::Play {
            if self.team_mode() {
                let blue = self.ps.values().filter(|p| p.team == 0 && !p.dead).count();
                let orange = self.ps.values().filter(|p| p.team == 1 && !p.dead).count();
                let total = self.ps.len();
                if blue + orange < total {
                    if blue == 0 && orange == 0 {
                        self.end_round(None, None);
                    } else if blue == 0 {
                        self.end_round(Some(0), Some(1));
                    } else {
                        self.end_round(Some(1), Some(0));
                    }
                }
            } else if alive.len() <= 1 {
                match alive.first() {
                    Some(w) => self.end_round(Some(*w), None),
                    None => self.end_round(None, None),
                }
            }
        }
    }

    fn update_player(&mut self, id: u32, dt: f32) {
        let mut want_dash = false;
        let mut want_fire = false;
        {
            let p = match self.ps.get_mut(&id) {
                Some(p) if !p.dead => p,
                _ => return,
            };
            p.slow_t -= dt;
            p.flash_t -= dt;
            p.dash_cd -= dt;
            p.dash_t -= dt;
            p.cd -= dt;

            // регенерация
            let regen = stack(&p.cards, CardId::Regen);
            if regen > 0 && p.hp < HP_MAX {
                p.hp = (p.hp + 2.0 * regen as f32 * dt).min(HP_MAX);
            }

            // движение (мировые оси; клиент шлёт направление уже в мировых координатах)
            let mut dx = p.inp.mx;
            let mut dz = p.inp.mz;
            let l = (dx * dx + dz * dz).sqrt();
            if l > 1.0 {
                dx /= l;
                dz /= l;
            }
            let slow = if p.slow_t > 0.0 { 0.55 } else { 1.0 };
            let dash = if p.dash_t > 0.0 { 3.0 } else { 1.0 };
            let sp = PLAYER_SPEED * slow * dash;
            let (cx, cz) = collide(p.x + dx * sp * dt, p.z + dz * sp * dt);
            p.x = cx;
            p.z = cz;

            // прыжок: только с земли; затем гравитация и приземление
            if p.inp.jump && p.y <= 0.0 && p.vy <= 0.0 {
                p.vy = JUMP_SPEED;
            }
            if p.y > 0.0 || p.vy > 0.0 {
                p.vy -= GRAVITY * dt;
                p.y += p.vy * dt;
                if p.y <= 0.0 {
                    p.y = 0.0;
                    p.vy = 0.0;
                }
            }

            // прицел
            let adx = p.inp.ax - p.x;
            let adz = p.inp.az - p.z;
            if adx * adx + adz * adz > 0.04 {
                p.angle = adz.atan2(adx);
            }

            // рывок
            let dashes = stack(&p.cards, CardId::Dash);
            if p.inp.dash && dashes > 0 && p.dash_cd <= 0.0 {
                p.dash_t = 0.16;
                p.dash_cd = 2.4 * 0.8f32.powf(dashes as f32);
                want_dash = true;
            }

            // стрельба
            if p.inp.fire && p.cd <= 0.0 {
                want_fire = true;
                let rapid = stack(&p.cards, CardId::Rapid);
                p.cd = FIRE_INTERVAL * 0.72f32.powf(rapid as f32);
            }
        }

        if want_dash {
            let (x, z) = self.ps.get(&id).map_or((0.0, 0.0), |p| (p.x, p.z));
            self.events.push(SnapEvent { e: "dash".into(), x, z, owner: id, v: 0.0 });
        }
        if want_fire {
            self.shoot(id);
        }
    }

    fn shoot(&mut self, id: u32) {
        let (angle, px, pz, shots) = match self.ps.get_mut(&id) {
            Some(p) if !p.dead => {
                p.shots += 1;
                (p.angle, p.x, p.z, p.shots)
            }
            _ => return,
        };
        let cards = self.ps.get(&id).map(|p| p.cards.clone()).unwrap_or_default();
        let twin = stack(&cards, CardId::Twin).min(2);
        let big = stack(&cards, CardId::Big);
        let crit = stack(&cards, CardId::Crit);
        let rico = stack(&cards, CardId::Ricochet).min(2) as u8;
        let freeze = stack(&cards, CardId::Cryo);
        let rocket = stack(&cards, CardId::Rocket);

        let is_crit = crit > 0 && shots % 4 == 0;
        let n = 1 + twin as usize;
        let spread = 0.10;
        let r = BULLET_R * (1.0 + 0.35 * big as f32);
        let mut dmg = BULLET_DMG * (1.0 + 0.30 * big as f32);
        if is_crit {
            dmg *= 2.5;
        }
        let bspeed = BULLET_SPEED * (1.0 - 0.10 * big as f32);
        let kind = if rocket > 0 { 1 } else if is_crit { 2 } else { 0 };

        for i in 0..n {
            let off = if n == 1 { 0.0 } else { spread * (i as f32 - (n - 1) as f32 / 2.0) };
            let a = angle + off;
            self.bullets.push(Bullet {
                x: px + a.cos() * (PLAYER_R + r),
                z: pz + a.sin() * (PLAYER_R + r),
                vx: a.cos() * bspeed,
                vz: a.sin() * bspeed,
                owner: id,
                r,
                dmg,
                life: BULLET_LIFE,
                kind,
                rico,
                freeze: freeze as u8,
            });
        }
        self.events.push(SnapEvent { e: "shoot".into(), x: px, z: pz, owner: id, v: angle });
    }

    fn update_bullets(&mut self, dt: f32) {
        let mut dead: Vec<usize> = Vec::new();
        let mut hits: Vec<(usize, f32, f32)> = Vec::new();
        for bi in 0..self.bullets.len() {
            let mut remove = false;
            {
                let b = &mut self.bullets[bi];
                b.life -= dt;
                if b.life <= 0.0 {
                    remove = true;
                } else {
                    let nx = b.x + b.vx * dt;
                    let nz = b.z + b.vz * dt;
                    let mut bx = nx;
                    let mut bz = nz;
                    // стены
                    let mut hit_wall = false;
                    if bx < -ARENA_HW + b.r || bx > ARENA_HW - b.r {
                        if b.rico > 0 {
                            b.vx = -b.vx;
                            b.rico -= 1;
                            bx = b.x + b.vx * dt;
                        } else {
                            hit_wall = true;
                        }
                    }
                    if bz < -ARENA_HD + b.r || bz > ARENA_HD - b.r {
                        if b.rico > 0 {
                            b.vz = -b.vz;
                            b.rico -= 1;
                            bz = b.z + b.vz * dt;
                        } else {
                            hit_wall = true;
                        }
                    }
                    if hit_wall {
                        remove = true;
                    } else {
                        // препятствия
                        for (ox, oz, hx, hz, _h) in OBSTACLES {
                            if bx > ox - hx - b.r && bx < ox + hx + b.r && bz > oz - hz - b.r && bz < oz + hz + b.r {
                                if b.rico > 0 {
                                    let dxl = (bx - (ox - hx - b.r)).abs();
                                    let dxr = ((ox + hx + b.r) - bx).abs();
                                    let dzl = (bz - (oz - hz - b.r)).abs();
                                    let dzr = ((oz + hz + b.r) - bz).abs();
                                    let m = dxl.min(dxr).min(dzl).min(dzr);
                                    if m == dxl || m == dxr {
                                        b.vx = -b.vx;
                                    } else {
                                        b.vz = -b.vz;
                                    }
                                    b.rico -= 1;
                                } else {
                                    remove = true;
                                }
                                break;
                            }
                        }
                    }
                    if !remove {
                        b.x = bx;
                        b.z = bz;
                    }
                }
            }
            if remove {
                dead.push(bi);
                continue;
            }
            // попадание в игрока? (выше DODGE_Y пуля пролетает мимо — прыжок-уклонение)
            let (bx, bz, owner) = (self.bullets[bi].x, self.bullets[bi].z, self.bullets[bi].owner);
            for (pid, p) in self.ps.iter() {
                if p.dead || p.y > DODGE_Y || *pid == owner {
                    continue;
                }
                if dist2d(bx, bz, p.x, p.z) < self.bullets[bi].r + PLAYER_R {
                    hits.push((bi, bx, bz));
                    break;
                }
            }
        }
        // Попадания и истёкшие пули удаляем ВМЕСТЕ в порядке убывания
        // индекса: иначе удаление с меньшим индексом сдвигает остальные,
        // и сохранённые ранее индексы становятся невалидными (паника).
        let mut removals: Vec<(usize, Option<(f32, f32)>)> =
            hits.into_iter().map(|(bi, x, z)| (bi, Some((x, z)))).collect();
        removals.extend(dead.into_iter().map(|bi| (bi, None)));
        removals.sort_unstable_by_key(|&(bi, _)| bi);
        for (bi, hit) in removals.into_iter().rev() {
            match hit {
                Some((x, z)) => self.apply_hit(bi, x, z),
                None => {
                    self.bullets.remove(bi);
                }
            }
        }
    }

    fn apply_hit(&mut self, bi: usize, hx: f32, hz: f32) {
        let (owner, dmg, kind, freeze) = match self.bullets.get(bi) {
            Some(b) => (b.owner, b.dmg, b.kind, b.freeze),
            None => return,
        };
        self.bullets.remove(bi);

        // ракета — взрыв по площади
        if kind == 1 {
            let rocket_stacks = self.ps.get(&owner).map_or(0, |p| stack(&p.cards, CardId::Rocket));
            let radius = 2.2 + 0.6 * (rocket_stacks.saturating_sub(1)) as f32;
            self.events.push(SnapEvent { e: "explode".into(), x: hx, z: hz, owner, v: radius });
            let victims: Vec<(u32, f32)> = self
                .ps
                .iter()
                .filter(|(_, p)| !p.dead && p.y <= DODGE_Y)
                .map(|(id, p)| (*id, dist2d(hx, hz, p.x, p.z)))
                .collect();
            for (vid, d) in victims {
                if d < radius && vid != owner {
                    let dmg2 = dmg * (1.0 - 0.6 * (d / radius));
                    self.damage(vid, dmg2, owner, hx, hz);
                }
            }
            return;
        }

        // обычное попадание: цель — ближайший живой игрок рядом с точкой удара
        let mut target: Option<u32> = None;
        for (pid, p) in self.ps.iter() {
            if p.dead || p.y > DODGE_Y || *pid == owner {
                continue;
            }
            if dist2d(hx, hz, p.x, p.z) < PLAYER_R + 0.35 {
                target = Some(*pid);
                break;
            }
        }
        let target = match target {
            Some(t) => t,
            None => return,
        };
        // щит
        if let Some(p) = self.ps.get_mut(&target) {
            if p.shield > 0 {
                p.shield -= 1;
                self.events.push(SnapEvent { e: "shield".into(), x: p.x, z: p.z, owner: target, v: 0.0 });
                return;
            }
        }
        self.damage(target, dmg, owner, hx, hz);
        // вампиризм
        let vamp = self.ps.get(&owner).map_or(0, |p| stack(&p.cards, CardId::Vamp));
        if vamp > 0 {
            let heal = dmg * 0.30 * vamp as f32;
            if let Some(o) = self.ps.get_mut(&owner) {
                if !o.dead {
                    o.hp = (o.hp + heal).min(HP_MAX);
                }
            }
        }
        // крио
        if freeze > 0 {
            if let Some(p) = self.ps.get_mut(&target) {
                p.slow_t = (p.slow_t + 1.0 + 0.4 * (freeze - 1) as f32).min(3.0);
            }
        }
    }

    fn damage(&mut self, target: u32, dmg: f32, attacker: u32, hx: f32, hz: f32) {
        let died = if let Some(p) = self.ps.get_mut(&target) {
            if p.dead {
                false
            } else {
                p.hp -= dmg;
                p.flash_t = 0.12;
                if p.hp <= 0.0 {
                    p.hp = 0.0;
                    p.dead = true;
                    true
                } else {
                    false
                }
            }
        } else {
            false
        };
        if died {
            let (x, z) = self.ps.get(&target).map_or((hx, hz), |p| (p.x, p.z));
            self.events.push(SnapEvent { e: "death".into(), x, z, owner: target, v: 0.0 });
        } else {
            self.events.push(SnapEvent { e: "hit".into(), x: hx, z: hz, owner: attacker, v: dmg });
        }
    }

    fn end_round(&mut self, winner: Option<u32>, win_team: Option<u8>) {
        // очки
        match win_team {
            Some(t) => {
                if (t as usize) < self.scores.len() {
                    self.scores[t as usize] += 1;
                }
            }
            None => {
                if let Some(w) = winner {
                    let slot = self.slot_of(w);
                    if slot < self.scores.len() {
                        self.scores[slot] += 1;
                    }
                }
            }
        }
        let (wx, wz) = winner.and_then(|w| self.ps.get(&w)).map_or((0.0, 0.0), |p| (p.x, p.z));
        self.events.push(SnapEvent { e: "roundwin".into(), x: wx, z: wz, owner: winner.unwrap_or(0), v: 0.0 });

        // матч закончен?
        let done = match win_team {
            Some(t) => self.scores.get(t as usize).copied().unwrap_or(0) >= self.target,
            None => winner.and_then(|w| {
                let slot = self.slot_of(w);
                self.scores.get(slot).copied()
            })
            .unwrap_or(0)
                >= self.target,
        };
        self.last_winner = winner;
        self.last_win_team = win_team;
        if done && self.target != u32::MAX {
            self.phase = Phase::Over;
            let msg = ServerMsg::Over {
                winner: winner.unwrap_or(0),
                win_team,
                scores: self.scores.clone(),
                rounds: self.round,
            };
            let s = serde_json::to_string(&msg).unwrap();
            for cid in self.order.clone() {
                if let Some(tx) = self.clients.get(&cid).and_then(|c| c.tx.clone()) {
                    let _ = tx.send(s.clone());
                }
            }
        } else {
            self.begin_pick();
        }
    }

    pub fn restart(&mut self, id: u32) {
        if self.phase != Phase::Over {
            return;
        }
        for p in self.ps.values_mut() {
            p.cards.clear();
        }
        self.ps.clear();
        self.bullets.clear();
        self.phase = Phase::Lobby;
        self.round = 0;
        self.scores.clear();
        self.refill();
        self.broadcast_lobby();
        let _ = id;
    }

    // ============================ БОТЫ ============================

    fn bot_update(&mut self, id: u32, dt: f32) {
        let (me_x, me_z, diff) = match self.ps.get(&id) {
            Some(p) if !p.dead => (p.x, p.z, self.bot_diff),
            _ => return,
        };
        // цель — ближайший живой враг
        let mut target: Option<(u32, f32, f32)> = None;
        let my_team = self.ps.get(&id).map(|p| p.team).unwrap_or(0);
        for (pid, p) in self.ps.iter() {
            if *pid == id || p.dead {
                continue;
            }
            if self.team_mode() && p.team == my_team {
                continue;
            }
            let d = dist2d(me_x, me_z, p.x, p.z);
            if target.map_or(true, |t| d < t.1) {
                target = Some((*pid, d, 0.0));
            }
        }
        let (tx_, tz_, tdist) = match target {
            Some((tid, d, _)) => {
                let p = &self.ps[&tid];
                (p.x, p.z, d)
            }
            None => (0.0, 0.0, 99.0),
        };

        let spread = [0.5, 0.22, 0.08][diff as usize];
        // ошибка прицела обновляется каждые ~0.4 с
        let p = self.ps.get_mut(&id).unwrap();
        p.bot_err_t -= dt;
        if p.bot_err_t <= 0.0 {
            p.bot_err_t = 0.4;
            p.bot_err_x = (self.rng.f() + self.rng.f() - 1.0) * spread * 2.0;
            p.bot_err_z = (self.rng.f() + self.rng.f() - 1.0) * spread * 2.0;
        }
        let aim_x = tx_ + p.bot_err_x * (tdist * 0.15).max(1.0);
        let aim_z = tz_ + p.bot_err_z * (tdist * 0.15).max(1.0);
        // упреждение по направлению OWN пули не нужно — стреляем в текущую точку
        let inp = Inp {
            mx: 0.0,
            mz: 0.0,
            ax: aim_x,
            az: aim_z,
            fire: tdist < 26.0 && los_clear(me_x, me_z, aim_x, aim_z),
            dash: false,
            // боты изредка прыгают — для живости, но редко (иначе сложно попадать)
            jump: self.rng.f() < 0.002,
        };


        // движение: держим дистанцию + стрейф + избегание стен
        let desired = [12.0, 9.0, 7.0][diff as usize];
        let dirx = (tx_ - me_x) / tdist.max(0.01);
        let dirz = (tz_ - me_z) / tdist.max(0.01);
        p.bot_switch -= dt;
        if p.bot_switch <= 0.0 {
            p.bot_switch = self.rng.range(1.0, 2.5);
            p.bot_strafe = if self.rng.f() > 0.5 { 1.0 } else { -1.0 };
        }
        let mut mx = 0.0;
        let mut mz = 0.0;
        if tdist > desired + 2.5 {
            mx += dirx;
            mz += dirz;
        } else if tdist < desired - 2.5 {
            mx -= dirx;
            mz -= dirz;
        }
        mx += -dirz * p.bot_strafe;
        mz += dirx * p.bot_strafe;
        // отталкивание от стен
        let wall = 4.0;
        if me_x < -ARENA_HW + wall {
            mx += 1.0;
        }
        if me_x > ARENA_HW - wall {
            mx -= 1.0;
        }
        if me_z < -ARENA_HD + wall {
            mz += 1.0;
        }
        if me_z > ARENA_HD - wall {
            mz -= 1.0;
        }
        p.inp.mx = mx;
        p.inp.mz = mz;
        p.inp.ax = inp.ax;
        p.inp.az = inp.az;
        p.inp.fire = inp.fire;
        // рывок: если враг близко и есть карта
        let has_dash = stack(&p.cards, CardId::Dash) > 0;
        p.inp.dash = has_dash && tdist < 6.0 && self.rng.f() < 0.02;
    }

    // ============================ СНАПШОТ ============================

    pub fn snapshot(&mut self) -> StateMsg {
        let mut players: Vec<SnapPlayer> = self
            .order
            .iter()
            .filter_map(|id| self.ps.get(id))
            .map(|p| SnapPlayer {
                id: p.id,
                name: p.name.clone(),
                team: p.team,
                bot: p.bot,
                color: p.color,
                x: p.x,
                z: p.z,
                y: p.y,
                angle: p.angle,
                hp: p.hp,
                dead: p.dead,
                shield: p.shield,
                slow: p.slow_t > 0.0,
                flash: p.flash_t > 0.0,
                cards: p.cards.clone(),
            })
            .collect();
        players.sort_by_key(|p| p.id);
        let bullets = self
            .bullets
            .iter()
            .map(|b| SnapBullet { x: b.x, z: b.z, owner: b.owner, r: b.r, kind: b.kind })
            .collect();
        let events = std::mem::take(&mut self.events);
        let banner = match self.phase {
            Phase::Pick => "ВЫБОР КАРТ".to_string(),
            Phase::Inter => format!("РАУНД {}", self.round + 1),
            Phase::Play => String::new(),
            Phase::Over => "МАТЧ ОКОНЧЕН".to_string(),
            Phase::Lobby => "ЛОББИ".to_string(),
        };
        let alive = self.ps.values().filter(|p| !p.dead).count();
        let sub = match self.phase {
            Phase::Pick => "Каждый выбирающий берёт одну карту".to_string(),
            Phase::Inter => format!("В бою: {}", alive),
            Phase::Play => format!("В бою: {}", alive),
            _ => String::new(),
        };
        StateMsg {
            tick: self.tick,
            phase: self.phase.as_str().to_string(),
            round: self.round,
            scores: self.scores.clone(),
            team_mode: self.team_mode(),
            target: self.target,
            banner,
            sub,
            players,
            bullets,
            events,
        }
    }

    pub fn send_state(&mut self) {
        let s = serde_json::to_string(&ServerMsg::State(Box::new(self.snapshot()))).unwrap();
        for cid in self.order.clone() {
            if let Some(tx) = self.clients.get(&cid).and_then(|c| c.tx.clone()) {
                let _ = tx.send(s.clone());
            }
        }
    }

    /// Обработка сообщения от клиента. Возвращает true, если нужно разослать лобби.
    pub fn handle(&mut self, id: u32, msg: ClientMsg) -> bool {
        let mut lobby_dirty = false;
        match msg {
            ClientMsg::Mode { mode } => {
                if self.phase == Phase::Lobby {
                    self.set_mode(mode);
                    lobby_dirty = true;
                }
            }
            ClientMsg::BotDiff { level } => {
                if self.phase == Phase::Lobby {
                    self.set_bot_diff(level);
                }
            }
            ClientMsg::BotFill { on } => {
                if self.phase == Phase::Lobby {
                    self.set_bot_fill(on);
                    lobby_dirty = true;
                }
            }
            ClientMsg::BotVote { on } => {
                if self.phase == Phase::Lobby {
                    self.set_bot_vote(on);
                    lobby_dirty = true;
                }
            }
            ClientMsg::Vote { pick } => {
                self.vote(id, pick);
                lobby_dirty = true;
            }
            ClientMsg::Start => {
                self.start(id);
                lobby_dirty = self.phase == Phase::Lobby;
            }
            ClientMsg::Input { mx, mz, ax, az, fire, dash, jump } => {
                if let Some(c) = self.clients.get_mut(&id) {
                    c.input = Inp { mx, mz, ax, az, fire, dash, jump };
                }
            }
            ClientMsg::SetColor { rgb } => {
                // Косметика: меняем цвет в лобби (в бою — только до спавна раунда).
                if self.phase == Phase::Lobby {
                    if let Some(c) = self.clients.get_mut(&id) {
                        c.color = Some(rgb);
                    }
                }
            }
            ClientMsg::Card { pick } => {
                self.take_card(id, pick);
            }
            ClientMsg::Restart => {
                self.restart(id);
            }
            ClientMsg::Join { .. } => {}
        }
        lobby_dirty
    }
}

// ============================ ГЕОМЕТРИЯ ============================

/// Столкновение круга с ареной и препятствиями.
fn collide(x: f32, z: f32) -> (f32, f32) {
    let mut x = x.clamp(-ARENA_HW + PLAYER_R, ARENA_HW - PLAYER_R);
    let mut z = z.clamp(-ARENA_HD + PLAYER_R, ARENA_HD - PLAYER_R);
    for (ox, oz, hx, hz, _h) in OBSTACLES {
        // ближайшая точка AABB
        let cx = x.clamp(ox - hx, ox + hx);
        let cz = z.clamp(oz - hz, oz + hz);
        let dx = x - cx;
        let dz = z - cz;
        let d2 = dx * dx + dz * dz;
        if d2 < PLAYER_R * PLAYER_R {
            if d2 > 1e-9 {
                let d = d2.sqrt();
                x = cx + dx / d * PLAYER_R;
                z = cz + dz / d * PLAYER_R;
            } else {
                // центр внутри — выталкиваем по короткой оси
                let px = (hx + PLAYER_R) - x.abs().min(hx);
                let _ = px;
                let left = x - (ox - hx);
                let right = (ox + hx) - x;
                let top = z - (oz - hz);
                let bottom = (oz + hz) - z;
                let m = left.min(right).min(top).min(bottom);
                if m == left {
                    x = ox - hx - PLAYER_R;
                } else if m == right {
                    x = ox + hx + PLAYER_R;
                } else if m == top {
                    z = oz - hz - PLAYER_R;
                } else {
                    z = oz + hz + PLAYER_R;
                }
            }
        }
    }
    (x, z)
}

/// Пересекает ли отрезок (ax,az)-(bx,bz) прямоугольный бокс? (Лянг-Барски)
fn seg_hits_box(ax: f32, az: f32, bx: f32, bz: f32, ox: f32, oz: f32, hx: f32, hz: f32) -> bool {
    let dx = bx - ax;
    let dz = bz - az;
    let mut u1 = 0.0f32;
    let mut u2 = 1.0f32;
    for (p, q) in [
        (-dx, ax - (ox - hx)),
        (dx, (ox + hx) - ax),
        (-dz, az - (oz - hz)),
        (dz, (oz + hz) - az),
    ] {
        if p.abs() < 1e-9 {
            if q < 0.0 {
                return false; // параллельны и вне полосы
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                if t > u1 {
                    u1 = t;
                }
            } else if t < u2 {
                u2 = t;
            }
            if u1 > u2 {
                return false; // отрезок целиком вне бокса
            }
        }
    }
    true // интервал [u1,u2] непуст → есть пересечение
}

/// Есть ли прямая видимость между точками (без препятствий на пути).
fn los_clear(ax: f32, az: f32, bx: f32, bz: f32) -> bool {
    !OBSTACLES
        .iter()
        .any(|&(ox, oz, hx, hz, _h)| seg_hits_box(ax, az, bx, bz, ox, oz, hx, hz))
}