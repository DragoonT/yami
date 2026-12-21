// Рабочий стол DE (SKind::Desktop, Layer::Bottom): реальные файлы, папки и .desktop-ярлыки из
// ~/Desktop (или своей папки deskDir), значки Домашней папки и Корзины, перетаскивание по сетке с
// сохранением раскладки, встроенное переименование (F2), ПКМ-меню стола и файла, создание папок,
// файлов и ярлыков программ, удаление в корзину (yami_px::trash) и слежение через inotify (0% CPU).

use crate::app::{App, Msg, SKind, State};
use crate::config::Settings;
use crate::font::PX;
use crate::gfx::{BoxStyle, R};
use crate::menu::{MAct, MItem, MenuState};
use crate::ui::{Act, Cur, Field, Ui};
use calloop::channel::Sender;
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Home,
    Trash,
    Dir,
    DesktopApp { exec: String, icon: String, terminal: bool, url: String },
    File { icon: &'static str },
}

#[derive(Clone, Debug)]
pub struct DeskItem {
    /// стабильный ключ для сохранения позиции в сетке (имя файла или "\0home" / "\0trash")
    pub key: String,
    /// отображаемое название под иконкой
    pub label: String,
    /// реальный путь на диске (для Home/Trash — путь к домашней папке или пусто)
    pub path: PathBuf,
    pub kind: ItemKind,
    pub mtime: u64,
    pub size: u64,
}

#[derive(Default)]
pub struct DeskState {
    pub items: Vec<DeskItem>,
    /// сохранённые клетки (col, row) по ключу элемента
    pub pos: HashMap<String, (i32, i32)>,
    /// актуальные вычисленные клетки (col, row) для отрисовки и hit-test
    pub placed: HashMap<String, (i32, i32)>,
    pub selected: Option<String>,
    /// встроенное переименование: (ключ элемента, поле ввода)
    pub renaming: Option<(String, Field)>,
    /// перетаскиваемый элемент и текущие координаты мыши (x, y)
    pub drag: Option<(String, i32, i32)>,
    pub watched_dir: Option<PathBuf>,
    pub dir_path: PathBuf,
}

/// папка рабочего стола: из настройки deskDir, иначе XDG DESKTOP, иначе ~/Desktop
pub fn desktop_dir(s: &Settings) -> PathBuf {
    let custom = s.desk_dir.trim();
    if !custom.is_empty() {
        return yami_px::paths::expand(custom);
    }
    yami_px::paths::xdg_dir("DESKTOP").unwrap_or_else(|| crate::config::home().join("Desktop"))
}

fn layout_file() -> PathBuf {
    crate::config::state_dir().join("desktop-layout.json")
}

pub fn load_positions() -> HashMap<String, (i32, i32)> {
    std::fs::read_to_string(layout_file())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_positions(pos: &HashMap<String, (i32, i32)>) {
    if let Ok(j) = serde_json::to_string_pretty(pos) {
        let _ = crate::config::write_atomic(&layout_file(), &(j + "\n"));
    }
}

/// подобрать пиксельную иконку по расширению файла
pub fn file_icon(path: &Path) -> &'static str {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "avif" => "image",
        "mp3" | "flac" | "ogg" | "wav" | "opus" | "m4a" => "music",
        "mp4" | "mkv" | "webm" | "mov" | "avi" => "play",
        "sh" | "bash" | "zsh" | "fish" | "py" | "rs" | "js" | "ts" | "c" | "cpp" | "lua" | "kdl" | "json" | "toml" => "term",
        "zip" | "tar" | "gz" | "xz" | "zst" | "7z" | "rar" => "layers",
        _ => "file",
    }
}

/// разобрать .desktop файл (Name с учётом языка, Icon, Exec, Terminal, Type=Link/URL)
pub fn parse_desktop_file(path: &Path) -> Option<(String, ItemKind)> {
    let text = std::fs::read_to_string(path).ok()?;
    let ini = yami_px::icons::parse_ini(&text);
    let (_, entry) = ini.into_iter().find(|(sec, _)| sec == "Desktop Entry")?;
    let lang = if crate::i18n::pt_br() { "pt_BR" } else if crate::i18n::en() { "en" } else { "ru" };
    let name = entry
        .get(&format!("Name[{lang}]"))
        .or_else(|| entry.get(&format!("Name[{}]", &lang[..2])))
        .or_else(|| entry.get("Name"))
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
    let icon = entry.get("Icon").cloned().unwrap_or_default();
    let exec = entry.get("Exec").cloned().unwrap_or_default();
    let url = entry.get("URL").cloned().unwrap_or_default();
    let terminal = entry.get("Terminal").is_some_and(|v| v.eq_ignore_ascii_case("true"));
    Some((name, ItemKind::DesktopApp { exec, icon, terminal, url }))
}

