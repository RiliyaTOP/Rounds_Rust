//! Программный 3D-рендер: фреймбуфер RGBA + z-буфер, без внешних движков.
//! Камера — фиксированная, сверху-сзади (как в Rounds).

use rounds_common::*;

pub const W: u32 = 640;
pub const H: u32 = 360;

pub const CAM_POS: V3 = [0.0, 16.0, 20.5];
pub const CAM_TARGET: V3 = [0.0, 0.0, -0.5];
pub const FOV: f32 = 56.0;

pub fn cam() -> Cam {
    Cam::new(CAM_POS, CAM_TARGET, FOV, W, H)
}

/// Подпись над игроком (рисуется 2D-контекстом поверх кадра).
pub struct Label {
    pub sx: f32,
    pub sy: f32,
    pub depth: f32,
    pub name: String,
    pub color: [u8; 3],
    pub hp: f32,
    pub shield: u8,
    pub me: bool,
}

/// Игрок для отрисовки (уже интерполированный).
pub struct RP {
    #[allow(dead_code)]
    pub id: u32,
    pub x: f32,
    pub z: f32,
    /// Высота над полом (прыжок).
    pub y: f32,
    pub angle: f32,
    pub hp: f32,
    pub color: [u8; 3],
    pub dead: bool,
    pub shield: u8,
    pub name: String,
    pub me: bool,
    pub flash: bool,
}

/// Пуля для отрисовки.
pub struct RB {
    pub x: f32,
    pub z: f32,
    pub r: f32,
    /// 0 — обычная, 1 — ракета, 2 — крит.
    pub kind: u8,
    pub color: [u8; 3],
}

/// Частица.
pub struct Particle {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub life: f32,
    pub max: f32,
    pub size: f32,
    pub color: [u8; 3],
}

pub struct Renderer {
    pub fb: Vec<u8>,
    zbuf: Vec<f32>,
    pub labels: Vec<Label>,
}

#[inline]
fn shade(c: [u8; 3], k: f32) -> [u8; 3] {
    [
        (c[0] as f32 * k).min(255.0) as u8,
        (c[1] as f32 * k).min(255.0) as u8,
        (c[2] as f32 * k).min(255.0) as u8,
    ]
}

