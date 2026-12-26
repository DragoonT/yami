// Композитор без своего IPC (labwc, wayfire, river, cosmic и прочие): всё — по общим протоколам на нити
// Wayland, без единой строки в его настройках. Окна — wlr-foreign-toplevel-management, столы —
// ext-workspace (нет его — у каждого монитора один «стол»), сон мониторов — wlr-output-power.
// Шелл получает то же, что прислал бы niri (Msg::Niri), а действия niri, что niri.rs откладывает в
// `pending`, выполняются здесь. На каком столе окно, протоколы не говорят: помним стол, где оно было в
// фокусе (приём из Hikari, wioletowa). Перенести окно на другой стол по ним нельзя.

use crate::app::{App, Msg};
use serde_json::{json, Value};
use smithay_client_toolkit::reexports::client::{event_created_child, globals::{registry_queue_init, GlobalListContents}, protocol::{wl_output, wl_registry}, Connection, Dispatch, Proxy, QueueHandle, WEnum};
use std::collections::HashSet;
use wayland_protocols::ext::workspace::v1::client::{ext_workspace_group_handle_v1 as wgroup, ext_workspace_handle_v1 as wsh, ext_workspace_manager_v1 as wsm};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{zwlr_foreign_toplevel_handle_v1 as top, zwlr_foreign_toplevel_manager_v1 as mgr};
use wayland_protocols_wlr::output_power_management::v1::client::{zwlr_output_power_manager_v1 as pwr_mgr, zwlr_output_power_v1 as pwr};

#[derive(Default)]
pub struct Top {
    h: Option<top::ZwlrForeignToplevelHandleV1>,
    /// Wayland protocol_id (переиспользуется после destroy) и уникальный монотонный id для Niri
    proto_id: u32,
    id: u64,
    title: String,
    app_id: String,
    outputs: Vec<wl_output::WlOutput>,
    active: bool,
    min: bool,
    max: bool,
    full: bool,
    /// пришёл первый done: окно описано целиком
    ready: bool,
    /// порядок фокуса: больше — позже
    ts: u64,
    /// стол, где окно в последний раз было в фокусе
    ws: Option<u64>,
    /// было в фокусе в прошлый sync
    was: bool,
}

/// стол композитора (ext-workspace)
struct Space {
    h: wsh::ExtWorkspaceHandleV1,
    id: u64,
    name: String,
    /// номер по координатам; нет их — по имени, нет и там — по порядку появления
    coord: Option<u32>,
    active: bool,
    urgent: bool,
    hidden: bool,
    group: Option<wgroup::ExtWorkspaceGroupHandleV1>,
}

#[derive(Default)]
pub struct Wlr {
    pub mgr: Option<mgr::ZwlrForeignToplevelManagerV1>,
    wsm: Option<wsm::ExtWorkspaceManagerV1>,
    power: Option<pwr_mgr::ZwlrOutputPowerManagerV1>,
    tops: Vec<Top>,
    spaces: Vec<Space>,
    /// группы столов и их мониторы
    groups: Vec<(wgroup::ExtWorkspaceGroupHandleV1, Vec<wl_output::WlOutput>)>,
    known: Option<HashSet<u64>>,
    clock: u64,
    next_id: u64,
    /// что-то пришло: собрать картину, когда разобрана вся пачка событий
    dirty: bool,
    /// активные столы прошлого sync; сменились при том же окне в фокусе — перепроверить через секунду
    active: Vec<u64>,
    recheck: bool,
    /// стол, с которого ушли: «прошлый стол»
    prev: u64,
    /// монитор, где был фокус: окон нет — остаётся он
    out: String,
    /// последнее отправленное: то же самое не шлём
    sent: Value,
}

/// сколько мониторов может делить один стол (labwc держит столы общими): номер для niri — стол << 4 | монитор
const SHARE: u32 = 4;