/// очистить строку Exec из .desktop от %u/%U/%f/%F/%i/%c/%k и разбить на аргументы
pub fn split_exec(exec: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote = None;
    let mut esc = false;
    for ch in exec.chars() {
        if esc {
            cur.push(ch);
            esc = false;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            esc = true;
            continue;
        }
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                cur.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch.is_whitespace() {
            if !cur.is_empty() {
                args.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        args.push(cur);
    }
    args.into_iter()
        .filter(|a| !matches!(a.as_str(), "%u" | "%U" | "%f" | "%F" | "%i" | "%c" | "%k" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m"))
        .collect()
}

/// прочитать содержимое папки рабочего стола + системные значки (Корзина, Дом)
pub fn scan(s: &Settings) -> (PathBuf, Vec<DeskItem>) {
    let dir = desktop_dir(s);
    let mut items = Vec::new();
    if s.desk_home {
        items.push(DeskItem {
            key: "\0home".into(),
            label: crate::i18n::tr("дом").to_string(),
            path: crate::config::home(),
            kind: ItemKind::Home,
            mtime: 0,
            size: 0,
        });
    }
    if s.desk_trash {
        items.push(DeskItem {
            key: "\0trash".into(),
            label: crate::i18n::tr("корзина").to_string(),
            path: PathBuf::new(),
            kind: ItemKind::Trash,
            mtime: 0,
            size: 0,
        });
    }
    let mut fs_items = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten().take(256) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.is_empty() || (!s.desk_hidden && name.starts_with('.')) {
                continue;
            }
            let path = entry.path();
            let meta = std::fs::metadata(&path).ok();
            let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
            let mtime = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let (label, kind) = if is_dir {
                (name.clone(), ItemKind::Dir)
            } else if path.extension().is_some_and(|e| e == "desktop") {
                parse_desktop_file(&path).unwrap_or_else(|| (name.clone(), ItemKind::File { icon: "file" }))
            } else {
                (name.clone(), ItemKind::File { icon: file_icon(&path) })
            };
            fs_items.push(DeskItem { key: name, label, path, kind, mtime, size });
        }
    }
    sort_items(&mut fs_items, &s.desk_sort);
    items.extend(fs_items);
    (dir, items)
}

pub fn sort_items(items: &mut [DeskItem], mode: &str) {
    items.sort_by(|a, b| match mode {
        "kind" => {
            let rank = |k: &ItemKind| match k {
                ItemKind::Home | ItemKind::Trash => 0,
                ItemKind::Dir => 1,
                ItemKind::DesktopApp { .. } => 2,
                ItemKind::File { .. } => 3,
            };
            rank(&a.kind).cmp(&rank(&b.kind)).then_with(|| yami_px::paths::natural(&a.label, &b.label))
        }
        "mtime" => b.mtime.cmp(&a.mtime).then_with(|| yami_px::paths::natural(&a.label, &b.label)),
        "size" => b.size.cmp(&a.size).then_with(|| yami_px::paths::natural(&a.label, &b.label)),
        _ => yami_px::paths::natural(&a.label, &b.label),
    });
}

/// параметры сетки рабочего стола в логических пикселях внутри рабочей области `area`
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    pub area: R,
    pub cell_w: i32,
    pub cell_h: i32,
    pub cols: i32,
    pub rows: i32,
}

impl Grid {
    pub fn new(area: R, s: &Settings) -> Grid {
        let cell_w = s.desk_grid.clamp(76, 148);
        let cell_h = (s.desk_icon_size.clamp(28, 72) + 52).max(cell_w - 4);
        let pad = 12;
        let inner = R::new(area.x + pad, area.y + pad, (area.w - pad * 2).max(cell_w), (area.h - pad * 2).max(cell_h));
        let cols = (inner.w / cell_w).max(1);
        let rows = (inner.h / cell_h).max(1);
        Grid { area: inner, cell_w, cell_h, cols, rows }
    }

    pub fn rect(&self, col: i32, row: i32) -> R {
        R::new(self.area.x + col * self.cell_w, self.area.y + row * self.cell_h, self.cell_w - 6, self.cell_h - 6)
    }

    pub fn cell_at(&self, px: i32, py: i32) -> (i32, i32) {
        let col = ((px - self.area.x) / self.cell_w).clamp(0, self.cols - 1);
        let row = ((py - self.area.y) / self.cell_h).clamp(0, self.rows - 1);
        (col, row)
    }
}

/// разложить элементы по клеткам сетки: сначала ставим сохранённые, остальные — в ближайшие свободные
pub fn compute_layout(items: &[DeskItem], saved: &HashMap<String, (i32, i32)>, g: Grid, align: &str) -> HashMap<String, (i32, i32)> {
    let mut out = HashMap::with_capacity(items.len());
    let mut used: HashSet<(i32, i32)> = HashSet::with_capacity(items.len());
    // 1. Сначала уважаем пользовательские позиции, если клетка влезает в экран и не занята
    for it in items {
        if let Some(&(c, r)) = saved.get(&it.key) {
            if c >= 0 && c < g.cols && r >= 0 && r < g.rows && used.insert((c, r)) {
                out.insert(it.key.clone(), (c, r));
            }
        }
    }
    // 2. Свободные клетки по выбранному направлению раскладки
    let mut order: Vec<(i32, i32)> = Vec::with_capacity((g.cols * g.rows) as usize);
    match align {
        "right" => {
            for c in (0..g.cols).rev() {
                for r in 0..g.rows {
                    order.push((c, r));
                }
            }
        }
        "top" => {
            for r in 0..g.rows {
                for c in 0..g.cols {
                    order.push((c, r));
                }
            }
        }
        _ => {
            for c in 0..g.cols {
                for r in 0..g.rows {
                    order.push((c, r));
                }
            }
        }
    }
    let mut next_free = order.into_iter().filter(|cell| !used.contains(cell));
    for it in items {
        if out.contains_key(&it.key) {
            continue;
        }
        if let Some(cell) = next_free.next() {
            out.insert(it.key.clone(), cell);
        }
    }
    out
}

/// свободное имя файла/папки без перезаписи существующих
pub fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let make = |n: usize| {
        if n == 0 {
            if ext.is_empty() { stem.to_string() } else { format!("{stem}.{ext}") }
        } else if ext.is_empty() {
            format!("{stem} {n}")
        } else {
            format!("{stem} {n}.{ext}")
        }
    };
    for n in 0..999 {
        let p = dir.join(make(n));
        if !p.exists() {
            return p;
        }
    }
    dir.join(make(1000))
}

