// Интерактивный редактор вырезки объекта для часов «за объектом» (без костылей и внешних нейросетей):
// человек просто обводит нужный объект лассо (или подправляет кистью/ластиком) прямо поверх обоев,
// контур плавно сглаживается (Chaikin + 4× AA + умная доводка по градиенту цвета обоев), сразу
// виден живой предпросмотр часов за объектом, их можно тут же подвинуть, и маска сохраняется в кэш.

use yami_px::Dist;
use crate::app::{App, Modal, SKind, State};
use crate::cutout::Cut;
use crate::font::{self, PX};
use crate::gfx::{BoxStyle, Img, C, R};
use crate::ui::{Act, Cur, Tone, Ui};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// рабочее разрешение маски по длинной стороне (чёткий край, < 600 КБ в RAM)
pub const MASK_SIDE: i32 = 1024;
const MAX_UNDO: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Lasso,
    Brush,
    Eraser,
    Clock,
}

pub struct MaskEdit {
    pub ow: i32,
    pub oh: i32,
    pub mw: i32,
    pub mh: i32,
    /// рабочая маска 0..255 размера mw×mh
    pub mask: Vec<u8>,
    /// уменьшенная копия обоев в размере mw×mh (RGB) для умного прилипания края к объекту
    pub guide: Vec<[u8; 3]>,
    /// запечённый слой переднего плана для живого предпросмотра (размера mw×mh)
    pub fg: Img,
    pub fg_dirty: bool,
    pub tool: Tool,
    /// радиус кисти/ластика в координатах экрана
    pub brush: i32,
    /// умная доводка края по цвету обоев
    pub snap_edge: bool,
    /// мягкость пера края (0..6 px маски)
    pub feather: i32,
    /// 0 — часы за объектом, 1 — полупрозрачная маска + контур
    pub view: u8,
    /// текущий штрих лассо (в координатах экрана)
    pub stroke: Vec<(f32, f32)>,
    pub drawing: bool,
    /// правая кнопка = мгновенный ластик поверх любого инструмента
    pub erasing: bool,
    pub last_pt: Option<(f32, f32)>,
    /// позиция и размер предпросмотра часов (в координатах экрана)
    pub clock_x: i32,
    pub clock_y: i32,
    pub clock_w: i32,
    pub clock_h: i32,
    pub clock_drag: Option<(f32, f32, i32, i32)>,
    /// стек отмен (предыдущие состояния маски)
    pub undo: Vec<Vec<u8>>,
    /// вернуться в настройки после закрытия
    pub back_settings: bool,
}

/// путь к сохранённой ручной маске текущих обоев
pub fn manual_path(st: &State) -> PathBuf {
    let src = crate::wall::source(st);
    let tag = match src {
        Some(p) => {
            if let Ok(m) = std::fs::metadata(&p) {
                let mt = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
                format!("{}|{}|{}|{}", p.display(), mt, m.len(), st.set.wall_fit)
            } else {
                format!("{}|{}", p.display(), st.set.wall_fit)
            }
        }
        None => format!("pixel|{}|{}|{}", st.set.palette, st.set.accent, st.set.light),
    };
    let h = yami_px::fnv(yami_px::FNV0, tag.as_bytes());
    yami_px::paths::cache_dir().join(format!("yami/walls/manual-{h:016x}.mask.png"))
}

/// загрузить ручную маску с диска, если человек её уже рисовал для этих обоев
pub fn load_manual(st: &State) -> Option<Cut> {
    let p = manual_path(st);
    if !p.is_file() {
        return None;
    }
    let m = image::open(&p).ok()?.into_luma8();
    let (w, h) = m.dimensions();
    if w < 8 || h < 8 {
        return None;
    }
    let raw = m.into_raw();
    // глубина для ручной маски — сама маска (авто-размещение часов работает идентично)
    let depth = raw.clone();
    Some(Cut { w: w as i32, h: h as i32, mask: raw, depth, bad: None, manual: true })
}

pub fn has_manual(st: &State) -> bool {
    manual_path(st).is_file()
}

pub fn remove_manual(st: &State) {
    let _ = std::fs::remove_file(manual_path(st));
}

/// сохранить маску атомарно (O_EXCL | O_NOFOLLOW + sync_all + rename, без порчи файла и symlink-гонок)
pub fn save_mask(path: &Path, w: i32, h: i32, mask: &[u8]) -> Result<(), String> {
    if w <= 0 || h <= 0 || mask.len() != (w as usize).saturating_mul(h as usize) {
        return Err("bad mask size".into());
    }
    let mut png = Vec::new();
    use image::ImageEncoder;
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(mask, w as u32, h as u32, image::ExtendedColorType::L8)
        .map_err(|e| e.to_string())?;
    yami_px::paths::write_atomic_bytes(path, &png).map_err(|e| e.to_string())
}

// ── геометрия и умное сглаживание контура ───────────────────────────────────

/// убрать лишние микроточки от дрожания мыши
pub fn simplify_stroke(pts: &[(f32, f32)], min_dist: f32) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(pts.len());
    let d2 = min_dist * min_dist;
    for &(x, y) in pts {
        if let Some(&(lx, ly)) = out.last() {
            if (x - lx) * (x - lx) + (y - ly) * (y - ly) < d2 {
                continue;
            }
        }
        out.push((x, y));
    }
    if out.len() >= 3 {
        let (fx, fy) = out[0];
        let (lx, ly) = out[out.len() - 1];
        if (fx - lx) * (fx - lx) + (fy - ly) * (fy - ly) < d2 {
            out.pop();
        }
    }
    out
}

