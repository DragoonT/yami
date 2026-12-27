// Рисование поверхностей шелла: каждая грязная поверхность рисуется заново в логическом холсте,
// при дробном масштабе увеличивается без сглаживания в буфер, размытие и ввод — регионами.
// Кадр, совпавший с уже отданным, композитору не отдаётся (frame_hash).

use crate::app::*;
use crate::gfx::{Canvas, R};
use crate::theme::CLEAR;
use crate::ui::Ui;
use smithay_client_toolkit::{compositor::Region, shell::WaylandSurface, shm::slot::SlotPool};
use std::time::Instant;
use wayland_client::protocol::wl_shm;

impl App {
    // ── рисование ───────────────────────────────────────────────────────────
    pub fn flush(&mut self) {
        // композитор без IPC: отложенные действия с окнами — здесь, на нити Wayland
        if self.st.niri.comp == crate::comp::Comp::Other {
            self.wlr_apply();
        }
        // смена темы: пока прежний экран снимается, новое не рисуем (wave.rs)
        if self.wave.is_some() {
            self.wave_flush();
            if self.wave_holds() {
                let _ = self.conn.flush();
                return;
            }
        }
        self.glide_step();
        // окно на весь экран (игра): что под ним, не рисуем — останется грязным до выхода из него
        let covered = if self.st.game.fullscreen { Some(self.focus_out()) } else { None };
        let under = |s: &Surf| covered.as_deref() == Some(s.output.as_str()) && matches!(s.kind, SKind::Bar | SKind::Widget(_) | SKind::Desktop | SKind::Dock | SKind::Wall | SKind::WallObj | SKind::Title(_) | SKind::Grip(_));
        // всплывашка перерисовывается — значит, её данные поменялись, и размер (строки сетей, устройств,
        // программ трея, время трека) мог тоже; resize_popup ничего не делает, если он тот же
        if self.surfs.values().any(|s| s.kind == SKind::Popup && s.dirty && !s.closing) {
            self.resize_popup();
        }
        let mut ids: Vec<u32> = self.surfs.iter().filter(|(_, s)| s.dirty && s.configured && s.pending_size.is_none() && !s.frame_pending && !under(s) && !matches!(s.kind, SKind::WallFx | SKind::Fireworks | SKind::Wave)).map(|(i, _)| *i).collect();
        // обои отложены в копии (wall_park): поверхность обоев ждёт полную картинку, шторка
        // рисуется сразу (её видят зрители) и станет чёткой, когда та придёт
        if self.st.wall_parked && ids.iter().any(|i| matches!(self.surfs[i].kind, SKind::Wall | SKind::Curtain)) {
            self.wall_need();
            ids.retain(|i| self.surfs[i].kind != SKind::Wall);
        }
        for id in ids {
            self.draw(id);
        }
        for i in 0..self.lock_surfs.len() {
            if self.lock_surfs[i].dirty {
                self.draw_lock(i);
            }
        }
        self.glide_frame();
        self.save_settings_if_changed();
        let _ = self.conn.flush();
    }