/// создать .desktop-ярлык приложения прямо в ~/Desktop
pub fn create_shortcut(dir: &Path, app: &yami_px::icons::App) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let safe: String = app.id.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' }).collect();
    let stem = safe.trim_end_matches(".desktop");
    let dst = unique_path(dir, if stem.is_empty() { "app" } else { stem }, "desktop");
    let content = format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec={}\nIcon={}\nTerminal={}\n",
        app.name,
        app.exec,
        app.icon,
        if app.terminal { "true" } else { "false" }
    );
    crate::config::write_atomic(&dst, &content).map_err(|e| e.to_string())?;
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&dst, std::fs::Permissions::from_mode(0o755));
    Ok(dst)
}

/// слежение за ~/Desktop через inotify (0% CPU в простое)
fn spawn_watcher(dir: PathBuf, tx: Sender<Msg>) {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let _ = std::thread::Builder::new().name("desk-watch".into()).spawn(move || {
        let _ = std::fs::create_dir_all(&dir);
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
        if fd < 0 {
            return;
        }
        let Ok(cpath) = CString::new(dir.as_os_str().as_bytes()) else {
            unsafe { libc::close(fd) };
            return;
        };
        let mask = libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO | libc::IN_CLOSE_WRITE | libc::IN_ATTRIB;
        let wd = unsafe { libc::inotify_add_watch(fd, cpath.as_ptr(), mask) };
        if wd < 0 {
            unsafe { libc::close(fd) };
            return;
        }
        let mut buf = [0u8; 4096];
        loop {
            let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
            if n <= 0 {
                break;
            }
            // короткая пауза чтобы схлопнуть пачку событий (например копирование файла)
            std::thread::sleep(std::time::Duration::from_millis(80));
            if tx.send(Msg::DesktopChanged).is_err() {
                break;
            }
        }
        unsafe { libc::close(fd) };
    });
}