impl Renderer {
    pub fn new() -> Renderer {
        Renderer {
            fb: vec![0u8; (W * H * 4) as usize],
            zbuf: vec![f32::MAX; (W * H) as usize],
            labels: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        for z in self.zbuf.iter_mut() {
            *z = f32::MAX;
        }
        // вертикальный градиент: тёмный небо → ещё темнее низ
        for y in 0..H {
            let t = y as f32 / H as f32;
            let r = (10.0 + 8.0 * t) as u8;
            let g = (12.0 + 10.0 * t) as u8;
            let b = (22.0 + 16.0 * t) as u8;
            for x in 0..W {
                let i = ((y * W + x) * 4) as usize;
                self.fb[i] = r;
                self.fb[i + 1] = g;
                self.fb[i + 2] = b;
                self.fb[i + 3] = 255;
            }
        }
    }

    /// Полигон с z-тестом. pts — 4 вершины в порядке обхода.
    fn quad(&mut self, cam: &Cam, pts: [V3; 4], col: [u8; 3]) {
        let mut sp: [(f32, f32, f32); 4] = [(0.0, 0.0, 0.0); 4];
        for i in 0..4 {
            match cam.project(pts[i]) {
                Some(p) => sp[i] = p,
                None => return, // вершина за камерой — упрощённо пропускаем грань
            }
        }
        let mut x0 = i32::MAX;
        let mut y0 = i32::MAX;
        let mut x1 = i32::MIN;
        let mut y1 = i32::MIN;
        for p in sp {
            x0 = x0.min(p.0.floor() as i32);
            y0 = y0.min(p.1.floor() as i32);
            x1 = x1.max(p.0.ceil() as i32);
            y1 = y1.max(p.1.ceil() as i32);
        }
        x0 = x0.max(0);
        y0 = y0.max(0);
        x1 = x1.min(W as i32 - 1);
        y1 = y1.min(H as i32 - 1);
        if x1 < x0 || y1 < y0 {
            return;
        }
        // два треугольника: (0,1,2) и (0,2,3)
        self.tri(cam, sp[0], sp[1], sp[2], col);
        self.tri(cam, sp[0], sp[2], sp[3], col);
    }

    fn tri(&mut self, _cam: &Cam, a: (f32, f32, f32), b: (f32, f32, f32), c: (f32, f32, f32), col: [u8; 3]) {
        let area = (b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1);
        if area.abs() < 1e-6 {
            return;
        }
        let inv = 1.0 / area;
        let x0 = (a.0.min(b.0).min(c.0).floor() as i32).max(0);
        let y0 = (a.1.min(b.1).min(c.1).floor() as i32).max(0);
        let x1 = (a.0.max(b.0).max(c.0).ceil() as i32).min(W as i32 - 1);
        let y1 = (a.1.max(b.1).max(c.1).ceil() as i32).min(H as i32 - 1);
        for y in y0..=y1 {
            let py = y as f32 + 0.5;
            let row = (y * W as i32) as usize;
            for x in x0..=x1 {
                let px = x as f32 + 0.5;
                let w0 = ((b.0 - px) * (c.1 - py) - (c.0 - px) * (b.1 - py)) * inv;
                let w1 = ((c.0 - px) * (a.1 - py) - (a.0 - px) * (c.1 - py)) * inv;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * a.2 + w1 * b.2 + w2 * c.2;
                let idx = row + x as usize;
                if z < self.zbuf[idx] {
                    self.zbuf[idx] = z;
                    let i = idx * 4;
                    self.fb[i] = col[0];
                    self.fb[i + 1] = col[1];
                    self.fb[i + 2] = col[2];
                    self.fb[i + 3] = 255;
                }
            }
        }
    }

    /// Круг с мягким краем и z-тестом (пули, частицы, свечение).
    fn circle(&mut self, sx: f32, sy: f32, r: f32, z: f32, col: [u8; 3], alpha: f32) {
        if r < 0.5 {
            return;
        }
        let x0 = ((sx - r).floor() as i32).max(0);
        let x1 = ((sx + r).ceil() as i32).min(W as i32 - 1);
        let y0 = ((sy - r).floor() as i32).max(0);
        let y1 = ((sy + r).ceil() as i32).min(H as i32 - 1);
        let r2 = r * r;
        for y in y0..=y1 {
            let row = (y * W as i32) as usize;
            for x in x0..=x1 {
                let dx = x as f32 + 0.5 - sx;
                let dy = y as f32 + 0.5 - sy;
                let d2 = dx * dx + dy * dy;
                if d2 > r2 {
                    continue;
                }
                let idx = row + x as usize;
                if z >= self.zbuf[idx] {
                    continue;
                }
                let edge = 1.0 - (d2 / r2).sqrt(); // 1 в центре, 0 на краю
                let a = alpha * edge;
                let i = idx * 4;
                self.fb[i] = (self.fb[i] as f32 * (1.0 - a) + col[0] as f32 * a) as u8;
                self.fb[i + 1] = (self.fb[i + 1] as f32 * (1.0 - a) + col[1] as f32 * a) as u8;
                self.fb[i + 2] = (self.fb[i + 2] as f32 * (1.0 - a) + col[2] as f32 * a) as u8;
                if a > 0.5 {
                    self.zbuf[idx] = z;
                }
            }
        }
    }

    ///_BOX: cx,cz — центр по полу, hx,hz — полуоси, h — высота.
    fn box3(&mut self, cam: &Cam, cx: f32, cz: f32, hx: f32, hz: f32, y0: f32, h: f32, col: [u8; 3], top: bool) {
        let x0 = cx - hx;
        let x1 = cx + hx;
        let z0 = cz - hz;
        let z1 = cz + hz;
        let y1 = y0 + h;
        // +Z грань (смотрит на камеру)
        self.quad(cam, [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], shade(col, 0.95));
        // +X
        self.quad(cam, [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]], shade(col, 0.72));
        // -X
        self.quad(cam, [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]], shade(col, 0.72));
        // -Z
        self.quad(cam, [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]], shade(col, 0.55));
        if top {
            self.quad(cam, [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]], shade(col, 1.12));
        }
    }

    pub fn draw(
        &mut self,
        players: &[RP],
        bullets: &[RB],
        particles: &[Particle],
        shake_x: f32,
        shake_y: f32,
    ) {
        self.clear();
        self.labels.clear();
        let mut cam = cam();
        if shake_x != 0.0 || shake_y != 0.0 {
            cam.pos[0] += shake_x;
            cam.pos[1] += shake_y;
        }

        // ---- пол ----
        let floor = [24, 28, 44];
        self.quad(
            &cam,
            [
                [-ARENA_HW, 0.0, -ARENA_HD],
                [ARENA_HW, 0.0, -ARENA_HD],
                [ARENA_HW, 0.0, ARENA_HD],
                [-ARENA_HW, 0.0, ARENA_HD],
            ],
            floor,
        );
        // сетка
        let grid = [34, 40, 62];
        let mut gx = -ARENA_HW + 3.0;
        while gx < ARENA_HW {
            self.quad(&cam, [[gx - 0.03, 0.01, -ARENA_HD], [gx + 0.03, 0.01, -ARENA_HD], [gx + 0.03, 0.01, ARENA_HD], [gx - 0.03, 0.01, ARENA_HD]], grid);
            gx += 3.0;
        }
        let mut gz = -ARENA_HD + 3.0;
        while gz < ARENA_HD {
            self.quad(&cam, [[-ARENA_HW, 0.01, gz - 0.03], [ARENA_HW, 0.01, gz - 0.03], [ARENA_HW, 0.01, gz + 0.03], [-ARENA_HW, 0.01, gz + 0.03]], grid);
            gz += 3.0;
        }

        // ---- стены ----
        let wall = [40, 48, 74];
        let t = 0.6;
        self.box3(&cam, 0.0, -ARENA_HD - t / 2.0, ARENA_HW + t, t / 2.0, 0.0, WALL_H, wall, true);
        self.box3(&cam, 0.0, ARENA_HD + t / 2.0, ARENA_HW + t, t / 2.0, 0.0, WALL_H, wall, true);
        self.box3(&cam, -ARENA_HW - t / 2.0, 0.0, t / 2.0, ARENA_HD, 0.0, WALL_H, wall, true);
        self.box3(&cam, ARENA_HW + t / 2.0, 0.0, t / 2.0, ARENA_HD, 0.0, WALL_H, wall, true);
        // неоновая кромка сверху стен
        let neon = [90, 200, 250];
        let ey = WALL_H;
        self.quad(&cam, [[-ARENA_HW - t, ey, -ARENA_HD - t], [ARENA_HW + t, ey, -ARENA_HD - t], [ARENA_HW + t, ey + 0.12, -ARENA_HD - t], [-ARENA_HW - t, ey + 0.12, -ARENA_HD - t]], neon);
        self.quad(&cam, [[-ARENA_HW - t, ey, ARENA_HD + t], [ARENA_HW + t, ey, ARENA_HD + t], [ARENA_HW + t, ey + 0.12, ARENA_HD + t], [-ARENA_HW - t, ey + 0.12, ARENA_HD + t]], neon);
        self.quad(&cam, [[-ARENA_HW - t, ey, -ARENA_HD - t], [-ARENA_HW - t, ey, ARENA_HD + t], [-ARENA_HW - t, ey + 0.12, ARENA_HD + t], [-ARENA_HW - t, ey + 0.12, -ARENA_HD - t]], neon);
        self.quad(&cam, [[ARENA_HW + t, ey, -ARENA_HD - t], [ARENA_HW + t, ey, ARENA_HD + t], [ARENA_HW + t, ey + 0.12, ARENA_HD + t], [ARENA_HW + t, ey + 0.12, -ARENA_HD - t]], neon);

        // ---- препятствия ----
        for (ox, oz, hx, hz, h) in OBSTACLES {
            let col = if h > 2.0 { [70, 62, 110] } else { [56, 74, 96] };
            self.box3(&cam, ox, oz, hx, hz, 0.0, h, col, true);
            // неоновая полоса сверху
            let strip = [120, 220, 255];
            self.quad(&cam, [[ox - hx, h, oz + hz], [ox + hx, h, oz + hz], [ox + hx, h + 0.06, oz + hz], [ox - hx, h + 0.06, oz + hz]], strip);
        }

        // ---- игроки ----
        for p in players {
            if p.dead {
                continue;
            }
            let mut col = p.color;
            if p.flash {
                col = [255, 255, 255];
            }
            // тело
            self.box3(&cam, p.x, p.z, 0.42, 0.42, p.y, 1.35, shade(col, 0.9), false);
            // голова
            self.box3(&cam, p.x, p.z, 0.26, 0.26, 1.35 + p.y, 0.5, shade(col, 1.15), true);
            // ствол
            let ca = p.angle.cos();
            let sa = p.angle.sin();
            let gx = p.x + ca * 0.75;
            let gz = p.z + sa * 0.75;
            self.box3(&cam, gx, gz, 0.09, 0.09, 0.92 + p.y, 0.18, [30, 32, 40], false);
            // щит — полупрозрачное кольцо (рисуем кругом у ног)
            if p.shield > 0 {
                if let Some((sx, sy, z)) = cam.project([p.x, 0.05 + p.y, p.z]) {
                    let k = 1.0 / z;
                    self.circle(sx, sy, 55.0 * k * 30.0 * 0.02 + 26.0 * k, z - 0.02, [120, 220, 255], 0.25);
                }
            }
            // подпись
            if let Some((sx, sy, z)) = cam.project([p.x, 2.35 + p.y, p.z]) {
                self.labels.push(Label {
                    sx,
                    sy,
                    depth: z,
                    name: p.name.clone(),
                    color: p.color,
                    hp: p.hp,
                    shield: p.shield,
                    me: p.me,
                });
            }
        }

        // ---- пули ----
        for b in bullets {
            if let Some((sx, sy, z)) = cam.project([b.x, 1.0, b.z]) {
                let k = 900.0 / z;
                let r = (b.r * k).max(2.0);
                let core: [u8; 3] = match b.kind {
                    1 => [255, 150, 60],
                    2 => [255, 70, 70],
                    _ => b.color,
                };
                // свечение
                self.circle(sx, sy, r * 2.2, z + 0.01, shade(core, 0.6), 0.35);
                self.circle(sx, sy, r, z, shade(core, 1.3), 1.0);
                self.circle(sx, sy, r * 0.45, z, [255, 255, 255], 0.9);
            }
        }

        // ---- частицы ----
        for pt in particles {
            if let Some((sx, sy, z)) = cam.project([pt.x, pt.y, pt.z]) {
                let t = (pt.life / pt.max).max(0.0);
                let k = 700.0 / z;
                self.circle(sx, sy, (pt.size * k * t).max(1.0), z, pt.color, t);
            }
        }
    }
}