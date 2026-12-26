// Заголовки окон в режиме «стол» (DE-режим на niri): над каждым плавающим окном — полоса во всю
// ширину: значок, название, свернуть / развернуть (с сохранением исходной геометрии!) / закрыть.
// Тащишь — едет окно (развёрнутое само восстанавливает размер под курсором), двойной клик —
// развернуть/вернуть, ПКМ — меню окна. В правом нижнем углу — ручка размера.
// Части, закрытые окнами выше, не рисуются и не ловят клики; при переносе к краям монитора и
// уменьшении окна шапочка остаётся видимой и синхронно ждёт configure перед перерисовкой.

use crate::app::{App, SKind, State, TITLE_H};
use crate::font::PX;
use crate::gfx::{BoxStyle, R};
use crate::icons;
use crate::niri::Win;
use crate::theme::CLEAR;
use crate::ui::{Act, Cur, Tone, Ui};
use serde_json::json;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
use smithay_client_toolkit::shell::WaylandSurface;

/// окна видимого стола снизу вверх (детерминированный порядок: фокус → время → id)
fn stack(st: &State, out: &str) -> Vec<Win> {
    let Some(ws) = st.niri.active_ws(out) else { return vec![] };
    let mut v: Vec<Win> = st
        .niri
        .wins
        .iter()
        .filter(|w| w.ws == Some(ws.id) && !st.niri.is_min(w) && w.layout.pos.is_some())
        .cloned()
        .collect();
    v.sort_by(|a, b| a.focused.cmp(&b.focused).then_with(|| a.ts.total_cmp(&b.ts)).then_with(|| a.id.cmp(&b.id)));
    v
}

fn tile(w: &Win) -> R {
    let (x, y) = w.layout.pos.unwrap_or((0.0, 0.0));
    R::new(x.round() as i32, y.round() as i32, w.layout.size.0.round() as i32, w.layout.size.1.round() as i32)
}

/// верхнее плавающее окно под точкой монитора вместе с его шапкой; под полноэкранным никого не берём
pub fn window_at(st: &State, (ow, oh): (i32, i32), top: i32, out: &str, (x, y): (i32, i32)) -> Option<u64> {
    let th = if st.set.titlebars { title_h(st) } else { 0 };
    let hit = |r: R| r.contains(x as f64, y as f64);
    let w = stack(st, out).into_iter().rev().find(|w| hit(tile(w)) || (th > 0 && clamp_bar(tile(w), th, ow, oh, top).is_some_and(hit)))?;
    (w.floating && !w.fullscreen).then_some(w.id)
}

/// высота полосы заголовка с учётом выбранного стиля
pub fn title_h(st: &State) -> i32 {
    if st.set.title_style == "compact" { 22 } else { TITLE_H }
}

/// куски полосы (в её координатах), не закрытые окнами выше
pub(crate) fn visible(bar: R, above: &[R]) -> Vec<R> {
    if bar.empty() {
        return vec![];
    }
    let mut parts = vec![bar];
    for a in above {
        let mut next = vec![];
        for p in parts {
            let i = p.inter(a);
            if i.empty() {
                next.push(p);
                continue;
            }
            if i.x > p.x {
                next.push(R::new(p.x, p.y, i.x - p.x, p.h));
            }
            if i.right() < p.right() {
                next.push(R::new(i.right(), p.y, p.right() - i.right(), p.h));
            }
            if i.y > p.y {
                next.push(R::new(i.x, p.y, i.w, i.y - p.y));
            }
            if i.bottom() < p.bottom() {
                next.push(R::new(i.x, i.bottom(), i.w, p.bottom() - i.bottom()));
            }
        }
        parts = next.into_iter().filter(|r| !r.empty()).collect();
    }
    parts
}