/// отрисовка слоя рабочего стола (прозрачный фон поверх обоев, сетка файлов и ярлыков)
pub fn draw(ui: &mut Ui, st: &State, out: &str, w: i32, h: i32) {
    let t = ui.t;
    let s = &st.set;
    let area = desktop_area(st, out, w, h);
    let g = Grid::new(area, s);

    // зона пустого стола (ПКМ — меню стола, ЛКМ — снять выделение)
    ui.zone(R::new(0, 0, w, h), Act::DeskBg, Cur::Default);

    // подсветка целевой клетки во время перетаскивания значка
    if let Some((_, dx, dy)) = &st.desk.drag {
        let (tc, tr) = g.cell_at(*dx, *dy);
        let target = g.rect(tc, tr);
        ui.cv.pxbox(target, &BoxStyle::new(t.selection.alpha(0.35), t.red));
    }

    let isz = s.desk_icon_size.clamp(28, 72);
    for it in &st.desk.items {
        let Some(&(col, row)) = st.desk.placed.get(&it.key) else { continue };
        let cell = g.rect(col, row);
        let sel = st.desk.selected.as_deref() == Some(it.key.as_str());
        let dragging = st.desk.drag.as_ref().is_some_and(|d| d.0 == it.key);
        let hov = ui.hover(cell);

        if sel || hov {
            let fill = if sel { t.selection.alpha(0.72) } else { t.panel.alpha(0.45) };
            let border = if sel { t.red } else { t.border.alpha(0.85) };
            ui.cv.pxbox(cell, &BoxStyle::new(fill, border).bevel(sel));
        }

        let alpha = if dragging { 0.45 } else { 1.0 };
        let ix = cell.x + (cell.w - isz) / 2;
        let iy = cell.y + 6;
        draw_item_icon(ui, st, it, ix, iy, isz, alpha);

        // подпись (или поле переименования)
        let ly = iy + isz + 4;
        let lr = R::new(cell.x + 2, ly, cell.w - 4, (cell.bottom() - ly - 2).max(18));
        if let Some((rk, field)) = &st.desk.renaming {
            if rk == &it.key {
                ui.field(R::new(cell.x + 2, ly, cell.w - 4, 24), field, "", true, false, Act::DeskItem(it.key.clone()));
                continue;
            }
        }
        let lines = ui.f.wrap(PX, &it.label, lr.w - 6, 2);
        let lh = ui.f.line(PX);
        let total_h = (lines.len() as i32 * lh + 4).min(lr.h);
        if s.desk_label_bg && !sel {
            let max_w = lines.iter().map(|l| ui.w(PX, l)).max().unwrap_or(0).min(lr.w - 4);
            let bg_r = R::new(lr.x + (lr.w - max_w - 8) / 2, lr.y, max_w + 8, total_h);
            ui.cv.fill(bg_r, t.bg.alpha(0.62));
        }
        ui.cv.push_clip(lr);
        for (idx, line) in lines.iter().enumerate() {
            let ty = lr.y + 2 + idx as i32 * lh;
            if ty + lh > lr.bottom() + 2 {
                break;
            }
            let tw = ui.w(PX, line).min(lr.w - 4);
            let tx = lr.x + (lr.w - tw) / 2;
            if !s.desk_label_bg {
                ui.text(PX, tx + 1, ty + 1, line, t.bg.alpha(0.9));
            }
            ui.text_in(PX, R::new(tx, ty, tw, lh), line, if sel { t.text_hi } else { t.text });
        }
        ui.cv.pop_clip();
        ui.zone(cell, Act::DeskItem(it.key.clone()), Cur::Pointer);
    }

    // силуэт перетаскиваемого значка прямо под курсором
    if let Some((key, dx, dy)) = &st.desk.drag {
        if let Some(it) = st.desk.items.iter().find(|i| &i.key == key) {
            draw_item_icon(ui, st, it, *dx - isz / 2, *dy - isz / 2, isz, 0.85);
        }
    }
}

