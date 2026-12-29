// Перетаскивание файлов между столом, доком и окнами и буфер файлов (wl_data_device). Наружу — text/uri-list
// с картинкой группы под курсором; внутрь — на стол, в папку, на ярлык, на значок дока (открыть программой)
// и в корзину. Буфер понимает GNOME (x-special/gnome-copied-files), KDE (метка «вырезано») и пути текстом.
// Без протокола значки можно перемещать только внутри рабочего стола (deskops.rs).

use crate::app::{App, Msg, SKind, State};
use crate::desktop::{drop_target, DeskDrag};
use crate::fileops::{parse_paths, uri_list};
use crate::gfx::{Canvas, R};
use crate::ui::{Act, Ui};
use smithay_client_toolkit::data_device_manager::data_device::{DataDeviceData, DataDeviceHandler};
use smithay_client_toolkit::data_device_manager::data_offer::{DataOfferHandler, DragOffer, SelectionOffer};
use smithay_client_toolkit::data_device_manager::data_source::{CopyPasteSource, DataSourceHandler, DragSource};
use smithay_client_toolkit::data_device_manager::{ReadPipe, WritePipe};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::slot::{Buffer, SlotPool};
use std::path::PathBuf;
use wayland_client::protocol::{wl_data_device::WlDataDevice, wl_data_device_manager::DndAction, wl_data_source::WlDataSource, wl_shm, wl_surface::WlSurface};
use wayland_client::{Connection, Proxy, QueueHandle};

const URIS: &str = "text/uri-list";
const GNOME: &str = "x-special/gnome-copied-files";
const KDE_CUT: &str = "application/x-kde-cutselection";
const TEXT: &str = "text/plain;charset=utf-8";

/// картинка под курсором: поверхность и её память
type DragIcon = (WlSurface, SlotPool, Buffer);

#[derive(Default)]
pub struct Dnd {
    /// своё перетаскивание: источник, пути и картинка под курсором (поверхность и её память)
    src: Option<DragSource>,
    paths: Vec<PathBuf>,
    icon: Option<DragIcon>,
    /// груз (свой или чужой) над нашей поверхностью
    pub(crate) offer: Option<DragOffer>,
    /// своё перетаскивание начато с полки (shelf.rs)
    pub(crate) shelf: bool,
    /// файлы в буфере: источник, пути, вырезаны ли
    clip: Option<(CopyPasteSource, Vec<PathBuf>, bool)>,
}

/// куда бросили
#[derive(Clone, Debug)]
pub enum DropAt {
    /// значок стола: папка, корзина, программа
    Item(String),
    Cell((i32, i32)),
    /// программа с дока
    App(String),
    Trash,
    /// бар или полка (shelf.rs)
    Shelf,
}

fn read_all(p: ReadPipe) -> String {
    use std::io::Read;
    let mut b = vec![];
    let _ = p.take(4 << 20).read_to_end(&mut b);
    String::from_utf8_lossy(&b).into_owned()
}

/// пути в том виде, в каком их просят
fn give(paths: &[PathBuf], cut: bool, mime: &str) -> String {
    let lines = |f: fn(&PathBuf) -> String| paths.iter().map(f).collect::<Vec<_>>().join("\n");
    match mime {
        URIS => uri_list(paths),
        GNOME => format!("{}\n{}", if cut { "cut" } else { "copy" }, lines(|p| yami_px::icons::file_uri(p))),
        KDE_CUT => if cut { "1" } else { "0" }.into(),
        _ => lines(|p| p.to_string_lossy().into_owned()),
    }
}