    pub(crate) fn draw(&mut self, id: u32) {
        let Some(mut s) = self.surfs.remove(&id) else { return };
        s.dirty = false;
        if s.fresh {
            s.fresh = false;
            s.born = Instant::now();
        }
        // анимация закрытия завершилась: не тратим кадр на рисование и upscale, сразу уничтожаем поверхность
        let group = anim_group(&s.kind);
        let (k, finished) = match s.kind {
            SKind::Modal | SKind::Popup | SKind::Menu | SKind::Dim | SKind::Catcher | SKind::Osd | SKind::EditBar | SKind::Widget(_) | SKind::Dock | SKind::CurtainBadge => reveal_of(&self.st, &s, group),
            _ => (1.0, true),
        };
        if s.closing && finished {
            self.surfs.insert(id, s);
            self.destroy(id);
            return;
        }
        // Dim/Catcher рисуются 1×1 только при наличии wp_viewporter
        let scaled = matches!(s.kind, SKind::Dim | SKind::Catcher | SKind::Hold) && s.viewport.is_some();
        // обои и объект на них — картинка под физические пиксели: рисуется прямо в буфер, без
        // логического холста (уменьшение и увеличение обратно давали «пиксельную» картинку, #83)
        let native = matches!(s.kind, SKind::Wall | SKind::WallObj) && s.viewport.is_some();
        let (bw, bh) = if scaled { (1, 1) } else if native { crate::gfx::phys(s.w, s.h, s.scale) } else { (s.w, s.h) };
        if bw <= 0 || bh <= 0 {
            self.surfs.insert(id, s);
            return;
        }
        // HiDPI: буфер в физических пикселях, холст — логический, потом увеличение
        let (pw, ph) = if scaled || native || s.viewport.is_none() || s.scale == 1.0 { (bw, bh) } else { crate::gfx::phys(bw, bh, s.scale) };
        if pw <= 0 || ph <= 0 {
            self.surfs.insert(id, s);
            return;
        }
        let up = (pw, ph) != (bw, bh);
        // SlotPool выравнивает каждый слот до 64 байт; без выравнивания двойной буфер может
        // не влезть и неожиданно удвоить пул на втором кадре
        let Some(need) = (pw as usize).checked_mul(ph as usize).and_then(|n| n.checked_mul(4)).map(|n| n.next_multiple_of(64)) else {
            self.surfs.insert(id, s);
            return;
        };
        let single = matches!(s.kind, SKind::Wall | SKind::WallObj | SKind::Curtain | SKind::EditGrid);
        if s.pool.as_ref().is_none_or(|p| p.len() < need || (single && p.len() > need) || p.len() > need.saturating_mul(4)) {
            let cap = if single {
                need
            } else {
                let Some(c) = need.checked_mul(2) else {
                    self.surfs.insert(id, s);
                    return;
                };
                c
            };
            s.pool = SlotPool::new(cap, &self.shm).ok();
        }
        s.used = Instant::now();
        let Some(pool) = s.pool.as_mut() else {
            self.surfs.insert(id, s);
            return;
        };
        let Some(stride) = pw.checked_mul(4) else {
            self.surfs.insert(id, s);
            return;
        };
        let Ok((buffer, bytes)) = pool.create_buffer(pw, ph, stride, wl_shm::Format::Argb8888) else {
            self.surfs.insert(id, s);
            return;
        };
        if bytes.as_ptr().align_offset(std::mem::align_of::<u32>()) != 0 {
            self.surfs.insert(id, s);
            return;
        }
        let (out_ptr, out_len) = (bytes.as_mut_ptr() as *mut u32, bytes.len() / 4);
        let mut scratch = std::mem::take(&mut self.scratch);
        let buf: &mut [u32] = if up {
            let Some(log_len) = (bw as usize).checked_mul(bh as usize) else {
                self.surfs.insert(id, s);
                return;
            };
            scratch.clear();
            scratch.resize(log_len, 0);
            &mut scratch
        } else {
            unsafe { std::slice::from_raw_parts_mut(out_ptr, out_len) }
        };
        let ptr = self.ptr.filter(|p| p.0 == id).map(|p| (p.1, p.2));
        let down = self.press.as_ref().map(|p| p.sid == id && p.button == 0x110).unwrap_or(false);
        let blur: Vec<R>;
        let photos;
        {
            let mut ui = Ui {
                cv: Canvas::new(buf, bw, bh),
                f: &mut self.res.fonts,
                ic: &mut self.res.icons,
                t: self.st.t,
                zones: vec![],
                ptr,
                down,
                anim: !finished,
                blink: self.st.blink,
                tr: crate::i18n::tr,
            };
            ui.cv.clear(CLEAR);
            let st = &self.st;
            // появление: проявление узором группы (настройки → анимации) + всплытие
            let style = yami_px::gfx::Reveal::from_id(st.set.reveal_for(group, s.closing));
            let rise = match s.kind {
                SKind::Modal | SKind::Popup => 12,
                SKind::Widget(_) => crate::widgets::RISE,
                SKind::Osd => crate::notif::OSD_RISE,
                SKind::EditBar | SKind::CurtainBadge => 8,
                SKind::Menu => 4,
                _ => 0,
            };
            ui.cv.opacity = (0.35 + 0.65 * k).min(1.0);
            // без движения — сразу на своём месте, только проявление
            let moves = st.set.anims.get(group).is_none_or(|a| a.motion);
            ui.cv.oy = if moves { rise - ((1.0 - k) * rise as f32).round() as i32 } else { rise };
            if moves && !s.closing && s.kind == SKind::Popup && st.popup_is("peek") {
                // выпрыгивает из бара: пролетает место на пару пикселей и садится обратно
                let t = -(1.0 - k).max(0.0).cbrt();
                ui.cv.oy = ((1.0 + 4.2 * t.powi(3) + 3.2 * t * t) * rise as f32).round() as i32;
            }
            let (w, h) = (s.w, s.h - rise);
            // док выезжает из-за своего края
            if s.kind == SKind::Dock && moves {
                let d = ((1.0 - k) * 18.0).round() as i32;
                (ui.cv.ox, ui.cv.oy) = match st.set.dock_side.as_str() {
                    "top" => (0, -d),
                    "left" => (-d, 0),
                    "right" => (d, 0),
                    _ => (0, d),
                };
            }
            match &s.kind {
                SKind::Wall => crate::wall::draw(&mut ui, st, &s.output, bw, bh, bw as f32 / s.w.max(1) as f32),
                SKind::WallObj => crate::wallobj::draw(&mut ui, st, bw, bh),
                SKind::Desktop => crate::desktop::draw(&mut ui, st, &s.output, w, h),
                SKind::DeskName => crate::desktop::draw_name(&mut ui, st, w),
                SKind::Bar => crate::bar::draw(&mut ui, st, &s.output, w, h),
                SKind::Dim => {
                    // затемнение цветом фона темы, а не чёрным: стол остаётся виден
                    let a = if matches!(st.modal, Some(crate::app::Modal::Settings | crate::app::Modal::Walls)) { st.set.dim * 0.7 } else { st.set.dim };
                    ui.cv.opacity = 1.0;
                    ui.cv.oy = 0;
                    ui.cv.clear(st.t.bg.alpha(a * k));
                }
                SKind::Catcher | SKind::Hold => {}
                SKind::Modal => match st.modal {
                    Some(Modal::Launcher) => crate::launcher::draw(&mut ui, st, w, h),
                    Some(Modal::Power) => crate::power::draw(&mut ui, st, w, h),
                    Some(Modal::Settings) => crate::settings::draw(&mut ui, st, w, h),
                    Some(Modal::Reply) => crate::reply::draw(&mut ui, st, w, h),
                    Some(Modal::Walls) => crate::walls::draw(&mut ui, st, w, h),
                    Some(Modal::Emoji) => crate::emoji::draw(&mut ui, st, w, h),
                    Some(Modal::MaskEdit) => crate::maskedit::draw(&mut ui, st, w, h),
                    None => {}
                },
                SKind::Popup => crate::popups::draw(&mut ui, st, w, h),
                SKind::Menu => crate::menu::draw(&mut ui, st, w, h),
                SKind::Notifs => crate::notif::draw(&mut ui, st, w, h),
                SKind::Osd => crate::notif::draw_osd(&mut ui, st, w, h),
                SKind::Widget(wid) => crate::widgets::draw(&mut ui, st, *wid, w, h),
                SKind::Title(win) => crate::titles::draw(&mut ui, st, *win, w, h),
                SKind::Grip(win) => crate::titles::draw_grip(&mut ui, st, *win, w, h),
                SKind::EditBar => crate::widgets::draw_editbar(&mut ui, st, w, h),
                SKind::EditGrid => crate::widgets::draw_grid(&mut ui, st, w, h),
                SKind::Dock => {
                    crate::dock::draw(&mut ui, st, w, h, !s.closing, &s.zones);
                    // ввод ловят панель и значки; запас под рост и подпись пропускает мышь в окно под доком
                    if !s.closing {
                        s.input = Some(ui.zones.iter().map(|z| z.r).collect());
                    }
                }
                SKind::DockDrag => crate::dock::draw_drag(&mut ui, st, w, h),
                SKind::Snap => crate::titles::draw_snap(&mut ui, w, h),
                SKind::DockEdge | SKind::WallFx | SKind::Fireworks | SKind::Wave => {}
                SKind::Curtain => crate::curtain::draw(&mut ui, st, &s.output, w, h),
                SKind::CurtainBadge => crate::curtain::draw_badge(&mut ui, w, h),
            }
            // развёртка — только панели: не обои, не оверлей скриншота, не шторка
            if st.set.scanlines && !matches!(s.kind, SKind::Dim | SKind::Catcher | SKind::Hold | SKind::Wall | SKind::WallObj | SKind::Desktop | SKind::DeskName | SKind::EditGrid | SKind::Curtain | SKind::CurtainBadge | SKind::DockEdge | SKind::DockDrag | SKind::Snap | SKind::Title(_) | SKind::Grip(_)) {
                ui.cv.scanlines(if st.t.light { 0.06 } else { 0.22 });
            }
            if k < 1.0 && !matches!(s.kind, SKind::Dim | SKind::Catcher) {
                ui.cv.dissolve_as(k, 2, style, st.set.reveal_grain);
            }
            // размытие — с первой трети проявления (#18: раньше ждало конца анимации и появлялось
            // рывком): под почти пустыми клетками ещё не нужно, дальше идёт вместе с панелью
            // (прямоугольники размытия сдвигаются с её всплытием); при закрытии гаснет так же
            blur = if !st.set.blur_on() || k < 0.35 {
                vec![]
            } else if let SKind::Title(_) = s.kind {
                s.input.clone().unwrap_or_else(|| vec![R::new(0, 0, s.w, s.h)])
            } else {
                std::mem::take(&mut ui.cv.blur)
            };
            photos = std::mem::take(&mut ui.cv.photos);
            s.zones = std::mem::take(&mut ui.zones);
            s.anim = ui.anim;
        }
        // тот же кадр, что уже у композитора (часы без секунд, датчики не сдвинулись): не отдавать —
        // композитору нечего пересобирать. Обои, скриншот и шторка рисуются один раз и так
        let hash = if s.anim || matches!(s.kind, SKind::Wall | SKind::WallObj | SKind::Curtain) { 0 } else { frame_hash(buf, [s.w, s.h, pw, ph]) };
        if hash != 0 && hash == s.drawn && s.input == s.input_set && blur == s.blur_set {
            drop(buffer);
            self.scratch = if scratch.capacity() > 1 << 20 { Vec::new() } else { scratch };
            self.surfs.insert(id, s);
            return;
        }
        s.drawn = hash;
        if up {
            let dst = unsafe { std::slice::from_raw_parts_mut(out_ptr, out_len) };
            crate::gfx::upscale(&scratch, bw, bh, dst, pw, ph);
            // обложки — в физических пикселях, а не увеличенными клетками
            yami_px::photo::sharpen(&photos, &scratch, (bw, bh), dst, (pw, ph));
        }
        // большой холст (обои, шторка) не держим; временный HiDPI-холст сохраняем только пока идёт анимация
        let keep_big = s.anim && !matches!(s.kind, SKind::Wall | SKind::WallObj | SKind::Curtain);
        self.scratch = if scratch.capacity() > 1 << 20 && !keep_big { Vec::new() } else { scratch };
        let surf = s.layer.wl_surface().clone();
        if let Some(vp) = &s.viewport {
            vp.set_destination(s.w.max(1), s.h.max(1));
        }
        surf.damage_buffer(0, 0, pw, ph);
        // поверхность ввода (заголовки окон: только видимые куски)
        if s.input != s.input_set {
            if let Ok(r) = Region::new(&self.compositor) {
                if let Some(rects) = &s.input {
                    for q in rects {
                        r.add(q.x, q.y, q.w, q.h);
                    }
                    surf.set_input_region(Some(r.wl_region()));
                } else {
                    surf.set_input_region(None);
                }
            }
            s.input_set = s.input.clone();
        }
        if blur != s.blur_set {
            if let Some(mgr) = &self.fx_mgr {
                let fx = s.fx.get_or_insert_with(|| mgr.get_background_effect(&surf, &self.qh, ()));
                if blur.is_empty() {
                    fx.set_blur_region(None);
                } else if let Ok(r) = Region::new(&self.compositor) {
                    for q in &blur {
                        r.add(q.x, q.y, q.w, q.h);
                    }
                    fx.set_blur_region(Some(r.wl_region()));
                }
            }
            s.blur_set = blur;
        }
        // виджеты просят кадр всегда: закрытые окнами они ждут его и не рисуют эквалайзер впустую
        // под курсором тоже: мышь шлёт до 1000 движений в секунду, рисовать столько же незачем
        let wants_frame = s.anim || self.ptr.is_some_and(|p| p.0 == id) || matches!(s.kind, SKind::Wall | SKind::WallObj | SKind::Curtain | SKind::Widget(_));
        if wants_frame {
            surf.frame(&self.qh, surf.clone());
            s.frame_pending = true;
        }
        let _ = buffer.attach_to(&surf);
        s.layer.commit();
        // обои и шторка рисуются один раз: буфер у композитора, свой не держим
        if matches!(s.kind, SKind::Wall | SKind::WallObj | SKind::Curtain) {
            s.release_pool = true;
        }
        let curtain = (s.kind == SKind::Curtain).then(|| s.output.clone());
        self.surfs.insert(id, s);
        if let Some(out) = curtain {
            self.curtain_drawn(id, &out);
        }
    }
}

