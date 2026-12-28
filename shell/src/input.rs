// Ввод: мышь (зоны, перетаскивание, колесо; оверлей скриншота — первым) и клавиатура (той
// поверхности, у которой фокус).

use crate::app::*;
use crate::ui::{Act, Cur, Field, Zone};
use crate::audio;

use smithay_client_toolkit::{
    seat::{
        keyboard::{KeyEvent, Keysym, Modifiers},
        pointer::{PointerEvent, PointerEventKind},
    },
    shell::WaylandSurface,
};
use std::time::{Duration, Instant};
use wayland_client::protocol::wl_surface;
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape;

impl App {
    // ── ввод ────────────────────────────────────────────────────────────────
    pub(crate) fn zone_at(&self, sid: u32, x: f64, y: f64) -> Option<Zone> {
        let zones = if sid >= LOCK_BASE {
            self.lock_surfs.get((sid - LOCK_BASE) as usize).map(|l| &l.zones)
        } else {
            self.surfs.get(&sid).map(|s| &s.zones)
        }?;
        zones.iter().rev().find(|z| z.r.contains(x, y)).cloned()
    }

    /// курсор над зоной: у краёв окна настроек — своя стрелка
    fn zone_cursor(&mut self, z: Option<&Zone>) {
        match z.map(|z| (&z.act, z.cur)) {
            Some((Act::MSize(1), _)) => self.set_shape(Shape::EwResize),
            Some((Act::MSize(2), _)) => self.set_shape(Shape::NsResize),
            Some((_, c)) => self.set_cursor(c),
            None => self.set_cursor(Cur::Default),
        }
    }

    pub(crate) fn set_cursor(&mut self, c: Cur) {
        self.set_shape(match c {
            Cur::Default => Shape::Default,
            Cur::Pointer => Shape::Pointer,
            Cur::Grab => Shape::Grabbing,
            Cur::Text => Shape::Text,
            Cur::Resize => Shape::SeResize,
        });
    }

    fn set_shape(&mut self, shape: Shape) {
        if self.cursor_now == Some(shape) {
            return;
        }
        self.cursor_now = Some(shape);
        if let Some(d) = &self.cursor_dev {
            d.set_shape(self.enter_serial, shape);
        }
    }

    pub(crate) fn surf_of(&self, s: &wl_surface::WlSurface) -> Option<u32> {
        if let Some((i, _)) = self.surfs.iter().find(|(_, x)| x.layer.wl_surface() == s) {
            return Some(*i);
        }
        self.lock_surfs.iter().position(|l| l.surface() == Some(s)).map(|i| LOCK_BASE + i as u32)
    }

    pub(crate) fn mark(&mut self, sid: u32) {
        if sid >= LOCK_BASE {
            if let Some(l) = self.lock_surfs.get_mut((sid - LOCK_BASE) as usize) {
                l.dirty = true;
            }
        } else if let Some(s) = self.surfs.get_mut(&sid) {
            s.dirty = true;
        }
    }

    pub fn surf_kind(&self, sid: u32) -> Option<SKind> {
        self.surfs.get(&sid).map(|s| s.kind.clone())
    }