fn draw_item_icon(ui: &mut Ui, st: &State, it: &DeskItem, x: i32, y: i32, isz: i32, alpha: f32) {
    let t = ui.t;
    let pcell = (isz / 7).max(2) / 2 * 2;
    let pcell = pcell.max(2);
    let ir = R::new(x, y, isz, isz);
    match &it.kind {
        ItemKind::Home => {
            ui.cv.pxbox(ir, &BoxStyle::new(t.surface.alpha(0.85 * alpha), t.border).bevel(true));
            ui.cv.icon_in("home", ir, pcell.min(4), t.red.fade(alpha));
        }
        ItemKind::Trash => {
            ui.cv.pxbox(ir, &BoxStyle::new(t.surface.alpha(0.85 * alpha), if st.trash_full { t.ember } else { t.border }).bevel(true));
            ui.cv.icon_in("trash", ir, pcell.min(4), if st.trash_full { t.ember.fade(alpha) } else { t.text_dim.fade(alpha) });
        }
        ItemKind::Dir => {
            ui.cv.pxbox(ir, &BoxStyle::new(t.surface.alpha(0.82 * alpha), t.border).bevel(true));
            ui.cv.icon_in("folder", ir, pcell.min(4), t.ember.fade(alpha));
        }
        ItemKind::DesktopApp { icon, .. } => {
            if !icon.is_empty() {
                ui.app_icon(icon, x, y, isz, alpha);
            } else {
                ui.cv.pxbox(ir, &BoxStyle::new(t.surface.alpha(0.85 * alpha), t.border).bevel(true));
                ui.cv.icon_in("spark", ir, pcell.min(4), t.red.fade(alpha));
            }
        }
        ItemKind::File { icon } => {
            ui.cv.pxbox(ir, &BoxStyle::new(t.surface.alpha(0.82 * alpha), t.border).bevel(true));
            ui.cv.icon_in(icon, ir, pcell.min(4), t.text.fade(alpha));
        }
    }
}

/// вычислить свободную область стола без бара и дока (для draw и hit-test)
fn desktop_area(st: &State, out: &str, w: i32, h: i32) -> R {
    let s = &st.set;
    let (mut top, mut right, mut bottom, mut left) = (0, 0, 0, 0);
    if !st.bar_hidden && (s.bar_outputs.is_empty() || s.bar_outputs.iter().any(|o| o == out)) {
        let (m, _, th) = crate::bar::geo(s, if crate::bar::vert(s) { h } else { w });
        let bar_r = m + th;
        match s.bar_pos.as_str() {
            "bottom" => bottom = bar_r,
            "left" => left = bar_r,
            "right" => right = bar_r,
            _ => top = bar_r,
        }
    }
    if s.dock && s.dock_hide != "always" {
        let ds = crate::dock::reserve(st);
        match s.dock_side.as_str() {
            "top" => top = top.max(ds),
            "left" => left = left.max(ds),
            "right" => right = right.max(ds),
            _ => bottom = bottom.max(ds),
        }
    }
    R::new(left, top, (w - left - right).max(160), (h - top - bottom).max(160))
}

impl App {
    /// нужно ли показывать слой значков рабочего стола
    pub fn desktop_on(&self) -> bool {
        !self.st.locked && self.st.set.desk_icons
    }

    pub fn sync_desktop(&mut self) {
        if !self.desktop_on() {
            for sid in self.find(&SKind::Desktop) {
                self.destroy(sid);
            }
            return;
        }
        let out = self.focus_out();
        if out.is_empty() {
            return;
        }
        let dir = desktop_dir(&self.st.set);
        if self.st.desk.watched_dir.as_ref() != Some(&dir) {
            self.st.desk.watched_dir = Some(dir.clone());
            self.st.desk.pos = load_positions();
            spawn_watcher(dir, self.tx.clone());
            self.desktop_reload();
        } else {
            self.desktop_relayout();
        }
        // убираем с чужих мониторов, держим один слой на главном мониторе
        for sid in self.find(&SKind::Desktop) {
            if self.surfs.get(&sid).is_some_and(|s| s.output != out) {
                self.destroy(sid);
            }
        }
        if self.find_on(&SKind::Desktop, &out).is_none() {
            self.mk(SKind::Desktop, &out, Layer::Bottom, "yami-desktop", Anchor::all(), (0, 0), (0, 0, 0, 0), -1, KeyboardInteractivity::OnDemand);
        }
        self.dirty(&SKind::Desktop);
    }

    pub fn desktop_reload(&mut self) {
        let (dir, items) = scan(&self.st.set);
        self.st.desk.dir_path = dir;
        self.st.desk.items = items;
        self.desktop_relayout();
        self.dirty(&SKind::Desktop);
    }

    pub fn desktop_relayout(&mut self) {
        let out = self.focus_out();
        let (ow, oh) = self.output_size(&out);
        if ow <= 0 || oh <= 0 {
            return;
        }
        let area = desktop_area(&self.st, &out, ow, oh);
        let g = Grid::new(area, &self.st.set);
        self.st.desk.placed = compute_layout(&self.st.desk.items, &self.st.desk.pos, g, &self.st.set.desk_align);
    }