/// стол, на котором окно: в фокусе — активный на его мониторе, если фокус пришёл сейчас или столы не
/// менялись; фокус старый, а столы сменились — верить рано (события окна и стола приходят порознь)
fn settle(ws: Option<u64>, active: bool, was: bool, moved: bool, here: Option<u64>) -> Option<u64> {
    if ws.is_none() || (active && (!was || !moved)) { here.or(ws) } else { ws }
}

/// номер и имя стола: «3» — это номер, а не имя
fn label(name: &str, coord: Option<u32>, nth: usize) -> (u32, Option<&str>) {
    let num = name.parse::<u32>().ok();
    (num.or(coord.map(|c| c + 1)).unwrap_or(nth as u32 + 1), Some(name).filter(|n| num.is_none() && !n.is_empty()))
}

impl App {
    /// протоколы есть и шелл не под niri/Hyprland/sway: окна и столы отсюда
    pub fn wlr_bind(&mut self, globals: &smithay_client_toolkit::reexports::client::globals::GlobalList) {
        if self.st.niri.comp != crate::comp::Comp::Other {
            return;
        }
        self.wlr.mgr = globals.bind(&self.qh, 1..=3, ()).ok();
        self.wlr.wsm = globals.bind(&self.qh, 1..=1, ()).ok();
        self.wlr.power = globals.bind(&self.qh, 1..=1, ()).ok();
        self.wlr.dirty = true;
    }

    /// собрать картину заново, когда кончится пачка событий (flush)
    pub(crate) fn wlr_sync(&mut self) {
        self.wlr.dirty = true;
    }

    /// раз в секунду: фокус и столы успокоились
    pub fn wlr_tick(&mut self) {
        if std::mem::take(&mut self.wlr.recheck) {
            self.wlr.dirty = true;
        }
    }

    fn wlr_out(&self, o: &wl_output::WlOutput) -> Option<String> {
        self.outputs.info(o).and_then(|i| i.name)
    }

    /// окна и столы словами niri — шелл разберёт их как события niri
    fn wlr_send(&mut self) {
        let outs: Vec<String> = self.output_names();
        // фокус — у окна; окна нет — где курсор над шеллом, иначе где был
        let focus = self.wlr.tops.iter().filter(|t| t.active).flat_map(|t| t.outputs.iter()).find_map(|o| self.wlr_out(o));
        let hover = || self.ptr.and_then(|p| self.surfs.get(&p.0)).map(|s| s.output.clone());
        let focus = focus.or_else(hover).or_else(|| Some(self.wlr.out.clone())).filter(|o| outs.contains(o)).or_else(|| outs.first().cloned()).unwrap_or_default();
        self.wlr.out = focus.clone();
        let mut ws: Vec<Value> = vec![];
        for (n, o) in outs.iter().enumerate() {
            let on = |s: &&Space| !s.hidden && s.group.as_ref().is_some_and(|g| self.wlr.groups.iter().any(|(h, v)| h == g && v.iter().any(|x| self.wlr_out(x).as_ref() == Some(o))));
            for (i, s) in self.wlr.spaces.iter().filter(on).enumerate() {
                let (idx, name) = label(&s.name, s.coord, i);
                ws.push(json!({"id": s.id << SHARE | n as u64, "idx": idx, "name": name, "output": o, "is_active": s.active, "is_focused": s.active && *o == focus, "is_urgent": s.urgent}));
            }
            // столов протокол не дал (или на этом мониторе их нет) — монитор и есть стол
            if !ws.iter().any(|w| w["output"] == json!(o)) {
                ws.push(json!({"id": n as u64 + 1, "idx": 1, "name": null, "output": o, "is_active": true, "is_focused": *o == focus, "is_urgent": false}));
            }
        }
        let active: Vec<u64> = ws.iter().filter(|w| w["is_active"] == true).filter_map(|w| w["id"].as_u64()).collect();
        let moved = active != self.wlr.active && !self.wlr.active.is_empty();
        if let Some(w) = self.st.niri.ws.iter().find(|w| w.focused && moved && !active.contains(&w.id)) {
            self.wlr.prev = w.id;
        }
        let live: HashSet<u64> = ws.iter().filter_map(|w| w["id"].as_u64()).collect();
        let mut tops = std::mem::take(&mut self.wlr.tops);
        for t in tops.iter_mut().filter(|t| t.ready) {
            let out = t.outputs.iter().find_map(|o| self.wlr_out(o)).unwrap_or_else(|| focus.clone());
            let here = ws.iter().find(|w| w["is_active"] == true && w["output"] == json!(out)).and_then(|w| w["id"].as_u64());
            t.ws = settle(t.ws.filter(|w| live.contains(w)), t.active, t.was, moved, here);
            self.wlr.recheck |= moved && t.active && t.was;
            t.was = t.active;
        }
        let wins: Vec<Value> = tops.iter().filter(|t| t.ready).map(|t| json!({"id": t.id, "title": t.title, "app_id": t.app_id, "workspace_id": t.ws, "is_floating": false, "is_focused": t.active, "is_urgent": false, "is_fullscreen": t.full, "focus_timestamp": {"secs": t.ts as f64, "nanos": 0}, "layout": {"tile_size": [0, 0]}, "is_minimized": t.min})).collect();
        (self.wlr.tops, self.wlr.active) = (tops, active);
        let now = json!([ws, wins]);
        if now == self.wlr.sent {
            return;
        }
        self.wlr.sent = now;
        let _ = self.tx.send(Msg::Niri(json!({"WorkspacesChanged": {"workspaces": ws}})));
        let ids: HashSet<u64> = wins.iter().filter_map(|w| w["id"].as_u64()).collect();
        match &self.wlr.known {
            None => {
                let _ = self.tx.send(Msg::Niri(json!({"WindowsChanged": {"windows": wins}})));
            }
            Some(k) => {
                let (old, new): (Vec<Value>, Vec<Value>) = wins.into_iter().partition(|w| w["id"].as_u64().is_some_and(|i| k.contains(&i)));
                let _ = self.tx.send(Msg::Niri(json!({"WindowsChanged": {"windows": old}})));
                for w in new {
                    let _ = self.tx.send(Msg::Niri(json!({"WindowOpenedOrChanged": {"window": w}})));
                }
            }
        }
        self.wlr.known = Some(ids);
    }