/// сглаживание замкнутого контура методом Чайкина (Chaikin corner-cutting):
/// каждый отрезок делится на 1/4 и 3/4, за 3 итерации ломаная становится плавной кривой
pub fn chaikin_closed(pts: &[(f32, f32)], iters: usize) -> Vec<(f32, f32)> {
    if pts.len() < 3 || iters == 0 {
        return pts.to_vec();
    }
    let mut cur = pts.to_vec();
    for _ in 0..iters {
        let n = cur.len();
        if n > 8192 {
            break;
        }
        let mut next = Vec::with_capacity(n * 2);
        for i in 0..n {
            let (x0, y0) = cur[i];
            let (x1, y1) = cur[(i + 1) % n];
            next.push((0.75 * x0 + 0.25 * x1, 0.75 * y0 + 0.25 * y1));
            next.push((0.25 * x0 + 0.75 * x1, 0.25 * y0 + 0.75 * y1));
        }
        cur = next;
    }
    cur
}

/// растеризация замкнутого полигона с 4× суперсэмплингом по строкам (чёткие мягкие края без лесенок)
pub fn rasterize_polygon(poly: &[(f32, f32)], w: i32, h: i32, out: &mut [u8], add: bool) {
    if poly.len() < 3 || w <= 0 || h <= 0 || out.len() < (w * h) as usize {
        return;
    }
    // ограничивающий прямоугольник полигона
    let (mut min_y, mut max_y) = (f32::MAX, f32::MIN);
    let (mut min_x, mut max_x) = (f32::MAX, f32::MIN);
    for &(x, y) in poly {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    let y0 = (min_y.floor() as i32).clamp(0, h - 1);
    let y1 = (max_y.ceil() as i32).clamp(0, h - 1);
    let x0 = (min_x.floor() as i32).clamp(0, w - 1);
    let x1 = (max_x.ceil() as i32).clamp(0, w - 1);
    if y0 > y1 || x0 > x1 {
        return;
    }
    const SUB: usize = 4;
    let span = (x1 - x0 + 1) as usize;
    let mut hits = vec![0u8; span];
    let mut xs: Vec<f32> = Vec::with_capacity(32);
    let n = poly.len();
    for y in y0..=y1 {
        hits.fill(0);
        for s in 0..SUB {
            let sy = y as f32 + (s as f32 + 0.5) / SUB as f32;
            xs.clear();
            for i in 0..n {
                let (ax, ay) = poly[i];
                let (bx, by) = poly[(i + 1) % n];
                if (ay <= sy && by > sy) || (by <= sy && ay > sy) {
                    let t = (sy - ay) / (by - ay);
                    xs.push(ax + t * (bx - ax));
                }
            }
            if xs.len() < 2 {
                continue;
            }
            xs.sort_by(|a, b| a.total_cmp(b));
            for pair in xs.as_chunks::<2>().0 {
                let lx = (pair[0].floor() as i32).max(x0);
                let rx = (pair[1].ceil() as i32).min(x1);
                if lx > rx {
                    continue;
                }
                for x in lx..=rx {
                    // проверяем 4 субпикселя по X для гладких диагоналей
                    let mut c = 0u8;
                    for sx in 0..SUB {
                        let px = x as f32 + (sx as f32 + 0.5) / SUB as f32;
                        if px >= pair[0] && px <= pair[1] {
                            c += 1;
                        }
                    }
                    let idx = (x - x0) as usize;
                    hits[idx] = hits[idx].saturating_add(c);
                }
            }
        }
        let row = (y * w) as usize;
        for (i, &h) in hits.iter().enumerate().take(span) {
            let cov = ((h as u32 * 255 + 8) / (SUB * SUB) as u32).min(255) as u8;
            if cov == 0 {
                continue;
            }
            let p = row + x0 as usize + i;
            if add {
                out[p] = out[p].max(cov);
            } else {
                out[p] = out[p].saturating_sub(cov);
            }
        }
    }
}

/// умная доводка края маски по цвету обоев (Joint Bilateral Filter в узкой полосе вдоль границы):
/// контур «притягивается» к реальному силуэту объекта на обоях, убирая дрожание руки, а внутренность
/// и далёкий фон не трогаются (быстро: ~8–15 мс на 1024×576)
pub fn edge_aware_refine(mask: &mut [u8], guide: &[[u8; 3]], w: usize, h: usize, radius: usize, feather: usize) {
    if w < 4 || h < 4 || mask.len() != w * h || guide.len() != w * h {
        return;
    }
    let rad = radius.clamp(1, 8);
    // находим граничную полосу: пиксели, рядом с которыми маска меняет знак (фон ↔ объект)
    let mut band = vec![false; w * h];
    let step = rad;
    for y in 0..h {
        let row = y * w;
        let y0 = y.saturating_sub(step);
        let y1 = (y + step).min(h - 1);
        for x in 0..w {
            let v = mask[row + x];
            let x0 = x.saturating_sub(step);
            let x1 = (x + step).min(w - 1);
            // быстрая проверка по 4 крайним точкам креста + промежуточной
            let diff = mask[y0 * w + x].abs_diff(v) > 32
                || mask[y1 * w + x].abs_diff(v) > 32
                || mask[row + x0].abs_diff(v) > 32
                || mask[row + x1].abs_diff(v) > 32
                || (v > 8 && v < 247);
            if diff {
                band[row + x] = true;
            }
        }
    }
    // таблица весов разницы цвета (σ_c ≈ 26): похожие цвета делятся альфой, разные — нет
    let mut color_lut = [0.0f32; 256];
    for (i, slot) in color_lut.iter_mut().enumerate() {
        let d = i as f32 / 26.0;
        *slot = (-0.5 * d * d).exp();
    }
    // два прохода совместного билатерального фильтра только по граничной полосе
    let mut tmp = mask.to_vec();
    let r = rad as isize;
    let st = if rad >= 5 { 2 } else { 1 };
    let filter_pass = |src: &[u8], dst: &mut [u8]| {
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let idx = row + x;
                if !band[idx] {
                    dst[idx] = src[idx];
                    continue;
                }
                let gc = guide[idx];
                let mut wsum = 0.0f32;
                let mut vsum = 0.0f32;
                let ny0 = (y as isize - r).max(0) as usize;
                let ny1 = (y as isize + r).min(h as isize - 1) as usize;
                let nx0 = (x as isize - r).max(0) as usize;
                let nx1 = (x as isize + r).min(w as isize - 1) as usize;
                let mut ny = ny0;
                while ny <= ny1 {
                    let nrow = ny * w;
                    let mut nx = nx0;
                    while nx <= nx1 {
                        let nidx = nrow + nx;
                        let gn = guide[nidx];
                        let dc = ((gc[0].abs_diff(gn[0]) as usize + gc[1].abs_diff(gn[1]) as usize + gc[2].abs_diff(gn[2]) as usize) / 3).min(255);
                        let wt = color_lut[dc];
                        wsum += wt;
                        vsum += wt * src[nidx] as f32;
                        nx += st;
                    }
                    ny += st;
                }
                let raw = if wsum > 1e-4 { vsum / wsum } else { src[idx] as f32 };
                // мягкий контрастный S-переход убирает серую «дымку», оставляя чистый 1–2px антиалиасинг
                let t = ((raw / 255.0 - 0.35) / 0.30).clamp(0.0, 1.0);
                let smooth = t * t * (3.0 - 2.0 * t);
                dst[idx] = (smooth * 255.0).round() as u8;
            }
        }
    };
    filter_pass(mask, &mut tmp);
    filter_pass(&tmp, mask);
    if feather > 0 {
        crate::cutout::refine(mask, w, h, 0, feather.min(6));
    }
}