impl App {
    /// отдать перетаскивание композитору; false — протокола нет или тащат только «Дом» и «Корзину»
    pub fn dnd_start(&mut self) -> bool {
        let Some(dr) = self.st.desk.drag.clone() else { return false };
        let paths: Vec<PathBuf> = dr.keys.iter().filter_map(|k| self.st.desk.item(k)).filter(|i| !i.system()).map(|i| i.path.clone()).collect();
        let origin = self.surfs.values().find(|s| s.kind == SKind::Desktop && !s.closing).map(|s| s.layer.wl_surface().clone());
        // у касания свой номер нажатия, композитор его здесь не примет
        let (Some(origin), false, None) = (origin, paths.is_empty(), self.touch_pt) else { return false };
        if self.dd_mgr.is_none() || self.data_dev.is_none() {
            return false;
        }
        let (icon, at) = match self.dnd_icon(&dr) {
            Some((i, r)) => (Some(i), (r.x - dr.press.0, r.y - dr.press.1)),
            None => (None, (0, 0)),
        };
        if !self.dnd_send(&origin, paths, icon, at, DndAction::Copy | DndAction::Move | DndAction::Ask) {
            return false;
        }
        if let Some(d) = self.st.desk.drag.as_mut() {
            d.native = true;
        }
        self.dirty(&SKind::Desktop);
        true
    }

    /// начать перетаскивание: at — сдвиг картинки от курсора; false — протокола нет или начато касанием
    pub(crate) fn dnd_send(&mut self, origin: &WlSurface, paths: Vec<PathBuf>, icon: Option<DragIcon>, (dx, dy): (i32, i32), actions: DndAction) -> bool {
        let (Some(mgr), Some(dev), None) = (&self.dd_mgr, &self.data_dev, self.touch_pt) else { return false };
        let src = mgr.create_drag_and_drop_source(&self.qh, [URIS, GNOME, TEXT], actions);
        src.start_drag(dev, origin, icon.as_ref().map(|i| &i.0), self.press_serial);
        // сдвиг (где за картинку взялись) действует, только когда поверхность уже стала значком перетаскивания
        self.dnd.icon = icon.and_then(|(surf, pool, buf)| {
            if surf.version() >= 5 {
                surf.offset(dx, dy);
                buf.attach_to(&surf).ok()?;
            } else {
                surf.attach(Some(buf.wl_buffer()), dx, dy);
            }
            surf.damage_buffer(0, 0, i32::MAX, i32::MAX);
            surf.commit();
            Some((surf, pool, buf))
        });
        (self.dnd.src, self.dnd.paths) = (Some(src), paths);
        // отпускание кнопки теперь придёт перетаскиванию, а не курсору
        self.press = None;
        true
    }