    pub(crate) fn on_pointer(&mut self, e: &PointerEvent) {
        let Some(sid) = self.surf_of(&e.surface) else { return };
        if self.surf_kind(sid) == Some(SKind::Hold) {
            self.win_drag_pointer(sid, e);
            return;
        }
        if self.surf_kind(sid) == Some(SKind::Wave) {
            self.wave_pointer(sid, e);
            return;
        }
        let (x, y) = e.position;
        match e.kind {
            PointerEventKind::Enter { serial } => {
                if matches!(self.surf_kind(sid), Some(SKind::Dock | SKind::DockEdge)) {
                    self.dock_hover(true);
                }
                if serial != 0 {
                    self.enter_serial = serial;
                    self.cursor_now = None;
                    let z = self.zone_at(sid, x, y);
                    self.zone_cursor(z.as_ref());
                }
                self.ptr = Some((sid, x, y));
                self.peek_over();
                self.mark(sid);
                if let Some(SKind::Notifs) = self.surf_kind(sid) {
                    self.st.notifs.hover = true;
                }
            }
            PointerEventKind::Leave { .. } => {
                if matches!(self.surf_kind(sid), Some(SKind::Dock | SKind::DockEdge)) {
                    self.dock_hover(false);
                }
                if self.ptr.map(|p| p.0) == Some(sid) {
                    self.ptr = None;
                }
                self.peek_over();
                self.mark(sid);
                if let Some(SKind::Notifs) = self.surf_kind(sid) {
                    self.st.notifs.hover = false;
                    self.st.notifs.resume();
                }
            }
            PointerEventKind::Motion { .. } => {
                let before = self.ptr.and_then(|p| if p.0 == sid { self.zone_at(sid, p.1, p.2) } else { None });
                self.ptr = Some((sid, x, y));
                if self.press.as_ref().is_some_and(|p| p.button == 0x110 || (p.act == Act::MaskCanvas && p.button == 0x111)) {
                    self.on_drag(x, y);
                    return;
                }
                if self.st.modal == Some(Modal::MaskEdit) {
                    self.mark(sid);
                }
                let after = self.zone_at(sid, x, y);
                self.zone_cursor(after.as_ref());
                // волна дока идёт за курсором, а не только от значка к значку
                if self.st.set.dock_anim != "none" && self.surf_kind(sid) == Some(SKind::Dock) {
                    self.mark(sid);
                }
                if before.as_ref().map(|z| (&z.act, z.r)) != after.as_ref().map(|z| (&z.act, z.r)) {
                    self.mark(sid);
                    if let Some(z) = &after {
                        self.on_hover(&z.act);
                    }
                    self.peek_over();
                }
            }
            PointerEventKind::Press { button, serial, .. } => {
                self.ptr = Some((sid, x, y));
                if serial != 0 {
                    (self.press_serial, self.sel_serial) = (serial, serial);
                }
                // нажатие пришло нам — значит, прежнее перетаскивание композитор так и не начал
                self.dnd_out_done();
                // не перебиваем активное нажатие/перетаскивание другой кнопкой мыши
                if self.press.is_some() {
                    return;
                }
                // щелчок мимо поля имени — имя принято, как в любом файловом менеджере
                if self.st.desk.renaming.is_some() && self.surf_kind(sid) != Some(SKind::DeskName) {
                    self.desktop_rename_commit();
                }
                let z = self.zone_at(sid, x, y);
                let (sx, sy) = self.surfs.get(&sid).map(|s| s.applied).unwrap_or((0, 0));
                if let Some(z) = z {
                    // тащим от того места, где поверхность реально стоит (для ресайза виджета — его исходный размер)
                    let start = match z.act {
                        Act::WResize(_) => self.surfs.get(&sid).map(|s| ((s.w - 4).max(120), (s.h - 4).max(56))).unwrap_or((300, 120)),
                        Act::MSize(_) => self.surfs.get(&sid).map(|s| (s.w, s.h - crate::settings::RISE)).unwrap_or(crate::settings::SIZE),
                        // ползунок прокрутки: где он был в момент нажатия
                        Act::SBar(k) => (self.scroll_state(k).0, 0),
                        _ => (sx, sy),
                    };
                    self.press = Some(Press { sid, act: z.act.clone(), button, x, y, zone: z.r, ax: x + sx as f64, ay: y + sy as f64, moved: false, start, origin: (sx, sy) });
                    if z.act == Act::MaskCanvas && matches!(button, 0x110 | 0x111) {
                        self.maskedit_press(x, y, button);
                    } else if z.act == Act::DeskName {
                        self.desk_name_place(x, self.mods.shift);
                    } else if z.act.is_drag() && button == 0x110 {
                        // в режиме «стол» сразу фокусируем и поднимаем окно при нажатии на заголовок/ручку (#69)
                        if let Act::TDrag(id) | Act::TSize(id) = z.act {
                            self.st.niri.focus_window(id);
                        }
                        self.on_drag(x, y);
                        // значок дока до первого сдвига — просто нажатая кнопка
                        if !matches!(z.act, Act::DockItem(_) | Act::DeskItem(_) | Act::DeskBg | Act::ShelfTile(_)) {
                            match z.act {
                                Act::MSize(_) | Act::SBar(_) => self.zone_cursor(Some(&z)),
                                Act::TSize(_) | Act::WResize(_) => self.set_cursor(Cur::Resize),
                                _ => self.set_cursor(Cur::Grab),
                            }
                        }
                    }
                } else {
                    // клик мимо панели — по затемнению или ловцу: закрыть
                    match self.surf_kind(sid) {
                        Some(SKind::Dim) if self.st.modal == Some(Modal::Walls) => self.walls_back(),
                        // щелчок мимо мастера не закрывает его: сначала вопрос
                        Some(SKind::Dim) if self.st.welcome.is_some() => self.welcome_ask(),
                        Some(SKind::Dim) => self.close_modal(),
                        Some(SKind::Catcher) => {
                            self.close_popup();
                            self.close_menu();
                        }
                        _ => {}
                    }
                }
                self.mark(sid);
            }
            PointerEventKind::Release { button, .. } => {
                if self.press.as_ref().is_some_and(|p| p.button != button) {
                    return;
                }
                let p = self.press.take();
                self.mark(sid);
                if let Some(p) = p {
                    if p.act.is_drag() {
                        // рука дрогнула на значке дока или порядок заперт — это всё ещё щелчок
                        let tap = matches!(p.act, Act::DockItem(_)) && self.st.dock.drag.borrow().is_none();
                        self.on_drag_end(&p);
                        if p.moved && !tap {
                            return;
                        }
                    }
                    let z = self.zone_at(sid, x, y);
                    // значок дока под волной и капли полки двигаются между нажатием и отпусканием
                    let live = matches!(p.act, Act::DockItem(_) | Act::DockLauncher | Act::DockTrash | Act::DockBg | Act::DeskItem(_)) || self.surf_kind(sid) == Some(SKind::Shelf);
                    if z.is_some_and(|z| z.act == p.act && (live || z.r == p.zone)) && p.button == button {
                        let double = matches!(&self.last_click, Some((a, t)) if *a == p.act && t.elapsed() < Duration::from_millis(350));
                        self.last_click = Some((p.act.clone(), Instant::now()));
                        self.on_click(p.act, button, sid, p.zone, double);
                    }
                }
            }
            PointerEventKind::Axis { vertical, .. } => {
                let d = if vertical.discrete != 0 { vertical.discrete as f64 } else if vertical.value120 != 0 { vertical.value120 as f64 / 120.0 } else { vertical.absolute / 15.0 };
                if d.abs() < 0.01 {
                    return;
                }
                if let Some(z) = self.zone_at(sid, x, y) {
                    let d = if d > 0.0 { 1 } else { -1 };
                    // окно настроек: колесо листает вкладку, если есть куда (ползунки и числа под
                    // курсором не меняются сами, пока листаешь); листать нечего — как раньше
                    let settings = self.st.modal == Some(crate::app::Modal::Settings) && self.surfs.get(&sid).is_some_and(|s| s.kind == SKind::Modal);
                    if settings && matches!(z.act, Act::SSideScroll | Act::SBar(1) | Act::STab(_)) {
                        self.settings_side_scroll(d);
                    } else if !(settings && self.settings_scroll(d)) {
                        self.on_wheel(z.act, d);
                    }
                }
            }
        }
    }

