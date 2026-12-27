// Заголовки окон в режиме «стол» (DE-режим на niri): шапка — верх рамки самого окна. Она заходит на окно ровно
// на толщину рамки niri и закрывает её верхнюю линию своей того же цвета: окно и шапка обведены одной рамкой.
// Тащишь — едет окно (развёрнутое само восстанавливает размер под курсором), двойной клик — развернуть/вернуть,
// ПКМ — меню окна. В правом нижнем углу — ручка размера.
// Шапка всегда там, где окно: уходит за край экрана и под бар вместе с ним и к экрану не прижимается. Упёрлось
// окно (rein) — стоит и шапка. У программ со своей шапкой (titleOff: Discord, Steam, GNOME) второй не рисуем.
// Части, закрытые баром и окнами выше, прозрачны и клики пропускают.

use crate::app::{App, SKind, State, TITLE_H};
use crate::font::PX;
use crate::gfx::{C, R};
use crate::icons;
use crate::niri::Win;
use crate::theme::CLEAR;
use crate::ui::{Act, Cur, Ui};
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

/// рамка, которую рисует композитор: на столько шапка заходит на окно
fn lap(w: &Win) -> i32 {
    (w.layout.inset.round() as i32).clamp(0, 16)
}

/// у этого окна наша шапка: плавает, не на весь экран, и своей у программы нет
pub fn titled(st: &State, w: &Win) -> bool {
    st.set.titlebars && w.floating && !w.fullscreen && !crate::games::listed(&st.set.title_off, &w.app_id)
}

/// на сколько шапка выше окна; без неё — нисколько
pub(crate) fn head(st: &State, w: &Win) -> i32 {
    if titled(st, w) { title_h(st) - lap(w) } else { 0 }
}

/// место шапки над окном
fn bar_of(st: &State, w: &Win) -> R {
    let (r, h) = (tile(w), head(st, w));
    R::new(r.x, r.y - h, r.w, h + lap(w))
}

fn tile(w: &Win) -> R {
    let (x, y) = w.layout.pos.unwrap_or((0.0, 0.0));
    R::new(x.round() as i32, y.round() as i32, w.layout.size.0.round() as i32, w.layout.size.1.round() as i32)
}

