// Рабочий стол DE (SKind::Desktop, Layer::Bottom): файлы, папки и ярлыки из ~/Desktop (или deskDir),
// «Дом» и «Корзина» — на сетке. Здесь — чтение папки (в нити, со слежением inotify), раскладка по
// клеткам, миниатюры и рисунок; щелчки, меню, клавиши и операции — deskops.rs, перетаскивание между
// окнами и буфер файлов — dnd.rs.

use crate::app::{App, Msg, SKind, State};
use crate::config::Settings;
use crate::font::PX;
use crate::gfx::{BoxStyle, Img, R};
use crate::ui::{Act, Cur, Field, Ui};
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

pub const HOME: &str = "\0home";
pub const TRASH: &str = "\0trash";
/// больше на стол всё равно не влезет
const MAX_ITEMS: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Home,
    Trash,
    Dir,
    /// `trusted`: файл исполняемый (или ссылка на установленную программу) — запускать без вопроса
    DesktopApp { exec: String, icon: String, terminal: bool, url: String, trusted: bool },
    File { icon: &'static str },
}

#[derive(Clone, Debug)]
pub struct DeskItem {
    /// ключ для места на сетке: имя файла, HOME или TRASH
    pub key: String,
    pub label: String,
    /// путь на диске (у корзины пустой)
    pub path: PathBuf,
    pub kind: ItemKind,
    pub mtime: u64,
    pub size: u64,
    pub mime: String,
    pub link: bool,
}

impl DeskItem {
    pub fn system(&self) -> bool {
        matches!(self.kind, ItemKind::Home | ItemKind::Trash)
    }
}

/// рамка выделения: откуда и докуда тянут, что было выделено до неё (Ctrl, Shift — добавить)
pub struct Band {
    pub from: (i32, i32),
    pub to: (i32, i32),
    pub base: HashSet<String>,
}

/// тащат значки (или чужие файлы — тогда `keys` пуст)
#[derive(Clone, Default)]
pub struct DeskDrag {
    pub keys: Vec<String>,
    /// за какой значок взялись: по его клетке считается сдвиг всей группы
    pub grab: String,
    /// где взялись и где курсор сейчас
    pub press: (i32, i32),
    pub at: (i32, i32),
    /// курсор над столом (а не над чужим окном)
    pub over: bool,
    /// картинку под курсором рисует композитор (Wayland DnD)
    pub native: bool,
}

/// значок тает после удаления
pub struct Ghost {
    pub item: DeskItem,
    pub cell: R,
    pub at: Instant,
}

/// что вернёт Ctrl+Z: (где лежит сейчас, где лежало)
pub type Undo = Vec<(PathBuf, PathBuf)>;

#[derive(Default)]
pub struct DeskState {
    pub items: Vec<DeskItem>,
    /// запомненные клетки (колонка, строка) по ключу
    pub pos: HashMap<String, (i32, i32)>,
    /// клетки сейчас: для рисунка и щелчков
    pub placed: HashMap<String, (i32, i32)>,
    pub sel: HashSet<String>,
    /// значок «в фокусе» (стрелки, F2) и край диапазона Shift
    pub cur: Option<String>,
    pub anchor: Option<String>,
    /// клавиатура у стола: без неё выделение бледное, а рамки «в фокусе» нет
    pub focus: bool,
    pub band: Option<Band>,
    pub drag: Option<DeskDrag>,
    pub renaming: Option<(String, Field)>,
    /// ширина поля имени сейчас и когда её меняли: растёт за текстом плавно; None — поле только открылось
    pub rename_w: std::cell::Cell<Option<(f32, std::time::Instant)>>,
    /// где в поле имени начинается текст: по нему щелчок ставит курсор
    pub rename_x: std::cell::Cell<i32>,
    /// создан файл с этим именем: как появится в списке — выделить и сразу дать имя
    pub want: Option<String>,
    pub thumbs: HashMap<String, (u64, Option<Rc<Img>>)>,
    /// вырезано (Ctrl+X): бледные до вставки
    pub cut: Vec<PathBuf>,
    pub ghosts: Vec<Ghost>,
    pub undo: Vec<Undo>,
    /// набранное начало имени и когда: печать ищет значок
    pub typed: (String, Option<Instant>),
    /// монитор стола: не прыгает за фокусом
    pub out: String,
    /// и его размер: поле имени ставится под значком, не заходя за край
    pub size: (i32, i32),
    pub dir: PathBuf,
    /// за какой папкой следит нить; закрылся конец канала — нить вышла
    watch: Option<(PathBuf, std::io::PipeWriter)>,
    /// номер последнего чтения папки: ответы прежних — мимо
    seq: u64,
    /// какое имя значка темы нашлось для вида файла (поиск по теме — один раз)
    names: std::cell::RefCell<HashMap<String, Option<String>>>,
}

impl DeskState {
    pub fn item(&self, key: &str) -> Option<&DeskItem> {
        self.items.iter().find(|i| i.key == key)
    }

    /// выделенные файлы по порядку на столе (без «Дома» и «Корзины»)
    pub fn files(&self) -> Vec<DeskItem> {
        self.items.iter().filter(|i| self.sel.contains(&i.key) && !i.system()).cloned().collect()
    }