    // ── сенсорный экран (wl_touch, #64) ───────────────────────────────────────
    pub(crate) fn on_touch_down(&mut self, surface: &wl_surface::WlSurface, id: i32, (x, y): (f64, f64)) {
        if self.touch_pt.is_some() {
            return;
        }
        let Some(sid) = self.surf_of(surface) else { return };
        self.touch_pt = Some((id, sid, x, y, y, false));
        let enter = PointerEvent { surface: surface.clone(), position: (x, y), kind: PointerEventKind::Enter { serial: 0 } };
        self.on_pointer(&enter);
        let press = PointerEvent { surface: surface.clone(), position: (x, y), kind: PointerEventKind::Press { time: 0, button: 0x110, serial: 0 } };
        self.on_pointer(&press);
    }

    pub(crate) fn on_touch_motion(&mut self, id: i32, (x, y): (f64, f64)) {
        let Some((tid, sid, x0, y0, last_y, scrolling)) = self.touch_pt else { return };
        if tid != id {
            return;
        }
        let is_drag = self.press.as_ref().is_some_and(|p| p.act.is_drag());
        if is_drag {
            self.ptr = Some((sid, x, y));
            self.on_drag(x, y);
            return;
        }
        let mut sc = scrolling;
        if !sc && (y - y0).abs() > 14.0 && (y - y0).abs() > (x - x0).abs() {
            sc = true;
            // прокрутка пальцем отменяет нажатие, чтобы при отпускании не сработала кнопка
            self.press = None;
        }
        if sc {
            let dy = last_y - y;
            if dy.abs() >= 24.0 {
                let d = if dy > 0.0 { 1 } else { -1 };
                let settings = self.st.modal == Some(Modal::Settings) && self.surfs.get(&sid).is_some_and(|s| s.kind == SKind::Modal);
                if let Some(z) = self.zone_at(sid, x, y) {
                    if settings && matches!(z.act, Act::SSideScroll | Act::SBar(1) | Act::STab(_)) {
                        self.settings_side_scroll(d);
                    } else if !(settings && self.settings_scroll(d)) {
                        self.on_wheel(z.act, d);
                    }
                } else if settings {
                    self.settings_scroll(d);
                }
                self.touch_pt = Some((tid, sid, x0, y0, y, true));
            } else {
                self.touch_pt = Some((tid, sid, x0, y0, last_y, true));
            }
            return;
        }
        self.ptr = Some((sid, x, y));
        self.mark(sid);
    }