/// нарисовать мягкий круглый штрих кисти/ластика по отрезку (x0,y0)→(x1,y1) в координатах маски
pub fn paint_segment(mask: &mut [u8], w: i32, h: i32, a: (f32, f32), b: (f32, f32), rad: f32, erase: bool) {
    if w <= 0 || h <= 0 || rad <= 0.5 {
        return;
    }
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let dist = dx.dist(dy);
    let steps = (dist / (rad * 0.25).max(1.0)).ceil().max(1.0) as i32;
    let soft = (rad * 0.25).clamp(1.0, 4.0);
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let cx = a.0 + dx * t;
        let cy = a.1 + dy * t;
        let x0 = ((cx - rad - 1.0).floor() as i32).clamp(0, w - 1);
        let x1 = ((cx + rad + 1.0).ceil() as i32).clamp(0, w - 1);
        let y0 = ((cy - rad - 1.0).floor() as i32).clamp(0, h - 1);
        let y1 = ((cy + rad + 1.0).ceil() as i32).clamp(0, h - 1);
        for y in y0..=y1 {
            let row = (y * w) as usize;
            let ry = y as f32 + 0.5 - cy;
            for x in x0..=x1 {
                let rx = x as f32 + 0.5 - cx;
                let d = rx.dist(ry);
                if d > rad {
                    continue;
                }
                let cov = if d <= rad - soft {
                    255u8
                } else {
                    (((rad - d) / soft).clamp(0.0, 1.0) * 255.0).round() as u8
                };
                let idx = row + x as usize;
                if erase {
                    mask[idx] = mask[idx].saturating_sub(cov);
                } else {
                    mask[idx] = mask[idx].max(cov);
                }
            }
        }
    }
}

/// подготовить RGB-гид обоев размера mw×mh (то же cover-отображение, что и на мониторе)
fn build_guide(img: Option<&Img>, ow: i32, oh: i32, mw: i32, mh: i32) -> Vec<[u8; 3]> {
    let mut g = vec![[24u8, 24, 24]; (mw * mh) as usize];
    let Some(img) = img else { return g };
    if img.w <= 0 || img.h <= 0 {
        return g;
    }
    let k = (ow as f32 / img.w as f32).max(oh as f32 / img.h as f32);
    let offx = (ow as f32 - img.w as f32 * k) / 2.0;
    let offy = (oh as f32 - img.h as f32 * k) / 2.0;
    for y in 0..mh {
        let sy = (y as f32 + 0.5) * oh as f32 / mh as f32;
        let iy = (((sy - offy) / k).floor() as i32).clamp(0, img.h - 1);
        for x in 0..mw {
            let sx = (x as f32 + 0.5) * ow as f32 / mw as f32;
            let ix = (((sx - offx) / k).floor() as i32).clamp(0, img.w - 1);
            let p = img.px[(iy * img.w + ix) as usize];
            g[(y * mw + x) as usize] = [((p >> 16) & 255) as u8, ((p >> 8) & 255) as u8, (p & 255) as u8];
        }
    }
    g
}

impl MaskEdit {
    pub fn push_undo(&mut self) {
        if self.undo.len() >= MAX_UNDO {
            self.undo.remove(0);
        }
        self.undo.push(self.mask.clone());
    }