/// прижать прямоугольник полосы заголовка в границы монитора (без отрицательных margin в layer-shell)
pub(crate) fn clamp_bar(tr: R, th: i32, ow: i32, oh: i32, bar_top: i32) -> Option<R> {
    if tr.w <= 0 || tr.h <= 0 || ow <= 0 || oh <= 0 {
        return None;
    }
    // если окно сдвинуто к самому верху, полоса прижимается к нижней границе бара (не уходит в минус!)
    let y = (tr.y - th).clamp(bar_top.max(0), (oh - th).max(0));
    let x0 = tr.x.clamp(0, (ow - 1).max(0));
    let x1 = tr.right().clamp(x0, ow);
    let w = (x1 - x0).max(88.min(ow - x0));
    if w < 48 || y >= oh {
        return None;
    }
    Some(R::new(x0, y, w, th))
}

pub fn draw(ui: &mut Ui, st: &State, id: u64, w: i32, h: i32) {
    let t = ui.t;
    let Some(win) = st.niri.win(id) else { return };
    let r = R::new(0, 0, w, h);
    let focused = win.focused;
    let maximized = st.saved_max.contains_key(&id);
    let accent_bar = st.set.title_style == "accent" && focused;
    let bg = if accent_bar {
        t.blood.lerp(t.panel, 0.35)
    } else if focused {
        t.panel
    } else {
        t.bg.lerp(t.panel, 0.5)
    };
    ui.cv.pxbox(r, &BoxStyle::new(bg, if focused { t.red } else { t.border }).bevel(true));
    if focused {
        ui.cv.fill(R::new(2, h - 3, (w - 4).max(0), 1), t.ember.fade(0.75));
    }
    ui.zone(r, Act::TDrag(id), Cur::Default);

    let bw = if w < 140 { 20 } else { 24 };
    let btns = 3 * (bw + 2);
    let left_btns = st.set.title_left;
    let max_icon = if maximized { "restore" } else { "max" };
    let btn_specs = if left_btns {
        [("close", Act::TClose(id), Tone::Danger), (max_icon, Act::TMax(id), Tone::Ghost), ("min", Act::TMin(id), Tone::Ghost)]
    } else {
        [("min", Act::TMin(id), Tone::Ghost), (max_icon, Act::TMax(id), Tone::Ghost), ("close", Act::TClose(id), Tone::Danger)]
    };

    let mut bx = if left_btns { 4 } else { (w - btns - 2).max(2) };
    for (icon, act, tone) in btn_specs {
        let br = R::new(bx, 3, bw, (h - 6).max(14));
        let hov = ui.hover(br);
        if tone == Tone::Danger && hov {
            ui.cv.pxbox(br, &BoxStyle::new(t.blood, t.ember).bevel(true));
            ui.cv.icon_in(icon, br, 2, yami_px::theme::contrast_fg(t.blood));
            ui.zone(br, act, Cur::Pointer);
        } else {
            ui.button(br, "", icon, Tone::Ghost, false, true, act);
        }
        bx += bw + 2;
    }

    let mut x = if left_btns { btns + 10 } else { 6 };
    let right_limit = if left_btns { w - 8 } else { (w - btns - 8).max(x) };
    // на узких окнах скрываем ручку-точки и иконку, чтобы кнопки и заголовок не наезжали друг на друга
    if right_limit - x > 90 && !left_btns {
        for i in 0..6 {
            ui.cv.fill(R::new(x + (i % 2) * 4, h / 2 - 5 + (i / 2) * 4, 2, 2), if focused { t.red } else { t.dim });
        }
        x += 14;
    }
    if right_limit - x > 56 {
        let icon = icons::icon_for(&st.apps, &win.app_id);
        ui.app_icon(&icon, x, (h - 16) / 2, 16, if focused { 1.0 } else { 0.65 });
        x += 22;
    }
    if right_limit > x + 8 {
        let title = if win.title.is_empty() { &win.app_id } else { &win.title };
        ui.text_in(PX, R::new(x, 0, right_limit - x, h - 1), title, if focused { t.text_hi } else { t.text_dim });
    }

    // закрытые чужими окнами места — прозрачные
    if let Some(s) = st.titles.get(&id) {
        for c in &s.covered {
            ui.cv.set(*c, CLEAR);
        }
    }
}