    pub(crate) fn on_touch_up(&mut self, id: i32) {
        let Some((tid, sid, _, _, _, scrolled)) = self.touch_pt else { return };
        if tid != id {
            return;
        }
        self.touch_pt = None;
        let pos = self.ptr.filter(|p| p.0 == sid).map(|p| (p.1, p.2)).unwrap_or((0.0, 0.0));
        if !scrolled {
            if let Some(surface) = self.surfs.get(&sid).map(|s| s.layer.wl_surface().clone()).or_else(|| {
                (sid >= LOCK_BASE).then(|| self.lock_surfs.get((sid - LOCK_BASE) as usize).and_then(|l| l.surface().cloned())).flatten()
            }) {
                let rel = PointerEvent { surface: surface.clone(), position: pos, kind: PointerEventKind::Release { time: 0, button: 0x110, serial: 0 } };
                self.on_pointer(&rel);
                let leave = PointerEvent { surface, position: pos, kind: PointerEventKind::Leave { serial: 0 } };
                self.on_pointer(&leave);
            }
        } else {
            self.press = None;
            if let Some(surface) = self.surfs.get(&sid).map(|s| s.layer.wl_surface().clone()).or_else(|| {
                (sid >= LOCK_BASE).then(|| self.lock_surfs.get((sid - LOCK_BASE) as usize).and_then(|l| l.surface().cloned())).flatten()
            }) {
                let leave = PointerEvent { surface, position: pos, kind: PointerEventKind::Leave { serial: 0 } };
                self.on_pointer(&leave);
            }
        }
        if self.ptr.map(|p| p.0) == Some(sid) {
            self.ptr = None;
        }
        self.mark(sid);
    }