/// верхнее плавающее окно под точкой монитора вместе с его шапкой и левый верхний угол того и другого;
/// под полноэкранным никого не берём
pub fn window_at(st: &State, out: &str, (x, y): (i32, i32)) -> Option<(u64, (i32, i32))> {
    let hit = |r: R| r.contains(x as f64, y as f64);
    let w = stack(st, out).into_iter().rev().find(|w| hit(tile(w)) || (titled(st, w) && hit(bar_of(st, w))))?;
    let r = tile(&w);
    (w.floating && !w.fullscreen).then_some((w.id, (r.x, r.y - head(st, &w))))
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

/// сколько окна по ширине и высоте остаётся на экране, как далеко его ни утащи. Чуть больше, чем требует сам
/// niri (75): упор наш, и окно с шапкой останавливаются вместе
const KEEP: i32 = 80;

/// куда можно поставить левый верхний угол окна с шапкой размером w×h: не выше рабочей области, а с остальных
/// сторон на экране остаётся край, за который окно можно вернуть
fn rein(area: R, (w, h): (i32, i32), (x, y): (i32, i32)) -> (i32, i32) {
    let (kw, kh) = (KEEP.min(w), KEEP.min(h));
    (x.clamp(area.x - w + kw, (area.right() - kw).max(area.x - w + kw)), y.clamp(area.y, (area.bottom() - kh).max(area.y)))
}

/// верх рамки: боковины и верх толщиной b, углы — как у окна (скругление) или срезаны клеткой; низ открыт в окно
fn frame(ui: &mut Ui, (w, h): (i32, i32), b: i32, rad: i32, line: C, bg: C) {
    let (r, i) = (R::new(0, 0, w, h), R::new(b, b, w - 2 * b, h - b));
    if rad > 0 {
        ui.cv.push_clip(r);
        ui.cv.rounded(R::new(0, 0, w, h + rad + b), rad + b, line);
        ui.cv.rounded(R::new(i.x, i.y, i.w, i.h + rad), rad, bg);
        ui.cv.pop_clip();
        return;
    }
    ui.cv.fill(r, line);
    ui.cv.fill(i, bg);
    if ui.cv.style.corners == yami_px::style::Corners::Square {
        return;
    }
    for (x, ix) in [(0, i.x), (w - 2, i.right() - 2)] {
        ui.cv.set(R::new(x, 0, 2, 2), CLEAR);
        ui.cv.fill(R::new(ix, b, 2, 2), if b > 0 { line } else { bg });
    }
}

pub fn draw(ui: &mut Ui, st: &State, id: u64, w: i32, h: i32) {
    let t = ui.t;
    let Some(win) = st.niri.win(id) else { return };
    let on = win.focused;
    let b = lap(win);
    let bg = if st.set.title_style == "accent" && on { t.blood.lerp(t.panel, 0.35) } else if on { t.panel } else { t.bg.lerp(t.panel, 0.5) };
    // рамка шапки — цветом рамки окна (winlook.rs)
    let f = crate::winlook::frame(&st.set, &t);
    let line = if on { f.active[0] } else if f.idle.a() > 0 { f.idle } else { t.border };
    frame(ui, (w, h), b, st.set.num("win_radius"), line, bg);
    // внутри рамки; нижняя строка — волосок между шапкой и окном одного с ней цвета
    let r = R::new(b, b, w - 2 * b, h - b - 1);
    ui.cv.fill(R::new(r.x, r.bottom(), r.w, 1), bg.lerp(t.border, 0.6));
    ui.zone(R::new(0, 0, w, h), Act::TDrag(id), Cur::Default);

    let max = if st.saved_max.contains_key(&id) { "restore" } else { "max" };
    // от края к середине; узкому окну хватает «закрыть»
    let all = [("close", Act::TClose(id)), (max, Act::TMax(id)), ("min", Act::TMin(id))];
    let bw = if r.w < 220 { 24 } else { 30 };
    let n = if r.w < 150 { 1 } else { 3 };
    let left = st.set.title_left;
    for (i, (icon, act)) in all.into_iter().take(n).enumerate() {
        let i = i as i32;
        let q = R::new(if left { r.x + i * bw } else { r.right() - (i + 1) * bw }, r.y, bw, r.h);
        let hov = ui.hover(q);
        let fill = if icon == "close" { t.blood } else { bg.lerp(t.selection, 0.8).lerp(t.text, 0.06) };
        if hov {
            ui.cv.fill(q, fill);
        }
        let c = if hov { yami_px::theme::contrast_fg(fill) } else if on { t.text_dim } else { t.text_faint };
        ui.cv.icon_in(icon, q, 2, c);
        ui.zone(q, act, Cur::Pointer);
    }

    let btns = n as i32 * bw;
    let (mut x, end) = if left { (r.x + btns + 8, r.right() - 8) } else { (r.x + 8, r.right() - btns - 6) };
    if end - x > 48 {
        let icon = icons::icon_for(&st.apps, &win.app_id);
        ui.app_icon(&icon, x, r.y + (r.h - 16) / 2, 16, if on { 1.0 } else { 0.6 });
        x += 23;
    }
    if end > x + 8 {
        let title = if win.title.is_empty() { &win.app_id } else { &win.title };
        ui.cv.text_in(ui.f, PX, R::new(x, r.y, end - x, r.h), title, if on { t.text_hi } else { t.text_dim });
    }

    // закрытые баром и чужими окнами места — прозрачные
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

/// ручка: три пиксельные диагонали, как у старых окон. Видна только под курсором: рядом с рамкой окна она бы парила
pub fn draw_grip(ui: &mut Ui, st: &State, id: u64, w: i32, h: i32) {
    if st.niri.win(id).is_none() {
        return;
    }
    if ui.hover(R::new(0, 0, w, h)) {
        for d in 0..3 {
            for k in 0..=d {
                ui.cv.fill(R::new(w - 4 - k * 4, h - 4 - (d - k) * 4, 2, 2), ui.t.red);
            }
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
    /// с какой высоты окно уже спускали из-под бара
    pub pushed: Option<i32>,
}

/// поверхность заголовка или ручки, которую надо поставить
struct Want {
    id: u64,
    out: String,
    r: R,
    vis: Vec<R>,
    cov: Vec<R>,
}

/// что из r видно на экране над окнами выше (в координатах r) и что закрыто
fn piece(id: u64, out: &str, r: R, screen: R, above: &[R]) -> Option<Want> {
    let vis = visible(r.inter(&screen), above);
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
    /// рабочая область монитора: без бара и закреплённого дока. Парящий бар стоит с отступом — с тем же отступом
    /// от него и от краёв встают развёрнутые окна: их рамка не сливается с его кромкой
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
        let air = if self.st.set.bar_float { self.st.set.num("bar_margin") } else { 0 };
        let (bt, br, bb, bl) = (bt + air, br + air, bb + air, bl + air);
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
        if let Some((x, y, ow, oh)) = self.st.saved_max.remove(&id) {
            self.de_size(id, (ow, oh));
            let r = tile(&w);
            self.de_shift(id, (x - r.x) as f64, (y - r.y) as f64);
            self.dirty_where(|k| matches!(k, SKind::Title(wid) if *wid == id));
            return;
        }
        let r = tile(&w);
        self.de_place(id, self.work_area(&out), (r.x, r.y), (r.x, r.y));
    }

    /// sway рисует заголовки сам: в режиме «стол» — включить их у плавающих окон и дать цвета темы. Вне режима
    /// его рамки и цвета не трогаем
    fn sway_titles(&mut self) {
        let on = self.st.niri.stacking && self.st.set.titlebars;
        let mut cmd = String::new();
        if on {
            let t = self.st.t;
            let hex = |c: C| format!("#{:06x}", c.0 & 0xff_ffff);
            let row = |k: &str, line: C, bg: C, fg: C| format!("client.{k} {} {} {} {} {}; ", hex(line), hex(bg), hex(fg), hex(line), hex(line));
            let dim = t.bg.lerp(t.panel, 0.5);
            cmd += &row("focused", t.red, t.panel, t.text_hi);
            for k in ["focused_inactive", "unfocused"] {
                cmd += &row(k, t.border, dim, t.text_dim);
            }
        }
        let ids: Vec<u64> = self.st.niri.wins.iter().filter(|w| w.floating).map(|w| w.id).collect();
        let w = if self.st.set.sway_look { crate::winlook::frame(&self.st.set, &self.st.t).width } else { 2 };
        let border = format!("{} {w}", if on { "normal" } else { "pixel" });
        cmd += &ids.iter().map(|id| format!("[con_id={id}] border {border}; ")).collect::<String>();
        // не менялось — не шлём; в «ленте» пишем один раз, на выходе из «стола»
        if cmd == self.sway_deco || (!on && self.sway_deco.is_empty()) {
            return;
        }
        let run = cmd.clone();
        self.sway_deco = if on { cmd } else { String::new() };
        if !run.is_empty() {
            let _ = std::thread::Builder::new().name("sway-deco".into()).spawn(move || crate::sway::run(&run));
        }
    }

    /// шапка над окнами этой программы: снять или вернуть (меню окна)
    pub fn title_toggle(&mut self, id: u64) {
        let Some(app) = self.st.niri.win(id).map(|w| w.app_id.to_lowercase()) else { return };
        let off = &mut self.st.set.title_off;
        if crate::games::listed(off, &app) {
            let keep: Vec<&str> = off.split([',', ' ']).filter(|x| !x.is_empty() && !crate::games::listed(x, &app)).collect();
            *off = keep.join(", ");
        } else {
            *off = if off.is_empty() { app } else { format!("{off}, {app}") };
        }
        self.settings_changed();
        self.sync_titles();
    }

    /// размер окна вместе с рамкой: niri считает его без неё, и каждое «развернуть и вернуть» растило бы окно
    fn de_size(&mut self, id: u64, (w, h): (i32, i32)) {
        let b = 2 * self.st.niri.win(id).map_or(0, lap);
        let (w, h) = (w - b, h - b);
        self.st.niri.act(json!({"SetWindowWidth": {"id": id, "change": {"SetFixed": w.max(MIN_W)}}}));
        self.st.niri.act(json!({"SetWindowHeight": {"id": id, "change": {"SetFixed": h.max(MIN_H)}}}));
    }

    /// сдвинуть плавающее окно. Всегда на разницу: начало отсчёта у niri — его рабочая область с отступами из
    /// настроек, и места «от края экрана» в неё не переводятся
    pub(crate) fn de_shift(&mut self, id: u64, dx: f64, dy: f64) {
        if dx != 0.0 || dy != 0.0 {
            self.st.niri.act(json!({"MoveFloatingWindow": {"id": id, "x": {"AdjustFixed": dx}, "y": {"AdjustFixed": dy}}}));
        }
    }

    /// поставить плавающее окно, что сейчас в `at`, в область `area` вместе с шапочкой; прежнее место `home` помним —
    /// вернёт «развернуть» ещё раз, а размер — и просто оттащив окно
    fn de_place(&mut self, id: u64, area: R, at: (i32, i32), home: (i32, i32)) {
        let Some(w) = self.st.niri.win(id) else { return };
        let (tr, th) = (tile(w), head(&self.st, w));
        if tr.w > 0 && tr.h > 0 {
            self.st.saved_max.entry(id).or_insert((home.0, home.1, tr.w, tr.h));
        }
        self.de_size(id, (area.w, area.h - th));
        self.de_shift(id, (area.x - at.0) as f64, (area.y + th - at.1) as f64);
        self.dirty_where(|k| matches!(k, SKind::Title(wid) if *wid == id));
    }

    pub fn sync_titles(&mut self) {
        if self.st.niri.comp == crate::comp::Comp::Sway {
            self.sync_sway_look();
            return self.sway_titles();
        }
        // подчищаем сохранённые геометрии закрытых окон
        self.st.saved_max.retain(|id, _| self.st.niri.wins.iter().any(|w| w.id == *id));
        let on = self.st.niri.stacking && self.st.set.titlebars && !self.st.locked && !self.st.niri.overview && crate::comp::niri();
        let held = match self.press.as_ref().map(|p| &p.act) {
            Some(Act::TDrag(id) | Act::TSize(id)) => Some(*id),
            _ => None,
        };
        if held.is_none() {
            self.let_go();
        } else {
            self.held_go();
        }
        // чего на экране нет, то и не едет
        let n = &self.st.niri;
        self.glides.retain(|id, _| on && n.win(*id).is_some_and(|w| n.ws.iter().any(|x| x.active && Some(x.id) == w.ws)));
        let (mut titles, mut grips): (Vec<Want>, Vec<Want>) = (vec![], vec![]);
        let mut low: Vec<(u64, i32, i32)> = vec![];
        if on {
            for out in self.output_names() {
                let (ow, oh) = self.output_size(&out);
                let screen = R::new(0, 0, ow, oh);
                let top = self.work_area(&out).y;
                let shell_bar = self.bar_rect(&out);
                let mut wins = stack(&self.st, &out);
                // шапки — там, где окна видны сейчас, а не куда едут
                self.glide_wins(&out, &mut wins, held);
                for (i, w) in wins.iter().enumerate() {
                    let tr = tile(w);
                    // настоящий полный экран (игра, видео) — без декора; развёрнутое на «столе» — с ним
                    let true_fs = w.fullscreen || (tr.w >= ow && tr.h >= oh && tr.y <= 2);
                    if !w.floating || tr.w <= 0 || tr.h <= 0 || true_fs {
                        continue;
                    }
                    let above: Vec<R> = shell_bar.into_iter().chain(wins[i + 1..].iter().flat_map(|a| {
                        let deco = if titled(&self.st, a) { vec![bar_of(&self.st, a), grip_of(tile(a))] } else { vec![] };
                        std::iter::once(tile(a)).chain(deco)
                    })).collect();
                    if titled(&self.st, w) {
                        let bar = bar_of(&self.st, w);
                        titles.extend(piece(w.id, &out, bar, screen, &above));
                        if bar.y < top && held != Some(w.id) && !self.gliding(w.id) {
                            low.push((w.id, tr.y, top - bar.y));
                        }
                    }
                    // у развёрнутого окна ручка размера не нужна
                    if !self.st.saved_max.contains_key(&w.id) {
                        grips.extend(piece(w.id, &out, grip_of(tr), screen, &above));
                    }
                }
            }
        }
        // шапка ушла под бар (окно открылось или само сдвинулось вверх) — окно ниже. Раз на каждое место: если
        // композитор его не подвинул, не просим снова
        for (id, y, d) in low {
            if self.st.titles.entry(id).or_default().pushed.replace(y) != Some(y) {
                self.de_shift(id, 0.0, d as f64);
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
        self.titles_layer();
        self.glide_on = true;
        let live: Vec<u64> = self
            .surfs
            .values()
            .filter_map(|s| if let SKind::Title(id) | SKind::Grip(id) = s.kind { Some(id) } else { None })
            .collect();
        self.st.titles.retain(|id, _| live.contains(id));
    }

    /// Окно тащат за собственную шапку программы: это ведёт сам niri и, пока не отпустят, не говорит, где оно (ни
    /// места, ни стола). Вырезать его из чужих шапок не по чему — на это время они уходят под окна
    fn titles_layer(&mut self) {
        let low = self.st.niri.wins.iter().any(|w| w.floating && w.ws.is_none() && w.layout.pos.is_none());
        if !low && !self.titles_low {
            return;
        }
        self.titles_low = low;
        for s in self.surfs.values().filter(|s| matches!(s.kind, SKind::Title(_) | SKind::Grip(_))) {
            s.layer.set_layer(if low { Layer::Bottom } else { Layer::Top });
            s.layer.commit();
        }
    }

    /// стол сменили, пока окно в руке: оно едет на новый вместе с курсором
    pub fn title_carry(&mut self) {
        let Some(Act::TDrag(id)) = self.press.as_ref().filter(|p| p.moved).map(|p| p.act.clone()) else { return };
        let Some(w) = self.st.niri.win(id) else { return };
        let Some(to) = self.st.niri.active_ws(&self.out_of(w)).map(|x| x.id).filter(|t| Some(*t) != w.ws) else { return };
        self.st.niri.act(json!({"MoveWindowToWorkspace": {"window_id": id, "reference": {"Id": to}, "focus": true}}));
    }

    /// кубик стола в баре под точкой монитора: бросить на него окно — отправить на этот стол
    fn desk_at(&self, out: &str, (x, y): (i32, i32)) -> Option<serde_json::Value> {
        let r = self.bar_rect(out).filter(|r| r.contains(x as f64, y as f64))?;
        let bar = self.surfs.values().find(|s| s.kind == SKind::Bar && s.output == out)?;
        bar.zones.iter().rev().filter(|z| z.r.contains((x - r.x) as f64, (y - r.y) as f64)).find_map(|z| match z.act {
            Act::Ws(id) => Some(json!({"Id": id})),
            Act::WsAt(idx) => Some(json!({"Index": idx})),
            _ => None,
        })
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

    /// тянем ручку: окно растёт и сжимается за мышкой, шапка — по событиям niri, то есть за самим окном (программа
    /// может отказаться от размера: терминал меняет его целыми буквами)
    pub fn grip_drag(&mut self, win: u64, sid: u32, start: (i32, i32), dx: f64, dy: f64) {
        let Some((x0, y0)) = self.st.niri.win(win).and_then(|w| w.layout.pos) else { return };
        let dx = dx.round().max((x0.round() as i32 + MIN_W - GRIP_IN - start.0) as f64);
        let dy = dy.round().max((y0.round() as i32 + MIN_H - GRIP_IN - start.1) as f64);
        if !self.hold_still() {
            return;
        }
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
        if self.tdrag_from.is_none() {
            self.tdrag_from = self.st.niri.win(win).map(|w| (tile(w).x, tile(w).y));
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
        if !self.hold_still() {
            return;
        }
        if let Some((_, _, ow, oh)) = self.st.saved_max.remove(&win) {
            // окно сожмётся к своему левому верхнему углу: сдвинуть, чтобы курсор остался на той же его доле
            if let (Some(tr), Some(p)) = (self.st.niri.win(win).map(tile), self.press.as_mut()) {
                let (sx, sy) = (keep_under(p.ax as i32 - tr.x, tr.w, ow.max(MIN_W)), keep_under(p.ay as i32 - tr.y, tr.h, oh.max(MIN_H)));
                start = (start.0 + sx, start.1 + sy);
                p.start = start;
                self.tdrag_from = Some((tr.x + sx, tr.y + sy));
                self.de_shift(win, sx as f64, sy as f64);
            }
            self.de_size(win, (ow, oh));
            if let Some(s) = self.surfs.get_mut(&sid) {
                let th = title_h(&self.st);
                let target = (ow.max(MIN_W), th);
                s.pending_size = Some(target);
                s.layer.set_size(target.0 as u32, target.1 as u32);
                s.layer.commit();
            }
        }
        let Some(w) = self.st.niri.win(win) else { return };
        let (tr, th) = (tile(w), head(&self.st, w));
        // упор считаем сами и одинаково для окна и шапки: у края они останавливаются вместе
        let (x, y) = rein(self.niri_area(w), (tr.w, tr.h + th), (start.0 + dx.round() as i32, start.1 + dy.round() as i32));
        let Some((mx, my)) = self.drag_step(win, (x - start.0) as f64, (y - start.1) as f64) else { return };
        self.de_shift(win, mx, my);
        self.drag_follow(sid, x, y);
        if let Some(g) = self.st.titles.get_mut(&win) {
            g.covered.clear();
        }
    }

    /// рабочая область, в которой двигается окно: ещё и без отступов у краёв (настройки → окна) — их вычитает niri
    fn niri_area(&self, w: &Win) -> R {
        let a = self.work_area(&self.out_of(w));
        let s = &self.st.set;
        let pad = |k: &str| (s.num(k) - s.num("win_gap")).max(0);
        let (l, r, b) = (pad("win_left"), pad("win_right"), pad("win_bottom"));
        R::new(a.x + l, a.y, (a.w - l - r).max(MIN_W), (a.h - b).max(MIN_H))
    }

    /// монитор окна
    fn out_of(&self, w: &Win) -> String {
        self.st.niri.ws.iter().find(|x| Some(x.id) == w.ws).map(|x| x.output.clone()).unwrap_or_else(|| self.focus_out())
    }

    /// окно тащат, курсор в (x, y) экрана: у края — показать, куда оно встанет
    pub fn title_snap(&mut self, sid: u32, x: f64, y: f64) {
        self.tdrag_at = (x as i32, y as i32);
        let Some(out) = self.surfs.get(&sid).map(|s| s.output.clone()).or_else(|| self.hold_out()).filter(|_| self.st.set.title_snap) else { return };
        let to = snap_zone(self.work_area(&out), self.output_size(&out), self.tdrag_at).filter(|_| self.desk_at(&out, self.tdrag_at).is_none());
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
        let sent = self.tdrag.take().filter(|t| t.0 == win).map(|t| t.1);
        let snap = self.st.snap.take();
        for s in self.find(&SKind::Snap) {
            self.destroy(s);
        }
        // где окно на деле: событие о последнем сдвиге могло ещё не прийти
        let from = self.tdrag_from.take();
        if let (Some(f), Some(d)) = (from, sent) {
            self.glide_drop(win, (f.0 + d.0 as i32, f.1 + d.1 as i32));
        }
        let desk = sent.and_then(|_| self.desk_at(&self.out_of(self.st.niri.win(win)?), self.tdrag_at));
        if let (Some(to), Some(d)) = (desk, sent) {
            // на другом столе — там же, где его взяли, а не под баром, куда его дотащили
            self.drop_at = None;
            self.de_shift(win, -d.0, -d.1);
            self.st.niri.act(json!({"MoveWindowToWorkspace": {"window_id": win, "reference": to, "focus": false}}));
        } else if let (Some(r), Some(f), Some(d)) = (snap, from, sent) {
            self.de_place(win, r, (f.0 + d.0 as i32, f.1 + d.1 as i32), f);
            let th = self.st.niri.win(win).map_or(0, |w| head(&self.st, w));
            self.drop_at = Some((win, (r.x, r.y + th), std::time::Instant::now()));
        } else if sent.is_some() {
            self.title_cross(win);
        }
        self.sync_titles();
    }

    pub fn grip_drag_end(&mut self, win: u64) {
        if let Some(at) = self.st.niri.win(win).map(|w| (tile(w).x, tile(w).y)).filter(|_| self.tdrag.is_some()) {
            self.glide_drop(win, at);
        }
        (self.tdrag, self.tdrag_from) = (None, None);
        self.sync_titles();
    }

    /// окно бросили, когда курсор был на соседнем мониторе: niri держит плавающее окно на его столе — перенести
    fn title_cross(&mut self, win: u64) {
        let Some(from) = self.st.niri.win(win).map(|w| self.out_of(w)) else { return };
        let o = self.output_pos(&from);
        let p = (o.0 + self.tdrag_at.0, o.1 + self.tdrag_at.1);
        let to = self.output_names().into_iter().find(|n| {
            let ((x, y), (w, h)) = (self.output_pos(n), self.output_size(n));
            R::new(x, y, w, h).contains(p.0 as f64, p.1 as f64)
        });
        if let Some(to) = to.filter(|n| *n != from) {
            self.st.niri.act(json!({"MoveWindowToMonitor": {"id": win, "output": to}}));
            self.st.niri.act(json!({"FocusWindow": {"id": win}}));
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
    fn a_window_and_its_titlebar_stop_together_at_the_edges() {
        let a = R::new(0, 38, 1920, 1042);
        let at = |x, y| rein(a, (400, 324), (x, y));
        assert_eq!(at(100, 200), (100, 200));
        // вбок — пока на экране остаётся край, вверх — до бара, вниз — пока видна шапка
        assert_eq!(at(-900, 200), (-320, 200));
        assert_eq!(at(3000, 200), (1840, 200));
        assert_eq!(at(100, -50), (100, 38));
        assert_eq!(at(100, 2000), (100, 1000));
        // окно уже запаса целиком остаётся на экране
        assert_eq!(rein(a, (60, 60), (-500, 5000)), (0, 1020));
    }

    #[test]
    fn off_screen_part_of_a_titlebar_takes_no_input() {
        let p = piece(1, "x", R::new(-100, 60, 300, 26), R::new(0, 0, 1920, 1080), &[R::new(0, 0, 1920, 70)]).unwrap();
        // координаты — от самой шапки: слева 100 точек за экраном, сверху 10 под баром
        assert_eq!(p.vis, vec![R::new(100, 10, 200, 16)]);
        assert!(piece(1, "x", R::new(-300, 60, 300, 26), R::new(0, 0, 1920, 1080), &[]).is_none());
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