    pub fn do_undo(&mut self) -> bool {
        let Some(prev) = self.undo.pop() else { return false };
        self.mask = prev;
        self.fg_dirty = true;
        true
    }

    /// перепечь предпросмотр переднего плана (быстро: mw×mh уже 1:1 с guide)
    pub fn rebuild_fg(&mut self) {
        if !self.fg_dirty {
            return;
        }
        self.fg_dirty = false;
        let n = (self.mw * self.mh) as usize;
        if self.fg.px.len() != n {
            self.fg = Img { w: self.mw, h: self.mh, px: vec![0; n] };
        }
        for i in 0..n {
            let a = self.mask[i] as u32;
            if a < 6 {
                self.fg.px[i] = 0;
                continue;
            }
            let [r, g, b] = self.guide[i];
            let pr = (r as u32 * a / 255) << 16;
            let pg = (g as u32 * a / 255) << 8;
            let pb = b as u32 * a / 255;
            self.fg.px[i] = (a << 24) | pr | pg | pb;
        }
    }

    fn to_mask(&self, sx: f32, sy: f32) -> (f32, f32) {
        (sx * self.mw as f32 / self.ow.max(1) as f32, sy * self.mh as f32 / self.oh.max(1) as f32)
    }

    fn apply_lasso(&mut self) {
        let raw = std::mem::take(&mut self.stroke);
        let simple = simplify_stroke(&raw, 3.0);
        if simple.len() < 3 {
            return;
        }
        self.push_undo();
        let mapped: Vec<(f32, f32)> = simple.into_iter().map(|(x, y)| self.to_mask(x, y)).collect();
        let smooth = chaikin_closed(&mapped, 3);
        rasterize_polygon(&smooth, self.mw, self.mh, &mut self.mask, !self.erasing);
        if self.snap_edge && !self.erasing {
            edge_aware_refine(&mut self.mask, &self.guide, self.mw as usize, self.mh as usize, 5, self.feather as usize);
        } else if self.feather > 0 {
            crate::cutout::refine(&mut self.mask, self.mw as usize, self.mh as usize, 0, self.feather as usize);
        }
        self.fg_dirty = true;
    }

    fn toolbar_rect(&self, w: i32) -> R {
        let tw = (w - 32).min(940);
        R::new((w - tw) / 2, 16, tw, 44)
    }
}