    pub(crate) fn on_touch_cancel(&mut self) {
        if let Some((_, sid, _, _, _, _)) = self.touch_pt.take() {
            self.press = None;
            if let Some(surface) = self.surfs.get(&sid).map(|s| s.layer.wl_surface().clone()).or_else(|| {
                (sid >= LOCK_BASE).then(|| self.lock_surfs.get((sid - LOCK_BASE) as usize).and_then(|l| l.surface().cloned())).flatten()
            }) {
                let leave = PointerEvent { surface, position: (0.0, 0.0), kind: PointerEventKind::Leave { serial: 0 } };
                self.on_pointer(&leave);
            }
            if self.ptr.map(|p| p.0) == Some(sid) {
                self.ptr = None;
            }
            self.mark(sid);
        }
    }

    pub(crate) fn on_drag(&mut self, x: f64, y: f64) {
        let Some(p) = self.press.as_mut() else { return };
        if (x - p.x).abs() + (y - p.y).abs() > 3.0 {
            p.moved = true;
        }
        let sid = p.sid;
        let act = p.act.clone();
        let (zone, moved, from) = (p.zone, p.moved, (p.x, p.y));
        let (sx, sy) = if crate::comp::grab_keeps_origin() { p.origin } else { self.surfs.get(&sid).map(|s| s.applied).unwrap_or(p.origin) };
        let ax = x + sx as f64;
        let ay = y + sy as f64;
        let (dx, dy) = (ax - p.ax, ay - p.ay);
        let start = p.start;
        let frac = ((x - zone.x as f64) / zone.w.max(1) as f64).clamp(0.0, 1.0) as f32;
        match act {
            Act::SSlider(key, from, to, seg) => {
                let f = (frac * seg as f32).ceil() / seg as f32;
                self.slider_set(key, from + f * (to - from));
            }
            Act::VolSlider => {
                let max = if self.st.set.vol_boost { 1.5 } else { 1.0 };
                audio::set_volume(frac as f64 * max);
            }
            Act::Bright(-1) => self.control_drag(&Act::CtlBright, frac),
            Act::Bright(i) => self.ddc_drag(i as usize, frac),
            // панель управления: горизонтальные ползунки с заливкой от значка слева
            Act::CtlVol | Act::CtlBright => {
                let left = (zone.x + 2 + crate::control::HSLIDER_ICON_W) as f64;
                let span = (zone.w - 4 - crate::control::HSLIDER_ICON_W).max(1) as f64;
                let fx = ((x - left) / span).clamp(0.0, 1.0) as f32;
                self.control_drag(&act, fx);
            }
            Act::MicSlider => audio::set_mic(frac as f64),
            Act::AppVol(i) => audio::set_stream(i, frac as f64),
            Act::MediaSeek => {
                // остальные карточки плеера догонят при отпускании (on_drag_end)
                if self.st.seek != Some(frac) {
                    self.st.seek = Some(frac);
                    self.mark(sid);
                }
            }
            Act::TDrag(win) => {
                if p.moved {
                    self.held_at = Some((x, y));
                    self.title_drag(win, sid, start, dx, dy);
                    self.title_snap(sid, ax, ay);
                }
                return;
            }
            Act::TSize(win) => {
                if p.moved {
                    self.held_at = Some((x, y));
                    self.grip_drag(win, sid, start, dx, dy);
                }
                return;
            }
            Act::MDrag => {
                if p.moved {
                    self.modal_drag(sid, dx, dy);
                }
                return;
            }
            Act::MSize(side) => {
                if p.moved {
                    let (lx, ly) = (x - p.x, y - p.y);
                    self.modal_resize(sid, side, start, lx, ly);
                }
                return;
            }
            Act::SBar(k) => {
                self.scroll_drag(k, zone, start.0, from.1, y);
                return;
            }
            Act::SModDrag(..) | Act::SModNew(_) => {
                if p.moved {
                    let press = (p.x, p.y);
                    self.bar_drag(&act, zone, press, x, y);
                }
                return;
            }
            Act::MaskCanvas => {
                self.maskedit_drag(x, y);
                return;
            }
            Act::DockItem(id) => {
                if p.moved {
                    self.dock_drag(&id, sid, x, y);
                }
                self.mark(sid);
                return;
            }
            Act::DeskItem(key) => {
                if moved {
                    self.desktop_drag(&key, from, x, y);
                }
                return;
            }
            Act::ShelfTile(i) => {
                if p.moved && self.dnd.offer.is_none() {
                    self.shelf_drag(i);
                }
                return;
            }
            Act::DeskBg => {
                if moved {
                    self.desk_band(from, x, y);
                }
                return;
            }
            Act::DeskName => {
                if moved {
                    self.desk_name_place(x, true);
                }
                return;
            }
            Act::DispDrag(i) => {
                if p.moved {
                    self.disp_drag(i, dx, dy);
                }
                return;
            }
            Act::WResize(id) => {
                if p.moved {
                    let step = if self.mods.shift { 2 } else { 8 };
                    let (lx, ly) = (x - p.x, y - p.y);
                    let Some((out, sx, sy)) = self.surfs.get(&sid).map(|s| (s.output.clone(), s.margin.0, s.margin.1)) else { return };
                    let (ow, oh) = self.output_size(&out);
                    let (min_w, min_h) = self.st.set.widgets.iter().find(|w| w.id == id).map_or((160, 64), crate::widgets::min_size);
                    let max_w = (ow - sx - 4).clamp(min_w, 1600);
                    let max_h = (oh - sy - 4).clamp(min_h, 1000);
                    let nw = (((start.0 as f64 + lx).round() as i32) / step * step).clamp(min_w, max_w);
                    let nh = (((start.1 as f64 + ly).round() as i32) / step * step).clamp(min_h, max_h);
                    let changed = if let Some(w) = self.st.set.widget_mut(id) {
                        let ch = w.w != nw || w.h != nh;
                        w.w = nw;
                        w.h = nh;
                        ch
                    } else {
                        false
                    };
                    if changed {
                        if let Some(s) = self.surfs.get_mut(&sid) {
                            s.layer.set_size((nw + 4) as u32, (nh + 4) as u32);
                            s.layer.commit();
                            s.dirty = true;
                        }
                    }
                }
                return;
            }
            Act::WDrag(id) => {
                if p.moved {
                    let (nx, ny) = ((start.0 as f64 + dx).round() as i32, (start.1 as f64 + dy).round() as i32);
                    let Some((out, ww, wh)) = self.surfs.get(&sid).map(|s| (s.output.clone(), s.w, s.h)) else { return };
                    let (ow, oh) = self.output_size(&out);
                    // Shift — без магнитов, по 2 px; иначе видимая часть липнет к краям, кресту, барам,
                    // соседям и сетке (widgets::snap)
                    let (nx, ny, cross) = if self.mods.shift {
                        (nx / 2 * 2, ny / 2 * 2, (false, false))
                    } else {
                        use crate::widgets::{visible, RISE};
                        let v = visible(nx, ny, ww, wh);
                        let (bt, br, bb, bl) = self.bar_reserve(&out);
                        let (bars, bars_x) = ([bt, oh - bb], [bl, ow - br]);
                        let others: Vec<crate::gfx::R> = self.surfs.iter().filter(|(k, s)| **k != sid && matches!(s.kind, SKind::Widget(_)) && !s.closing && s.output == out).map(|(_, s)| visible(s.margin.0, s.margin.1, s.w, s.h)).collect();
                        let (vx, vy, cross) = crate::widgets::snap(v.x, v.y, v.w, v.h, ow, oh, &bars, &bars_x, &others);
                        (vx, vy - RISE, cross)
                    };
                    let (x0, x1, y0, y1) = self.widget_bounds(&out, ww, wh);
                    let (nx, ny) = (nx.clamp(x0, x1), ny.clamp(y0, y1));
                    if self.st.snap_cross != cross {
                        self.st.snap_cross = cross;
                        self.dirty(&SKind::EditGrid);
                    }
                    if let Some(w) = self.st.set.widget_mut(id) {
                        w.x = nx;
                        w.y = ny;
                    }
                    // двигаем только эту поверхность, без перерисовки и без записи настроек
                    self.move_surface(sid, nx, ny);
                }
                return;
            }
            _ => {}
        }
        self.mark(sid);
    }