    pub fn select_one(&mut self, key: &str) {
        self.sel = HashSet::from([key.to_string()]);
        (self.cur, self.anchor) = (Some(key.into()), Some(key.into()));
    }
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
    std::fs::read_to_string(layout_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_positions(pos: &HashMap<String, (i32, i32)>) {
    if let Ok(j) = serde_json::to_string_pretty(pos) {
        let _ = crate::config::write_atomic(&layout_file(), &(j + "\n"));
    }
}

/// свой пиксельный значок по расширению: когда в теме нет ничего подходящего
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

/// имена значков темы для элемента, от точного к общему
fn theme_names(it: &DeskItem) -> Vec<String> {
    let own = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    match &it.kind {
        ItemKind::Home => own(&["user-home", "folder-home"]),
        ItemKind::Trash => own(&["user-trash"]),
        ItemKind::Dir => own(&["folder", "inode-directory"]),
        ItemKind::DesktopApp { .. } => vec![],
        ItemKind::File { icon } => {
            let mut v = vec![it.mime.replace('/', "-")];
            v.extend(match *icon {
                "layers" => own(&["package-x-generic", "application-x-archive"]),
                "term" => own(&["text-x-script", "text-x-generic"]),
                _ => vec![format!("{}-x-generic", it.mime.split('/').next().unwrap_or("text"))],
            });
            if it.mime.contains("officedocument") || it.mime.contains("opendocument") {
                v.push("x-office-document".into());
            }
            v.push("text-x-generic".into());
            v
        }
    }
}

/// разобрать .desktop: имя на языке шелла, значок, команда или ссылка
pub fn parse_desktop_file(path: &Path) -> Option<(String, ItemKind)> {
    use std::os::unix::fs::PermissionsExt;
    let text = String::from_utf8(yami_px::paths::read_capped(path, 256 << 10)?).ok()?;
    let (_, e) = yami_px::icons::parse_ini(&text).into_iter().find(|(sec, _)| sec == "Desktop Entry")?;
    let lang = crate::i18n::code();
    let get = |k: &str| e.get(k).filter(|v| !v.is_empty()).cloned();
    let name = get(&format!("Name[{lang}]")).or_else(|| get(&format!("Name[{}]", lang.split('_').next().unwrap_or("")))).or_else(|| get("Name"));
    let name = name.unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
    // скачанный ярлык с чужой командой — не то же, что поставленный: исполняемым его делает человек (или шелл сам)
    let exec_bit = std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0);
    let installed = path.canonicalize().is_ok_and(|p| std::iter::once(crate::config::data_dir()).chain(yami_px::paths::data_dirs()).any(|d| p.starts_with(d.join("applications"))));
    let kind = ItemKind::DesktopApp {
        exec: get("Exec").unwrap_or_default(),
        icon: get("Icon").unwrap_or_default(),
        terminal: get("Terminal").is_some_and(|v| v.eq_ignore_ascii_case("true")),
        url: get("URL").unwrap_or_default(),
        trusted: exec_bit || installed,
    };
    Some((name, kind))
}

/// папка удалённых файлов
pub fn trash_dir() -> PathBuf {
    crate::config::data_dir().join("Trash/files")
}

pub fn trash_has_files() -> bool {
    std::fs::read_dir(trash_dir()).is_ok_and(|mut r| r.next().is_some())
}

/// прочитать папку стола + «Дом» и «Корзина» (у неё `size` — есть ли в ней что-нибудь)
pub fn scan(s: &Settings) -> (PathBuf, Vec<DeskItem>) {
    let dir = desktop_dir(s);
    let own = |key: &str, label: &str, path: PathBuf, kind: ItemKind| DeskItem { key: key.into(), label: crate::i18n::tr(label).to_string(), path, kind, mtime: 0, size: 0, mime: String::new(), link: false };
    let mut items = Vec::new();
    if s.desk_home {
        items.push(own(HOME, "дом", crate::config::home(), ItemKind::Home));
    }
    if s.desk_trash {
        items.push(DeskItem { size: trash_has_files() as u64, ..own(TRASH, "корзина", PathBuf::new(), ItemKind::Trash) });
    }
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // наше недокопированное (fileops) не показываем и при «скрытых файлах»
        if name.is_empty() || (!s.desk_hidden && name.starts_with('.')) || name.starts_with(".yami-copy-") {
            continue;
        }
        if files.len() == MAX_ITEMS {
            break;
        }
        let path = entry.path();
        let meta = std::fs::metadata(&path).ok();
        let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
        let is_file = meta.as_ref().is_some_and(|m| m.is_file());
        let mtime = meta.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        let mime = crate::fileops::mime_of(&path, is_dir);
        let plain = || (name.clone(), ItemKind::File { icon: file_icon(&path) });
        let (label, kind) = if is_dir {
            (name.clone(), ItemKind::Dir)
        } else if is_file && path.extension().is_some_and(|e| e == "desktop") {
            parse_desktop_file(&path).unwrap_or_else(plain)
        } else {
            plain()
        };
        files.push(DeskItem { label, kind, mtime, size: meta.map_or(0, |m| m.len()), mime, link: entry.file_type().is_ok_and(|t| t.is_symlink()), key: name, path });
    }
    sort_items(&mut files, &s.desk_sort);
    items.extend(files);
    (dir, items)
}

pub fn sort_items(items: &mut [DeskItem], mode: &str) {
    let rank = |k: &ItemKind| match k {
        ItemKind::Home | ItemKind::Trash => 0,
        ItemKind::Dir => 1,
        ItemKind::DesktopApp { .. } => 2,
        ItemKind::File { .. } => 3,
    };
    items.sort_by(|a, b| {
        match mode {
            "kind" => rank(&a.kind).cmp(&rank(&b.kind)),
            "mtime" => b.mtime.cmp(&a.mtime),
            "size" => b.size.cmp(&a.size),
            _ => std::cmp::Ordering::Equal,
        }
        .then_with(|| yami_px::paths::natural(&a.label, &b.label))
    });
}

/// сетка стола внутри свободной области `area`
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
        let inner = R::new(area.x + 12, area.y + 12, (area.w - 24).max(cell_w), (area.h - 24).max(cell_h));
        Grid { area: inner, cell_w, cell_h, cols: (inner.w / cell_w).max(1), rows: (inner.h / cell_h).max(1) }
    }

    pub fn rect(&self, (col, row): (i32, i32)) -> R {
        R::new(self.area.x + col * self.cell_w, self.area.y + row * self.cell_h, self.cell_w - 6, self.cell_h - 6)
    }

    pub fn cell_at(&self, px: i32, py: i32) -> (i32, i32) {
        self.clamp(((px - self.area.x).div_euclid(self.cell_w), (py - self.area.y).div_euclid(self.cell_h)))
    }

    pub fn clamp(&self, (c, r): (i32, i32)) -> (i32, i32) {
        (c.clamp(0, self.cols - 1), r.clamp(0, self.rows - 1))
    }

    fn holds(&self, (c, r): (i32, i32)) -> bool {
        c >= 0 && c < self.cols && r >= 0 && r < self.rows
    }

    /// все клетки в порядке раскладки
    fn order(&self, align: &str) -> Vec<(i32, i32)> {
        let by_col = |c: i32| (0..self.rows).map(move |r| (c, r));
        match align {
            "right" => (0..self.cols).rev().flat_map(by_col).collect(),
            "top" => (0..self.rows).flat_map(|r| (0..self.cols).map(move |c| (c, r))).collect(),
            _ => (0..self.cols).flat_map(by_col).collect(),
        }
    }

    /// ближайшая к `at` клетка, про которую `free` говорит «можно»
    pub fn nearest(&self, at: (i32, i32), free: impl Fn((i32, i32)) -> bool) -> Option<(i32, i32)> {
        self.order("left").into_iter().filter(|c| free(*c)).min_by_key(|c| (c.0 - at.0).pow(2) + (c.1 - at.1).pow(2))
    }
}