/// отрисовка полноэкранного интерактивного редактора обводки
pub fn draw(ui: &mut Ui, st: &State, w: i32, h: i32) {
    let t = ui.t;
    ui.cv.fill(R::new(0, 0, w, h), t.bg);
    if let Some(img) = &st.wall {
        crate::wall::cover(ui, img, w, h);
    }
    let Some(ed) = &st.mask_ed else { return };

    // 1. Средний слой: живые часы (прямо на том месте, где они будут стоять)
    let cr = R::new(ed.clock_x, ed.clock_y, ed.clock_w, ed.clock_h);
    if ed.view == 0 {
        draw_preview_clock(ui, st, cr);
    }

    // 2. Передний слой: вырезанный объект (в виде «часы») или полупрозрачная красная маска (в виде «маска»)
    if ed.view == 0 {
        ui.cv.image_scaled(&ed.fg, R::new(0, 0, w, h), 1.0);
        // тонкая пунктирная рамка вокруг часов в режиме их перетаскивания
        if ed.tool == Tool::Clock {
            ui.cv.ants(cr, t.ember, 6, 0);
        }
    } else {
        // полупрозрачная красная заливка маски поверх обоев
        let sx = ed.mw as f32 / w.max(1) as f32;
        let sy = ed.mh as f32 / h.max(1) as f32;
        let step = 2;
        let fill_c = t.red.alpha(0.45);
        let edge_c = t.ember.alpha(0.95);
        for y in (0..h).step_by(step) {
            let my = ((y as f32 * sy) as i32).clamp(0, ed.mh - 1);
            let row = (my * ed.mw) as usize;
            for x in (0..w).step_by(step) {
                let mx = ((x as f32 * sx) as i32).clamp(0, ed.mw - 1);
                let a = ed.mask[row + mx as usize];
                if a > 20 {
                    // яркая кромка по краю маски
                    let is_edge = a < 210;
                    ui.cv.fill(R::new(x, y, step as i32, step as i32), if is_edge { edge_c } else { fill_c });
                }
            }
        }
        draw_preview_clock(ui, st, cr);
    }

    // 3. Рисуемый прямо сейчас контур лассо
    if ed.stroke.len() >= 2 {
        for win in ed.stroke.windows(2) {
            draw_line(&mut ui.cv, win[0], win[1], if ed.erasing { t.warn } else { t.ember });
        }
        // пунктир замыкания от последней точки к первой
        if let (Some(&a), Some(&b)) = (ed.stroke.last(), ed.stroke.first()) {
            draw_dashed(&mut ui.cv, a, b, t.text_hi.alpha(0.75));
        }
    }

    // 4. Курсор кисти/ластика под указателем
    if matches!(ed.tool, Tool::Brush | Tool::Eraser) {
        if let Some((px, py)) = ui.ptr {
            let r = ed.brush;
            let c = if ed.tool == Tool::Eraser || ed.erasing { t.warn } else { t.ember };
            draw_circle_outline(&mut ui.cv, px.round() as i32, py.round() as i32, r, c);
        }
    }

    // 5. Зона холста под панелью (ловит рисование и перетаскивание)
    let cur = match ed.tool {
        Tool::Clock => Cur::Grab,
        _ => Cur::Default,
    };
    ui.zone(R::new(0, 0, w, h), Act::MaskCanvas, cur);

    // 6. Верхняя панель инструментов (в пиксельном стиле yami)
    let tb = ed.toolbar_rect(w);
    ui.frame(tb, true);
    ui.zone(tb, Act::Block, Cur::Default);
    let by = tb.y + 8;
    let bh = 28;
    let done_w = ui.w(PX, "готово") + 38;
    let esc_w = ui.w(PX, "отмена") + 22;
    let right_x = tb.right() - done_w - esc_w - 20;
    let snap_lbl = if ed.snap_edge { "край: авто" } else { "край: как есть" };
    let view_lbl = if ed.view == 0 { "вид: часы" } else { "вид: маска" };
    let btn_w = |ui: &mut Ui, lbl: &str, ic: &str| -> i32 {
        if lbl.is_empty() { 30 } else { (ui.w(PX, lbl) + if ic.is_empty() { 18 } else { 34 }).max(54) }
    };
    let full_left = btn_w(ui, "лассо", "lasso")
        + btn_w(ui, "кисть", "brush")
        + btn_w(ui, "ластик", "eraser")
        + btn_w(ui, "часы", "clock")
        + btn_w(ui, snap_lbl, "spark")
        + btn_w(ui, view_lbl, "eye")
        + 30 * 2
        + 6 * 8
        + 10;
    let compact_opts = tb.x + 8 + full_left > right_x;
    let mut x = tb.x + 8;
    let add_btn = |ui: &mut Ui, x: &mut i32, lbl: &str, ic: &str, tone: Tone, active: bool, enabled: bool, act: Act| {
        let bw = if lbl.is_empty() { 30 } else { (ui.w(PX, lbl) + if ic.is_empty() { 18 } else { 34 }).max(54) };
        ui.button(R::new(*x, by, bw, bh), lbl, ic, tone, active, enabled, act);
        *x += bw + 6;
    };
    add_btn(ui, &mut x, "лассо", "lasso", Tone::Plain, ed.tool == Tool::Lasso, true, Act::MaskOp("lasso"));
    add_btn(ui, &mut x, "кисть", "brush", Tone::Plain, ed.tool == Tool::Brush, true, Act::MaskOp("brush"));
    add_btn(ui, &mut x, "ластик", "eraser", Tone::Plain, ed.tool == Tool::Eraser, true, Act::MaskOp("eraser"));
    add_btn(ui, &mut x, "часы", "clock", Tone::Plain, ed.tool == Tool::Clock, true, Act::MaskOp("clock"));
    ui.cv.sep(x + 2, tb.cy(), t.border);
    x += 10;
    add_btn(ui, &mut x, if compact_opts { "" } else { snap_lbl }, "spark", Tone::Ghost, ed.snap_edge, true, Act::MaskOp("snap"));
    add_btn(ui, &mut x, if compact_opts { "" } else { view_lbl }, "eye", Tone::Ghost, ed.view == 1, true, Act::MaskOp("view"));
    add_btn(ui, &mut x, "", "undo", Tone::Ghost, false, !ed.undo.is_empty(), Act::MaskOp("undo"));
    add_btn(ui, &mut x, "", "trash", Tone::Ghost, false, true, Act::MaskOp("clear"));

    // справа: Отмена и Готово
    ui.button(R::new(tb.right() - done_w - 8, by, done_w, bh), "готово", "check", Tone::Primary, false, true, Act::MaskOp("save"));
    ui.button(R::new(tb.right() - done_w - esc_w - 14, by, esc_w, bh), "отмена", "", Tone::Plain, false, true, Act::MaskOp("cancel"));

    // 7. Нижняя строка подсказки
    let hint = match ed.tool {
        Tool::Lasso => "обведи объект ЛКМ — контур сгладится сам · ПКМ — ластик · Tab — вид · Ctrl+Z — отмена · Enter — готово",
        Tool::Brush | Tool::Eraser => "ЛКМ — рисовать · ПКМ — ластик · Колесо — размер кисти · Ctrl+Z — отмена · Enter — готово",
        Tool::Clock => "тащи часы ЛКМ туда, где они красивее лягут за объект · Enter — готово",
    };
    let hw = (ui.w(PX, hint) + 28).min(w - 40);
    let hr = R::new((w - hw) / 2, h - 38, hw, 26);
    ui.cv.pxbox(hr, &BoxStyle::new(t.glass_panel(), t.border));
    ui.zone(hr, Act::Block, Cur::Default);
    ui.text_center(PX, hr, hint, t.text_dim);
}

fn draw_preview_clock(ui: &mut Ui, st: &State, cr: R) {
    let tm = crate::clock::local_now();
    let sample = format!("{:02}:{:02}", tm.hour, tm.min);
    let col = st.set.widgets.iter().find(|w| w.kind == "clock").map(|w| crate::widgets::color_for(st, &ui.t, &w.color)).unwrap_or(ui.t.red);
    // подбираем максимальный чёткий размер шрифта, влезающий в cr
    let mut size = ((cr.h as f32 * 0.78) as u16 / 8 * 8).clamp(48, 200);
    while size > 48 && ui.w(font::px(size), &sample) > cr.w - 16 {
        size -= 8;
    }
    let face = font::px(size);
    let tw = ui.w(face, &sample);
    let lh = ui.f.line(face);
    let tx = cr.x + (cr.w - tw) / 2;
    let ty = cr.y + (cr.h - lh) / 2;
    ui.text(face, tx + 3, ty + 3, &sample, ui.t.bg.alpha(0.55));
    ui.text(face, tx, ty, &sample, col);
}

