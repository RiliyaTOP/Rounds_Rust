//! Общие данные Rounds 3D: математика, протокол, игровые константы и карты.
//! Используется и сервером (симуляция), и клиентом (рендер/ввод).

// ============================== МАТЕМАТИКА ==============================

pub type V3 = [f32; 3];

pub fn v_add(a: V3, b: V3) -> V3 { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
pub fn v_sub(a: V3, b: V3) -> V3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
pub fn v_scale(a: V3, k: f32) -> V3 { [a[0] * k, a[1] * k, a[2] * k] }
pub fn v_dot(a: V3, b: V3) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
pub fn v_cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn v_len(a: V3) -> f32 { v_dot(a, a).sqrt() }
pub fn v_norm(a: V3) -> V3 {
    let l = v_len(a);
    if l < 1e-9 { [0.0, 0.0, 1.0] } else { v_scale(a, 1.0 / l) }
}

/// Расстояние между точками на плоскости XZ.
pub fn dist2d(ax: f32, az: f32, bx: f32, bz: f32) -> f32 {
    let dx = ax - bx;
    let dz = az - bz;
    (dx * dx + dz * dz).sqrt()
}

/// Быстрый ГПСЧ xorshift64* — детерминированный, без зависимостей.
pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(if seed == 0 { 0x9e3779b97f4a7c15 } else { seed })
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545f4914f6cdd1d)
    }
    /// float в [0, 1)
    pub fn f(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1 << 24) as f32
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + self.f() * (b - a)
    }
    pub fn idx(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next_u64() % n as u64) as usize }
    }
}

/// Камера с перспективной проекцией (общая для рендера и прицела мышью).
pub struct Cam {
    pub pos: V3,
    /// Базис: right, up, forward (единичные, ортогональные).
    pub r: V3,
    pub u: V3,
    pub f: V3,
    pub tan_half: f32, // tan(fov_y / 2)
    pub w: f32,
    pub h: f32,
}

impl Cam {
    pub fn new(pos: V3, target: V3, fov_deg: f32, w: u32, h: u32) -> Cam {
        let f = v_norm(v_sub(target, pos));
        let r = v_norm(v_cross(f, [0.0, 1.0, 0.0]));
        let u = v_cross(r, f);
        let tan_half = f32::to_radians(fov_deg / 2.0).tan();
        Cam { pos, r, u, f, tan_half, w: w as f32, h: h as f32 }
    }

    fn fpx(&self) -> f32 { self.h / 2.0 / self.tan_half }

    /// Мир → экран: (screen_x, screen_y, глубина.view). None — за ближней плоскостью.
    pub fn project(&self, p: V3) -> Option<(f32, f32, f32)> {
        let d = v_sub(p, self.pos);
        let zv = v_dot(d, self.f);
        if zv < 0.15 {
            return None;
        }
        let xv = v_dot(d, self.r);
        let yv = v_dot(d, self.u);
        let k = self.fpx() / zv;
        Some((self.w / 2.0 + xv * k, self.h / 2.0 - yv * k, zv))
    }

    /// Пиксель экрана → луч → точка на горизонтальной плоскости y = plane_y.
    pub fn unproject_ground(&self, sx: f32, sy: f32, plane_y: f32) -> Option<V3> {
        let aspect = self.w / self.h;
        let ndc_x = (sx - self.w / 2.0) / (self.w / 2.0);
        let ndc_y = (self.h / 2.0 - sy) / (self.h / 2.0);
        let dir = v_add(
            v_add(
                v_scale(self.r, ndc_x * self.tan_half * aspect),
                v_scale(self.u, ndc_y * self.tan_half),
            ),
            self.f,
        );
        if dir[1] >= -1e-4 {
            return None;
        }
        let t = (plane_y - self.pos[1]) / dir[1];
        if t <= 0.0 {
            return None;
        }
        Some(v_add(self.pos, v_scale(dir, t)))
    }
}

pub fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    let mut d = (b - a) % (std::f32::consts::PI * 2.0);
    if d > std::f32::consts::PI { d -= std::f32::consts::PI * 2.0 }
    if d < -std::f32::consts::PI { d += std::f32::consts::PI * 2.0 }
    a + d * t
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }

// ============================== КОНСТАНТЫ ИГРЫ ==============================

pub const ARENA_HW: f32 = 21.0; // полуширина арены по X
pub const ARENA_HD: f32 = 13.0; // полуширина по Z
pub const WALL_H: f32 = 3.0;
pub const PLAYER_R: f32 = 0.7; // радиус столкновений
pub const PLAYER_SPEED: f32 = 9.5;
pub const HP_MAX: f32 = 100.0;
pub const BULLET_SPEED: f32 = 26.0;
pub const BULLET_DMG: f32 = 12.0;
pub const BULLET_R: f32 = 0.22;
pub const BULLET_LIFE: f32 = 3.0;
pub const FIRE_INTERVAL: f32 = 0.45;
pub const AIM_Y: f32 = 1.0; // плоскость прицеливания
pub const TICK: f32 = 1.0 / 30.0;
pub const INTERP_DELAY: f64 = 0.10; // задержка интерполяции, сек