    /// сдвинуть поверхность; положение считается применённым, когда композитор ответит на sync
    pub fn move_surface(&mut self, sid: u32, x: i32, y: i32) {
        let Some(s) = self.surfs.get_mut(&sid) else { return };
        if s.margin == (x, y) {
            return;
        }
        s.layer.set_margin(y, 0, 0, x);
        s.margin = (x, y);
        s.layer.commit();
        self.conn.display().sync(&self.qh, (sid, x, y));
    }

    pub(crate) fn on_drag_end(&mut self, p: &Press) {
        if p.act == Act::MaskCanvas {
            self.maskedit_release();
            return;
        }
        if matches!(p.act, Act::DeskItem(_)) && p.moved {
            self.desktop_drag_end();
            return;
        }
        if p.act == Act::DeskBg {
            self.desk_band_end();
        }
        if let Act::DockItem(_) = p.act {
            self.dock_drop();
        }
        match p.act {
            Act::TDrag(win) => self.title_drag_end(win),
            Act::TSize(win) => self.grip_drag_end(win),
            _ => {}
        }
        if let Act::MDrag = p.act {
            self.mdrag = None;
        }
        if let (Act::MSize(side), true) = (&p.act, p.moved) {
            self.modal_resized(p.sid, *side);
        }
        if let Act::SSlider("pixel_level", ..) = p.act {
            self.look_apply();
        }
        if let Act::DispDrag(_) = p.act {
            self.disp_drag_end();
        }
        if matches!(p.act, Act::SModDrag(..) | Act::SModNew(_)) {
            self.bar_drop();
        }
        if let (Act::MediaSeek, Some(f)) = (&p.act, self.st.seek.take()) {
            // одна перемотка на отпускание, а не процесс playerctl на каждое движение
            let m = &mut self.st.media;
            if m.length > 0.0 {
                m.pos = f as f64 * m.length;
                m.at = Instant::now();
                crate::media::seek(&m.inst, m.pos);
            }
            self.dirty_where(|k| matches!(k, SKind::Popup | SKind::Widget(_)));
        }
        if let Act::SSlider(k, ..) = p.act {
            // ползунок отпустили: для края объекта — перечитать кэш с новыми cut_edge/cut_soft,
            // для остальных — пересчитать обои и слой объекта
            if k == "cut_edge" || k == "cut_soft" {
                self.cut_refine();
            } else {
                self.sync_wall();
                self.sync_cut();
                self.sync_wall_obj();
            }
        }
        if let Act::WDrag(_) | Act::WResize(_) = p.act {
            // виджет переставили или изменили размер: сохранить настройки, обновить контраст, погасить крест
            if matches!(p.act, Act::WResize(_)) {
                self.settings_changed();
            } else {
                self.widget_contrast();
            }
            if self.st.snap_cross != (false, false) {
                self.st.snap_cross = (false, false);
                self.dirty(&SKind::EditGrid);
            }
        }
    }