/// разложить: запомненные клетки, остальные — в свободные по порядку. Закрытые виджетами (`busy`) — мимо
pub fn compute_layout(items: &[DeskItem], saved: &HashMap<String, (i32, i32)>, g: Grid, align: &str, busy: &[R]) -> HashMap<String, (i32, i32)> {
    let open = |c: (i32, i32)| {
        let r = g.rect(c);
        !busy.iter().any(|b| !b.inter(&r).empty())
    };
    let mut out = HashMap::with_capacity(items.len());
    let mut used: HashSet<(i32, i32)> = HashSet::with_capacity(items.len());
    for it in items {
        if let Some(&c) = saved.get(&it.key) {
            if g.holds(c) && open(c) && used.insert(c) {
                out.insert(it.key.clone(), c);
            }
        }
    }
    let free: Vec<(i32, i32)> = g.order(align).into_iter().filter(|c| !used.contains(c) && open(*c)).collect();
    let mut next = free.into_iter();
    for it in items.iter().filter(|i| !out.contains_key(&i.key)).cloned().collect::<Vec<_>>() {
        let Some(c) = next.next() else { break };
        out.insert(it.key, c);
    }
    out
}

/// куда встанет группа, если сдвинуть её на `delta` клеток. Один значок на занятой клетке меняется с
/// хозяином местами, группа обтекает чужие значки
pub fn plan_move(placed: &HashMap<String, (i32, i32)>, keys: &[String], delta: (i32, i32), g: Grid) -> HashMap<String, (i32, i32)> {
    let mut out = HashMap::new();
    if let [one] = keys {
        let Some(&from) = placed.get(one) else { return out };
        let to = g.clamp((from.0 + delta.0, from.1 + delta.1));
        if let Some((other, _)) = placed.iter().find(|(k, c)| **c == to && *k != one) {
            out.insert(other.clone(), from);
        }
        out.insert(one.clone(), to);
        return out;
    }
    let mut used: HashSet<(i32, i32)> = placed.iter().filter(|(k, _)| !keys.contains(k)).map(|(_, c)| *c).collect();
    for k in keys {
        let Some(&from) = placed.get(k) else { continue };
        let to = g.clamp((from.0 + delta.0, from.1 + delta.1));
        if let Some(c) = g.nearest(to, |c| !used.contains(&c)) {
            used.insert(c);
            out.insert(k.clone(), c);
        }
    }
    out
}

/// сосед по стрелке: ближе всего по направлению, отклонение вбок дороже
pub fn step(placed: &HashMap<String, (i32, i32)>, from: &str, (dx, dy): (i32, i32)) -> Option<String> {
    let at = *placed.get(from)?;
    let cost = |c: (i32, i32)| {
        let (x, y) = (c.0 - at.0, c.1 - at.1);
        let (ahead, off) = if dx != 0 { (x * dx, y.abs()) } else { (y * dy, x.abs()) };
        (ahead > 0).then_some(ahead + off * 3)
    };
    placed.iter().filter_map(|(k, c)| Some((cost(*c)?, k))).min().map(|(_, k)| k.clone())
}