    pub fn desktop_click(&mut self, key: Option<String>, button: u32, double: bool, out: &str, x: i32, y: i32) {
        self.close_menu();
        self.close_popup();
        // завершить переименование, если кликнули мимо
        if self.st.desk.renaming.as_ref().is_some_and(|(rk, _)| key.as_deref() != Some(rk.as_str())) {
            self.desktop_rename_commit();
        }
        match key {
            None => {
                self.st.desk.selected = None;
                if button == crate::click::RMB {
                    self.open_desktop_bg_menu(out, x, y);
                }
            }
            Some(k) => {
                self.st.desk.selected = Some(k.clone());
                if button == crate::click::RMB {
                    self.open_desktop_item_menu(&k, out, x, y);
                } else if double || self.st.set.desk_single_click {
                    self.desktop_open_item(&k);
                }
            }
        }
        self.dirty(&SKind::Desktop);
    }

    pub fn desktop_drag(&mut self, key: &str, x: f64, y: f64) {
        self.st.desk.drag = Some((key.to_string(), x.round() as i32, y.round() as i32));
        self.dirty(&SKind::Desktop);
    }

    pub fn desktop_drag_end(&mut self) {
        let Some((key, dx, dy)) = self.st.desk.drag.take() else { return };
        let out = self.focus_out();
        let (ow, oh) = self.output_size(&out);
        let g = Grid::new(desktop_area(&self.st, &out, ow, oh), &self.st.set);
        let target = g.cell_at(dx, dy);
        // если целевая клетка занята другим значком — меняем их местами
        let old = self.st.desk.placed.get(&key).copied();
        if let Some(other) = self.st.desk.placed.iter().find(|(k, &p)| p == target && *k != &key).map(|(k, _)| k.clone()) {
            if let Some(o) = old {
                self.st.desk.pos.insert(other, o);
            }
        }
        self.st.desk.pos.insert(key, target);
        save_positions(&self.st.desk.pos);
        self.desktop_relayout();
        self.dirty(&SKind::Desktop);
    }

    pub fn desktop_open_item(&mut self, key: &str) {
        let Some(it) = self.st.desk.items.iter().find(|i| i.key == key).cloned() else { return };
        match it.kind {
            ItemKind::Home => App::open_dir(it.path.to_string_lossy().into_owned()),
            ItemKind::Trash => App::open_dir("trash:///".into()),
            ItemKind::Dir => App::open_dir(it.path.to_string_lossy().into_owned()),
            ItemKind::DesktopApp { exec, terminal, url, .. } => {
                if !url.is_empty() {
                    App::spawn(&["xdg-open".into(), url]);
                } else {
                    let args = split_exec(&exec);
                    if !args.is_empty() {
                        if terminal {
                            App::spawn(&crate::proc::in_term(args));
                        } else {
                            App::spawn(&args);
                        }
                    }
                }
            }
            ItemKind::File { .. } => {
                App::spawn(&["xdg-open".into(), it.path.to_string_lossy().into_owned()]);
            }
        }
    }

    fn open_desktop_bg_menu(&mut self, out: &str, x: i32, y: i32) {
        if self.st.apps.is_empty() {
            self.st.apps = yami_px::icons::load_apps();
        }
        let app_sub: Vec<MItem> = self
            .st
            .apps
            .iter()
            .take(24)
            .map(|a| MItem::new(&a.name, "", MAct::DeskApp(a.id.clone())))
            .collect();
        let sort_sub = vec![
            MItem::new("по имени", "", MAct::DeskOp("sort:name".into())).check(self.st.set.desk_sort == "name"),
            MItem::new("по типу", "", MAct::DeskOp("sort:kind".into())).check(self.st.set.desk_sort == "kind"),
            MItem::new("по дате", "", MAct::DeskOp("sort:mtime".into())).check(self.st.set.desk_sort == "mtime"),
            MItem::new("по размеру", "", MAct::DeskOp("sort:size".into())).check(self.st.set.desk_sort == "size"),
        ];
        let mut items = vec![
            MItem::new("новая папка", "folder", MAct::DeskOp("new_dir".into())),
            MItem::new("новый файл", "file", MAct::DeskOp("new_file".into())),
        ];
        if !app_sub.is_empty() {
            items.push(MItem::sub("добавить ярлык", "plus", app_sub));
        }
        items.push(MItem::sep());
        items.push(MItem::sub("сортировка", "sliders", sort_sub));
        items.push(MItem::new("выровнять по сетке", "grid", MAct::DeskOp("align".into())));
        items.push(MItem::new("обновить стол", "reload", MAct::DeskOp("refresh".into())));
        items.push(MItem::new("открыть папку стола", "folder", MAct::DeskOp("open_dir".into())));
        items.push(MItem::sep());
        items.push(MItem::new("сменить обои…", "image", MAct::DeskOp("walls".into())));
        items.push(MItem::new("настройки стола…", "gear", MAct::DeskOp("settings".into())));
        self.open_menu(MenuState::new(out, x, y, "рабочий стол", items));
    }

