//! Магазин: косметика (цвета/следы), монеты за победы, локальный профиль.
//!
//! Прогресс сохраняется в файл профиля (JSON):
//!   Windows: %APPDATA%\Rounds3D\profile.json
//!   Linux:   ~/.local/share/Rounds3D/profile.json

use std::path::PathBuf;

/// Товар каталога цветов.
pub struct ColorItem {
    pub name: &'static str,
    pub rgb: [u8; 3],
    /// Цена в монетах; 0 — бесплатно (входит в стартовую палитру).
    pub price: u32,
}

/// Товар каталога следов (частицы за игроком).
pub struct TrailItem {
    pub name: &'static str,
    pub price: u32,
    pub rgb: [u8; 3],
    /// Размер частиц следа.
    pub size: f32,
}

/// Каталог цветов: первые 8 совпадают с игровой палитрой (бесплатные).
pub const COLORS: &[ColorItem] = &[
    ColorItem { name: "Голубой", rgb: [79, 195, 247], price: 0 },
    ColorItem { name: "Оранжевый", rgb: [255, 138, 101], price: 0 },
    ColorItem { name: "Зелёный", rgb: [129, 199, 132], price: 0 },
    ColorItem { name: "Розовый", rgb: [240, 98, 146], price: 0 },
    ColorItem { name: "Жёлтый", rgb: [255, 213, 79], price: 0 },
    ColorItem { name: "Фиолетовый", rgb: [149, 117, 205], price: 0 },
    ColorItem { name: "Бирюзовый", rgb: [77, 182, 172], price: 0 },
    ColorItem { name: "Красный", rgb: [255, 82, 82], price: 0 },
    ColorItem { name: "Токсик", rgb: [178, 255, 89], price: 150 },
    ColorItem { name: "Маджента", rgb: [255, 64, 214], price: 200 },
    ColorItem { name: "Золото", rgb: [255, 196, 0], price: 250 },
    ColorItem { name: "Плазма", rgb: [150, 90, 255], price: 300 },
    ColorItem { name: "Кровь", rgb: [255, 45, 60], price: 350 },
    ColorItem { name: "Призрак", rgb: [225, 235, 255], price: 400 },
];

/// Каталог следов. Индекс 0 — «без следа» (бесплатный).
pub const TRAILS: &[TrailItem] = &[
    TrailItem { name: "Без следа", price: 0, rgb: [0, 0, 0], size: 0.0 },
    TrailItem { name: "Искры", price: 100, rgb: [255, 200, 90], size: 0.09 },
    TrailItem { name: "Иней", price: 200, rgb: [140, 220, 255], size: 0.11 },
    TrailItem { name: "Плазма", price: 350, rgb: [215, 100, 255], size: 0.14 },
];

/// Монеты за выигранный раунд (по сложности ботов: 0/1/2).
pub fn coins_round(diff: u8) -> u32 {
    8 + 4 * diff.min(2) as u32
}

/// Монеты за выигранный матч.
pub fn coins_match(diff: u8) -> u32 {
    30 + 20 * diff.min(2) as u32
}

/// Сохраняемый профиль игрока.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Profile {
    pub coins: u32,
    /// Индекс выбранного цвета в COLORS.
    pub color: usize,
    /// Купленные цвета (индексы в COLORS).
    pub owned_colors: Vec<usize>,
    /// Индекс выбранного следа в TRAILS.
    pub trail: usize,
    /// Купленные следы (индексы в TRAILS).
    pub owned_trails: Vec<usize>,
}

impl Default for Profile {
    fn default() -> Self {
        Profile {
            coins: 0,
            color: 0,
            owned_colors: (0..8).collect(),
            trail: 0,
            owned_trails: vec![0],
        }
    }
}

impl Profile {
    /// Загрузить профиль; при отсутствии/ошибке — новый.
    pub fn load() -> Profile {
        let Some(path) = path() else {
            return Profile::default();
        };
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Profile>(&s).ok())
            .map(|mut p| {
                // санация: индексы в пределах каталогов, бесплатные всегда куплены
                p.color = p.color.min(COLORS.len() - 1);
                p.trail = p.trail.min(TRAILS.len() - 1);
                p.owned_colors.retain(|i| *i < COLORS.len());
                p.owned_trails.retain(|i| *i < TRAILS.len());
                for i in 0..8 {
                    if !p.owned_colors.contains(&i) {
                        p.owned_colors.push(i);
                    }
                }
                if !p.owned_trails.contains(&0) {
                    p.owned_trails.push(0);
                }
                p.owned_colors.sort();
                p.owned_trails.sort();
                p
            })
            .unwrap_or_default()
    }

    /// Сохранить профиль (ошибки диска молча игнорируем — игра не должна падать).
    pub fn save(&self) {
        if let Some(path) = path() {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(json) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(path, json);
            }
        }
    }

    pub fn color_rgb(&self) -> [u8; 3] {
        COLORS[self.color.min(COLORS.len() - 1)].rgb
    }

    pub fn owns_color(&self, i: usize) -> bool {
        self.owned_colors.contains(&i)
    }

    pub fn owns_trail(&self, i: usize) -> bool {
        self.owned_trails.contains(&i)
    }

    /// Начислить монеты и сохранить.
    pub fn add_coins(&mut self, n: u32) {
        self.coins = self.coins.saturating_add(n);
        self.save();
    }
}

/// Путь к файлу профиля (платформозависимый).
fn path() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from)?;
    #[cfg(not(windows))]
    let base = {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
        PathBuf::from(home)
            .join(".local")
            .join("share")
    };
    Some(base.join("Rounds3D").join("profile.json"))
}