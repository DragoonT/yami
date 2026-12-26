// Слой объекта (SKind::WallObj): найденный на обоях объект (нейросеть cutout.rs) отдельной
// поверхностью на Layer::Background над виджетом часов с depth_behind=true — как вторые обои с
// прозрачным фоном. Картинка слоя — пиксели тех же обоев (уже с тоном и пикселизацией) с альфой
// маски (ScreenMap + билинейная mask_at), растягивается тем же cover: совпадает с обоями точка в
// точку. Ввод проходит сквозь него к столу и часам. Перенесено из Hikari (wallobj.rs + wallclock::place).

use crate::app::{App, SKind, State};
use crate::gfx::{Img, C};
use crate::ui::Ui;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
use std::rc::Rc;

/// есть ли активный виджет часов в режиме «за объектом»
pub fn has_depth_clock(st: &State) -> bool {
    !st.locked && st.set.widgets.iter().any(|w| w.on && w.kind == "clock" && w.depth_behind)
}

/// нужен ли слой: есть часы за объектом, готовые обои и годная вырезка нейросети
pub fn on(st: &State) -> bool {
    has_depth_clock(st) && st.cut.data.is_some() && st.wall.is_some()
}

/// объект в размере картинки обоев: её пиксели с альфой маски (предумноженные); None — объекта нет
fn bake(st: &State, ow: i32, oh: i32) -> Option<Img> {
    let (c, img) = (st.cut.data.as_ref()?, st.wall.as_ref()?);
    let m = crate::cutout::ScreenMap::new(st, ow, oh)?;
    // обои на мониторе — «как обложка» (wall::cover): точка картинки → точка экрана
    let k = (ow as f32 / img.w as f32).max(oh as f32 / img.h as f32);
    let (offx, offy) = ((ow as f32 - img.w as f32 * k) / 2.0, (oh as f32 - img.h as f32 * k) / 2.0);
    let mut px = vec![0u32; img.px.len()];
    let mut any = false;
    for iy in 0..img.h {
        for ix in 0..img.w {
            let (sx, sy) = (offx + (ix as f32 + 0.5) * k, offy + (iy as f32 + 0.5) * k);
            let Some((u, v)) = m.uv(sx, sy) else { continue };
            let a = crate::cutout::mask_at(c, u, v) as u32;
            if a < 8 {
                continue;
            }
            let i = (iy * img.w + ix) as usize;
            let p = img.px[i];
            let ch = |s: u32| ((p >> s) & 255) * a / 255;
            px[i] = a << 24 | ch(16) << 16 | ch(8) << 8 | ch(0);
            any = true;
        }
    }
    any.then_some(Img { w: img.w, h: img.h, px })
}

/// превью вырезки 256×144 для вкладки «обои»: 0 — передний план (прозрачный фон), 1 — маска
/// объекта (красный оттенок), 2 — карта глубины (оттенки серого)
pub fn preview_layer(st: &State, pw: i32, ph: i32, view: u8) -> Option<Img> {
    let c = st.cut.data.as_ref().or(st.cut.held.as_ref())?;
    let img = st.wall.as_ref()?;
    let m = crate::cutout::ScreenMap::with(st, c, pw, ph)?;
    let k = (pw as f32 / img.w as f32).max(ph as f32 / img.h as f32);
    let (offx, offy) = ((pw as f32 - img.w as f32 * k) / 2.0, (ph as f32 - img.h as f32 * k) / 2.0);
    let mut px = vec![0u32; (pw * ph) as usize];
    for y in 0..ph {
        for x in 0..pw {
            let Some((u, v)) = m.uv(x as f32 + 0.5, y as f32 + 0.5) else { continue };
            let idx = (y * pw + x) as usize;
            match view {
                1 => {
                    let a = crate::cutout::mask_at(c, u, v) as u32;
                    if a >= 8 {
                        let a2 = (a * 170 / 255).min(255);
                        px[idx] = a2 << 24 | a2 << 16 | (a2 / 5) << 8 | (a2 / 5);
                    }
                }
                2 => {
                    let (ui, vi) = ((u as i32).clamp(0, c.w - 1), (v as i32).clamp(0, c.h - 1));
                    let d = c.depth.get((vi * c.w + ui) as usize).copied().unwrap_or(0) as u32;
                    px[idx] = 0xff00_0000 | d << 16 | d << 8 | d;
                }
                _ => {
                    let a = crate::cutout::mask_at(c, u, v) as u32;
                    if a < 8 {
                        continue;
                    }
                    let ix = (((x as f32 + 0.5) - offx) / k).floor() as i32;
                    let iy = (((y as f32 + 0.5) - offy) / k).floor() as i32;
                    if ix < 0 || iy < 0 || ix >= img.w || iy >= img.h {
                        continue;
                    }
                    let p = img.px[(iy * img.w + ix) as usize];
                    let ch = |s: u32| ((p >> s) & 255) * a / 255;
                    px[idx] = a << 24 | ch(16) << 16 | ch(8) << 8 | ch(0);
                }
            }
        }
    }
    Some(Img { w: pw, h: ph, px })
}