    fn open_desktop_item_menu(&mut self, key: &str, out: &str, x: i32, y: i32) {
        let Some(it) = self.st.desk.items.iter().find(|i| i.key == key).cloned() else { return };
        let mut items = vec![MItem::new("открыть", "right", MAct::DeskItemOp(key.into(), "open"))];
        match it.kind {
            ItemKind::Trash => {
                items.push(MItem::sep());
                items.push(MItem::new("очистить корзину", "trash", MAct::DeskOp("empty_trash".into())).danger());
            }
            ItemKind::Home => {}
            _ => {
                items.push(MItem::new("переименовать", "pen", MAct::DeskItemOp(key.into(), "rename")));
                items.push(MItem::new("копировать путь", "copy", MAct::DeskItemOp(key.into(), "copy_path")));
                items.push(MItem::sep());
                items.push(MItem::new("в корзину", "trash", MAct::DeskItemOp(key.into(), "trash")).danger());
            }
        }
        self.open_menu(MenuState::new(out, x, y, &it.label, items));
    }

    pub fn desktop_op(&mut self, op: &str) {
        let dir = desktop_dir(&self.st.set);
        let _ = std::fs::create_dir_all(&dir);
        match op {
            "new_dir" => {
                let p = unique_path(&dir, crate::i18n::tr("Новая папка"), "");
                if std::fs::create_dir(&p).is_ok() {
                    self.desktop_reload();
                    if let Some(name) = p.file_name().map(|n| n.to_string_lossy().into_owned()) {
                        self.st.desk.selected = Some(name.clone());
                        let mut f = Field::default();
                        f.set(&name);
                        f.select_all();
                        self.st.desk.renaming = Some((name, f));
                    }
                }
            }
            "new_file" => {
                let p = unique_path(&dir, crate::i18n::tr("Новый файл"), "txt");
                if std::fs::write(&p, "").is_ok() {
                    self.desktop_reload();
                    if let Some(name) = p.file_name().map(|n| n.to_string_lossy().into_owned()) {
                        self.st.desk.selected = Some(name.clone());
                        let mut f = Field::default();
                        f.set(&name);
                        f.select_all();
                        self.st.desk.renaming = Some((name, f));
                    }
                }
            }
            "align" => {
                self.st.desk.pos.clear();
                save_positions(&self.st.desk.pos);
                self.desktop_relayout();
            }
            "refresh" => self.desktop_reload(),
            "open_dir" => App::open_dir(dir.to_string_lossy().into_owned()),
            "walls" => self.walls_open(false),
            "settings" => self.open_settings_tab("windows"),
            "empty_trash" => {
                let _ = yami_px::trash::empty();
                self.st.trash_full = false;
                self.dirty(&SKind::Dock);
            }
            s if let Some(sort) = s.strip_prefix("sort:") => {
                self.st.set.desk_sort = sort.to_string();
                self.st.desk.pos.clear();
                save_positions(&self.st.desk.pos);
                self.settings_changed();
                self.desktop_reload();
            }
            _ => {}
        }
        self.dirty(&SKind::Desktop);
    }

    pub fn desktop_add_app(&mut self, app_id: &str) {
        let Some(app) = self.st.apps.iter().find(|a| a.id == app_id).cloned() else { return };
        let dir = desktop_dir(&self.st.set);
        if create_shortcut(&dir, &app).is_ok() {
            self.desktop_reload();
        }
    }