// Прыжок (вертикальная физика, как в Minecraft-подобных аренах).
pub const JUMP_SPEED: f32 = 9.0; // начальная вертикальная скорость
pub const GRAVITY: f32 = 26.0; // ускорение вниз, ед/с²
pub const EYE_H: f32 = 1.62; // высота глаз (для вида от 1-го лица)
/// Выше этой высоты пуля пролетает мимо игрока (прыжок = уклонение).
pub const DODGE_Y: f32 = 0.75;

/// Побед до конца матча (голосование).
pub const VOTE_OPTS: [&str; 4] = ["До 1 победы", "До 3 побед", "До 5 побед", "∞ Бесконечный"];
pub const VOTE_TARGETS: [u32; 4] = [1, 3, 5, u32::MAX];

/// Препятствия: (cx, cz, полуось_x, полуось_z, высота).
pub const OBSTACLES: [(f32, f32, f32, f32, f32); 5] = [
    (0.0, 0.0, 2.6, 0.8, 1.8),
    (-6.5, -4.5, 0.9, 0.9, 2.4),
    (6.5, -4.5, 0.9, 0.9, 2.4),
    (-6.5, 4.5, 0.9, 0.9, 2.4),
    (6.5, 4.5, 0.9, 0.9, 2.4),
];

/// Точки спавна для FFA (по периметру).
pub const FFA_SPAWNS: [(f32, f32); 8] = [
    (-17.0, -9.0), (17.0, -9.0), (-17.0, 9.0), (17.0, 9.0),
    (0.0, -10.5), (0.0, 10.5), (-18.0, 0.0), (18.0, 0.0),
];

/// Спавны по командам: [команда][слот].
pub const TEAM_SPAWNS: [[(f32, f32); 4]; 2] = [
    [(-17.0, -8.0), (-18.0, 0.0), (-17.0, 8.0), (-11.0, -5.0)],
    [(17.0, -8.0), (18.0, 0.0), (17.0, 8.0), (11.0, 5.0)],
];

/// Цвета игроков для FFA.
pub const PALETTE: [(u8, u8, u8); 8] = [
    (79, 195, 247),  // голубой
    (255, 138, 101), // оранжевый
    (129, 199, 132), // зелёный
    (240, 98, 146),  // розовый
    (255, 213, 79),  // жёлтый
    (149, 117, 205), // фиолетовый
    (77, 182, 172),  // бирюзовый
    (255, 82, 82),   // красный
];

/// Цвета команд.
pub const TEAM_COLORS: [(u8, u8, u8); 2] = [
    (66, 165, 245),  // синий
    (255, 112, 67),  // оранжевый
];

// ============================== КАРТЫ ==============================

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardId {
    Rapid,
    Big,
    Twin,
    Ricochet,
    Vamp,
    Cryo,
    Dash,
    Shield,
    Crit,
    Rocket,
    Regen,
}

impl CardId {
    pub const ALL: [CardId; 11] = [
        CardId::Rapid, CardId::Big, CardId::Twin, CardId::Ricochet, CardId::Vamp,
        CardId::Cryo, CardId::Dash, CardId::Shield, CardId::Crit, CardId::Rocket,
        CardId::Regen,
    ];

    pub fn name(&self) -> &'static str {
        match self {
            CardId::Rapid => "Скорострельность",
            CardId::Big => "Гигантские пули",
            CardId::Twin => "Двойной выстрел",
            CardId::Ricochet => "Рикошет",
            CardId::Vamp => "Вампиризм",
            CardId::Cryo => "Крио-патроны",
            CardId::Dash => "Рывок",
            CardId::Shield => "Энергощит",
            CardId::Crit => "Слабое место",
            CardId::Rocket => "Разрывные патроны",
            CardId::Regen => "Регенерация",
        }
    }

    pub fn desc(&self) -> &'static str {
        match self {
            CardId::Rapid => "Перезарядка на 28% быстрее (стек)",
            CardId::Big => "Пули крупнее и больнее, но медленнее (стек)",
            CardId::Twin => "+1 пуля в выстреле (стек, макс 2)",
            CardId::Ricochet => "Пули отскакивают от стен и колонн (стек)",
            CardId::Vamp => "Восполняет 30% нанесённого урона (стек)",
            CardId::Cryo => "Попадания замедляют врага (стек)",
            CardId::Dash => "Пробел — рывок; стек ускоряет перезарядку",
            CardId::Shield => "+1 щит в раунде: блокирует попадание (стек, макс 3)",
            CardId::Crit => "Каждый 4-й выстрел — критический ×2.5 (стек)",
            CardId::Rocket => "Пули взрываются при попадании (стек: больше радиус)",
            CardId::Regen => "Восстанавливает HP без урона (стек)",
        }
    }

    /// Максимум стеков карты.
    pub fn max_stack(&self) -> u32 {
        match self {
            CardId::Twin => 2,
            _ => 3,
        }
    }
}