/// нить слежения за папкой стола и корзиной: inotify будит её только на изменениях, закрытый канал — велит выйти
fn watch(dir: PathBuf, tx: calloop::channel::Sender<Msg>) -> Option<std::io::PipeWriter> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    let (stop, keep) = std::io::pipe().ok()?;
    let cpath = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    std::thread::Builder::new()
        .name("desk-watch".into())
        .spawn(move || {
            let _ = std::fs::create_dir_all(&dir);
            // SAFETY: новый дескриптор сразу уходит во владение OwnedFd
            let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
            if fd < 0 {
                return;
            }
            let fd = unsafe { OwnedFd::from_raw_fd(fd) };
            let mask = libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO | libc::IN_CLOSE_WRITE | libc::IN_ATTRIB;
            // SAFETY: строка жива, дескриптор открыт
            if unsafe { libc::inotify_add_watch(fd.as_raw_fd(), cpath.as_ptr(), mask) } < 0 {
                return;
            }
            // корзину наполняют и другие программы; её папки может ещё не быть — тогда следим за той, где появится
            let trash = trash_dir();
            if let Some(c) = [Some(trash.as_path()), trash.parent()].into_iter().flatten().find(|p| p.is_dir()).and_then(|p| std::ffi::CString::new(p.as_os_str().as_bytes()).ok()) {
                // SAFETY: строка жива, дескриптор открыт
                unsafe { libc::inotify_add_watch(fd.as_raw_fd(), c.as_ptr(), libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO) };
            }
            let mut buf = [0u8; 4096];
            let pfd = |f: i32| libc::pollfd { fd: f, events: libc::POLLIN, revents: 0 };
            let mut fds = [pfd(fd.as_raw_fd()), pfd(stop.as_raw_fd())];
            loop {
                // SAFETY: массив из двух записей на стеке
                let n = unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
                if fds[1].revents != 0 || (n < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted) {
                    return;
                }
                if fds[0].revents == 0 {
                    continue;
                }
                // пачка событий (копия, распаковка) — одно чтение папки
                std::thread::sleep(std::time::Duration::from_millis(80));
                // SAFETY: читаем не больше размера буфера
                while unsafe { libc::read(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
                if tx.send(Msg::DesktopChanged).is_err() {
                    return;
                }
            }
        })
        .ok()?;
    Some(keep)
}

/// картинка крупными точками: каждая клетка n×n — среднее своих пикселей
fn blocks(img: &Img, n: i32) -> Img {
    let (w, h) = (img.w / n * n, img.h / n * n);
    let mut px = vec![0u32; (w * h) as usize];
    for y in (0..h).step_by(n as usize) {
        for x in (0..w).step_by(n as usize) {
            let cell = || (0..n).flat_map(move |dy| (0..n).map(move |dx| (x + dx, y + dy)));
            let sum = |sh: u32| cell().map(|(a, b)| img.px[(b * img.w + a) as usize] >> sh & 255).sum::<u32>() / (n * n) as u32;
            let c = sum(24) << 24 | sum(16) << 16 | sum(8) << 8 | sum(0);
            cell().for_each(|(a, b)| px[(b * w + a) as usize] = c);
        }
    }
    Img { w, h, px }
}

/// клетка под значком и подписью: высота — по строкам подписи, а не вся клетка
fn tile_rect(ui: &mut Ui, st: &State, it: &DeskItem, cell: R, full: bool) -> (R, Vec<String>) {
    let max = if full { 5 } else { 2 };
    let mut lines = ui.f.wrap(PX, &it.label, cell.w - 10, max + 1);
    if lines.len() > max {
        // не влезло — последняя строка честно кончается многоточием
        lines.truncate(max);
        if let Some(l) = lines.last_mut() {
            while !l.is_empty() && ui.f.width(PX, &format!("{l}…")) > cell.w - 10 {
                l.pop();
            }
            l.push('…');
        }
    }
    let h = 6 + st.set.desk_icon_size + 4 + lines.len() as i32 * ui.f.line(PX) + 8;
    (R::new(cell.x, cell.y, cell.w, if full { h } else { h.min(cell.h) }), lines)
}

/// поле имени под значком: ровно по тексту, растёт и сжимается вместе с ним, расширение тусклое.
/// Имя, которое не примут (занято, косая черта, пустое), видно сразу: рамка и черта — цвета тревоги
fn name_field(ui: &mut Ui, st: &State, cx: i32, y: i32, w: i32, f: &Field, key: &str) {
    let t = ui.t;
    let d = &st.desk;
    let (lh, pad) = (ui.f.line(PX), 9);
    let max = 260.min(w - 8);
    let byte = |ci: usize| f.text.char_indices().nth(ci).map_or(f.text.len(), |c| c.0);
    let full = ui.f.width(PX, &f.text);
    // место под курсор справа есть всегда: ширина не дёргается, пока он мигает
    let want = (full + 2 * pad + 5).clamp(44, max) as f32;
    let fw = match d.rename_w.get() {
        _ if !st.set.anim() => want,
        // появление — из точки под значком
        None => 12.0,
        Some((cur, at)) => {
            let k = 1.0 - (-at.elapsed().as_secs_f32() * 22.0 / st.set.anim_speed.max(0.1)).exp();
            let next = cur + (want - cur) * k;
            if (want - next).abs() < 0.6 { want } else { next }
        }
    };
    d.rename_w.set(Some((fw, std::time::Instant::now())));
    if fw != want {
        ui.anim = true;
    }
    // чётная ширина: поле растёт в обе стороны поровну
    let fw = (fw / 2.0).round() as i32 * 2;
    let r = R::new((cx - fw / 2).clamp(4, (w - fw - 4).max(4)), y, fw, lh + 8);
    let name = f.text.trim();
    let bad = name.is_empty() || name.contains('/') || name == "." || name == ".." || (name != key && d.item(name).is_some());
    let edge = if bad { t.warn } else { t.red };
    ui.cv.pxbox(r, &BoxStyle::new(t.code_bg, edge).shadow(3));
    ui.cv.fill(R::new(r.x + 2, r.bottom() - 3, r.w - 4, 2), edge);
    let inner = R::new(r.x + pad - 2, r.y, r.w - 2 * pad + 6, r.h);
    let at = ui.f.width(PX, &f.text[..byte(f.cur)]);
    // текст короче поля — по центру, длиннее — прокручен к курсору
    let x0 = if full + 5 <= inner.w { inner.x + (inner.w - full - 3) / 2 } else { inner.x - (at - (inner.w - 6)).max(0) };
    d.rename_x.set(x0);
    let ty = r.y + (r.h - 2 - lh) / 2;
    ui.cv.push_clip(inner);
    let stem = byte(crate::deskops::stem_len(&f.text, d.item(key).is_some_and(|i| i.kind == ItemKind::Dir)));
    let sw = ui.cv.text(ui.f, PX, x0, ty, &f.text[..stem], t.text_hi);
    ui.cv.text(ui.f, PX, x0 + sw, ty, &f.text[stem..], t.text_faint);
    if let Some((a, b)) = f.sel() {
        let (ba, bb) = (byte(a), byte(b));
        let xa = x0 + ui.f.width(PX, &f.text[..ba]);
        let mid = &f.text[ba..bb];
        let mw = ui.f.width(PX, mid);
        ui.cv.fill(R::new(xa - 1, ty - 1, mw + 2, lh + 1), t.blood);
        ui.cv.text(ui.f, PX, xa, ty, mid, crate::theme::contrast_fg(t.blood));
    }
    if ui.blink {
        ui.cv.fill(R::new(x0 + at, ty, 2, lh), t.ember);
    }
    ui.cv.pop_clip();
    ui.zone(r, Act::DeskName, Cur::Text);
}

/// ширина и высота поверхности поля имени: самое длинное поле с тенью
const NAME_W: i32 = 276;
fn name_h(line: i32) -> i32 {
    line + 8 + 8
}

/// место поверхности поля имени под значком и середина значка в ней
fn name_place(cell: R, icon: i32, (ow, oh): (i32, i32), h: i32) -> (R, i32) {
    let cx = cell.x + cell.w / 2;
    let x = (cx - NAME_W / 2).clamp(0, (ow - NAME_W).max(0));
    (R::new(x, (cell.y + 6 + icon + 5 - 2).clamp(0, (oh - h).max(0)), NAME_W, h), cx - x)
}

/// где на мониторе `size` стоит поверхность поля имени; None — никого не переименовывают
pub fn name_rect(st: &State, size: (i32, i32), line: i32) -> Option<R> {
    let c = *st.desk.placed.get(&st.desk.renaming.as_ref()?.0)?;
    let g = Grid::new(desktop_area(st, &st.desk.out, size.0, size.1), &st.set);
    Some(name_place(g.rect(c), st.set.desk_icon_size, size, name_h(line)).0)
}

/// поле имени — своя поверхность (SKind::DeskName): клавиатура у неё сразу, без щелчка
pub fn draw_name(ui: &mut Ui, st: &State, w: i32) {
    let Some((key, f)) = &st.desk.renaming else { return };
    let cx = st.desk.placed.get(key).map_or(w / 2, |c| {
        let g = Grid::new(desktop_area(st, &st.desk.out, st.desk.size.0, st.desk.size.1), &st.set);
        name_place(g.rect(*c), st.set.desk_icon_size, st.desk.size, 0).1
    });
    name_field(ui, st, cx, 2, w, f, key);
}

/// один значок с подписью; им же рисуется картинка под курсором при перетаскивании (dnd.rs)
pub fn draw_tile(ui: &mut Ui, st: &State, it: &DeskItem, cell: R, alpha: f32, sel: bool, hot: bool) -> R {
    let (t, s) = (ui.t, &st.set);
    let isz = s.desk_icon_size;
    let (r, lines) = tile_rect(ui, st, it, cell, sel);
    let keep = ui.cv.opacity;
    ui.cv.opacity = keep * alpha;
    if sel {
        // раскрытая подпись ложится на соседа снизу — там плашка глухая
        let fill = if r.h > cell.h { t.panel.lerp(t.selection, 0.7).alpha(1.0) } else { t.selection.alpha(0.72) };
        ui.cv.pxbox(r, &BoxStyle::new(fill, if st.desk.focus { t.red } else { t.border }));
    } else if hot {
        ui.cv.pxbox(r, &BoxStyle::new(t.panel.alpha(0.5), t.border));
    }
    let ir = R::new(r.x + (r.w - isz) / 2, r.y + 6, isz, isz);
    draw_icon(ui, st, it, ir);
    if it.link {
        let b = R::new(ir.x - 2, ir.bottom() - 12, 14, 14);
        ui.cv.pxbox(b, &BoxStyle::new(t.panel, t.border));
        ui.cv.icon("right", b.x + 3, b.y + 3, 1, t.text);
    }
    let lh = ui.f.line(PX);
    let y0 = ir.bottom() + 4;
    if s.desk_label_bg && !sel {
        // ярлычок по размеру подписи: цвет и углы — как у панелей шелла, кромка едва заметна
        let w = (lines.iter().map(|l| ui.w(PX, l)).max().unwrap_or(0) + 14).min(r.w);
        let edge = if hot { t.red } else { t.border.alpha(0.55) };
        ui.cv.pxbox(R::new(r.x + (r.w - w) / 2, y0, w, lines.len() as i32 * lh + 4), &BoxStyle::new(t.panel.alpha(0.8), edge));
    }
    for (i, l) in lines.iter().enumerate() {
        let tw = ui.w(PX, l).min(r.w - 4);
        let tr = R::new(r.x + (r.w - tw) / 2, y0 + 2 + i as i32 * lh, tw, lh);
        if !s.desk_label_bg && !sel {
            // контур со всех сторон на «пиксель» шрифта: читается и на светлых, и на пёстрых обоях
            let d = (lh / 10).max(1);
            for (dx, dy) in [(-d, 0), (d, 0), (0, -d), (0, d), (d, d)] {
                ui.cv.text(ui.f, PX, tr.x + dx, tr.y + dy, l, t.bg);
            }
        }
        ui.text_in(PX, tr, l, if sel || hot { t.text_hi } else { t.text });
    }
    ui.cv.opacity = keep;
    r
}

fn draw_icon(ui: &mut Ui, st: &State, it: &DeskItem, r: R) {
    let t = ui.t;
    if let Some((_, Some(img))) = st.desk.thumbs.get(&it.key) {
        let q = R::new(r.x + (r.w - img.w) / 2, r.y + (r.h - img.h) / 2, img.w, img.h);
        ui.cv.pxbox(R::new(q.x - 2, q.y - 2, q.w + 4, q.h + 4), &BoxStyle::new(t.panel, t.border));
        return ui.cv.image(img, q.x, q.y, 1.0);
    }
    if let ItemKind::DesktopApp { icon, trusted, .. } = &it.kind {
        if !icon.is_empty() {
            ui.app_icon(icon, r.x, r.y, r.w, if *trusted { 1.0 } else { 0.55 });
        }
        if !trusted {
            let b = R::new(r.right() - 12, r.bottom() - 14, 16, 16);
            ui.cv.pxbox(b, &BoxStyle::new(t.warn, t.bg));
            ui.cv.icon("lock", b.x + 4, b.y + 4, 1, crate::theme::contrast_fg(t.warn));
        }
        if !icon.is_empty() {
            return;
        }
    }
    let full = it.kind == ItemKind::Trash && st.trash_full;
    let named = {
        let key = if full { "\0full".into() } else if it.kind == ItemKind::Dir { "\0dir".into() } else if it.system() { it.key.clone() } else { format!("{}|{}", it.mime, if let ItemKind::File { icon } = it.kind { icon } else { "" }) };
        let mut names = st.desk.names.borrow_mut();
        names.entry(key).or_insert_with(|| full.then(|| "user-trash-full".to_string()).into_iter().chain(theme_names(it)).into_iter().find(|n| ui.ic.find(n, r.w).is_some())).clone()
    };
    if let Some(n) = named {
        return ui.app_icon(&n, r.x, r.y, r.w, 1.0);
    }
    // в теме нет — свой битмап на плашке
    let (icon, c) = match &it.kind {
        ItemKind::Home => ("home", t.red),
        ItemKind::Trash => (if full { "litter" } else { "trash" }, t.text_dim),
        ItemKind::Dir => ("folder", t.ember),
        ItemKind::DesktopApp { .. } => ("spark", t.red),
        ItemKind::File { icon } => (*icon, t.text),
    };
    ui.cv.pxbox(r, &BoxStyle::new(t.surface.alpha(0.85), t.border).bevel(true));
    ui.cv.icon_in(icon, r, (r.w / 14 * 2).clamp(2, 4), c);
}

/// слой рабочего стола: прозрачный фон поверх обоев, значки, рамка выделения, цель перетаскивания
pub fn draw(ui: &mut Ui, st: &State, out: &str, w: i32, h: i32) {
    let (t, d) = (ui.t, &st.desk);
    let g = Grid::new(desktop_area(st, out, w, h), &st.set);
    ui.zone(R::new(0, 0, w, h), Act::DeskBg, Cur::Default);

    let drag = d.drag.as_ref();
    let target = drag.filter(|x| x.over).and_then(|x| drop_target(st, g, x));
    if let Some(x) = drag.filter(|x| x.over && target.is_none()) {
        for c in landing(st, g, x) {
            ui.cv.pxbox(g.rect(c), &BoxStyle::new(t.selection.alpha(0.35), t.red));
        }
    }
    // выделенные — последними: их подпись раскрыта целиком и ложится поверх соседей
    for pass in [false, true] {
        for it in d.items.iter().filter(|i| d.sel.contains(&i.key) == pass) {
            let Some(&c) = d.placed.get(&it.key) else { continue };
            let cell = g.rect(c);
            let moving = drag.is_some_and(|x| x.keys.contains(&it.key));
            let hot = target.as_deref() == Some(it.key.as_str()) || (drag.is_none() && d.band.is_none() && ui.hover(cell));
            let cut = d.cut.contains(&it.path) && !it.system();
            // подпись переименуемого — в поле имени (draw_name)
            if d.renaming.as_ref().is_some_and(|(k, _)| *k == it.key) {
                let ir = R::new(cell.x + (cell.w - st.set.desk_icon_size) / 2, cell.y + 6, st.set.desk_icon_size, st.set.desk_icon_size);
                draw_icon(ui, st, it, ir);
                continue;
            }
            let r = draw_tile(ui, st, it, cell, if moving || cut { 0.45 } else { 1.0 }, pass && !moving, hot);
            if d.focus && !pass && d.cur.as_deref() == Some(it.key.as_str()) {
                ui.cv.ants(r, t.red, 4, 0);
            }
            ui.zone(r, Act::DeskItem(it.key.clone()), Cur::Pointer);
        }
    }

    // удалённые тают клетками на своём месте
    let anim = st.set.anim();
    for q in &d.ghosts {
        let k = q.at.elapsed().as_secs_f32() * 1000.0 / (320.0 * st.set.anim_speed.max(0.1));
        if anim && k < 1.0 && !d.placed.values().any(|c| g.rect(*c).x == q.cell.x && g.rect(*c).y == q.cell.y) {
            let r = draw_tile(ui, st, &q.item, q.cell, 1.0, false, false);
            ui.cv.dissolve_rect_as(r, 1.0 - k, 4, yami_px::gfx::Reveal::Noise, 1);
            ui.anim = true;
        }
    }
    if let Some(b) = &d.band {
        let r = band_rect(b);
        ui.cv.fill(r, t.selection.alpha(0.28));
        ui.cv.ants(r, t.red, 4, 0);
    }
    // без протокола перетаскивания (или в нём только «Дом» и «Корзина») значки под курсором рисуем сами
    if let Some(x) = drag.filter(|x| !x.native && !x.keys.is_empty()) {
        for k in &x.keys {
            if let (Some(it), Some(c)) = (d.item(k).cloned(), d.placed.get(k)) {
                let r = g.rect(*c);
                draw_tile(ui, st, &it, R::new(r.x + x.at.0 - x.press.0, r.y + x.at.1 - x.press.1, r.w, r.h), 0.8, false, false);
            }
        }
    }
}

pub fn band_rect(b: &Band) -> R {
    let (x0, x1) = (b.from.0.min(b.to.0), b.from.0.max(b.to.0));
    let (y0, y1) = (b.from.1.min(b.to.1), b.from.1.max(b.to.1));
    R::new(x0, y0, x1 - x0 + 1, y1 - y0 + 1)
}

/// значок под курсором, в который можно бросить: папка, корзина, программа (не сам себя)
pub fn drop_target(st: &State, g: Grid, x: &DeskDrag) -> Option<String> {
    let d = &st.desk;
    let it = d.items.iter().find(|i| d.placed.get(&i.key).is_some_and(|c| g.rect(*c).contains(x.at.0 as f64, x.at.1 as f64)))?;
    let takes = matches!(it.kind, ItemKind::Dir | ItemKind::Home | ItemKind::Trash) || matches!(&it.kind, ItemKind::DesktopApp { exec, trusted: true, .. } if !exec.is_empty());
    // «Дом» и «Корзину» никуда не бросают — их только переставляют
    let files = x.keys.is_empty() || x.keys.iter().any(|k| d.item(k).is_some_and(|i| !i.system()));
    (takes && files && !x.keys.contains(&it.key)).then(|| it.key.clone())
}

/// клетки, куда лягут значки
fn landing(st: &State, g: Grid, x: &DeskDrag) -> Vec<(i32, i32)> {
    let to = g.cell_at(x.at.0, x.at.1);
    if x.keys.is_empty() {
        return vec![to];
    }
    let from = st.desk.placed.get(&x.grab).copied().unwrap_or(to);
    let plan = plan_move(&st.desk.placed, &x.keys, (to.0 - from.0, to.1 - from.1), g);
    plan.into_iter().filter(|(k, _)| x.keys.contains(k)).map(|(_, c)| c).collect()
}

/// свободная область стола без бара и дока
pub fn desktop_area(st: &State, out: &str, w: i32, h: i32) -> R {
    let s = &st.set;
    let (mut top, mut right, mut bottom, mut left) = (0, 0, 0, 0);
    let mut take = |side: &str, v: i32| match side {
        "bottom" => bottom = bottom.max(v),
        "left" => left = left.max(v),
        "right" => right = right.max(v),
        _ => top = top.max(v),
    };
    if !st.bar_hidden && (s.bar_outputs.is_empty() || s.bar_outputs.iter().any(|o| o == out)) {
        let (m, _, th) = crate::bar::geo(s, if crate::bar::vert(s) { h } else { w });
        take(&s.bar_pos, m + th);
    }
    if s.dock && s.dock_hide != "always" {
        take(&s.dock_side, crate::dock::reserve(st));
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
            self.desk_name_close();
            // под замком стол вернётся тем же; выключенный — отпускает нить, миниатюры и список
            if !self.st.set.desk_icons && self.st.desk.watch.is_some() {
                self.st.desk = DeskState::default();
            }
            return;
        }
        // стол живёт на одном мониторе и за фокусом не прыгает; монитор ушёл — на другой
        if !self.output_names().contains(&self.st.desk.out) {
            self.st.desk.out = self.focus_out();
        }
        let out = self.st.desk.out.clone();
        if out.is_empty() {
            return;
        }
        self.st.desk.names.get_mut().clear();
        let dir = desktop_dir(&self.st.set);
        if self.st.desk.watch.as_ref().is_none_or(|w| w.0 != dir) {
            self.st.desk.pos = load_positions();
            self.st.desk.watch = watch(dir.clone(), self.tx.clone()).map(|w| (dir, w));
            self.desktop_reload();
        } else {
            self.desktop_relayout();
        }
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

    /// перечитать папку — в нити: сетевой или спящий диск не должен держать бар и часы
    pub fn desktop_reload(&mut self) {
        if !self.st.set.desk_icons {
            return;
        }
        self.st.desk.seq += 1;
        let (seq, set, tx) = (self.st.desk.seq, self.st.set.clone(), self.tx.clone());
        let old: HashMap<String, u64> = self.st.desk.thumbs.iter().map(|(k, v)| (k.clone(), v.0)).collect();
        let _ = std::thread::Builder::new().name("desk-scan".into()).spawn(move || {
            let (dir, items) = scan(&set);
            let pics: Vec<(String, PathBuf, u64)> = items.iter().filter(|i| i.mime.starts_with("image/") && i.size < 64 << 20 && old.get(&i.key) != Some(&i.mtime)).map(|i| (i.key.clone(), i.path.clone(), i.mtime)).collect();
            if tx.send(Msg::DeskScan(seq, dir, items)).is_err() {
                return;
            }
            // миниатюры — следом, по одной; кеш общий с yami-files
            for (key, path, mtime) in &pics {
                let img = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) { crate::icons::load_file(path, 128) } else { crate::icons::thumb(path, *mtime as i64, 192).map(|t| crate::icons::fit_in(t, set.desk_icon_size - 4, set.desk_icon_size - 4)) };
                if tx.send(Msg::DeskThumb(key.clone(), *mtime, img)).is_err() {
                    return;
                }
            }
            if !pics.is_empty() {
                yami_px::trim_heap();
            }
        });
    }

    pub fn desk_scanned(&mut self, seq: u64, dir: PathBuf, items: Vec<DeskItem>) {
        let d = &mut self.st.desk;
        if seq != d.seq {
            return;
        }
        let has = |k: &String| items.iter().any(|i| i.key == *k);
        d.sel.retain(has);
        d.cur = d.cur.take().filter(has);
        d.anchor = d.anchor.take().filter(has);
        d.thumbs.retain(|k, (m, _)| items.iter().any(|i| i.key == *k && i.mtime == *m));
        d.cut.retain(|p| p.symlink_metadata().is_ok());
        d.ghosts.retain(|q| q.at.elapsed().as_secs() < 2);
        let gone = d.renaming.as_ref().is_some_and(|(k, _)| !has(k));
        let full = items.iter().find(|i| i.kind == ItemKind::Trash).map(|i| i.size > 0);
        (d.dir, d.items) = (dir, items);
        if gone {
            self.desk_name_close();
        }
        if let Some(full) = full.filter(|f| *f != self.st.trash_full) {
            self.st.trash_full = full;
            self.dirty(&SKind::Dock);
        }
        self.desktop_relayout();
        // создан, но папка прочитана раньше — подождёт следующего чтения
        if let Some(k) = self.st.desk.want.clone().filter(|k| self.st.desk.item(k).is_some()) {
            self.st.desk.want = None;
            self.st.desk.select_one(&k);
            self.desktop_rename(&k);
        }
        self.dirty(&SKind::Desktop);
    }

    pub fn desk_thumb(&mut self, key: String, mtime: u64, img: Option<Img>) {
        let pixel = self.st.set.icon_pixel;
        // в пиксельном виде миниатюра — в той же крупной клетке, что и значки рядом
        let img = img.map(|i| Rc::new(if pixel { blocks(&i, 2) } else { i }));
        self.st.desk.thumbs.insert(key, (mtime, img));
        self.dirty(&SKind::Desktop);
    }

    /// сетка стола на его мониторе
    pub fn desk_grid(&self) -> Grid {
        let out = &self.st.desk.out;
        let (w, h) = self.output_size(out);
        Grid::new(desktop_area(&self.st, out, w, h), &self.st.set)
    }

    /// показать поле имени под значком. Слой стола — самый нижний, и после меню композитор возвращает клавиатуру
    /// окну, а не ему: поле — своя поверхность наверху, с клавиатурой сразу. Щелчок мимо ловит Catcher
    pub fn desk_name_open(&mut self) {
        let out = self.st.desk.out.clone();
        self.st.desk.size = self.output_size(&out);
        let Some(r) = name_rect(&self.st, self.st.desk.size, self.res.fonts.line(PX)) else { return };
        for sid in self.find(&SKind::DeskName) {
            self.destroy(sid);
        }
        self.mk_catcher(&out);
        self.mk(SKind::DeskName, &out, Layer::Overlay, "yami-desk-name", Anchor::TOP | Anchor::LEFT, (r.w, r.h), (r.y, 0, 0, r.x), -1, KeyboardInteractivity::Exclusive);
    }

    pub fn desk_name_close(&mut self) -> Option<(String, Field)> {
        let was = self.st.desk.renaming.take()?;
        for sid in self.find(&SKind::DeskName) {
            self.destroy(sid);
        }
        if self.st.popup.is_none() && self.st.menu.is_none() {
            self.close_kind(&SKind::Catcher);
        }
        self.dirty(&SKind::Desktop);
        Some(was)
    }

    /// щелчок и протяжка в поле имени: курсор — к ближайшей букве
    pub fn desk_name_place(&mut self, x: f64, extend: bool) {
        let x0 = self.st.desk.rename_x.get();
        let Some((_, f)) = self.st.desk.renaming.as_mut() else { return };
        let want = x as i32 - x0;
        let fonts = &mut self.res.fonts;
        let at = (0..=f.text.chars().count()).min_by_key(|n| {
            let b = f.text.char_indices().nth(*n).map_or(f.text.len(), |c| c.0);
            (fonts.width(PX, &f.text[..b]) - want).abs()
        });
        f.place(at.unwrap_or(0), extend);
        self.dirty(&SKind::DeskName);
    }

    /// места под виджетами на мониторе стола: значки туда не кладём
    fn desk_busy(&self) -> Vec<R> {
        self.surfs.values().filter(|s| matches!(s.kind, SKind::Widget(_)) && !s.closing && s.output == self.st.desk.out).map(|s| crate::widgets::visible(s.margin.0, s.margin.1, s.w, s.h)).collect()
    }

    pub fn desktop_relayout(&mut self) {
        if self.st.desk.out.is_empty() {
            return;
        }
        let (g, busy) = (self.desk_grid(), self.desk_busy());
        let d = &mut self.st.desk;
        d.placed = compute_layout(&d.items, &d.pos, g, &self.st.set.desk_align, &busy);
        // новое запоминает своё место сразу: следующий файл не сдвинет весь стол
        let fresh: Vec<(String, (i32, i32))> = d.placed.iter().filter(|(k, _)| !d.pos.contains_key(*k)).map(|(k, c)| (k.clone(), *c)).collect();
        if !fresh.is_empty() {
            d.pos.extend(fresh);
            // места давно удалённых файлов не копятся вечно
            if d.pos.len() > 4 * MAX_ITEMS {
                d.pos.retain(|k, _| d.placed.contains_key(k));
            }
            save_positions(&d.pos);
        }
    }

    /// забыть места и разложить заново (сортировка, «выровнять»)
    pub fn desktop_arrange(&mut self) {
        self.st.desk.pos.clear();
        self.st.desk.placed.clear();
        self.desktop_reload();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(k: &str) -> DeskItem {
        DeskItem { key: k.into(), label: k.into(), path: PathBuf::new(), kind: ItemKind::Dir, mtime: 0, size: 0, mime: String::new(), link: false }
    }

    fn grid() -> Grid {
        Grid::new(R::new(0, 32, 1000, 700), &Settings { desk_grid: 100, desk_icon_size: 44, ..Settings::default() })
    }

    fn cells(v: &[(&str, (i32, i32))]) -> HashMap<String, (i32, i32)> {
        v.iter().map(|(k, c)| (k.to_string(), *c)).collect()
    }

    #[test]
    fn layout_keeps_saved_cells_and_avoids_collisions_and_widgets() {
        let g = grid();
        let items = [mk("a"), mk("b"), mk("c")];
        let placed = compute_layout(&items, &cells(&[("b", (3, 2)), ("c", (3, 2))]), g, "left", &[g.rect((0, 0))]);
        assert_eq!(placed["b"], (3, 2));
        // c столкнулся с b, а первую клетку закрыл виджет
        assert_eq!((placed["a"], placed["c"]), ((0, 1), (0, 2)));
        let right = compute_layout(&items, &HashMap::new(), g, "right", &[]);
        assert_eq!(right["a"], (g.cols - 1, 0));
    }

    #[test]
    fn single_icon_swaps_and_a_group_flows_around() {
        let g = grid();
        let placed = cells(&[("a", (0, 0)), ("b", (0, 1)), ("c", (2, 0)), ("d", (2, 1))]);
        let one = plan_move(&placed, &["a".into()], (2, 0), g);
        assert_eq!((one["a"], one["c"]), ((2, 0), (0, 0)));
        let two = plan_move(&placed, &["a".into(), "b".into()], (2, 0), g);
        assert!(!two.contains_key("c") && !two.contains_key("d"));
        let all: HashSet<_> = two.values().chain([&(2, 0), &(2, 1)]).collect();
        assert_eq!(all.len(), 4, "{two:?}");
        // за край сетки не уходит
        assert_eq!(plan_move(&placed, &["a".into()], (-5, 99), g)["a"], (0, g.rows - 1));
    }

    #[test]
    fn arrows_go_to_the_nearest_neighbour() {
        let p = cells(&[("a", (0, 0)), ("b", (0, 3)), ("c", (1, 0)), ("d", (4, 1))]);
        assert_eq!(step(&p, "a", (0, 1)).as_deref(), Some("b"));
        assert_eq!(step(&p, "a", (1, 0)).as_deref(), Some("c"));
        assert_eq!(step(&p, "c", (1, 0)).as_deref(), Some("d"));
        assert_eq!(step(&p, "a", (-1, 0)), None);
    }

    #[test]
    fn downloaded_launcher_is_not_trusted_until_executable() {
        use std::os::unix::fs::PermissionsExt;
        let d = yami_px::paths::private_tmp("yami-desk-trust").unwrap();
        let p = d.join("x.desktop");
        std::fs::write(&p, "[Desktop Entry]\nType=Application\nName=X\nExec=sh -c true\n").unwrap();
        let trusted = || matches!(parse_desktop_file(&p), Some((_, ItemKind::DesktopApp { trusted: true, .. })));
        assert!(!trusted());
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(trusted());
        let _ = std::fs::remove_dir_all(&d);
    }
}