    /// картинка под курсором w×h
    pub(crate) fn dnd_paint(&mut self, w: i32, h: i32, f: impl FnOnce(&mut Ui, &State)) -> Option<DragIcon> {
        let mut px = vec![0u32; (w * h) as usize];
        f(&mut Ui { cv: Canvas::new(&mut px, w, h), f: &mut self.res.fonts, ic: &mut self.res.icons, t: self.st.t, zones: vec![], ptr: None, down: false, anim: false, blink: false, tr: crate::i18n::tr }, &self.st);
        let mut pool = SlotPool::new(px.len() * 4, &self.shm).ok()?;
        let (buf, mem) = pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888).ok()?;
        for (dst, p) in mem.as_chunks_mut::<4>().0.iter_mut().zip(&px) {
            *dst = p.to_le_bytes();
        }
        Some((self.compositor.create_surface(&self.qh), pool, buf))
    }

    /// картинка группы: значки на своих местах относительно друг друга; R — где она стоит на столе
    fn dnd_icon(&mut self, dr: &DeskDrag) -> Option<(DragIcon, R)> {
        let g = self.desk_grid();
        let d = &self.st.desk;
        let tiles: Vec<_> = dr.keys.iter().filter_map(|k| Some((d.item(k)?.clone(), g.rect(*d.placed.get(k)?)))).collect();
        let (x0, y0) = (tiles.iter().map(|t| t.1.x).min()?, tiles.iter().map(|t| t.1.y).min()?);
        let r = R::new(x0, y0, tiles.iter().map(|t| t.1.right()).max()? - x0, tiles.iter().map(|t| t.1.bottom()).max()? - y0);
        let icon = self.dnd_paint(r.w, r.h, |ui, st| {
            for (it, c) in &tiles {
                crate::desktop::draw_tile(ui, st, it, R::new(c.x - x0, c.y - y0, c.w, c.h), 0.9, false, false);
            }
        })?;
        Some((icon, r))
    }

    /// своё перетаскивание кончилось: брошено, отменено или композитор его не начал
    pub fn dnd_out_done(&mut self) {
        self.dnd.shelf = false;
        if self.dnd.src.take().is_some() {
            if let Some((surf, ..)) = self.dnd.icon.take() {
                surf.destroy();
            }
            self.dnd.paths.clear();
            self.st.desk.drag = None;
            self.dirty(&SKind::Desktop);
        }
    }

    /// груз над точкой нашей поверхности; true — здесь его примут
    fn dnd_over(&mut self, surface: &WlSurface, x: f64, y: f64) -> bool {
        let Some(sid) = self.surf_of(surface).filter(|_| !self.st.locked && !self.st.editing) else { return false };
        match self.surf_kind(sid) {
            Some(SKind::Desktop) => {
                self.st.desk.drag.get_or_insert_with(DeskDrag::default);
                self.desk_drag_to(x, y);
                true
            }
            // док под грузом живёт как под курсором: волна, подсветка, выезд из-за края
            Some(SKind::Dock | SKind::DockEdge) => {
                self.ptr = Some((sid, x, y));
                self.dock_hover(true);
                self.mark(sid);
                self.dock_target(sid, x, y).is_some()
            }
            Some(SKind::Bar | SKind::Shelf) => self.shelf_over(sid, x, y),
            _ => false,
        }
    }

    fn dock_target(&self, sid: u32, x: f64, y: f64) -> Option<DropAt> {
        match self.zone_at(sid, x, y)?.act {
            Act::DockTrash => Some(DropAt::Trash),
            Act::DockItem(id) => self.st.apps.iter().any(|a| a.id == id).then_some(DropAt::App(id)),
            _ => None,
        }
    }

    pub fn desk_dropped(&mut self, files: Vec<PathBuf>, at: DropAt, mv: bool) {
        match at {
            DropAt::Item(k) => self.desk_drop_on(&k, files, mv),
            DropAt::Trash => self.desk_trash(files),
            DropAt::Shelf => self.shelf_take(files),
            DropAt::App(id) => {
                if let Some(a) = self.st.apps.iter().find(|a| a.id == id).filter(|_| !files.is_empty()) {
                    self.open_files_with(&a.exec, a.terminal, &files);
                }
            }
            DropAt::Cell(c) => {
                // файл уже лежит на столе (тащили из окна с этой же папкой) — только переставить
                let dir = self.st.desk.dir.clone();
                let (here, new): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| f.parent() == Some(dir.as_path()));
                self.desk_place(&here, c);
                self.desk_transfer(new, dir, mv, Some(c));
            }
        }
    }

    // ── буфер ───────────────────────────────────────────────────────────────
    pub fn clip_files(&mut self, paths: Vec<PathBuf>, cut: bool) {
        let (Some(mgr), Some(dev), false) = (&self.dd_mgr, &self.data_dev, paths.is_empty()) else { return };
        let src = mgr.create_copy_paste_source(&self.qh, [GNOME, URIS, KDE_CUT, TEXT]);
        src.set_selection(dev, self.sel_serial);
        self.st.desk.cut = if cut { paths.clone() } else { vec![] };
        self.dnd.clip = Some((src, paths, cut));
        self.dirty(&SKind::Desktop);
    }

    fn clip_offer(&self) -> Option<SelectionOffer> {
        self.data_dev.as_ref()?.inner().data::<DataDeviceData>()?.selection_offer()
    }

    pub fn clip_has_files(&self) -> bool {
        self.dnd.clip.is_some() || self.clip_offer().is_some_and(|o| o.with_mime_types(|m| m.iter().any(|t| t == GNOME || t == URIS)))
    }

    /// вставить файлы из буфера в папку; вырезанные — переносом
    pub fn clip_paste(&mut self, dir: PathBuf, cell: Option<(i32, i32)>) {
        if let Some((_, paths, cut)) = &self.dnd.clip {
            return self.desk_pasted(paths.clone(), dir, *cut, cell);
        }
        let Some(o) = self.clip_offer() else { return };
        let has = |t: &str| o.with_mime_types(|m| m.iter().any(|x| x == t));
        let Some(main) = [GNOME, URIS].into_iter().find(|t| has(t)).and_then(|t| o.receive(t.into()).ok()) else { return };
        let flag = has(KDE_CUT).then(|| o.receive(KDE_CUT.into()).ok()).flatten();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let (paths, cut) = parse_paths(&read_all(main));
            let cut = cut || flag.is_some_and(|f| read_all(f).trim() == "1");
            let _ = tx.send(Msg::DeskPasted(paths, dir, cut, cell));
        });
    }

    pub fn desk_pasted(&mut self, paths: Vec<PathBuf>, dir: PathBuf, cut: bool, cell: Option<(i32, i32)>) {
        if cut {
            // вырезанное вставляется один раз
            self.dnd.clip = None;
            self.st.desk.cut.clear();
            if let Some(d) = &self.data_dev {
                d.unset_selection(self.sel_serial);
            }
        }
        self.desk_transfer(paths, dir, cut, cell);
    }
}