    /// на стол `id` (номер для niri)
    fn wlr_go(&self, id: u64) {
        if let (Some(s), Some(m)) = (self.wlr.spaces.iter().find(|s| s.id == id >> SHARE), &self.wlr.wsm) {
            s.h.activate();
            m.commit();
        }
    }

    /// мониторы спят или просыпаются
    fn wlr_power(&self, on: bool) {
        let Some(m) = &self.wlr.power else { return };
        for o in self.outputs.outputs() {
            let p = m.get_output_power(&o, &self.qh, ());
            p.set_mode(if on { pwr::Mode::On } else { pwr::Mode::Off });
            p.destroy();
        }
    }

    /// события и отложенные действия niri.rs — руками протокола (зовётся из flush)
    pub fn wlr_apply(&mut self) {
        if std::mem::take(&mut self.wlr.dirty) {
            self.wlr_send();
        }
        let acts: Vec<Value> = std::mem::take(&mut *self.st.niri.pending.borrow_mut());
        if acts.is_empty() {
            return;
        }
        let seat = self.seat.seats().next();
        for a in acts {
            let Value::Object(m) = &a else { continue };
            let Some((k, v)) = m.iter().next() else { continue };
            let here = self.st.niri.ws.iter().find(|w| w.focused);
            let near = |by: i64| {
                let cur = here?;
                let mut on: Vec<_> = self.st.niri.ws.iter().filter(|w| w.output == cur.output).collect();
                on.sort_by_key(|w| w.idx);
                let i = on.iter().position(|w| w.id == cur.id)? as i64 + by;
                usize::try_from(i).ok().and_then(|i| on.get(i)).map(|w| w.id)
            };
            match k.as_str() {
                "FocusWorkspace" => {
                    let r = &v["reference"];
                    let by_idx = || self.st.niri.ws.iter().find(|w| Some(w.idx as u64) == r["Index"].as_u64() && here.is_none_or(|h| h.output == w.output)).map(|w| w.id);
                    if let Some(id) = r["Id"].as_u64().or_else(by_idx) {
                        self.wlr_go(id);
                    }
                    continue;
                }
                "FocusWorkspacePrevious" => {
                    self.wlr_go(self.wlr.prev);
                    continue;
                }
                "FocusWorkspaceUp" | "FocusWorkspaceDown" => {
                    if let Some(id) = near(if k == "FocusWorkspaceUp" { -1 } else { 1 }) {
                        self.wlr_go(id);
                    }
                    continue;
                }
                "PowerOffMonitors" | "PowerOnMonitors" => {
                    self.wlr_power(k == "PowerOnMonitors");
                    continue;
                }
                "Quit" => {
                    quit();
                    continue;
                }
                _ => {}
            }
            let id = v["id"].as_u64().or(v["window_id"].as_u64()).unwrap_or(0);
            let Some(t) = self.wlr.tops.iter().find(|t| if id > 0 { t.id == id } else { t.active }) else { continue };
            let Some(h) = &t.h else { continue };
            match k.as_str() {
                "FocusWindow" | "YamiRestore" => {
                    if t.min {
                        h.unset_minimized();
                    }
                    if let Some(s) = &seat {
                        h.activate(s);
                    }
                }
                "CloseWindow" => h.close(),
                "YamiMinimize" => h.set_minimized(),
                "FullscreenWindow" => {
                    if t.full {
                        h.unset_fullscreen();
                    } else {
                        h.set_fullscreen(None);
                    }
                }
                "MaximizeWindowToEdges" | "MaximizeColumn" => {
                    if t.max {
                        h.unset_maximized();
                    } else {
                        h.set_maximized();
                    }
                }
                _ => {}
            }
        }
    }
}