    pub fn desktop_item_op(&mut self, key: &str, op: &str) {
        let Some(it) = self.st.desk.items.iter().find(|i| i.key == key).cloned() else { return };
        match op {
            "open" => self.desktop_open_item(key),
            "rename" => {
                if !matches!(it.kind, ItemKind::Home | ItemKind::Trash) {
                    let mut f = Field::default();
                    f.set(&it.key);
                    f.select_all();
                    self.st.desk.renaming = Some((it.key, f));
                }
            }
            "copy_path" => {
                let p = it.path.to_string_lossy().into_owned();
                std::thread::spawn(move || crate::launcher::wl_copy(p.into_bytes(), "text/plain;charset=utf-8"));
            }
            "trash"
                if !matches!(it.kind, ItemKind::Home | ItemKind::Trash) && yami_px::trash::put(&it.path).is_ok() =>
            {
                self.st.desk.pos.remove(&it.key);
                save_positions(&self.st.desk.pos);
                self.st.trash_full = true;
                self.desktop_reload();
                self.dirty(&SKind::Dock);
            }
            _ => {}
        }
        self.dirty(&SKind::Desktop);
    }

    pub fn desktop_rename_commit(&mut self) {
        let Some((old_key, field)) = self.st.desk.renaming.take() else { return };
        let new_name = field.text.trim().to_string();
        if new_name.is_empty() || new_name == old_key || new_name.contains('/') || new_name == "." || new_name == ".." {
            self.dirty(&SKind::Desktop);
            return;
        }
        let dir = desktop_dir(&self.st.set);
        let old_p = dir.join(&old_key);
        let new_p = dir.join(&new_name);
        if !new_p.exists() && std::fs::rename(&old_p, &new_p).is_ok() {
            if let Some(cell) = self.st.desk.pos.remove(&old_key) {
                self.st.desk.pos.insert(new_name.clone(), cell);
                save_positions(&self.st.desk.pos);
            }
            self.st.desk.selected = Some(new_name);
            self.desktop_reload();
        }
        self.dirty(&SKind::Desktop);
    }

    pub fn desktop_key(&mut self, e: &KeyEvent) {
        if let Some((_, field)) = self.st.desk.renaming.as_mut() {
            match e.keysym {
                Keysym::Escape => self.st.desk.renaming = None,
                Keysym::Return | Keysym::KP_Enter => self.desktop_rename_commit(),
                _ => {
                    let mods = self.mods;
                    App::edit_text(field, e, &mods);
                }
            }
            self.dirty(&SKind::Desktop);
            return;
        }
        let sel = self.st.desk.selected.clone();
        match e.keysym {
            Keysym::Escape => self.st.desk.selected = None,
            Keysym::F5 => self.desktop_reload(),
            Keysym::Return | Keysym::KP_Enter => {
                if let Some(k) = sel {
                    self.desktop_open_item(&k);
                }
            }
            Keysym::F2 => {
                if let Some(k) = sel {
                    self.desktop_item_op(&k, "rename");
                }
            }
            Keysym::Delete => {
                if let Some(k) = sel {
                    self.desktop_item_op(&k, "trash");
                }
            }
            _ => {}
        }
        self.dirty(&SKind::Desktop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_exec_strips_field_codes_and_respects_quotes() {
        assert_eq!(split_exec("firefox --new-window \"%u\" %U"), vec!["firefox", "--new-window"]);
        assert_eq!(split_exec("env FOO='a b' /usr/bin/app %F"), vec!["env", "FOO=a b", "/usr/bin/app"]);
    }

    #[test]
    fn compute_layout_keeps_saved_cells_and_avoids_collisions() {
        let s = Settings { desk_grid: 100, desk_icon_size: 44, ..Settings::default() };
        let g = Grid::new(R::new(0, 32, 1000, 700), &s);
        let mk = |k: &str| DeskItem { key: k.into(), label: k.into(), path: PathBuf::new(), kind: ItemKind::Dir, mtime: 0, size: 0 };
        let items = vec![mk("a"), mk("b"), mk("c")];
        let mut saved = HashMap::new();
        saved.insert("b".into(), (3, 2));
        saved.insert("c".into(), (3, 2)); // коллизия — c должен уйти в свободную клетку
        let placed = compute_layout(&items, &saved, g, "left");
        assert_eq!(placed["b"], (3, 2));
        assert_ne!(placed["c"], (3, 2));
        assert_ne!(placed["a"], placed["c"]);
        assert_eq!(placed.values().collect::<HashSet<_>>().len(), 3);
    }

    #[test]
    fn unique_path_never_overwrites_existing_entries() {
        let dir = yami_px::paths::private_tmp("yami-desk-test").unwrap();
        let p0 = unique_path(&dir, "note", "txt");
        assert_eq!(p0.file_name().unwrap(), "note.txt");
        std::fs::write(&p0, "").unwrap();
        let p1 = unique_path(&dir, "note", "txt");
        assert_eq!(p1.file_name().unwrap(), "note 1.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