impl DataDeviceHandler for App {
    fn enter(&mut self, _: &Connection, _: &QueueHandle<Self>, dev: &WlDataDevice, x: f64, y: f64, s: &WlSurface) {
        let Some(offer) = dev.data::<DataDeviceData>().and_then(|d| d.drag_offer()) else { return };
        if !offer.with_mime_types(|m| m.iter().any(|t| t == URIS)) {
            return offer.accept_mime_type(offer.serial, None);
        }
        self.dnd.offer = Some(offer);
        // Hyprland при входе называет середину поверхности, а где курсор — следом, движением
        if !crate::comp::hyprland() {
            self.dnd_at(s, x, y);
        }
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {
        if self.dnd.offer.as_ref().is_some_and(|o| !o.dropped) {
            self.dnd.offer = None;
            self.shelf_left();
        }
        if self.ptr.take().is_some_and(|p| matches!(self.surf_kind(p.0), Some(SKind::Dock | SKind::DockEdge))) {
            self.dock_hover(false);
            self.dirty(&SKind::Dock);
        }
        match self.st.desk.drag.as_mut() {
            Some(d) if !d.keys.is_empty() => d.over = false,
            _ => self.st.desk.drag = None,
        }
        self.dirty(&SKind::Desktop);
    }

    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, x: f64, y: f64) {
        if let Some(s) = self.dnd.offer.as_ref().map(|o| o.surface.clone()) {
            self.dnd_at(&s, x, y);
        }
    }

    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn drop_performed(&mut self, _: &Connection, _: &QueueHandle<Self>, dev: &WlDataDevice) {
        self.dnd.offer = None;
        let Some(offer) = dev.data::<DataDeviceData>().and_then(|d| d.drag_offer()) else { return };
        let own = self.dnd.src.is_some();
        let kind = self.surf_of(&offer.surface).and_then(|sid| Some((sid, self.surf_kind(sid)?)));
        // finish() без выбранного действия — ошибка протокола, за неё шелл отключат. Hyprland называет действие
        // один раз, ещё до входа груза на поверхность: в offer оно не попадает, а за finish() он не ругает
        let chosen = offer.inner().version() < 3 || !offer.selected_action.is_empty() || crate::comp::hyprland();
        let at = match kind {
            _ if !chosen => None,
            Some((_, SKind::Desktop)) if own && !self.dnd.shelf => {
                self.desktop_drag_end();
                offer.finish();
                return offer.destroy();
            }
            Some((_, SKind::Desktop)) => self.st.desk.drag.take().map(|d| {
                let g = self.desk_grid();
                drop_target(&self.st, g, &d).map_or_else(|| DropAt::Cell(g.cell_at(d.at.0, d.at.1)), DropAt::Item)
            }),
            Some((sid, SKind::Dock)) => self.dock_target(sid, offer.x, offer.y),
            Some((_, SKind::Bar | SKind::Shelf)) => Some(DropAt::Shelf),
            _ => None,
        };
        self.dirty(&SKind::Desktop);
        let Some(at) = at else {
            self.shelf_left();
            return offer.destroy();
        };
        if own {
            let paths = self.dnd.paths.clone();
            // с полки файлы только копируют: она их лишь держит
            self.desk_dropped(paths, at, !self.dnd.shelf);
            offer.finish();
            return offer.destroy();
        }
        let mv = offer.selected_action == DndAction::Move;
        let Ok(pipe) = offer.receive(URIS.into()) else { return offer.destroy() };
        let (tx, conn) = (self.tx.clone(), self.conn.clone());
        std::thread::spawn(move || {
            let (paths, _) = parse_paths(&read_all(pipe));
            offer.finish();
            offer.destroy();
            let _ = conn.flush();
            let _ = tx.send(Msg::DeskDropped(paths, at, mv));
        });
    }
}