    pub(crate) fn on_hover(&mut self, a: &Act) {
        match a {
            Act::LRun(i) => {
                if self.st.launcher.cur != *i {
                    self.st.launcher.cur = *i;
                }
            }
            Act::PowerDo(i) => self.st.power_cur = *i,
            Act::Menu(i) => {
                if let Some(m) = self.st.menu.as_mut() {
                    m.cur = Some(*i);
                }
            }
            _ => {}
        }
    }

    // ── клавиатура ──────────────────────────────────────────────────────────
    pub(crate) fn on_key(&mut self, e: &KeyEvent) {
        if self.st.locked {
            self.lock_key(e);
            return;
        }
        let Some(sid) = self.kb_surf else { return };
        match self.surf_kind(sid) {
            Some(SKind::Modal) => match self.st.modal {
                Some(Modal::Launcher) => self.launcher_key(e),
                Some(Modal::Emoji) => self.emoji_key(e),
                Some(Modal::Power) => self.power_key(e),
                Some(Modal::Settings) => self.settings_key(e),
                Some(Modal::Reply) => self.reply_key(e),
                Some(Modal::Walls) => self.walls_key(e),
                Some(Modal::MaskEdit) => self.maskedit_key(e),
                None => {}
            },
            Some(SKind::Popup) => self.popup_key(e),
            Some(SKind::Menu) => self.menu_key(e),
            Some(SKind::Widget(_)) => self.widget_key(e),
            Some(SKind::Desktop) => self.desktop_key(e),
            Some(SKind::DeskName) => self.desk_name_key(e),
            Some(SKind::Shelf) => match e.keysym {
                Keysym::Escape => self.shelf_op("esc"),
                Keysym::Return | Keysym::KP_Enter => self.shelf_op("enter"),
                _ => {}
            },
            Some(SKind::EditBar) => {
                if matches!(e.keysym, Keysym::Escape | Keysym::Return) {
                    self.set_editing(false);
                }
            }
            _ => {}
        }
        self.mark(sid);
    }