/// буфер меньше этого не стоит возни: бар и доки рисуются каждую минуту
const IDLE_POOL: usize = 512 << 10;
const IDLE: std::time::Duration = std::time::Duration::from_secs(3);

impl App {
    /// вернуть память больших поверхностей, которые стоят без движения. Пул растёт до четырёх кадров
    /// (рабочий стол на весь экран — 32 МБ) и раньше так и держался до закрытия; кадр на экране живёт
    /// у композитора, а новый пул — один вызов memfd
    pub(crate) fn pools_rest(&mut self) {
        for s in self.surfs.values_mut() {
            let idle = s.configured && !s.dirty && !s.anim && !s.frame_pending && s.used.elapsed() > IDLE;
            // частицы (festive.rs) дописывают свой кадр, им буфер нужен целым
            if idle && !matches!(s.kind, SKind::WallFx | SKind::Fireworks | SKind::Wave) && s.pool.as_ref().is_some_and(|p| p.len() > IDLE_POOL) {
                s.pool = None;
            }
        }
    }
}

/// отпечаток кадра: размер и пиксели (FNV по 64-битным словам — на бар ~30 мкс)
fn frame_hash(px: &[u32], dims: [i32; 4]) -> u64 {
    // FNV-1a по 8-байтным словам, а не по байтам: кадр — сотни килобайт, умножений в 8 раз меньше
    let mut h = yami_px::FNV0;
    let mut eat = |v: u64| h = (h ^ v).wrapping_mul(0x0000_0100_0000_01b3);
    for d in dims {
        eat(d as u32 as u64);
    }
    let (chunks, rem) = px.as_chunks::<2>();
    for c in chunks {
        eat(c[0] as u64 | (c[1] as u64) << 32);
    }
    for c in rem {
        eat(*c as u64);
    }
    h | 1
}

/// группа анимаций поверхности (config::ANIM_GROUPS); шторка — как окна
pub fn anim_group(k: &SKind) -> &'static str {
    match k {
        SKind::Popup | SKind::Catcher => "popups",
        SKind::Menu => "menus",
        SKind::Osd => "notifs",
        SKind::Widget(_) | SKind::EditBar => "widgets",
        SKind::Dock => "dock",
        _ => "windows",
    }
}

pub fn reveal_of(st: &State, s: &Surf, group: &str) -> (f32, bool) {
    if !st.set.anim() || st.set.reveal_for(group, s.closing) == "none" {
        return (if s.closing { 0.0 } else { 1.0 }, true);
    }
    // закрытие быстрее открытия
    let dur = st.set.anim_ms(group) * if s.closing { 0.7 } else { 1.0 };
    let t = (s.born.elapsed().as_secs_f32() * 1000.0 / dur).min(1.0);
    // открытие: быстро и мягко садится (ease-out cubic); закрытие: разгоняется (ease-in)
    let k = if s.closing { 1.0 - t * t } else { 1.0 - (1.0 - t).powi(3) };
    (k, t >= 1.0)
}