fn draw_line(cv: &mut crate::gfx::Canvas<'_>, a: (f32, f32), b: (f32, f32), c: C) {
    let steps = (b.0 - a.0).dist(b.1 - a.1).ceil().max(1.0) as i32;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = (a.0 + (b.0 - a.0) * t).round() as i32;
        let y = (a.1 + (b.1 - a.1) * t).round() as i32;
        cv.fill(R::new(x - 1, y - 1, 3, 3), c);
    }
}

fn draw_dashed(cv: &mut crate::gfx::Canvas<'_>, a: (f32, f32), b: (f32, f32), c: C) {
    let steps = (b.0 - a.0).dist(b.1 - a.1).ceil().max(1.0) as i32;
    for i in 0..=steps {
        if (i / 6) % 2 == 1 {
            continue;
        }
        let t = i as f32 / steps as f32;
        let x = (a.0 + (b.0 - a.0) * t).round() as i32;
        let y = (a.1 + (b.1 - a.1) * t).round() as i32;
        cv.fill(R::new(x, y, 2, 2), c);
    }
}

fn draw_circle_outline(cv: &mut crate::gfx::Canvas<'_>, cx: i32, cy: i32, r: i32, c: C) {
    let steps = (r * 6).clamp(24, 180);
    for i in 0..steps {
        let ang = i as f32 * std::f32::consts::TAU / steps as f32;
        let x = cx + (ang.cos() * r as f32).round() as i32;
        let y = cy + (ang.sin() * r as f32).round() as i32;
        cv.fill(R::new(x, y, 2, 2), c);
    }
}

impl App {
    /// открыть интерактивный редактор обводки объекта поверх текущих обоев
    pub fn maskedit_open(&mut self, back_settings: bool) {
        if self.st.locked {
            return;
        }
        if self.st.wall_parked {
            self.wall_need();
        }
        let out = self.focus_out();
        if out.is_empty() {
            return;
        }
        let (ow, oh) = self.output_size(&out);
        let (mw, mh) = if ow >= oh {
            (MASK_SIDE, ((oh as f32 * MASK_SIDE as f32 / ow.max(1) as f32).round() as i32).max(64))
        } else {
            (((ow as f32 * MASK_SIDE as f32 / oh.max(1) as f32).round() as i32).max(64), MASK_SIDE)
        };
        let guide = build_guide(self.st.wall.as_deref(), ow, oh, mw, mh);
        // стартуем с текущей маски (ручной или ONNX), чтобы человек мог подправить её, а не начинать с нуля
        let mut mask = vec![0u8; (mw * mh) as usize];
        if let Some(c) = self.st.cut.data.as_ref().or(self.st.cut.held.as_ref()) {
            if let Some(m) = crate::cutout::ScreenMap::with(&self.st, c, ow, oh) {
                for y in 0..mh {
                    let sy = (y as f32 + 0.5) * oh as f32 / mh as f32;
                    for x in 0..mw {
                        let sx = (x as f32 + 0.5) * ow as f32 / mw as f32;
                        if let Some((u, v)) = m.uv(sx, sy) {
                            mask[(y * mw + x) as usize] = crate::cutout::mask_at(c, u, v);
                        }
                    }
                }
            }
        }
        let (cw, ch, cx, cy) = if let Some(w) = self.st.set.widgets.iter().find(|w| w.kind == "clock") {
            let (ww, wh) = crate::widgets::size_of(w);
            let x = if w.x >= 0 { w.x } else { (ow - ww) / 2 };
            let y = if w.y >= 0 { w.y } else { self.bar_bottom(&out) + oh / 10 };
            (ww - 4, wh - 4, x, y)
        } else {
            (720, 240, (ow - 720) / 2, self.bar_bottom(&out) + oh / 10)
        };
        let mut ed = MaskEdit {
            ow,
            oh,
            mw,
            mh,
            mask,
            guide,
            fg: Img { w: mw, h: mh, px: vec![0; (mw * mh) as usize] },
            fg_dirty: true,
            tool: Tool::Lasso,
            brush: 28,
            snap_edge: true,
            feather: (self.st.set.cut_soft as i32).clamp(1, 4),
            view: 0,
            stroke: Vec::new(),
            drawing: false,
            erasing: false,
            last_pt: None,
            clock_x: cx,
            clock_y: cy,
            clock_w: cw,
            clock_h: ch,
            clock_drag: None,
            undo: Vec::new(),
            back_settings,
        };
        ed.rebuild_fg();
        self.close_all();
        self.st.mask_ed = Some(ed);
        self.st.modal = Some(Modal::MaskEdit);
        self.mk(SKind::Modal, &out, Layer::Overlay, "yami-maskedit", Anchor::all(), (0, 0), (0, 0, 0, 0), -1, KeyboardInteractivity::Exclusive);
    }

    pub fn maskedit_close(&mut self, reopen_settings: bool) {
        let back = self.st.mask_ed.take().is_some_and(|e| e.back_settings) && reopen_settings;
        if self.st.modal == Some(Modal::MaskEdit) {
            self.st.modal = None;
            self.close_kind(&SKind::Modal);
        }
        yami_px::trim_heap();
        if back {
            self.open_settings_tab("wall");
        }
    }