impl App {
    /// сказать источнику, примем ли груз в этой точке и как
    fn dnd_at(&mut self, s: &WlSurface, x: f64, y: f64) {
        let ok = self.dnd_over(s, x, y);
        let kind = self.surf_of(s).and_then(|sid| self.surf_kind(sid));
        let desk = kind == Some(SKind::Desktop);
        let Some(o) = &self.dnd.offer else { return };
        o.accept_mime_type(o.serial, ok.then(|| URIS.to_string()));
        // свои — переносом, чужие — копией (с Shift композитор выберет перенос)
        let want = if self.dnd.src.is_some() && desk { DndAction::Move } else { DndAction::Copy };
        // полка исходное не трогает: только копия, чтобы программа не стёрла файл у себя
        let can = if matches!(kind, Some(SKind::Bar | SKind::Shelf)) { DndAction::Copy } else { DndAction::Copy | DndAction::Move };
        o.set_actions(if ok { can } else { DndAction::empty() }, if ok { want } else { DndAction::empty() });
    }
}

impl DataOfferHandler for App {
    fn source_actions(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &mut DragOffer, _: DndAction) {}
    fn selected_action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &mut DragOffer, _: DndAction) {}
}

impl DataSourceHandler for App {
    fn accept_mime(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: Option<String>) {}

    fn send_request(&mut self, _: &Connection, _: &QueueHandle<Self>, src: &WlDataSource, mime: String, mut fd: WritePipe) {
        let data = if self.dnd.src.as_ref().is_some_and(|s| s.inner() == src) {
            give(&self.dnd.paths, false, &mime)
        } else if let Some((_, paths, cut)) = self.dnd.clip.as_ref().filter(|c| c.0.inner() == src) {
            give(paths, *cut, &mime)
        } else {
            return;
        };
        // получатель может читать медленно
        std::thread::spawn(move || {
            use std::io::Write;
            let _ = fd.write_all(data.as_bytes());
        });
    }

    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, src: &WlDataSource) {
        if self.dnd.src.as_ref().is_some_and(|s| s.inner() == src) {
            self.dnd_out_done();
        } else if self.dnd.clip.as_ref().is_some_and(|c| c.0.inner() == src) {
            // буфер занял другой: вырезанное больше не бледное
            self.dnd.clip = None;
            self.st.desk.cut.clear();
            self.dirty(&SKind::Desktop);
        }
    }

    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}

    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, src: &WlDataSource) {
        if self.dnd.src.as_ref().is_some_and(|s| s.inner() == src) {
            self.dnd_out_done();
        }
    }

    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: DndAction) {}
}

smithay_client_toolkit::delegate_data_device!(App);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_we_give_we_can_take() {
        let p = [PathBuf::from("/tmp/a b.txt"), PathBuf::from("/tmp/ж%")]; // i18n-ok
        for (mime, cut) in [(URIS, false), (GNOME, true), (GNOME, false), (TEXT, false)] {
            assert_eq!(parse_paths(&give(&p, cut, mime)), (p.to_vec(), cut && mime == GNOME), "{mime}");
        }
        assert_eq!(give(&p, true, KDE_CUT), "1");
    }
}