// ============================== ПРОТОКОЛ ==============================

/// Сообщения клиент → сервер.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ClientMsg {
    /// Вход в лобби.
    Join { name: String },
    /// Выбрать режим матча (только в лобби): "ffa2".."ffa8", "t2".."t8" (n на команду).
    Mode { mode: String },
    /// Сложность ботов (только в лобби): 0 — лёгкие, 1 — средние, 2 — сложные.
    BotDiff { level: u8 },
    /// Автозаполнение свободных слотов ботами (только в лобби).
    BotFill { on: bool },
    /// Боты голосуют за длину матча (только в лобби).
    BotVote { on: bool },
    /// Голос за длину матча (только в лобби): индекс в VOTE_OPTS.
    Vote { pick: u8 },
    /// Запросить старт матча (только в лобби).
    Start,
    /// Ввод, шлётся ~30 Гц. ax/az — мировая точка прицела на плоскости.
    Input {
        mx: f32,
        mz: f32,
        ax: f32,
        az: f32,
        fire: bool,
        dash: bool,
        /// Прыжок (зажатый Пробел); срабатывает только с земли.
        #[serde(default)]
        jump: bool,
    },
    /// Выбрать свой цвет (только в лобби; косметика из магазина).
    SetColor { rgb: [u8; 3] },
    /// Выбрать карту (в фазе CardPick, если ты выбирающий).
    Card { pick: usize },
    /// Перезапуск после конца матча.
    Restart,
}

/// Публичная информация об игроке (лобби/таблица).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct PubPlayer {
    pub id: u32,
    pub name: String,
    pub team: u8,
    pub bot: bool,
    pub you: bool,
}

/// Снапшот игрока для клиент-рендера.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct SnapPlayer {
    pub id: u32,
    pub name: String,
    pub team: u8,
    pub bot: bool,
    pub color: [u8; 3],
    pub x: f32,
    pub z: f32,
    /// Высота над полом (прыжок).
    pub y: f32,
    pub angle: f32,
    pub hp: f32,
    pub dead: bool,
    pub shield: u8,
    pub slow: bool,
    pub flash: bool,
    pub cards: Vec<CardId>,
}

/// Снапшот пули. kind: 0 — обычная, 1 — ракета, 2 — крит.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct SnapBullet {
    pub x: f32,
    pub z: f32,
    pub owner: u32,
    pub r: f32,
    pub kind: u8,
}

/// Событие для «сока» на клиенте (частицы, тряска, звук).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct SnapEvent {
    /// "hit" | "death" | "explode" | "shield" | "spawn" | "dash" | "start" | "roundwin"
    pub e: String,
    pub x: f32,
    pub z: f32,
    pub owner: u32,
    pub v: f32,
}

/// Полный снапшот состояния (30 Гц).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct StateMsg {
    pub tick: u64,
    /// "lobby" | "pick" | "inter" | "play" | "over"
    pub phase: String,
    pub round: u32,
    /// FFA: победы по игрокам; команды: победы по командам [синие, оранжевые].
    pub scores: Vec<u32>,
    pub team_mode: bool,
    /// Целевое число побед (u32::MAX — бесконечный режим).
    pub target: u32,
    pub banner: String,
    pub sub: String,
    pub players: Vec<SnapPlayer>,
    pub bullets: Vec<SnapBullet>,
    pub events: Vec<SnapEvent>,
}

/// Предложение карты.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CardOffer {
    pub id: CardId,
    pub name: String,
    pub desc: String,
}

/// Сообщения сервер → клиент.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ServerMsg {
    Joined { id: u32 },
    Lobby {
        players: Vec<PubPlayer>,
        mode: String,
        phase: String,
        you: u32,
        bot_diff: u8,
        bot_fill: bool,
        bot_vote: bool,
        /// Число голосов за каждый вариант длины матча.
        votes: [u32; 4],
        /// Твой голос (-1 — не голосовал).
        my_vote: i8,
    },
    State(Box<StateMsg>),
    /// Фаза выбора карт: только для выбирающих, у каждого свои 3 предложения.
    Cards { round: u32, offers: Vec<CardOffer> },
    /// Кто какую карту взял (тост + чипы).
    Picked { who: u32, name: String, card: CardId },
    Over { winner: u32, win_team: Option<u8>, scores: Vec<u32>, rounds: u32 },
    Err { text: String },
}