    /// правка обычного поля (не пароля): ещё Ctrl+C и Ctrl+X — выделенное в буфер обмена
    pub fn edit_text(f: &mut Field, e: &KeyEvent, mods: &Modifiers) -> bool {
        if mods.ctrl {
            let take = match crate::keys::latin_letter(e) {
                Some('C') => f.selected().map(String::from),
                Some('X') => f.cut(),
                _ => return App::edit_field(f, e, mods),
            };
            if let Some(t) = take {
                std::thread::spawn(move || crate::launcher::wl_copy(t.into_bytes(), "text/plain;charset=utf-8"));
            }
            return true;
        }
        App::edit_field(f, e, mods)
    }

    /// общая правка поля, и паролей тоже (из них ничего не копируется): true — клавиша поглощена.
    /// Shift со стрелками, Home и End выделяет
    pub fn edit_field(f: &mut Field, e: &KeyEvent, mods: &Modifiers) -> bool {
        match e.keysym {
            Keysym::BackSpace => f.backspace(mods.ctrl),
            Keysym::Delete => f.delete(),
            Keysym::Left if mods.shift => f.select_left(),
            Keysym::Right if mods.shift => f.select_right(),
            Keysym::Home if mods.shift => f.select_home(),
            Keysym::End if mods.shift => f.select_end(),
            Keysym::Left => f.left(),
            Keysym::Right => f.right(),
            Keysym::Home => f.home(),
            Keysym::End => f.end(),
            _ => {
                if mods.ctrl {
                    // Ctrl+A/U/V — и в русской раскладке (по положению), и в AZERTY/Dvorak (по букве)
                    match crate::keys::latin_letter(e) {
                        Some('U') => f.wipe(),
                        Some('A') => f.select_all(),
                        Some('V') => {
                            if let Some(mut t) = yami_px::ui::paste() {
                                f.insert(&t);
                                yami_px::ui::wipe(&mut t);
                            }
                        }
                        _ => return false,
                    }
                    return true;
                }
                match &e.utf8 {
                    Some(s) if !s.is_empty() && !s.chars().any(|c| c.is_control()) => f.insert(s),
                    _ => return false,
                }
            }
        }
        true
    }

    /// ввод в поле пароля экрана блокировки: без Ctrl+V из буфера сессии, Ctrl+U затирает память
    pub(crate) fn edit_secret(f: &mut Field, e: &KeyEvent, mods: &Modifiers) -> bool {
        if mods.ctrl && crate::keys::latin_letter(e) == Some('V') {
            return true;
        }
        App::edit_field(f, e, mods)
    }
}