    pub fn maskedit_op(&mut self, op: &str) {
        match op {
            "lasso" => {
                if let Some(e) = self.st.mask_ed.as_mut() {
                    e.tool = Tool::Lasso;
                }
            }
            "brush" => {
                if let Some(e) = self.st.mask_ed.as_mut() {
                    e.tool = Tool::Brush;
                }
            }
            "eraser" => {
                if let Some(e) = self.st.mask_ed.as_mut() {
                    e.tool = Tool::Eraser;
                }
            }
            "clock" => {
                if let Some(e) = self.st.mask_ed.as_mut() {
                    e.tool = Tool::Clock;
                }
            }
            "snap" => {
                if let Some(e) = self.st.mask_ed.as_mut() {
                    e.snap_edge = !e.snap_edge;
                }
            }
            "view" => {
                if let Some(e) = self.st.mask_ed.as_mut() {
                    e.view = (e.view + 1) % 2;
                }
            }
            "undo" => {
                if let Some(e) = self.st.mask_ed.as_mut() {
                    if e.do_undo() {
                        e.rebuild_fg();
                    }
                }
            }
            "clear" => {
                if let Some(e) = self.st.mask_ed.as_mut() {
                    e.push_undo();
                    e.mask.fill(0);
                    e.fg_dirty = true;
                    e.rebuild_fg();
                }
            }
            "cancel" => {
                self.maskedit_close(true);
                return;
            }
            "save" => {
                self.maskedit_save();
                return;
            }
            _ => {}
        }
        self.dirty(&SKind::Modal);
    }

