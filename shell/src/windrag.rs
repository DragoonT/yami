// Mod+левая кнопка в режиме «стол» на niri. Свой перенос niri ведёт молча: пока окно тащат, места в событиях
// нет (Layout::with_windows), и шапке не за чем ехать, а у края — не с чем сравнить. Поэтому на «столе»
// сочетание забирает шелл (keys::kdl → `yami-shell msg win-drag`), а окно едет тем же кодом, что и за
// шапку: titles::title_drag, прилипание к краям, возврат размера развёрнутого.
//
// Курсор над чужим окном шеллу не виден, и на экраны ложится прозрачный слой (SKind::Hold). Отпускание кнопки,
// нажатие которой ушло в сочетание, niri глотает (suppressed_buttons), поэтому, как только слой поймал
// курсор, шлём отпускание сами, виртуальной мышью: niri глотает его, а настоящее придёт слою. Если кнопку
// успели отпустить раньше, слою придёт наше — и перенос тут же кончится. Залипнуть нечему.

use crate::app::{App, Press, SKind};
use crate::gfx::R;
use crate::ui::{Act, Cur};
use smithay_client_toolkit::reexports::client::{Connection, Dispatch, QueueHandle};
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind};
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
use std::time::{Duration, Instant};
use wayland_client::protocol::wl_pointer::ButtonState;
use wayland_protocols_wlr::virtual_pointer::v1::client::{zwlr_virtual_pointer_manager_v1 as vmgr, zwlr_virtual_pointer_v1 as vptr};

const LEFT: u32 = 0x110;
/// столько ждём курсор на слое: не пришёл — слой прочь, чтобы не закрывал окна
const WAIT: Duration = Duration::from_millis(700);

pub struct Hold {
    since: Instant,
    /// монитор, на котором окно взяли; None — курсора ещё не было
    out: Option<String>,
}

impl App {
    pub fn win_drag_start(&mut self) {
        let on = crate::comp::niri() && self.st.niri.stacking && !self.st.locked && !self.st.niri.overview;
        if !on || self.vptr.is_none() || self.hold.is_some() || self.press.is_some() {
            return;
        }
        // курсор над своей панелью: окно под ней тащить не просили
        if let Some(k) = self.ptr.and_then(|p| self.surf_kind(p.0)) {
            if !matches!(k, SKind::Title(_) | SKind::Grip(_) | SKind::Desktop | SKind::Wall | SKind::WallObj | SKind::Widget(_)) {
                return;
            }
        }
        self.hold = Some(Hold { since: Instant::now(), out: None });
        for out in self.output_names() {
            self.mk(SKind::Hold, &out, Layer::Overlay, "yami-hold", Anchor::all(), (0, 0), (0, 0, 0, 0), -1, KeyboardInteractivity::None);
        }
    }

    /// обзор столов открыли или закрыли: в нём окна между столами носит сам niri, и Mod+левую кнопку отдаём ему
    pub fn win_drag_overview(&mut self) {
        if !crate::comp::niri() || !self.st.niri.stacking {
            return;
        }
        if self.st.niri.overview {
            self.win_drag_end();
        }
        // файл niri заметил бы и сам, но через полсекунды: за окно к тому времени уже взялись
        if crate::keys::write(&self.st.set, self.st.niri.overview) {
            self.st.niri.act(serde_json::json!({"LoadConfigFile": {}}));
        }
    }

    pub fn win_drag_stop(&mut self) {
        if self.hold.take().is_none() {
            return;
        }
        for s in self.find(&SKind::Hold) {
            self.destroy(s);
        }
        self.ptr = None;
        self.cursor_now = None;
    }

    /// слой не дождался курсора или экран заперли
    pub fn win_drag_tick(&mut self) {
        let late = self.hold.as_ref().is_some_and(|h| h.out.is_none() && h.since.elapsed() > WAIT);
        if late || (self.hold.is_some() && self.st.locked) {
            self.win_drag_end();
        }
    }

    fn win_drag_end(&mut self) {
        if matches!(self.press.as_ref().map(|p| &p.act), Some(Act::TDrag(_))) {
            if let Some(p) = self.press.take() {
                self.on_drag_end(&p);
            }
        }
        self.win_drag_stop();
    }

    /// события курсора на слое
    pub fn win_drag_pointer(&mut self, sid: u32, e: &PointerEvent) {
        let Some(here) = self.surfs.get(&sid).map(|s| s.output.clone()) else { return };
        let (x, y) = e.position;
        match e.kind {
            PointerEventKind::Enter { serial } => {
                if serial != 0 {
                    self.enter_serial = serial;
                    self.cursor_now = None;
                    self.set_cursor(Cur::Grab);
                }
                if self.hold.as_ref().is_some_and(|h| h.out.is_none()) {
                    self.win_drag_take(&here, x, y);
                } else {
                    self.win_drag_move(&here, x, y);
                }
            }
            PointerEventKind::Motion { .. } => self.win_drag_move(&here, x, y),
            PointerEventKind::Release { button: LEFT, .. } => self.win_drag_end(),
            // нажали ещё раз — отпускание мы пропустили
            PointerEventKind::Press { button: LEFT, .. } => self.win_drag_end(),
            _ => {}
        }
    }

    fn win_drag_take(&mut self, out: &str, x: f64, y: f64) {
        let Some((id, start)) = crate::titles::window_at(&self.st, out, (x as i32, y as i32)) else {
            self.win_drag_stop();
            return;
        };
        if let Some(h) = self.hold.as_mut() {
            h.out = Some(out.to_string());
        }
        if let Some(v) = &self.vptr {
            v.button(0, LEFT, ButtonState::Released);
            v.frame();
        }
        self.st.niri.focus_window(id);
        // шапки может не быть (выключены): тогда едет одно окно, номер 0 поверхности не дают
        let sid = self.surfs.iter().find(|(_, s)| s.kind == SKind::Title(id) && s.output == out).map_or(0, |(i, _)| *i);
        self.press = Some(Press { sid, act: Act::TDrag(id), button: LEFT, x, y, zone: R::new(0, 0, 1, 1), ax: x, ay: y, moved: false, start, origin: (0, 0) });
    }

    fn win_drag_move(&mut self, here: &str, x: f64, y: f64) {
        let Some(home) = self.hold.as_ref().and_then(|h| h.out.clone()) else { return };
        // окно закрылось под рукой
        if self.press.is_none() {
            self.win_drag_stop();
            return;
        }
        // соседний монитор: координаты — в системе того, где окно взяли
        let (a, b) = (self.output_pos(&home), self.output_pos(here));
        self.on_drag(x + (b.0 - a.0) as f64, y + (b.1 - a.1) as f64);
    }

    /// монитор, на котором тащат окно за Mod: у нажатия без шапки поверхности нет
    pub fn hold_out(&self) -> Option<String> {
        self.hold.as_ref().and_then(|h| h.out.clone())
    }
}

impl Dispatch<vmgr::ZwlrVirtualPointerManagerV1, ()> for App {
    fn event(_: &mut Self, _: &vmgr::ZwlrVirtualPointerManagerV1, _: vmgr::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<vptr::ZwlrVirtualPointerV1, ()> for App {
    fn event(_: &mut Self, _: &vptr::ZwlrVirtualPointerV1, _: vptr::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