/// ручка размера: квадрат на углу окна, GRIP_IN пикселей внутри, остальное снаружи
const GRIP: i32 = 14;
const GRIP_IN: i32 = 5;
/// меньше этого окно ручкой не сжать
const MIN_W: i32 = 160;
const MIN_H: i32 = 90;

fn grip_of(tr: R) -> R {
    R::new(tr.right() - GRIP_IN, tr.bottom() - GRIP_IN, GRIP, GRIP)
}

/// ручка: три пиксельные диагонали, как у старых окон; у активного — акцентом
pub fn draw_grip(ui: &mut Ui, st: &State, id: u64, w: i32, h: i32) {
    let t = ui.t;
    let Some(win) = st.niri.win(id) else { return };
    let hov = ui.hover(R::new(0, 0, w, h));
    let c = if hov { t.text_hi } else if win.focused { t.red } else { t.dim };
    for d in 0..3 {
        for k in 0..=d {
            let (x, y) = (w - 4 - k * 4, h - 4 - (d - k) * 4);
            ui.cv.fill(R::new(x, y, 2, 2), c);
        }
    }
    ui.zone(R::new(0, 0, w, h), Act::TSize(id), Cur::Resize);
    if let Some(s) = st.titles.get(&id) {
        for r in &s.grip_covered {
            ui.cv.set(*r, CLEAR);
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct TitleGeo {
    pub covered: Vec<R>,
    pub grip_covered: Vec<R>,
}

/// поверхность заголовка или ручки, которую надо поставить
struct Want {
    id: u64,
    out: String,
    r: R,
    vis: Vec<R>,
    cov: Vec<R>,
}

/// что из r видно над окнами выше (в координатах r) и что закрыто
fn piece(id: u64, out: &str, r: R, above: &[R]) -> Option<Want> {
    let vis = visible(r, above);
    if vis.is_empty() {
        return None;
    }
    let local = |x: &R| R::new(x.x - r.x, x.y - r.y, x.w, x.h);
    let cov = above.iter().map(|a| local(&a.inter(&r))).filter(|x| !x.empty()).collect();
    Some(Want { id, out: out.to_string(), r, vis: vis.iter().map(local).collect(), cov })
}

/// куда встанет окно, если отпустить его с курсором в p: верх — вся область, бока — половины, углы —
/// четверти; не у края — никуда
fn snap_zone(a: R, (ow, oh): (i32, i32), (x, y): (i32, i32)) -> Option<R> {
    const EDGE: i32 = 8;
    let (hw, hh) = (a.w / 2, a.h / 2);
    if x <= EDGE || x >= ow - 1 - EDGE {
        let left = if x <= EDGE { a.x } else { a.x + a.w - hw };
        // у бока верхняя и нижняя пятые части экрана — это уже углы
        return Some(if y < oh / 5 {
            R::new(left, a.y, hw, hh)
        } else if y > oh * 4 / 5 {
            R::new(left, a.y + a.h - hh, hw, hh)
        } else {
            R::new(left, a.y, hw, a.h)
        });
    }
    (y <= a.y + EDGE).then_some(a)
}

/// окно размером `was` станет `now`: на сколько сдвинуть его начало, чтобы точка `at` (от начала) осталась на
/// той же доле. Точка выше окна (шапка) — не сдвигать
fn keep_under(at: i32, was: i32, now: i32) -> i32 {
    if at <= 0 || was <= 0 {
        return 0;
    }
    at - (at.min(was) as i64 * now as i64 / was as i64) as i32
}

/// подсказка у края: сюда встанет окно
pub fn draw_snap(ui: &mut Ui, w: i32, h: i32) {
    let (t, r) = (ui.t, R::new(6, 6, w - 12, h - 12));
    ui.cv.fill(r, t.selection.alpha(0.34));
    ui.cv.outline(r, t.red, 2);
}

impl App {
    /// рабочая область монитора (без бара и закреплённого дока) для идеального «развернуть» в DE
    pub fn work_area(&self, out: &str) -> R {
        let (ow, oh) = self.output_size(out);
        let (mut bt, mut br, mut bb, mut bl) = self.bar_reserve(out);
        if self.st.set.dock && self.st.set.dock_hide == "never" {
            let ds = crate::dock::reserve(&self.st);
            match self.st.set.dock_side.as_str() {
                "top" => bt = bt.max(ds),
                "left" => bl = bl.max(ds),
                "right" => br = br.max(ds),
                _ => bb = bb.max(ds),
            }
        }
        R::new(bl, bt, (ow - bl - br).max(MIN_W), (oh - bt - bb).max(MIN_H + TITLE_H))
    }

    /// развернуть/восстановить плавающее окно в DE-режиме с сохранением шапочки и исходной геометрии
    pub fn de_maximize_toggle(&mut self, id: u64) {
        let Some(w) = self.st.niri.win(id).cloned() else { return };
        if !w.floating {
            self.st.niri.act(json!({"FocusWindow": {"id": id}}));
            self.st.niri.act(json!({"MaximizeColumn": {}}));
            return;
        }
        let out = self
            .st
            .niri
            .ws
            .iter()
            .find(|x| Some(x.id) == w.ws)
            .map(|x| x.output.clone())
            .unwrap_or_else(|| self.focus_out());
        // SetFixed у niri — от рабочей области (без бара), а места окон в событиях — от края экрана
        let area = self.work_area(&out);
        if let Some((ox, oy, ow, oh)) = self.st.saved_max.remove(&id) {
            // вернуть прежний размер и позицию
            self.st.niri.act(json!({"SetWindowWidth": {"id": id, "change": {"SetFixed": ow.max(MIN_W)}}}));
            self.st.niri.act(json!({"SetWindowHeight": {"id": id, "change": {"SetFixed": oh.max(MIN_H)}}}));
            self.st.niri.act(json!({"MoveFloatingWindow": {"id": id, "x": {"SetFixed": (ox - area.x) as f64}, "y": {"SetFixed": (oy - area.y).max(title_h(&self.st)) as f64}}}));
            self.dirty_where(|k| matches!(k, SKind::Title(wid) if *wid == id));
            return;
        }
        self.de_place(id, area, area);
    }

    /// поставить плавающее окно в область `area` вместе с шапочкой; прежнее место помним — вернёт
    /// «развернуть» ещё раз, а размер — и просто оттащив окно
    fn de_place(&mut self, id: u64, area: R, work: R) {
        let Some(tr) = self.st.niri.win(id).map(tile) else { return };
        // шапки выключены — места под них не оставлять
        let th = if self.st.set.titlebars { title_h(&self.st) } else { 0 };
        if tr.w > 0 && tr.h > 0 {
            self.st.saved_max.entry(id).or_insert((tr.x, tr.y, tr.w, tr.h));
        }
        let target_w = area.w.max(MIN_W);
        let target_h = (area.h - th).max(MIN_H);
        let target_x = area.x - work.x;
        let target_y = area.y - work.y + th;
        self.st.niri.act(json!({"SetWindowWidth": {"id": id, "change": {"SetFixed": target_w}}}));
        self.st.niri.act(json!({"SetWindowHeight": {"id": id, "change": {"SetFixed": target_h}}}));
        self.st.niri.act(json!({"MoveFloatingWindow": {"id": id, "x": {"SetFixed": target_x as f64}, "y": {"SetFixed": target_y as f64}}}));
        self.dirty_where(|k| matches!(k, SKind::Title(wid) if *wid == id));
    }

    pub fn sync_titles(&mut self) {
        // подчищаем сохранённые геометрии закрытых окон
        self.st.saved_max.retain(|id, _| self.st.niri.wins.iter().any(|w| w.id == *id));
        let on = self.st.niri.stacking && self.st.set.titlebars && !self.st.locked && !self.st.niri.overview && crate::comp::niri();
        let th = title_h(&self.st);
        let (mut titles, mut grips): (Vec<Want>, Vec<Want>) = (vec![], vec![]);
        if on {
            for out in self.output_names() {
                let (ow, oh) = self.output_size(&out);
                let top = self.bar_bottom(&out);
                let wins = stack(&self.st, &out);
                for (i, w) in wins.iter().enumerate() {
                    if !w.floating {
                        continue;
                    }
                    let tr = tile(w);
                    // прячем декор ТОЛЬКО у настоящих полноэкранных окон (игра/видео), но НЕ у развёрнутых в DE!
                    let true_fs = w.fullscreen || (tr.w >= ow && tr.h >= oh && tr.y <= 2);
                    if tr.w <= 0 || tr.h <= 0 || true_fs {
                        continue;
                    }
                    let above: Vec<R> = wins[i + 1..]
                        .iter()
                        .flat_map(|a| {
                            let ar = tile(a);
                            if a.floating && !a.fullscreen {
                                let mut v = vec![ar];
                                if let Some(ab) = clamp_bar(ar, th, ow, oh, top) {
                                    v.push(ab);
                                }
                                v.push(grip_of(ar));
                                v
                            } else {
                                vec![ar]
                            }
                        })
                        .collect();
                    if let Some(bar) = clamp_bar(tr, th, ow, oh, top) {
                        titles.extend(piece(w.id, &out, bar, &above));
                    }
                    // у развёрнутого окна ручка размера не нужна
                    if !self.st.saved_max.contains_key(&w.id) {
                        let g = grip_of(tr);
                        if g.x >= 0 && g.y >= 0 && g.x < ow && g.y < oh {
                            grips.extend(piece(w.id, &out, g, &above));
                        }
                    }
                }
            }
        }
        let (mut by_title, mut by_grip) = (None, None);
        match self.press.as_ref().filter(|p| p.moved).map(|p| &p.act) {
            Some(Act::TDrag(id)) => by_title = Some(*id),
            Some(Act::TSize(id)) => by_grip = Some(*id),
            _ => {}
        }
        self.place(true, titles, by_title);
        self.place(false, grips, by_grip);
        let live: Vec<u64> = self
            .surfs
            .values()
            .filter_map(|s| if let SKind::Title(id) | SKind::Grip(id) = s.kind { Some(id) } else { None })
            .collect();
        self.st.titles.retain(|id, _| live.contains(id));
    }

    /// поставить поверхности одного вида (заголовки или ручки): никогда не рушим удерживаемую при drag
    /// и корректно ждём configure при изменении размера (иначе буфер старого размера сбивал шапочку!)
    fn place(&mut self, is_title: bool, want: Vec<Want>, held: Option<u64>) {
        let kind: fn(u64) -> SKind = if is_title { SKind::Title } else { SKind::Grip };
        let have: Vec<(u32, u64, String)> = self
            .surfs
            .iter()
            .filter_map(|(sid, s)| match s.kind {
                SKind::Title(id) if is_title => Some((*sid, id, s.output.clone())),
                SKind::Grip(id) if !is_title => Some((*sid, id, s.output.clone())),
                _ => None,
            })
            .collect();
        for (sid, id, out) in &have {
            if held == Some(*id) {
                continue;
            }
            if !want.iter().any(|w| w.id == *id && w.out == *out) {
                self.destroy(*sid);
            }
        }
        for w in want {
            let g = self.st.titles.entry(w.id).or_default();
            if is_title {
                g.covered = w.cov;
            } else {
                g.grip_covered = w.cov;
            }
            if held == Some(w.id) {
                continue;
            }
            let (r, ns) = (w.r, if is_title { "yami-title" } else { "yami-grip" });
            match have.iter().find(|h| h.1 == w.id && h.2 == w.out).map(|h| h.0) {
                None => {
                    let sid = self.mk(kind(w.id), &w.out, Layer::Top, ns, Anchor::TOP | Anchor::LEFT, (r.w, r.h), (r.y, 0, 0, r.x), -1, KeyboardInteractivity::None);
                    if let Some(s) = self.surfs.get_mut(&sid) {
                        s.margin = (r.x, r.y);
                        s.applied = (r.x, r.y);
                        s.input = Some(w.vis);
                    }
                }
                Some(sid) => {
                    self.move_surface(sid, r.x, r.y);
                    if let Some(s) = self.surfs.get_mut(&sid) {
                        s.input = Some(w.vis);
                        let target = (r.w, r.h);
                        if (s.w, s.h) != target {
                            if s.pending_size != Some(target) {
                                s.pending_size = Some(target);
                                s.layer.set_size(r.w as u32, r.h as u32);
                                s.layer.commit();
                            }
                            // НЕ рисуем старый размер до configure: configure сам обновит s.w/s.h и поставит dirty
                        } else {
                            s.pending_size = None;
                            s.dirty = true;
                        }
                    }
                }
            }
        }
    }

    /// тянем ручку: окно растёт/сжимается вслед за мышкой, а ширина шапочки плавно синхронизируется
    pub fn grip_drag(&mut self, win: u64, sid: u32, start: (i32, i32), dx: f64, dy: f64) {
        let Some((x0, y0)) = self.st.niri.win(win).and_then(|w| w.layout.pos) else { return };
        let dx = dx.round().max((x0.round() as i32 + MIN_W - GRIP_IN - start.0) as f64);
        let dy = dy.round().max((y0.round() as i32 + MIN_H - GRIP_IN - start.1) as f64);
        let Some((mx, my)) = self.drag_step(win, dx, dy) else { return };
        if mx != 0.0 {
            self.st.niri.act(json!({"SetWindowWidth": {"id": win, "change": {"AdjustFixed": mx.round() as i32}}}));
        }
        if my != 0.0 {
            self.st.niri.act(json!({"SetWindowHeight": {"id": win, "change": {"AdjustFixed": my.round() as i32}}}));
        }
        let gx = (start.0 + dx as i32).max(0);
        let gy = (start.1 + dy as i32).max(0);
        self.drag_follow(sid, gx, gy);
        // синхронно подстраиваем ширину шапочки при уменьшении/увеличении окна, чтобы она не отставала и не пропадала
        let nw = (gx + GRIP_IN - x0.round() as i32).max(MIN_W);
        let th = title_h(&self.st);
        if let Some(tsid) = self.surfs.iter().find(|(_, s)| s.kind == SKind::Title(win)).map(|(i, _)| *i) {
            if let Some(ts) = self.surfs.get_mut(&tsid) {
                let target = (nw, th);
                if (ts.w, ts.h) != target && ts.pending_size != Some(target) {
                    ts.pending_size = Some(target);
                    ts.layer.set_size(nw as u32, th as u32);
                    ts.layer.commit();
                }
            }
        }
        if let Some(g) = self.st.titles.get_mut(&win) {
            g.grip_covered.clear();
        }
    }

    fn drag_step(&mut self, win: u64, dx: f64, dy: f64) -> Option<(f64, f64)> {
        let sent = self.tdrag.filter(|t| t.0 == win).map(|t| t.1).unwrap_or((0.0, 0.0));
        let (mx, my) = (dx - sent.0, dy - sent.1);
        if mx == 0.0 && my == 0.0 {
            return None;
        }
        self.tdrag = Some((win, (dx, dy)));
        Some((mx, my))
    }

    fn drag_follow(&mut self, sid: u32, x: i32, y: i32) {
        if let Some(s) = self.surfs.get_mut(&sid) {
            if s.input.is_some() {
                s.input = None;
                s.dirty = true;
            }
        }
        self.move_surface(sid, x, y);
    }

    /// тащим заголовок: если окно было развёрнуто — сначала мягко восстанавливаем его прежний размер
    pub fn title_drag(&mut self, win: u64, sid: u32, mut start: (i32, i32), dx: f64, dy: f64) {
        if let Some((_, _, ow, oh)) = self.st.saved_max.remove(&win) {
            // окно сожмётся к своему левому верхнему углу: сдвинуть, чтобы курсор остался на той же его доле
            if let (Some(tr), Some(p)) = (self.st.niri.win(win).map(tile), self.press.as_mut()) {
                let (sx, sy) = (keep_under(p.ax as i32 - tr.x, tr.w, ow.max(MIN_W)), keep_under(p.ay as i32 - tr.y, tr.h, oh.max(MIN_H)));
                start = (start.0 + sx, start.1 + sy);
                p.start = start;
                self.st.niri.act(json!({"MoveFloatingWindow": {"id": win, "x": {"AdjustFixed": sx as f64}, "y": {"AdjustFixed": sy as f64}}}));
            }
            self.st.niri.act(json!({"SetWindowWidth": {"id": win, "change": {"SetFixed": ow.max(MIN_W)}}}));
            self.st.niri.act(json!({"SetWindowHeight": {"id": win, "change": {"SetFixed": oh.max(MIN_H)}}}));
            if let Some(s) = self.surfs.get_mut(&sid) {
                let th = title_h(&self.st);
                let target = (ow.max(MIN_W), th);
                s.pending_size = Some(target);
                s.layer.set_size(target.0 as u32, target.1 as u32);
                s.layer.commit();
            }
        }
        let (dx, dy) = (dx.round(), dy.round());
        let Some((mx, my)) = self.drag_step(win, dx, dy) else { return };
        self.st.niri.act(json!({"MoveFloatingWindow": {"id": win, "x": {"AdjustFixed": mx}, "y": {"AdjustFixed": my}}}));
        let min_y = self
            .surfs
            .get(&sid)
            .map(|s| self.bar_bottom(&s.output))
            .unwrap_or(0);
        let nx = (start.0 + dx as i32).max(0);
        let ny = (start.1 + dy as i32).max(min_y);
        self.drag_follow(sid, nx, ny);
        if let Some(g) = self.st.titles.get_mut(&win) {
            g.covered.clear();
        }
    }

    /// окно тащат, курсор в (x, y) экрана: у края — показать, куда оно встанет
    pub fn title_snap(&mut self, sid: u32, x: f64, y: f64) {
        let Some(out) = self.surfs.get(&sid).map(|s| s.output.clone()).or_else(|| self.hold_out()).filter(|_| self.st.set.title_snap) else { return };
        let to = snap_zone(self.work_area(&out), self.output_size(&out), (x as i32, y as i32));
        if to == self.st.snap {
            return;
        }
        for s in self.find(&SKind::Snap) {
            self.destroy(s);
        }
        self.st.snap = to;
        if let Some(r) = to {
            self.mk(SKind::Snap, &out, Layer::Top, "yami-snap", Anchor::TOP | Anchor::LEFT, (r.w, r.h), (r.y, 0, 0, r.x), -1, KeyboardInteractivity::None);
        }
    }

    pub fn title_drag_end(&mut self, win: u64) {
        if let Some(r) = self.st.snap.take() {
            for s in self.find(&SKind::Snap) {
                self.destroy(s);
            }
            self.tdrag = None;
            let work = self.st.niri.win(win).map(|w| w.ws).and_then(|id| self.st.niri.ws.iter().find(|x| Some(x.id) == id)).map(|x| self.work_area(&x.output));
            self.de_place(win, r, work.unwrap_or(r));
            self.sync_titles();
            return;
        }
        if self.tdrag.map(|t| t.0) == Some(win) {
            self.tdrag = None;
        }
        // заголовок не должен уехать под бар: окно — ниже
        if let Some(w) = self.st.niri.win(win) {
            let top = self.win_top(w);
            if let Some((_, y)) = w.layout.pos {
                if (y as i32) < top {
                    self.st.niri.act(json!({"MoveFloatingWindow": {"id": win, "x": {"AdjustFixed": 0.0}, "y": {"AdjustFixed": (top - y as i32) as f64}}}));
                }
            }
        }
        self.sync_titles();
    }

    fn win_top(&self, w: &Win) -> i32 {
        let out = self.st.niri.ws.iter().find(|x| Some(x.id) == w.ws).map(|x| x.output.clone()).unwrap_or_else(|| self.focus_out());
        self.bar_bottom(&out) + title_h(&self.st)
    }

    /// новое плавающее окно под самым баром — сдвинуть, чтобы заголовок поместился
    pub fn fit_title(&mut self, id: u64) {
        if !(self.st.niri.stacking && self.st.set.titlebars && !self.st.locked && !self.st.niri.overview && crate::comp::niri()) {
            return;
        }
        if let Some(w) = self.st.niri.win(id) {
            if w.fullscreen {
                return;
            }
            let top = self.win_top(w);
            if let Some((_, y)) = w.layout.pos {
                if (y as i32) < top && w.floating {
                    self.st.niri.act(json!({"MoveFloatingWindow": {"id": id, "x": {"AdjustFixed": 0.0}, "y": {"AdjustFixed": (top - y as i32) as f64}}}));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_snap_to_halves_quarters_and_full() {
        let a = R::new(0, 32, 1920, 1000);
        let at = |x, y| snap_zone(a, (1920, 1080), (x, y));
        assert_eq!(at(960, 500), None);
        assert_eq!(at(960, 34), Some(a));
        assert_eq!(at(0, 500), Some(R::new(0, 32, 960, 1000)));
        assert_eq!(at(1919, 500), Some(R::new(960, 32, 960, 1000)));
        assert_eq!(at(2, 40), Some(R::new(0, 32, 960, 500)));
        assert_eq!(at(1919, 1070), Some(R::new(960, 532, 960, 500)));
    }

    #[test]
    fn restored_window_stays_under_the_cursor() {
        assert_eq!(keep_under(1100, 1280, 640), 550);
        assert_eq!(keep_under(100, 1280, 1280), 0);
        // за шапку по высоте не сдвигаем
        assert_eq!(keep_under(-13, 700, 300), 0);
        for at in [1, 400, 1279] {
            let s = keep_under(at, 1280, 616);
            assert!((0..616).contains(&(at - s)));
        }
    }

    #[test]
    fn clamp_bar_keeps_titlebar_visible_at_negative_and_top_edges() {
        // окно утащили вверх и частично за левый край
        let b = clamp_bar(R::new(-120, 10, 400, 300), 26, 1920, 1080, 32).expect("bar");
        assert_eq!(b.x, 0);
        assert_eq!(b.y, 32);
        assert_eq!(b.w, 280);
        assert_eq!(b.h, 26);

        // окно уменьшено до узкого размера — ширина сохраняется и остаётся >= 88
        let narrow = clamp_bar(R::new(100, 100, 160, 120), 26, 1920, 1080, 32).expect("narrow");
        assert_eq!(narrow, R::new(100, 74, 160, 26));
    }

    #[test]
    fn visible_splits_around_overlapping_window() {
        let bar = R::new(100, 100, 400, 26);
        let above = [R::new(200, 80, 120, 100)];
        let parts = visible(bar, &above);
        assert_eq!(parts, vec![R::new(100, 100, 100, 26), R::new(320, 100, 180, 26)]);
    }

    #[test]
    fn visible_empty_when_fully_covered() {
        let bar = R::new(100, 100, 300, 26);
        let above = [R::new(50, 50, 500, 200)];
        assert!(visible(bar, &above).is_empty());
    }
}