/// автоместо часов w×h на мониторе ow×oh (из Hikari wallclock::place): по карте объекта
/// (cutout::occlusion, уровень 2) — где он закрывает около трети низа цифр, верх свободен,
/// и ни одна цифра не скрыта больше чем наполовину. Верх — не выше бара
pub fn place(st: &State, ow: i32, oh: i32, w: i32, h: i32, top: i32) -> (i32, i32) {
    let fallback = ((ow - w) / 2, top + oh / 10);
    let (occ, cols) = crate::cutout::occlusion(st, ow, oh);
    if occ.is_empty() || cols <= 0 {
        return fallback;
    }
    let cell = crate::cutout::OCC_CELL;
    let rows = occ.len() as i32 / cols;
    // сумма по прямоугольнику клеток — за O(1) по таблице сумм
    let stride = (cols + 1) as usize;
    let mut sum = vec![0u32; stride * (rows + 1) as usize];
    for j in 0..rows as usize {
        let mut run = 0u32;
        for i in 0..cols as usize {
            run += (occ[j * cols as usize + i] >= 2) as u32;
            sum[(j + 1) * stride + i + 1] = sum[j * stride + i + 1] + run;
        }
    }
    let area = |x0: i32, y0: i32, x1: i32, y1: i32| -> f32 {
        let (x0, y0) = ((x0 / cell).clamp(0, cols) as usize, (y0 / cell).clamp(0, rows) as usize);
        let (x1, y1) = ((x1 / cell).clamp(0, cols) as usize, (y1 / cell).clamp(0, rows) as usize);
        let n = ((x1 - x0) * (y1 - y0)).max(1) as f32;
        (sum[y1 * stride + x1] + sum[y0 * stride + x0] - sum[y0 * stride + x1] - sum[y1 * stride + x0]) as f32 / n
    };
    let pad = 12;
    let dig_y = pad;
    let digits = (h - 2 * pad).max(24);
    let mut best = (f32::MIN, fallback);
    let (ymin, ymax) = (top + 24, (oh * 2 / 3 - h).max(top + 24));
    let mut y = ymin;
    while y <= ymax {
        let mut x = 32;
        while x <= ow - w - 32 {
            let dy = y + dig_y;
            let line = area(x, y, x + w, dy);
            let up = area(x, dy, x + w, dy + digits / 2);
            let down = area(x, dy + digits / 2, x + w, dy + digits);
            // ни одна цифра не скрыта больше чем наполовину: «11:23» не должно читаться как «1:23»
            let slot = ((w - 2 * pad) / 5).max(1);
            let worst = [0, 1, 3, 4].iter().map(|&i| area(x + pad + i * slot, dy, x + pad + (i + 1) * slot, dy + digits)).fold(0.0f32, f32::max);
            let score = -line * 6.0 - (up - 0.08).max(0.0) * 3.0 - (down - 0.35).abs() * 1.5 - (worst - 0.45).max(0.0) * 5.0 - (y - ymin) as f32 / oh as f32 * 0.3;
            if down > 0.08 && score > best.0 {
                best = (score, (x, y));
            }
            x += 16;
        }
        y += 16;
    }
    best.1
}

/// рисование поверхности переднего плана (один раз после запекания, затем буфер освобождается)
pub fn draw(ui: &mut Ui, st: &State, w: i32, h: i32) {
    ui.cv.clear(C(0));
    if !on(st) {
        return;
    }
    let Some(img) = &st.wall_obj else { return };
    crate::wall::cover(ui, img, w, h);
}

