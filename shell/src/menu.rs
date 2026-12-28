// Пиксельное меню у курсора: меню трея (dbusmenu, по уровням), меню окна (свернуть,
// во весь экран, плавающим, поверх всех…), меню виджета в режиме расстановки.

use crate::app::{App, SKind, State};
use crate::font::{Fonts, PX};
use crate::gfx::{BoxStyle, R};
use crate::ui::{Act, Cur, Ui};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
use smithay_client_toolkit::shell::WaylandSurface;

#[derive(Clone, Debug, PartialEq)]
pub enum MAct {
    Win(u64, &'static str),
    WinWs(u64, u32),
    Tray(String, String, i32),
    Widget(u32, &'static str, String),
    WidgetDel(u32),
    WidgetDup(u32),
    WidgetEdit,
    MaskEdit,
    /// список шрифтов для часов
    DialFont(u32),
    Dock(String, &'static str),
    /// действие программы из её .desktop: id и команда
    DockRun(String, String),
    DeskOp(String),
    DeskApp(String),
    DeskItemOp(String, &'static str),
    /// открыть файл стола программой: ключ, id
    DeskWith(String, String),
}

#[derive(Clone, Debug, Default)]
pub struct MItem {
    pub label: String,
    pub icon: String,
    pub check: Option<bool>,
    pub enabled: bool,
    pub sep: bool,
    pub danger: bool,
    /// заголовок раздела (не нажимается)
    pub head: bool,
    /// строка вариантов в ряд: подпись, действие, выбран ли
    pub chips: Vec<(String, MAct, bool)>,
    /// меню не закрывается после нажатия
    pub keep: bool,
    pub act: Option<MAct>,
    pub children: Vec<MItem>,
    /// клавиша того же действия — тускло справа
    pub key: &'static str,
}

impl MItem {
    pub fn new(label: &str, icon: &str, act: MAct) -> MItem {
        MItem { label: label.into(), icon: icon.into(), enabled: true, act: Some(act), ..Default::default() }
    }
    pub fn sep() -> MItem {
        MItem { sep: true, ..Default::default() }
    }
    pub fn head(label: &str) -> MItem {
        MItem { label: label.into(), head: true, ..Default::default() }
    }
    pub fn chips(label: &str, chips: Vec<(String, MAct, bool)>) -> MItem {
        MItem { label: label.into(), enabled: true, chips, keep: true, ..Default::default() }
    }
    pub fn keep(mut self) -> MItem {
        self.keep = true;
        self
    }
    pub fn check(mut self, on: bool) -> MItem {
        self.check = Some(on);
        self
    }
    pub fn key(mut self, k: &'static str) -> MItem {
        self.key = k;
        self
    }
    pub fn danger(mut self) -> MItem {
        self.danger = true;
        self
    }
    pub fn sub(label: &str, icon: &str, children: Vec<MItem>) -> MItem {
        MItem { label: label.into(), icon: icon.into(), enabled: true, children, ..Default::default() }
    }
}

pub struct MenuState {
    pub output: String,
    pub x: i32,
    pub y: i32,
    pub stack: Vec<(String, Vec<MItem>)>,
    pub cur: Option<usize>,
    /// меню настроек этого виджета: после правки пересобирается на месте
    pub widget: Option<u32>,
}

impl MenuState {
    pub fn new(output: &str, x: i32, y: i32, title: &str, items: Vec<MItem>) -> MenuState {
        MenuState { output: output.into(), x, y, stack: vec![(title.into(), items)], cur: None, widget: None }
    }
    fn top(&self) -> &(String, Vec<MItem>) {
        self.stack.last().unwrap()
    }
    /// строки меню: «назад» на подуровнях
    fn rows(&self) -> Vec<MItem> {
        let mut v = vec![];
        if self.stack.len() > 1 {
            v.push(MItem { label: "назад".into(), icon: "up".into(), enabled: true, ..Default::default() });
        }
        v.extend(self.top().1.iter().cloned());
        v
    }
}

const W_MIN: i32 = 240;

fn row_h(r: &MItem) -> i32 {
    if r.sep {
        9
    } else if r.head {
        20
    } else if !r.chips.is_empty() {
        28
    } else {
        24
    }
}

pub fn size(m: &MenuState, f: &mut Fonts) -> (i32, i32) {
    let rows = m.rows();
    let mut w = W_MIN;
    for r in &rows {
        if !r.chips.is_empty() {
            let lw = f.width(PX, crate::i18n::tr(&r.label));
            let cw: i32 = r.chips.iter().map(|(l, _, _)| f.width(PX, crate::i18n::tr(l)) + 14).sum::<i32>() + (r.chips.len().saturating_sub(1) as i32) * 4;
            w = w.max(lw + cw + 34);
        } else {
            let kw = if r.key.is_empty() { 0 } else { f.width(PX, r.key) + 16 };
            w = w.max(f.width(PX, crate::i18n::tr(&r.label)) + 64 + kw);
        }
    }
    let mut h = 10 + if m.top().0.is_empty() { 0 } else { 24 };
    for r in &rows {
        h += row_h(r);
    }
    (w.min(440) + 4, h + 4)
}

pub fn draw(ui: &mut Ui, st: &State, w: i32, h: i32) {
    let t = ui.t;
    let Some(m) = &st.menu else { return };
    let fr = R::new(0, 0, w - 4, h - 4);
    ui.cv.pxbox(fr, &BoxStyle::new(t.panel, t.border).shadow(4));
    // верхняя акцентная полоска, как у всплывашек шелла
    ui.cv.part(R::new(0, 0, fr.w, fr.h), 2, 0, R::new(2, 0, fr.w - 4, 2), t.red);
    ui.zone(fr, Act::Block, Cur::Default);
    let mut y = 6;
    let title = &m.top().0;
    if !title.is_empty() {
        ui.text_in(PX, R::new(12, y, fr.w - 24, 18), title, t.red);
        ui.cv.fill(R::new(8, y + 20, fr.w - 16, 1), t.border.fade(0.7));
        y += 24;
    }
    for (i, it) in m.rows().iter().enumerate() {
        let rh = row_h(it);
        if it.sep {
            ui.cv.fill(R::new(10, y + 4, fr.w - 20, 1), t.border.fade(0.75));
            y += rh;
            continue;
        }
        if it.head {
            let lw = ui.text_in(PX, R::new(10, y, fr.w - 20, rh), &it.label, t.text_faint);
            let lx = 10 + lw + 8;
            if lx < fr.w - 12 {
                ui.cv.fill(R::new(lx, y + rh / 2, fr.w - 10 - lx, 1), t.border.fade(0.5));
            }
            y += rh;
            continue;
        }
        let r = R::new(5, y, fr.w - 10, rh);
        if !it.chips.is_empty() {
            ui.text_in(PX, R::new(r.x + 6, r.y, r.w / 2, r.h), &it.label, t.text_dim);
            let mut cx = r.right() - 4;
            for (ci, (cl, _, on)) in it.chips.iter().enumerate().rev() {
                let cw = ui.w(PX, cl) + 12;
                cx -= cw;
                let cr = R::new(cx, r.y + 3, cw, r.h - 6);
                let ch = ui.hover(cr);
                ui.cv.pxbox(cr, &BoxStyle::new(if *on { t.red } else if ch { t.surface_hi } else { t.surface }, if *on { t.ember } else if ch { t.red } else { t.border }).bevel(*on));
                ui.text_center(PX, cr, cl, if *on { t.on_accent } else if ch { t.text_hi } else { t.text });
                ui.zone(cr, Act::MenuChip(i, ci), Cur::Pointer);
                cx -= 4;
            }
            y += rh;
            continue;
        }
        let hov = it.enabled && (ui.hover(r) || m.cur == Some(i));
        let danger_fg = yami_px::theme::contrast_fg(t.blood);
        if hov {
            ui.cv.pxbox(r, &BoxStyle::new(if it.danger { t.blood } else { t.surface_hi }, if it.danger { t.ember } else { t.red.fade(0.6) }));
        }
        let ic = R::new(r.x + 7, r.y, 14, r.h);
        if let Some(on) = it.check {
            let b = R::new(ic.x + 1, r.cy() - 6, 12, 12);
            ui.cv.pxbox(b, &BoxStyle::new(if on { t.red } else { t.code_bg }, if on { t.ember } else { t.border }));
            if on {
                ui.cv.tick(b, 3, t.on_accent);
            }
        } else if !it.icon.is_empty() {
            if crate::gfx::icon7(&it.icon).is_some() {
                ui.cv.icon_in(&it.icon, ic, 2, if it.danger && hov { danger_fg } else if it.danger { t.ember } else if hov { t.red } else { t.text_dim });
            } else {
                let name = it.icon.clone();
                ui.app_icon(&name, ic.x - 1, r.cy() - 8, 16, 1.0);
            }
        }
        let c = if !it.enabled { t.text_faint } else if it.danger && hov { danger_fg } else if hov { t.text_hi } else { t.text };
        ui.text_in(PX, R::new(r.x + 29, r.y, r.w - 48, r.h), &it.label, c);
        if !it.key.is_empty() {
            ui.text_right(PX, R::new(r.x, r.y, r.w - 10, r.h), it.key, if it.danger && hov { danger_fg } else { t.text_faint });
        }
        if !it.children.is_empty() {
            ui.cv.icon("right", r.right() - 14, r.cy() - 4, 1, if it.danger && hov { danger_fg } else if hov { t.red } else { t.text_dim });
        }
        if it.enabled {
            ui.zone(r, if i == 0 && m.stack.len() > 1 { Act::MenuBack } else { Act::Menu(i) }, Cur::Pointer);
        }
        y += rh;
    }
}

impl App {
    pub fn menu_pick(&mut self, i: usize) {
        let Some(m) = self.st.menu.as_mut() else { return };
        let rows = m.rows();
        let Some(it) = rows.get(i).cloned() else { return };
        if it.head || it.sep || !it.chips.is_empty() {
            return;
        }
        if m.stack.len() > 1 && i == 0 {
            m.stack.pop();
            m.cur = None;
            self.resize_menu();
            return;
        }
        if !it.children.is_empty() {
            m.stack.push((it.label.clone(), it.children.clone()));
            m.cur = None;
            self.resize_menu();
            return;
        }
        let act = it.act.clone();
        let keep = it.keep;
        if !keep {
            self.close_menu();
        }
        if let Some(a) = act {
            self.menu_act(a);
        }
        if keep {
            self.refresh_widget_menu();
            self.dirty(&SKind::Menu);
        }
    }

    pub fn menu_chip(&mut self, row: usize, idx: usize) {
        let act = self.st.menu.as_ref().and_then(|m| m.rows().get(row)?.chips.get(idx).map(|c| c.1.clone()));
        let Some(a) = act else { return };
        self.menu_act(a);
        self.refresh_widget_menu();
        self.dirty(&SKind::Menu);
    }

    fn refresh_widget_menu(&mut self) {
        let Some(wid) = self.st.menu.as_ref().and_then(|m| m.widget) else { return };
        let Some(w) = self.st.set.widgets.iter().find(|w| w.id == wid).cloned() else {
            self.close_menu();
            return;
        };
        if let Some(m) = self.st.menu.as_mut() {
            if let Some(top) = m.stack.first_mut() {
                top.1 = crate::widgets::widget_menu(&w);
            }
        }
        self.resize_menu();
    }

    fn resize_menu(&mut self) {
        let Some(m) = &self.st.menu else { return };
        let (w, h) = size(m, &mut self.res.fonts);
        for s in self.surfs.values_mut() {
            if s.kind == SKind::Menu && !s.closing {
                s.layer.set_size(w as u32, h as u32);
                s.layer.commit();
                s.dirty = true;
            }
        }
    }

    pub fn menu_act(&mut self, a: MAct) {
        match a {
            MAct::Win(id, op) => self.window_op(id, op),
            MAct::WinWs(id, idx) => {
                self.st.niri.act(serde_json::json!({"MoveWindowToWorkspace": {"window_id": id, "reference": {"Index": idx}, "focus": false}}));
            }
            MAct::Tray(svc, path, item) => {
                crate::dbus::tray_menu_click(&svc, &path, item);
                // пункт выбран из меню во всплывашке трея — закрыть и её
                if self.st.popup_is("tray") {
                    self.close_popup();
                }
            }
            MAct::Widget(id, key, val) => {
                if let Some(w) = self.st.set.widget_mut(id) {
                    crate::widgets::set_opt(w, key, &val);
                }
                self.settings_changed();
            }
            MAct::Dock(id, op) => self.dock_op(&id, op),
            MAct::DockRun(id, exec) => self.dock_run(&id, &exec),
            MAct::WidgetDel(id) => {
                self.st.set.widgets.retain(|w| w.id != id);
                self.settings_changed();
            }
            MAct::WidgetDup(id) => {
                if let Some(mut copy) = self.st.set.widgets.iter().find(|w| w.id == id).cloned() {
                    copy.id = self.st.set.next_widget_id();
                    if copy.x >= 0 {
                        copy.x += 24;
                    }
                    if copy.y >= 0 {
                        copy.y += 24;
                    }
                    self.st.set.widgets.push(copy);
                    self.settings_changed();
                }
            }
            MAct::WidgetEdit => {
                self.close_menu();
                self.set_editing(!self.st.editing);
            }
            MAct::DialFont(id) => {
                self.st.sel_widget = id;
                self.open_settings_tab("widgets");
                self.dial_pick(id);
            }
            MAct::MaskEdit => {
                self.close_menu();
                self.maskedit_open(false);
            }
            MAct::DeskOp(op) => {
                self.close_menu();
                self.desktop_op(&op);
            }
            MAct::DeskApp(id) => {
                self.close_menu();
                self.desktop_add_app(&id);
            }
            MAct::DeskItemOp(key, op) => {
                self.close_menu();
                self.desktop_item_op(&key, op);
            }
            MAct::DeskWith(key, app) => {
                self.close_menu();
                self.desk_open_with(&key, &app);
            }
        }
    }

    pub fn menu_key(&mut self, e: &KeyEvent) {
        let Some(m) = self.st.menu.as_mut() else { return };
        let rows = m.rows();
        let n = rows.len();
        let ok = |i: usize| !rows[i].sep && !rows[i].head && rows[i].chips.is_empty() && rows[i].enabled;
        match e.keysym {
            Keysym::Escape => self.close_menu(),
            Keysym::Down | Keysym::Up => {
                let mut i = m.cur.unwrap_or(if e.keysym == Keysym::Down { n - 1 } else { 0 });
                for _ in 0..n {
                    i = if e.keysym == Keysym::Down { (i + 1) % n } else { (i + n - 1) % n };
                    if ok(i) {
                        break;
                    }
                }
                m.cur = Some(i);
            }
            Keysym::Return | Keysym::KP_Enter | Keysym::Right => {
                if let Some(c) = m.cur {
                    self.menu_pick(c);
                }
            }
            Keysym::Left | Keysym::BackSpace
                if m.stack.len() > 1 => {
                    m.stack.pop();
                    m.cur = None;
                    self.resize_menu();
                }
            _ => {}
        }
        self.dirty(&SKind::Menu);
    }

    /// меню окна у курсора (ПКМ по окну в баре или по заголовку)
    pub fn open_window_menu(&mut self, id: u64, out: &str, x: i32, y: i32) {
        let Some(w) = self.st.niri.win(id).cloned() else { return };
        let min = self.st.niri.is_min(&w);
        let mut items = vec![
            MItem::new(if min { "вернуть" } else { "свернуть" }, if min { "up" } else { "min" }, MAct::Win(id, "minimize")),
            MItem::new("развернуть", "max", MAct::Win(id, "maximize")),
            MItem::new("во весь экран", "max", MAct::Win(id, "fullscreen")),
            MItem::new(if w.floating { "в ленту" } else { "плавающим" }, if w.floating { "tile" } else { "float" }, MAct::Win(id, "float")),
            MItem::new("по центру", "grid", MAct::Win(id, "center")),
        ];
        if self.st.niri.stacking && self.st.set.titlebars && w.floating && crate::comp::niri() && !w.app_id.is_empty() {
            items.push(MItem::new("шапка yami", "window", MAct::Win(id, "titlebar")).check(crate::titles::titled(&self.st, &w)));
        }
        // на другой стол
        let mut wsm = vec![];
        for ws in self.st.niri.ws.iter().filter(|x| x.output == out) {
            let name = ws.name.clone().unwrap_or_else(|| crate::tf!("стол {}", "workspace {}", "área de trabalho {}", ws.idx));
            wsm.push(MItem::new(&name, "right", MAct::WinWs(id, ws.idx)));
        }
        if !wsm.is_empty() {
            items.push(MItem::sub("на стол", "right", wsm));
        }
        items.push(MItem::sep());
        items.push(MItem::new("закрыть", "close", MAct::Win(id, "close")).danger());
        let title = if w.app_id.is_empty() { w.title.clone() } else { w.app_id.clone() };
        self.close_popup();
        self.open_menu(MenuState::new(out, x, y, &title, items));
    }

    pub fn window_op(&mut self, id: u64, op: &str) {
        use serde_json::json;
        let n = &mut self.st.niri;
        match op {
            "minimize" => n.toggle_minimize(id),
            "maximize" => {
                if n.stacking && crate::comp::niri() && n.win(id).is_some_and(|w| w.floating) {
                    self.de_maximize_toggle(id);
                } else if n.win(id).map(|w| w.floating).unwrap_or(false) {
                    n.act(json!({"MaximizeWindowToEdges": {"id": id}}));
                } else {
                    n.act(json!({"FocusWindow": {"id": id}}));
                    n.act(json!({"MaximizeColumn": {}}));
                }
            }
            "titlebar" => self.title_toggle(id),
            "fullscreen" => n.act(json!({"FullscreenWindow": {"id": id}})),
            "float" => n.act(json!({"ToggleWindowFloating": {"id": id}})),
            "center" => {
                n.act(json!({"FocusWindow": {"id": id}}));
                n.act(json!({"CenterWindow": {"id": id}}));
            }
            "close" => n.close_window(id),
            "focus" => {
                if n.win(id).map(|w| n.is_min(w)).unwrap_or(false) {
                    n.restore(id);
                } else {
                    n.act(json!({"FocusWindow": {"id": id}}));
                }
            }
            o if o.starts_with("ws") => {
                if let Ok(idx) = o[2..].parse::<u32>() {
                    n.act(json!({"MoveWindowToWorkspace": {"window_id": id, "reference": {"Index": idx}, "focus": false}}));
                }
            }
            _ => {}
        }
    }

    pub fn open_tray_menu(&mut self, svc: &str, items: Vec<MItem>) {
        if items.is_empty() {
            return;
        }
        let (out, x, y) = self.tray_anchor.clone().unwrap_or_else(|| {
            let out = self.focus_out();
            // бар снизу — меню встанет над ним, у бокового — рядом (open_menu прижимает к нему)
            let y = if crate::bar::low(&self.st.set) { i32::MAX / 2 } else { self.bar_bottom(&out) + 2 };
            (out, if self.st.set.bar_pos == "right" { i32::MAX / 2 } else { 100 }, y)
        });
        let title = self.st.tray.iter().find(|t| t.service == svc).map(|t| t.title.clone()).unwrap_or_default();
        self.open_menu(MenuState::new(&out, x, y, &title, items));
    }
}