/// выйти из сеанса: у labwc есть своя команда, остальным сеанс закрывает logind
fn quit() {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    if env("LABWC_PID").is_some() {
        App::spawn(&["labwc".into(), "--exit".into()]);
    } else if let Some(id) = env("XDG_SESSION_ID") {
        App::spawn(&["loginctl".into(), "terminate-session".into(), id]);
    }
}

impl Dispatch<mgr::ZwlrForeignToplevelManagerV1, ()> for App {
    fn event(app: &mut Self, _: &mgr::ZwlrForeignToplevelManagerV1, e: mgr::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            mgr::Event::Toplevel { toplevel } => {
                let proto_id = toplevel.id().protocol_id();
                app.wlr.next_id += 1;
                let id = app.wlr.next_id;
                app.wlr.tops.push(Top { h: Some(toplevel), proto_id, id, ..Default::default() });
            }
            mgr::Event::Finished => {
                app.wlr.mgr = None;
                for top in app.wlr.tops.drain(..) {
                    if let Some(h) = top.h {
                        h.destroy();
                    }
                }
                app.wlr_sync();
            }
            _ => {}
        }
    }

    event_created_child!(App, mgr::ZwlrForeignToplevelManagerV1, [
        mgr::EVT_TOPLEVEL_OPCODE => (top::ZwlrForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<top::ZwlrForeignToplevelHandleV1, ()> for App {
    fn event(app: &mut Self, h: &top::ZwlrForeignToplevelHandleV1, e: top::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let proto_id = h.id().protocol_id();
        if let top::Event::Closed = e {
            app.wlr.tops.retain(|t| t.proto_id != proto_id);
            h.destroy();
            app.wlr_sync();
            return;
        }
        app.wlr.clock += 1;
        let clock = app.wlr.clock;
        let Some(t) = app.wlr.tops.iter_mut().find(|t| t.proto_id == proto_id) else { return };
        match e {
            top::Event::Title { title } => t.title = title,
            top::Event::AppId { app_id } => t.app_id = app_id,
            top::Event::OutputEnter { output } => {
                if !t.outputs.contains(&output) {
                    t.outputs.push(output);
                }
            }
            top::Event::OutputLeave { output } => t.outputs.retain(|o| *o != output),
            top::Event::State { state } => {
                let (max, min, active, full) = parse_state(&state);
                let was = t.active;
                (t.max, t.min, t.active, t.full) = (max, min, active, full);
                if t.active && !was {
                    t.ts = clock;
                }
            }
            top::Event::Done => {
                t.ready = true;
                app.wlr_sync();
            }
            _ => {}
        }
    }
}

impl Dispatch<wsm::ExtWorkspaceManagerV1, ()> for App {
    fn event(app: &mut Self, _: &wsm::ExtWorkspaceManagerV1, e: wsm::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let w = &mut app.wlr;
        match e {
            wsm::Event::WorkspaceGroup { workspace_group } => w.groups.push((workspace_group, vec![])),
            wsm::Event::Workspace { workspace } => {
                w.next_id += 1;
                w.spaces.push(Space { h: workspace, id: w.next_id, name: String::new(), coord: None, active: false, urgent: false, hidden: false, group: None });
            }
            wsm::Event::Done => w.dirty = true,
            wsm::Event::Finished => {
                w.spaces.drain(..).for_each(|s| s.h.destroy());
                w.groups.drain(..).for_each(|g| g.0.destroy());
                (w.wsm, w.dirty) = (None, true);
            }
            _ => {}
        }
    }

    event_created_child!(App, wsm::ExtWorkspaceManagerV1, [
        wsm::EVT_WORKSPACE_GROUP_OPCODE => (wgroup::ExtWorkspaceGroupHandleV1, ()),
        wsm::EVT_WORKSPACE_OPCODE => (wsh::ExtWorkspaceHandleV1, ()),
    ]);
}

impl Dispatch<wgroup::ExtWorkspaceGroupHandleV1, ()> for App {
    fn event(app: &mut Self, g: &wgroup::ExtWorkspaceGroupHandleV1, e: wgroup::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let w = &mut app.wlr;
        let outs = w.groups.iter_mut().find(|x| x.0 == *g).map(|x| &mut x.1);
        match (e, outs) {
            (wgroup::Event::OutputEnter { output }, Some(v)) => v.push(output),
            (wgroup::Event::OutputLeave { output }, Some(v)) => v.retain(|o| *o != output),
            (wgroup::Event::WorkspaceEnter { workspace }, _) => {
                if let Some(s) = w.spaces.iter_mut().find(|s| s.h == workspace) {
                    s.group = Some(g.clone());
                }
            }
            (wgroup::Event::WorkspaceLeave { workspace }, _) => {
                if let Some(s) = w.spaces.iter_mut().find(|s| s.h == workspace && s.group.as_ref() == Some(g)) {
                    s.group = None;
                }
            }
            (wgroup::Event::Removed, _) => {
                w.groups.retain(|x| x.0 != *g);
                g.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<wsh::ExtWorkspaceHandleV1, ()> for App {
    fn event(app: &mut Self, h: &wsh::ExtWorkspaceHandleV1, e: wsh::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let w = &mut app.wlr;
        let Some(i) = w.spaces.iter().position(|s| s.h == *h) else { return };
        let s = &mut w.spaces[i];
        match e {
            wsh::Event::Name { name } => s.name = name,
            wsh::Event::Coordinates { coordinates } => s.coord = coordinates.as_chunks::<4>().0.first().map(|c| u32::from_ne_bytes(*c)),
            wsh::Event::State { state: WEnum::Value(st) } => (s.active, s.urgent, s.hidden) = (st.contains(wsh::State::Active), st.contains(wsh::State::Urgent), st.contains(wsh::State::Hidden)),
            wsh::Event::Removed => {
                w.spaces.remove(i);
                h.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<pwr_mgr::ZwlrOutputPowerManagerV1, ()> for App {
    fn event(_: &mut Self, _: &pwr_mgr::ZwlrOutputPowerManagerV1, _: pwr_mgr::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<pwr::ZwlrOutputPowerV1, ()> for App {
    fn event(_: &mut Self, _: &pwr::ZwlrOutputPowerV1, _: pwr::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

/// окно в фокусе для CLI и обновлений (у них нет App): своё короткое подключение, id программы и «на весь экран»
pub fn focused_app() -> (String, bool) {
    #[derive(Default)]
    struct Probe(Vec<(top::ZwlrForeignToplevelHandleV1, String, (bool, bool))>);
    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Probe {
        fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
    }
    impl Dispatch<mgr::ZwlrForeignToplevelManagerV1, ()> for Probe {
        fn event(p: &mut Self, _: &mgr::ZwlrForeignToplevelManagerV1, e: mgr::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
            if let mgr::Event::Toplevel { toplevel } = e {
                p.0.push((toplevel, String::new(), (false, false)));
            }
        }
        event_created_child!(Probe, mgr::ZwlrForeignToplevelManagerV1, [mgr::EVT_TOPLEVEL_OPCODE => (top::ZwlrForeignToplevelHandleV1, ())]);
    }
    impl Dispatch<top::ZwlrForeignToplevelHandleV1, ()> for Probe {
        fn event(p: &mut Self, h: &top::ZwlrForeignToplevelHandleV1, e: top::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
            let Some(t) = p.0.iter_mut().find(|t| t.0 == *h) else { return };
            match e {
                top::Event::AppId { app_id } => t.1 = app_id,
                top::Event::State { state } => {
                    let (_, _, active, full) = parse_state(&state);
                    t.2 = (active, full);
                }
                _ => {}
            }
        }
    }
    let ask = || {
        let conn = Connection::connect_to_env().ok()?;
        let (globals, mut q) = registry_queue_init::<Probe>(&conn).ok()?;
        let _m: mgr::ZwlrForeignToplevelManagerV1 = globals.bind(&q.handle(), 1..=3, ()).ok()?;
        let mut p = Probe::default();
        // окна приходят в ответ на bind, их свойства — следом
        q.roundtrip(&mut p).ok()?;
        q.roundtrip(&mut p).ok()?;
        p.0.into_iter().find(|t| t.2 .0).map(|t| (t.1, t.2 .1))
    };
    ask().unwrap_or_default()
}

/// массив u32 в порядке байт машины: 0 maximized, 1 minimized, 2 activated, 3 fullscreen
fn parse_state(state: &[u8]) -> (bool, bool, bool, bool) {
    let st: Vec<u32> = state.as_chunks::<4>().0.iter().map(|c| u32::from_ne_bytes(*c)).collect();
    (st.contains(&0), st.contains(&1), st.contains(&2), st.contains(&3))
}

#[cfg(test)]
mod tests {
    use super::{label, parse_state, settle};

    #[test]
    fn a_window_keeps_the_workspace_it_was_focused_on() {
        // новое окно — на активном столе; без фокуса остаётся, где было
        assert_eq!(settle(None, false, false, false, Some(1)), Some(1));
        assert_eq!(settle(Some(1), false, true, true, Some(2)), Some(1));
        // стол сменился, а фокус ещё числится за старым окном: подождать, потом поверить
        assert_eq!(settle(Some(1), true, true, true, Some(2)), Some(1));
        assert_eq!(settle(Some(1), true, true, false, Some(2)), Some(2));
        // фокус только что пришёл
        assert_eq!(settle(Some(1), true, false, true, Some(2)), Some(2));
    }

    #[test]
    fn workspace_numbers_and_names() {
        assert_eq!(label("3", Some(0), 7), (3, None));
        assert_eq!(label("web", Some(1), 7), (2, Some("web")));
        assert_eq!(label("", None, 2), (3, None));
    }

    #[test]
    fn parses_wlr_toplevel_state_flags() {
        let mut raw = Vec::new();
        for f in [1u32, 3u32] {
            raw.extend_from_slice(&f.to_ne_bytes());
        }
        assert_eq!(parse_state(&raw), (false, true, false, true));
        assert_eq!(parse_state(&[1, 2, 3]), (false, false, false, false));
    }
}