impl App {
    /// пересобрать слой объекта из готовой маски cutout.rs и синхронизировать SKind::WallObj
    pub fn sync_wall_obj(&mut self) {
        // у монитора своя картинка: вырезка сделана по общим обоям и на ней ни к чему
        if !on(&self.st) || self.st.set.wall_outputs.contains_key(&self.focus_out()) {
            for sid in self.find(&SKind::WallObj) {
                self.destroy(sid);
            }
            self.wall_obj_key.clear();
            if self.st.wall_obj.take().is_some() {
                yami_px::trim_heap();
            }
            return;
        }
        // полная картинка обоев для чёткой вырезки: отложенную уменьшенную сначала вернуть
        if self.st.wall_parked {
            self.wall_need();
            return;
        }
        let out = self.focus_out();
        if out.is_empty() {
            return;
        }
        // в физических пикселях, как и сами обои
        let (ow, oh, _) = self.output_phys(&out);
        let key = format!("{out}|{ow}x{oh}|{}|{}|{}|{:.0}|{:.0}", self.st.wall_stamp, self.st.cut.job, self.st.set.wall_fit, self.st.set.cut_edge, self.st.set.cut_soft);
        let changed = key != self.wall_obj_key || self.st.wall_obj.is_none();
        if changed {
            self.st.wall_obj = bake(&self.st, ow, oh).map(Rc::new);
            if self.st.wall_obj.is_some() {
                self.wall_obj_key = key;
            } else {
                self.wall_obj_key.clear();
            }
            yami_px::trim_heap();
        }
        if self.st.wall_obj.is_none() {
            for sid in self.find(&SKind::WallObj) {
                self.destroy(sid);
            }
            return;
        }
        if changed || self.find(&SKind::WallObj).is_empty() {
            self.mount_wall_obj();
        }
    }

    /// (пере)создать SKind::WallObj поверх виджетов depth_behind на Layer::Background
    pub fn mount_wall_obj(&mut self) {
        if !on(&self.st) || self.st.wall_obj.is_none() {
            return;
        }
        let out = self.focus_out();
        if out.is_empty() {
            return;
        }
        // пересоздаём после depth-виджетов, чтобы композитор положил оверлей поверх цифр часов
        for sid in self.find(&SKind::WallObj) {
            self.destroy(sid);
        }
        let sid = self.mk(SKind::WallObj, &out, Layer::Background, "yami-wall-obj", Anchor::all(), (0, 0), (0, 0, 0, 0), -1, KeyboardInteractivity::None);
        if let Some(s) = self.surfs.get_mut(&sid) {
            // мышь проходит насквозь к столу и виджетам
            s.input = Some(vec![]);
            s.dirty = true;
        }
    }

    /// поставить часы за объектом в лучшее место по маске (из Hikari wallclock::place)
    pub fn place_depth_clock(&mut self) {
        let out = self.focus_out();
        if out.is_empty() {
            return;
        }
        let (ow, oh) = self.output_size(&out);
        let top = self.bar_bottom(&out);
        let target = self.st.set.widgets.iter().find(|w| w.on && w.kind == "clock" && w.depth_behind).cloned();
        let Some(w) = target else { return };
        let (ww, wh) = crate::widgets::size_of(&w);
        let (x, y) = place(&self.st, ow, oh, ww, wh, top);
        if let Some(wm) = self.st.set.widgets.iter_mut().find(|item| item.id == w.id) {
            wm.x = x;
            wm.y = y;
        }
        self.sync_widgets();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cutout::Cut;
    use crate::niri::Niri;

    #[test]
    fn manual_mask_maps_linearly_and_place_picks_readable_clock_spot() {
        let mut st = State::new(crate::config::Settings::default(), Niri::default());
        // ручная маска 160×90 с объектом в нижней центральной половине экрана
        let (mw, mh) = (160, 90);
        let mut mask = vec![0u8; (mw * mh) as usize];
        for y in 42..mh {
            for x in 50..110 {
                mask[(y * mw + x) as usize] = 255;
            }
        }
        let depth = mask.clone();
        st.cut.data = Some(Rc::new(Cut { w: mw, h: mh, mask, depth, bad: None, manual: true }));
        let m = crate::cutout::ScreenMap::new(&st, 1600, 900).unwrap();
        let (u, v) = m.uv(800.0, 450.0).unwrap();
        assert!((u - 80.0).abs() < 0.6 && (v - 45.0).abs() < 0.6);
        // авторазмещение должно поставить часы так, чтобы низ касался объекта, но не вылезал за экран
        let (cx, cy) = place(&st, 1600, 900, 320, 140, 32);
        assert!(cx >= 32 && cx + 320 <= 1600 - 32);
        assert!(cy >= 56 && cy + 140 <= 900);
    }
}