    /// сохранить нарисованную маску, включить часы за объектом и сразу обновить слой
    pub fn maskedit_save(&mut self) {
        let Some(ed) = self.st.mask_ed.take() else { return };
        let path = manual_path(&self.st);
        let any = ed.mask.iter().any(|&v| v > 16);
        if any {
            if let Err(e) = save_mask(&path, ed.mw, ed.mh, &ed.mask) {
                self.st.cut.err = e;
            } else {
                let cut = Rc::new(Cut { w: ed.mw, h: ed.mh, mask: ed.mask.clone(), depth: ed.mask.clone(), bad: None, manual: true });
                self.st.cut.key = path.display().to_string();
                self.st.cut.job += 1;
                self.st.cut.busy = false;
                self.st.cut.err.clear();
                self.st.cut.device = crate::i18n::tr("вручную").to_string();
                self.st.cut.held = Some(cut.clone());
                self.st.cut.data = Some(cut);
                // включить часы за объектом и поставить их в выбранную в редакторе позицию
                if let Some(w) = self.st.set.widgets.iter_mut().find(|w| w.kind == "clock") {
                    w.on = true;
                    w.depth_behind = true;
                    w.frame = false;
                    w.x = ed.clock_x;
                    w.y = ed.clock_y;
                    w.w = ed.clock_w;
                    w.h = ed.clock_h;
                } else {
                    let id = self.st.set.next_widget_id();
                    let mut w = crate::config::Widget::new(id, "clock");
                    w.depth_behind = true;
                    w.frame = false;
                    w.align = "center".into();
                    w.color = "wall".into();
                    w.seconds = false;
                    w.date = false;
                    w.x = ed.clock_x;
                    w.y = ed.clock_y;
                    w.w = ed.clock_w;
                    w.h = ed.clock_h;
                    self.st.set.widgets.push(w);
                }
                self.st.set.cut_on = true;
                self.st.set.cut_over.remove(&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                self.settings_changed();
                self.sync_widgets();
                self.sync_wall_obj();
            }
        } else {
            // маска очищена — удалить ручной файл
            remove_manual(&self.st);
            self.st.cut.key.clear();
            self.sync_cut();
            self.sync_wall_obj();
        }
        if self.st.modal == Some(Modal::MaskEdit) {
            self.st.modal = None;
            self.close_kind(&SKind::Modal);
        }
        yami_px::trim_heap();
        if ed.back_settings {
            self.open_settings_tab("wall");
        }
    }

    pub fn maskedit_press(&mut self, x: f64, y: f64, button: u32) {
        let Some(ed) = self.st.mask_ed.as_mut() else { return };
        let (fx, fy) = (x as f32, y as f32);
        let rmb = button == crate::click::RMB;
        if !rmb && ed.tool == Tool::Clock {
            ed.clock_drag = Some((fx, fy, ed.clock_x, ed.clock_y));
            return;
        }
        ed.drawing = true;
        ed.erasing = rmb || ed.tool == Tool::Eraser;
        if ed.tool == Tool::Lasso && !rmb {
            ed.stroke.clear();
            ed.stroke.push((fx, fy));
        } else {
            ed.push_undo();
            let mp = ed.to_mask(fx, fy);
            let mrad = ed.brush as f32 * ed.mw as f32 / ed.ow.max(1) as f32;
            paint_segment(&mut ed.mask, ed.mw, ed.mh, mp, mp, mrad, ed.erasing);
            ed.last_pt = Some(mp);
            ed.fg_dirty = true;
            ed.rebuild_fg();
        }
        self.dirty(&SKind::Modal);
    }

    pub fn maskedit_drag(&mut self, x: f64, y: f64) {
        let Some(ed) = self.st.mask_ed.as_mut() else { return };
        let (fx, fy) = (x as f32, y as f32);
        if let Some((x0, y0, cx0, cy0)) = ed.clock_drag {
            ed.clock_x = (cx0 + (fx - x0).round() as i32).clamp(0, (ed.ow - ed.clock_w).max(0));
            ed.clock_y = (cy0 + (fy - y0).round() as i32).clamp(0, (ed.oh - ed.clock_h).max(0));
            self.dirty(&SKind::Modal);
            return;
        }
        if !ed.drawing {
            return;
        }
        if ed.tool == Tool::Lasso && !ed.erasing {
            if ed.stroke.last().is_none_or(|&(lx, ly)| (fx - lx).dist(fy - ly) >= 2.5) {
                ed.stroke.push((fx, fy));
            }
        } else {
            let mp = ed.to_mask(fx, fy);
            let prev = ed.last_pt.unwrap_or(mp);
            let mrad = ed.brush as f32 * ed.mw as f32 / ed.ow.max(1) as f32;
            paint_segment(&mut ed.mask, ed.mw, ed.mh, prev, mp, mrad, ed.erasing);
            ed.last_pt = Some(mp);
            ed.fg_dirty = true;
            ed.rebuild_fg();
        }
        self.dirty(&SKind::Modal);
    }

    pub fn maskedit_release(&mut self) {
        let Some(ed) = self.st.mask_ed.as_mut() else { return };
        ed.clock_drag = None;
        if !ed.drawing {
            return;
        }
        ed.drawing = false;
        ed.last_pt = None;
        if ed.tool == Tool::Lasso && !ed.erasing {
            ed.apply_lasso();
            ed.rebuild_fg();
        } else if ed.snap_edge && !ed.erasing {
            edge_aware_refine(&mut ed.mask, &ed.guide, ed.mw as usize, ed.mh as usize, 4, ed.feather as usize);
            ed.fg_dirty = true;
            ed.rebuild_fg();
        }
        ed.erasing = false;
        self.dirty(&SKind::Modal);
    }

    pub fn maskedit_wheel(&mut self, d: i32) {
        if let Some(ed) = self.st.mask_ed.as_mut() {
            ed.brush = (ed.brush - d * 4).clamp(6, 120);
            self.dirty(&SKind::Modal);
        }
    }

    pub fn maskedit_key(&mut self, e: &KeyEvent) {
        match e.keysym {
            Keysym::Escape => self.maskedit_close(true),
            Keysym::Return | Keysym::KP_Enter => self.maskedit_save(),
            Keysym::Tab => self.maskedit_op("view"),
            Keysym::bracketleft => self.maskedit_wheel(1),
            Keysym::bracketright => self.maskedit_wheel(-1),
            Keysym::_1 => self.maskedit_op("lasso"),
            Keysym::_2 => self.maskedit_op("brush"),
            Keysym::_3 => self.maskedit_op("eraser"),
            Keysym::_4 => self.maskedit_op("clock"),
            _ => {
                if self.mods.ctrl && crate::keys::latin_letter(e) == Some('Z') {
                    self.maskedit_op("undo");
                } else if crate::keys::latin_letter(e) == Some('S') {
                    self.maskedit_op("snap");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaikin_smooths_square_and_keeps_centroid() {
        let sq = vec![(10.0, 10.0), (50.0, 10.0), (50.0, 50.0), (10.0, 50.0)];
        let sm = chaikin_closed(&sq, 3);
        assert_eq!(sm.len(), 32);
        let cx = sm.iter().map(|p| p.0).sum::<f32>() / sm.len() as f32;
        let cy = sm.iter().map(|p| p.1).sum::<f32>() / sm.len() as f32;
        assert!((cx - 30.0).abs() < 0.01 && (cy - 30.0).abs() < 0.01);
        // сглаженный контур лежит внутри исходного квадрата и срезает его острые углы
        assert!(sm.iter().all(|&(x, y)| (10.0..=50.0).contains(&x) && (10.0..=50.0).contains(&y)));
        assert!(sm.iter().all(|&(x, y)| (x - 10.0).dist(y - 10.0) > 1.0));
    }

    #[test]
    fn rasterize_polygon_fills_interior_and_leaves_exterior_zero() {
        let poly = vec![(10.0, 10.0), (30.0, 10.0), (30.0, 30.0), (10.0, 30.0)];
        let mut m = vec![0u8; 64 * 64];
        rasterize_polygon(&poly, 64, 64, &mut m, true);
        assert_eq!(m[20 * 64 + 20], 255);
        assert_eq!(m[2 * 64 + 2], 0);
        // вычитание тем же полигоном полностью очищает центр
        rasterize_polygon(&poly, 64, 64, &mut m, false);
        assert_eq!(m[20 * 64 + 20], 0);
    }

    #[test]
    fn edge_aware_refine_snaps_to_high_contrast_subject_edge() {
        // объект — яркий квадрат x in 20..44, фон — тёмный; грубая маска промахнулась на 2 px (18..46)
        let (w, h) = (64usize, 64usize);
        let mut guide = vec![[15u8, 15, 15]; w * h];
        let mut mask = vec![0u8; w * h];
        for y in 16..48 {
            for x in 20..44 {
                guide[y * w + x] = [230, 230, 230];
            }
        }
        for y in 14..50 {
            for x in 18..46 {
                mask[y * w + x] = 255;
            }
        }
        edge_aware_refine(&mut mask, &guide, w, h, 4, 1);
        // внутри объекта осталось 255, а ошибочный ореол x=18 (тёмный фон!) должен заметно погаснуть
        assert_eq!(mask[32 * w + 32], 255);
        assert!(mask[32 * w + 18] < 128, "expected background halo to snap off, got {}", mask[32 * w + 18]);
    }
}
