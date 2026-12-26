// Наборы значков и курсоров: какие установлены (~/.local/share/icons, ~/.icons, системные), превью
// для настроек → стиль → значки (значки — шесть программ набора в выбранном виде, курсор — его стрелка из
// файла Xcursor), свой набор из архива или папки в ~/.local/share/icons; yami icons / yami cursor.
// Превью строит нить (Msg::Sets), пока открыта вкладка «значки»; настройки закрылись — память
// отдаётся (sets_free). Применяет выбор yami-shell recolor: --icons (GTK, Qt), --cursor (niri, GTK, X11).

use crate::app::*;
use crate::font::PX;
use crate::gfx::{BoxStyle, Img, C, R};
use crate::ui::{Act, Cur, Tone, Ui};
use std::path::{Path, PathBuf};

/// установленный набор: значки (index.theme с Directories) и/или курсоры (папка cursors)
pub struct Found {
    pub name: String,
    pub title: String,
    pub dir: PathBuf,
    pub icons: bool,
    pub cursors: bool,
    /// стоит в домашней папке: можно убрать (системные — дело пакетного менеджера)
    pub own: bool,
}

/// карточка выбора: имя для настроек, подпись, превью
pub struct Card {
    pub name: String,
    pub title: String,
    pub imgs: Vec<Img>,
    pub own: bool,
}

#[derive(Default)]
pub struct Sets {
    pub icons: Vec<Card>,
    pub cursors: Vec<Card>,
}

/// имя набора, которое можно отдать в settings.ini, qt6ct и KDL: без кавычек, разделителей и
/// служебных символов (config.rs sanitize чистит так же), не скрытое и не наше сгенерированное
fn good_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 64
        && !n.starts_with('.')
        && !n.chars().any(|c| c.is_control() || "/\"\\'`$;,{}<>|&#=".contains(c))
        && !matches!(n, "default" | "hicolor" | "locolor" | "yami-cursor")
        && !generated(n)
}

/// пиксельный курсор, который recolor рисует в палитре: yami-<акцент>[-l]
fn generated(n: &str) -> bool {
    let Some(rest) = n.strip_prefix("yami-") else { return false };
    let hex = rest.strip_suffix("-l").unwrap_or(rest);
    hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// корни, где наборы ставит сам пользователь
fn own_roots() -> [PathBuf; 2] {
    [yami_px::paths::data_dir().join("icons"), yami_px::paths::home().join(".icons")]
}

/// кто из установленных наборов берёт недостающие значки у name (Inherits)
fn heirs(name: &str) -> Vec<String> {
    let inherits = |f: &Found| {
        let txt = yami_px::paths::read_capped(&f.dir.join("index.theme"), 1 << 20).map(|d| String::from_utf8_lossy(&d).into_owned()).unwrap_or_default();
        crate::icons::parse_ini(&txt).iter().any(|(_, m)| m.get("Inherits").is_some_and(|v| v.split(',').any(|x| x.trim() == name)))
    };
    installed().into_iter().filter(|f| f.name != name && inherits(f)).map(|f| f.name).collect()
}

/// убрать свой набор: папки — в корзину (вернуть можно оттуда), ссылки на них — удалить. Системный
/// с тем же именем остаётся. roots — own_roots() (в тестах свои)
fn remove_from(roots: &[PathBuf], name: &str) -> Result<(), String> {
    if !good_name(name) {
        return Err(crate::tf!("нет такого набора: {}", "no such set: {}", "conjunto inexistente: {}", name));
    }
    let mut n = 0;
    // сперва ссылки: после переезда папки они повисли бы
    let mut dirs = vec![];
    for p in roots.iter().map(|r| r.join(name)) {
        match std::fs::symlink_metadata(&p) {
            Ok(m) if m.is_symlink() => {
                std::fs::remove_file(&p).map_err(|e| e.to_string())?;
                n += 1;
            }
            Ok(m) if m.is_dir() => dirs.push(p),
            _ => {}
        }
    }
    for p in dirs {
        yami_px::trash::put(&p).map_err(|e| match e {
            yami_px::trash::PutErr::NoTrash => crate::tf!("на этом диске нет корзины: {}", "no trash on this disk: {}", "sem lixeira neste disco: {}", p.display()),
            yami_px::trash::PutErr::Io(e) => e.to_string(),
        })?;
        n += 1;
    }
    if n == 0 {
        return Err(crate::tf!("{} — системный набор: его убирает пакетный менеджер", "{} is a system set: the package manager removes it", "{} é do sistema: quem remove é o gerenciador de pacotes", name));
    }
    Ok(())
}

/// убрать набор и увести с него настройки: true — был выбран (значки или курсор), нужен recolor
pub fn remove(s: &mut crate::config::Settings, name: &str) -> Result<(bool, bool), String> {
    // «авто» берёт набор системы: если убирают его, GTK остался бы с именем пропавшей папки
    let icons = s.icon_theme == name || crate::icons::system_theme() == name;
    let cursor = s.cursor == name;
    remove_from(&own_roots(), name)?;
    let left = installed();
    if icons && !left.iter().any(|f| f.icons && f.name == name) {
        s.icon_theme = ["Adwaita", "breeze"].iter().find(|n| left.iter().any(|f| f.icons && f.name == **n)).map(|n| n.to_string()).unwrap_or_default();
    }
    if cursor && !left.iter().any(|f| f.cursors && f.name == name) {
        s.cursor = "yami".into();
    }
    Ok((icons, cursor))
}

pub fn installed() -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let homes = own_roots();
    for root in crate::icons::icon_roots() {
        let own = homes.contains(&root);
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        let mut here: Vec<Found> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let dir = e.path();
                if !good_name(&name) || !dir.is_dir() {
                    return None;
                }
                let txt = yami_px::paths::read_capped(&dir.join("index.theme"), 1 << 20).map(|d| String::from_utf8_lossy(&d).into_owned()).unwrap_or_default();
                let ini = crate::icons::parse_ini(&txt);
                let head = ini.iter().find(|(n, _)| n == "Icon Theme").map(|(_, m)| m);
                // Hidden прячет набор из выбора; Adwaita — основа GTK и прячется тоже, но выбрать её нужно
                let hidden = name != "Adwaita" && head.and_then(|m| m.get("Hidden")).map(|v| v == "true").unwrap_or(false);
                let icons = !hidden && head.and_then(|m| m.get("Directories")).map(|d| !d.trim().is_empty()).unwrap_or(false);
                let cursors = dir.join("cursors").is_dir();
                if !icons && !cursors {
                    return None;
                }
                let title = head.and_then(|m| m.get("Name")).map(|s| s.chars().take(40).collect()).filter(|s: &String| !s.is_empty()).unwrap_or_else(|| name.clone());
                Some(Found { name, title, dir, icons, cursors, own })
            })
            .collect();
        here.sort_by(|a, b| yami_px::paths::natural(&a.name.to_lowercase(), &b.name.to_lowercase()));
        for f in here {
            if let Some(old) = out.iter_mut().find(|o| o.name == f.name) {
                // тот же набор в другом корне: курсоры могут лежать отдельно от значков
                old.icons |= f.icons;
                old.cursors |= f.cursors;
                old.own |= f.own;
            } else {
                out.push(f);
            }
        }
    }
    out.truncate(64);
    out
}

/// программы для превью набора: первое имя, что в наборе есть
const SAMPLES: &[&[&str]] = &[
    &["system-file-manager", "org.gnome.Nautilus", "org.kde.dolphin", "folder"],
    &["utilities-terminal", "org.gnome.Terminal", "org.kde.konsole", "kitty"],
    &["web-browser", "internet-web-browser", "firefox", "chromium"],
    &["accessories-text-editor", "org.gnome.TextEditor", "org.kde.kate", "text-editor"],
    &["multimedia-audio-player", "audio-player", "org.gnome.Rhythmbox3", "audio-x-generic"],
    &["preferences-system", "preferences-desktop", "systemsettings", "org.gnome.Settings"],
];

/// превью всех наборов (в нити): значки — в виде из настроек, курсоры — стрелка ≤ 32 px
pub fn build(pix: yami_px::pixel::PixStyle, pixel: bool) -> Sets {
    let all = installed();
    let preview = |theme: &str| {
        let mut ic = crate::icons::Icons::new(theme);
        ic.set_pix(pix, pixel);
        SAMPLES.iter().filter_map(|alts| alts.iter().find(|a| ic.find(a, 32).is_some()).and_then(|a| ic.app(a, 32)).map(|i| (*i).clone())).collect::<Vec<Img>>()
    };
    let sys = crate::icons::system_theme();
    let mut icons = vec![Card { name: String::new(), title: crate::tf!("как в системе: {}", "as the system: {}", "como no sistema: {}", sys), imgs: preview(""), own: false }];
    icons.extend(all.iter().filter(|f| f.icons).map(|f| Card { name: f.name.clone(), title: f.title.clone(), imgs: preview(&f.name), own: f.own }));
    let mut cursors = vec![Card { name: "yami".into(), title: crate::tf!("пиксельный, в цвет палитры", "pixel, in the palette", "pixel, na paleta"), imgs: vec![], own: false }];
    cursors.extend(all.iter().filter(|f| f.cursors).map(|f| Card { name: f.name.clone(), title: f.title.clone(), imgs: cursor_img(&f.dir, 32).into_iter().collect(), own: f.own }));
    cursors.push(Card { name: "system".into(), title: crate::tf!("не трогать", "leave alone", "não mexer"), imgs: vec![], own: false });
    Sets { icons, cursors }
}

/// стрелка набора курсоров: left_ptr (или default/arrow) ближайшего к want размера
pub fn cursor_img(dir: &Path, want: u32) -> Option<Img> {
    ["left_ptr", "default", "arrow"].iter().find_map(|n| xcursor(&dir.join("cursors").join(n), want))
}

/// файл Xcursor: заголовок «Xcur», оглавление (тип, номинальный размер, смещение), картинки
/// ARGB с предумноженной альфой — как холст шелла
fn xcursor(p: &Path, want: u32) -> Option<Img> {
    let d = yami_px::paths::read_capped(p, 8 << 20)?;
    if d.get(..4)? != b"Xcur" {
        return None;
    }
    let u = |o: usize| d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let (hsize, ntoc) = (u(4)? as usize, u(12)?.min(4096) as usize);
    let best = (0..ntoc)
        .filter_map(|i| {
            let o = hsize + i * 12;
            (u(o)? == 0xfffd0002).then_some((u(o + 4)?, u(o + 8)? as usize))
        })
        .min_by_key(|(nom, _)| (*nom as i64 - want as i64).abs())?;
    let o = best.1;
    let (w, h) = (u(o + 16)? as i32, u(o + 20)? as i32);
    if !(1..=256).contains(&w) || !(1..=256).contains(&h) {
        return None;
    }
    let px: Option<Vec<u32>> = (0..(w * h) as usize).map(|i| u(o + 36 + i * 4)).collect();
    let img = Img { w, h, px: px? };
    // крупнее want — вдвое меньше выборкой (курсоры рисуют целыми пикселями)
    Some(if w > want as i32 * 3 / 2 { half(&img) } else { img })
}

fn half(i: &Img) -> Img {
    let (w, h) = ((i.w / 2).max(1), (i.h / 2).max(1));
    let px = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| i.px[((y * 2) * i.w + x * 2) as usize]).collect();
    Img { w, h, px }
}

/// свой набор из архива (.tar.*, .zip, .7z — bsdtar, иначе tar или unzip) или из папки: в
/// ~/.local/share/icons, по папке на набор (в ней index.theme или cursors/). Свой с тем же
/// именем заменяется, системный остаётся (свой его перекрывает). Возвращает имена наборов
pub fn install(src: &Path) -> Result<Vec<String>, String> {
    let dest = yami_px::paths::data_dir().join("icons");
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    let meta = std::fs::metadata(src).map_err(|e| format!("{}: {e}", src.display()))?;
    // распаковка — рядом с целью: переезд на место тогда rename, а не копия
    let work = dest.join(format!(".yami-add-{}-{}", std::process::id(), crate::clock::unix_now()));
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(&work).map_err(|e| e.to_string())?;
    }
    let res = (|| {
        let from = if meta.is_dir() {
            src.to_path_buf()
        } else {
            if meta.len() > 1 << 30 {
                return Err(crate::tf!("архив больше 1 ГБ", "the archive is over 1 GB", "o arquivo passa de 1 GB"));
            }
            unpack(src, &work)?;
            work.clone()
        };
        let found = theme_dirs(&from);
        if found.is_empty() {
            return Err(crate::tf!("здесь нет набора: нужна папка с index.theme или cursors/", "no set here: a folder with index.theme or cursors/ is needed", "nenhum conjunto aqui: é preciso uma pasta com index.theme ou cursors/"));
        }
        let mut names = Vec::new();
        for d in found {
            // архив с index.theme или cursors/ прямо в корне: берём имя из имени файла архива
            let root_archive = !meta.is_dir() && d == work;
            let name = if root_archive {
                let stem = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let stem = stem
                    .strip_suffix(".tar.gz")
                    .or_else(|| stem.strip_suffix(".tar.xz"))
                    .or_else(|| stem.strip_suffix(".tar.zst"))
                    .or_else(|| stem.strip_suffix(".tar.bz2"))
                    .or_else(|| stem.strip_suffix(".tgz"))
                    .or_else(|| stem.strip_suffix(".txz"))
                    .or_else(|| stem.strip_suffix(".zip"))
                    .or_else(|| stem.strip_suffix(".7z"))
                    .or_else(|| stem.strip_suffix(".tar"))
                    .unwrap_or(&stem);
                stem.to_string()
            } else {
                d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            };
            if !good_name(&name) {
                continue;
            }
            let to = dest.join(&name);
            // своя копия папки (из папки — копия, из архива — переезд), потом на место старой
            let stage = work.join(format!(".stage-{name}"));
            if meta.is_dir() {
                let ok = std::process::Command::new("cp").arg("-a").arg("--").arg(&d).arg(&stage).status().map(|s| s.success()).unwrap_or(false);
                if !ok {
                    continue;
                }
            } else if root_archive {
                if std::fs::create_dir_all(&stage).is_err() {
                    continue;
                }
                let mut ok = true;
                if let Ok(rd) = std::fs::read_dir(&work) {
                    for e in rd.flatten() {
                        let nm = e.file_name();
                        if nm.to_string_lossy().starts_with(".stage-") || nm.to_string_lossy().starts_with(".old-") {
                            continue;
                        }
                        if std::fs::rename(e.path(), stage.join(&nm)).is_err() {
                            ok = false;
                            break;
                        }
                    }
                }
                if !ok {
                    continue;
                }
            } else if std::fs::rename(&d, &stage).is_err() {
                continue;
            }
            // атомарная подмена: старую папку прячем в .old-*, при ошибке переименования возвращаем на место
            let backup = work.join(format!(".old-{name}"));
            let had_old = std::fs::symlink_metadata(&to).is_ok();
            if had_old && std::fs::rename(&to, &backup).is_err() {
                continue;
            }
            if std::fs::rename(&stage, &to).is_ok() {
                names.push(name);
            } else if had_old {
                let _ = std::fs::rename(&backup, &to);
            }
        }
        if names.is_empty() {
            return Err(crate::tf!("набор не поставился (имя или права)", "the set was not installed (name or permissions)", "o conjunto não foi instalado (nome ou permissões)"));
        }
        Ok(names)
    })();
    let _ = std::fs::remove_dir_all(&work);
    res
}

/// архив в папку to. bsdtar и GNU tar не пишут за её пределы (`..` и абсолютные пути режутся),
/// unzip — тоже; перед и после распаковки проверяем лимиты (защита от zip-bomb), права и убираем
/// внешние ссылки и спецфайлы
pub(crate) fn unpack(src: &Path, to: &Path) -> Result<(), String> {
    let abs = std::fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
    let low = abs.to_string_lossy().to_lowercase();
    let mut c = if crate::proc::have("bsdtar") {
        let mut c = std::process::Command::new("bsdtar");
        c.arg("--no-same-owner").arg("--no-same-permissions").arg("-xf").arg(&abs).arg("-C").arg(to);
        c
    } else if low.ends_with(".zip") {
        // заранее проверяем список записей zip: если есть симлинки, не даём unzip следовать по ним
        let list = std::process::Command::new("unzip").arg("-Z").arg("-l").arg("--").arg(&abs).stdin(std::process::Stdio::null()).output();
        if let Ok(o) = list {
            let txt = String::from_utf8_lossy(&o.stdout);
            if txt.lines().any(|l| l.starts_with('l')) {
                return Err(crate::tf!("в zip-архиве есть симлинки (нужен bsdtar)", "zip archive contains symlinks (install bsdtar)", "o arquivo zip contém links simbólicos (instale bsdtar)"));
            }
        }
        let mut c = std::process::Command::new("unzip");
        c.arg("-qq").arg("-n").arg("-d").arg(to).arg("--").arg(&abs);
        c
    } else {
        let mut c = std::process::Command::new("tar");
        c.arg("--force-local").arg("-xf").arg(&abs).arg("-C").arg(to).arg("--no-same-owner").arg("--no-same-permissions");
        c
    };
    let out = c.stdin(std::process::Stdio::null()).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("unpack failed").chars().take(160).collect());
    }
    sanitize_extracted(to)
}

/// проверка распакованного архива: потолок файлов/размера, chmod 0700 (чтобы папки 0000 не
/// обходили обход), fail-closed на ошибках read_dir, удаление спецфайлов и внешних симлинков
fn sanitize_extracted(root: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    const MAX_FILES: usize = 30_000;
    const MAX_BYTES: u64 = 512 << 20;
    let canon_root = std::fs::canonicalize(root).map_err(|e| e.to_string())?;
    let mut stack = vec![canon_root.clone()];
    let (mut files, mut bytes) = (0usize, 0u64);
    while let Some(d) = stack.pop() {
        let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
        let rd = std::fs::read_dir(&d).map_err(|e| e.to_string())?;
        for e in rd {
            let e = e.map_err(|err| err.to_string())?;
            files += 1;
            if files > MAX_FILES {
                return Err(crate::tf!("в архиве слишком много файлов", "the archive has too many files", "o arquivo tem arquivos demais"));
            }
            let p = e.path();
            let m = std::fs::symlink_metadata(&p).map_err(|err| err.to_string())?;
            let ft = m.file_type();
            if ft.is_symlink() {
                let safe = std::fs::canonicalize(&p).is_ok_and(|t| t.starts_with(&canon_root));
                if !safe {
                    std::fs::remove_file(&p).map_err(|err| err.to_string())?;
                }
            } else if ft.is_dir() {
                let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o700));
                stack.push(p);
            } else if ft.is_file() {
                let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644));
                bytes = bytes.saturating_add(m.len());
                if bytes > MAX_BYTES {
                    return Err(crate::tf!("распакованный архив больше 512 МБ", "the unpacked archive is over 512 MB", "o arquivo descompactado passa de 512 MB"));
                }
            } else {
                // FIFO, сокеты и устройства из архива — долой
                std::fs::remove_file(&p).map_err(|err| err.to_string())?;
            }
        }
    }
    Ok(())
}

/// папки наборов: сама папка, если это набор, иначе наборы в ней (до трёх уровней)
fn theme_dirs(root: &Path) -> Vec<PathBuf> {
    let real_file = |p: PathBuf| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file());
    let real_dir = |p: PathBuf| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    let is_set = |d: &Path| real_file(d.join("index.theme")) || real_dir(d.join("cursors"));
    if is_set(root) {
        return vec![root.to_path_buf()];
    }
    let mut out = Vec::new();
    let mut q = vec![(root.to_path_buf(), 0)];
    while let Some((d, depth)) = q.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) || e.file_name().to_string_lossy().starts_with(".stage-") {
                continue;
            }
            if is_set(&p) {
                out.push(p);
            } else if depth < 3 {
                q.push((p, depth + 1));
            }
        }
    }
    out.truncate(32);
    out
}

// ── настройки → стиль → значки ─────────────────────────────────────────────────────────

/// сетка карточек; sel — имя выбранной; cursor — курсоры, а не значки
fn cards(ui: &mut Ui, st: &State, cards: &[Card], sel: &str, b: R, y: i32, cursor: bool) -> i32 {
    let act = if cursor { Act::SCursorSet } else { Act::SIconSet };
    let t = ui.t;
    let cols = if b.w >= 720 { 3 } else { 2 };
    let gap = 10;
    let cw = (b.w - (cols - 1) * gap) / cols;
    // превью значков — 32 px: набор, нарисованный клетками 16×16, ложится ровно
    let ch = if cursor { 58 } else { 66 };
    for (i, c) in cards.iter().enumerate() {
        let r = R::new(b.x + (i as i32 % cols) * (cw + gap), y + (i as i32 / cols) * (ch + gap), cw, ch);
        let on = c.name == sel;
        let hov = ui.hover(r);
        // «убрать?» — на месте самой карточки: видно, о каком наборе речь
        if c.own && st.sets_ask.as_deref() == Some(c.name.as_str()) {
            ui.cv.pxbox(r, &BoxStyle::new(t.surface, t.warn));
            ui.cv.icon("trash", r.x + 9, r.y + 7, 2, t.warn);
            let ask = crate::tf!("убрать {}?", "remove {}?", "remover {}?", c.title);
            ui.cv.text_in(ui.f, PX, R::new(r.x + 30, r.y + 3, r.w - 36, 22), &ask, t.text);
            let bw = (r.w - 22) / 2;
            ui.button(R::new(r.x + 8, r.y + 28, bw, 24), "в корзину", "", Tone::Danger, false, !st.sets_busy, Act::SSetDel(c.name.clone()));
            ui.button(R::new(r.x + 14 + bw, r.y + 28, bw, 24), "оставить", "", Tone::Plain, false, true, Act::SSetAsk(String::new()));
            continue;
        }
        let bg = if on { t.selection.alpha(0.55) } else if hov { t.surface_hi } else { t.surface };
        ui.cv.pxbox(r, &BoxStyle::new(bg, if on { t.red } else { t.border }));
        if cursor {
            // стрелка слева, подпись справа
            let pr = R::new(r.x + 6, r.y + 6, 44, ch - 12);
            ui.cv.pxbox(pr, &BoxStyle::new(t.code_bg, t.border));
            match c.name.as_str() {
                "yami" => yami_arrow(ui, pr, 3),
                "system" => ui.cv.icon("cursor", pr.x + (pr.w - 14) / 2, pr.y + (pr.h - 14) / 2, 2, t.text_faint),
                _ => {
                    if let Some(img) = c.imgs.first() {
                        ui.cv.push_clip(pr.inset(2));
                        ui.cv.image(img, pr.x + (pr.w - img.w) / 2, pr.y + (pr.h - img.h) / 2, 1.0);
                        ui.cv.pop_clip();
                    }
                }
            }
            ui.text_in(PX, R::new(r.x + 58, r.y + 6, cw - 66 - if c.own { 20 } else { 0 }, ch - 12), &c.title, if on { t.text } else { t.text_dim });
        } else {
            ui.text_in(PX, R::new(r.x + 8, r.y + 3, cw - 16 - if c.own { 20 } else { 0 }, 20), &c.title, if on { t.text } else { t.text_dim });
            let mut x = r.x + 8;
            for img in &c.imgs {
                if x + img.w > r.right() - 6 {
                    break;
                }
                ui.cv.image(img, x, r.y + 26, 1.0);
                x += img.w + 6;
            }
        }
        ui.zone(r, act(i), Cur::Pointer);
        // свой набор можно убрать: крестик в углу, ярче под курсором
        if c.own {
            let x = R::new(r.right() - 23, r.y + 3, 20, 20);
            ui.ghost(x, "close", Act::SSetAsk(c.name.clone()));
        }
    }
    y + (cards.len() as i32 + cols - 1) / cols * (ch + gap)
}

/// пиксельная стрелка yami (та же, что рисует yami-shell recolor) клетками по k px в r
pub fn yami_arrow(ui: &mut Ui, r: R, k: i32) {
    const ARROW: [&str; 12] = ["o...........", "oo..........", "obo.........", "oaao........", "oaaao.......", "oaaaao......", "oaaaaao.....", "oaaaaaao....", "oaaaoooo....", "oaoao.......", "oo.oao......", "o...oo......"];
    let t = ui.t;
    let (ox, oy) = (r.x + (r.w - 8 * k) / 2, r.y + (r.h - 12 * k) / 2);
    for (j, row) in ARROW.iter().enumerate() {
        for (i, ch) in row.bytes().enumerate() {
            let c = match ch {
                b'o' => t.bg.lerp(crate::gfx::C(0xff000000), 0.5),
                b'a' => t.red,
                b'b' => t.ember,
                _ => continue,
            };
            ui.cv.fill(R::new(ox + i as i32 * k, oy + j as i32 * k, k, k), c);
        }
    }
}

/// названия окрасок: ключ (iconTone; «own» — без окраски), подпись
const TONES: [(&str, &str); 4] = [("own", "свои цвета"), ("", "акцент"), ("duo", "два тона"), ("mono", "серые")];

/// программы образца: закреплённые в доке, а не хватило — известные имена
fn sample_apps(st: &State, n: usize) -> Vec<String> {
    let known = ["yami-files", "firefox", "kitty", "steam", "org.telegram.desktop", "discord", "spotify", "code", "gimp", "vlc", "obs"];
    let mut v: Vec<String> = vec![];
    for a in st.set.dock_pins.iter().map(|p| crate::icons::icon_for(&st.apps, p)).chain(known.map(String::from)) {
        if !a.is_empty() && !v.contains(&a) {
            v.push(a);
        }
    }
    v.truncate(n);
    v
}

/// вид значков программ: живой образец, окраска, обводка, клетка
pub fn draw_look(ui: &mut Ui, st: &State, b: R) -> i32 {
    let t = ui.t;
    let s = &st.set;
    let half = (b.w - 20) / 2;
    let mut y = crate::settings::title(ui, b.x, b.y, b.w, "вид значков");
    let r = R::new(b.x, y, b.w, 68);
    ui.cv.pxbox(r, &BoxStyle::new(t.code_bg, t.border));
    let n = ((r.w - 24) / 60).max(1);
    let x0 = r.x + (r.w - (n * 60 - 12)) / 2;
    for (i, a) in sample_apps(st, n as usize).iter().enumerate() {
        ui.app_icon(a, x0 + i as i32 * 60, r.y + 10, 48, 1.0);
    }
    y += 80;
    ui.toggle(R::new(b.x, y, half, 40), "пиксельные", "рисунок по сетке, как в старой игре", s.icon_pixel, Act::SBool("icon_pixel"));
    if !s.icon_pixel {
        return y + 50;
    }
    ui.toggle(R::new(b.x + half + 20, y, half, 40), "свет и тень", "сверху светлее, снизу темнее", s.icon_shade, Act::SBool("icon_shade"));
    y += 48;
    ui.text_in(PX, R::new(b.x, y, b.w, 20), "окраска", t.text);
    y += 24;
    let bw = (b.w - 3 * 8) / 4;
    for (i, (id, name)) in TONES.iter().enumerate() {
        let on = if *id == "own" { !s.icon_tint } else { s.icon_tint && s.icon_tone == *id };
        let r = R::new(b.x + i as i32 * (bw + 8), y, bw, 46);
        let hov = ui.hover(r);
        ui.cv.pxbox(r, &BoxStyle::new(if on { t.selection.alpha(0.55) } else if hov { t.surface_hi } else { t.surface }, if on || hov { t.red } else { t.border }).bevel(true));
        // из чего выйдет значок: четыре тона, у своих цветов — вся радуга
        let sw = if *id == "own" { [C(0xffe0_5a47), C(0xffe8_b04a), C(0xff5c_b86a), C(0xff4a_90d8)] } else { yami_px::pixel::swatch(&yami_px::pixel::ramp(&t, id)) };
        let cw = (r.w - 16) / 4;
        for (j, c) in sw.iter().enumerate() {
            ui.cv.fill(R::new(r.x + 8 + j as i32 * cw, r.y + 8, cw, 10), *c);
        }
        ui.text_center(PX, R::new(r.x, r.y + 22, r.w, 20), name, if on { t.text_hi } else { t.text_dim });
        ui.zone(r, Act::SIconTone(id.to_string()), Cur::Pointer);
    }
    y += 54;
    // любой другой цвет: акценты палитр yami, не меняя саму палитру
    let presets = crate::theme::PRESETS;
    let cw = (b.w - (presets.len() as i32 - 1) * 6) / presets.len() as i32;
    for (i, p) in presets.iter().enumerate() {
        let hex = format!("#{:06x}", p.accent & 0xff_ffff);
        let r = R::new(b.x + i as i32 * (cw + 6), y, cw, 18);
        let on = s.icon_tint && s.icon_tone == hex;
        let c = C(0xff00_0000 | p.accent);
        ui.cv.pxbox(r, &BoxStyle::new(c, if on { t.text_hi } else if ui.hover(r) { t.ember } else { t.border }).bevel(true));
        ui.zone(r, Act::SIconTone(hex), Cur::Pointer);
    }
    y += 30;
    if s.icon_tint {
        ui.slider(R::new(b.x, y, half, 40), "сила окраски", s.icon_mix, &format!("{:.0}%", s.icon_mix * 100.0), 10, Act::SSlider("icon_mix", 0.0, 1.0, 10));
    } else {
        ui.slider(R::new(b.x, y, half, 40), "сочность", s.icon_vivid / 2.0, &format!("{:.0}%", s.icon_vivid * 100.0), 10, Act::SSlider("icon_vivid", 0.0, 2.0, 20));
    }
    let edge = match s.icon_edge.as_str() {
        "dark" => "тёмная",
        "none" => "нет",
        _ => "в тон значку",
    };
    crate::settings::opt_btn(ui, R::new(b.x + half + 20, y + 8, half, 26), "обводка", edge, Act::SCycle("icon_edge"));
    y += 50;
    let cell = if s.icon_cell == 0 { "по размеру значка".to_string() } else { format!("{} px", s.icon_cell) };
    crate::settings::opt_btn(ui, R::new(b.x, y, half, 26), "клетка", &cell, Act::SCycle("icon_cell"));
    ui.text_in(PX, R::new(b.x + half + 28, y, half - 8, 26), "крупнее клетка — проще рисунок", t.text_faint);
    y + 40
}

/// наборы значков карточками
pub fn draw_icons(ui: &mut Ui, st: &State, b: R, mut y: i32) -> i32 {
    let s = &st.set;
    match &st.sets {
        Some(sets) => y = cards(ui, st, &sets.icons, &s.icon_theme, b, y, false),
        None => {
            ui.text_in(PX, R::new(b.x, y, b.w, 20), "собираю наборы…", ui.t.text_faint);
            y += 28;
        }
    }
    add_row(ui, st, b, y)
}

/// «курсор»: размер и наборы карточками
pub fn draw_cursors(ui: &mut Ui, st: &State, b: R, mut y: i32) -> i32 {
    let s = &st.set;
    crate::settings::opt_btn(ui, R::new(b.x, y, (b.w - 20) / 2, 26), "размер", &format!("{} px", s.cursor_size), Act::SCycle("cursor_size"));
    y += 36;
    if let Some(sets) = &st.sets {
        let sel = if s.cursor.is_empty() { "yami" } else { s.cursor.as_str() };
        y = cards(ui, st, &sets.cursors, sel, b, y, true);
    }
    add_row(ui, st, b, y)
}

/// «поставить свой набор…» и итог последней установки
fn add_row(ui: &mut Ui, st: &State, b: R, y: i32) -> i32 {
    let t = ui.t;
    let bw = 230;
    ui.button(R::new(b.x, y, bw, 26), "поставить свой набор…", "plus", Tone::Plain, false, !st.sets_busy, Act::SCycle("set_add"));
    let note = if st.sets_note.is_empty() { crate::tf!("архив или папка → ~/.local/share/icons", "an archive or a folder → ~/.local/share/icons", "um arquivo ou uma pasta → ~/.local/share/icons") } else { st.sets_note.clone() };
    ui.text_in(PX, R::new(b.x + bw + 12, y, b.w - bw - 12, 26), &note, t.text_faint);
    y + 40
}

impl App {
    /// превью наборов — в нити; уже идёт — не второй раз
    pub fn sets_load(&mut self) {
        if self.st.sets_busy {
            return;
        }
        self.st.sets_busy = true;
        let (pix, pixel) = (self.st.set.pix(&self.st.t), self.st.set.icon_pixel);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Sets(Box::new(build(pix, pixel))));
        });
    }

    /// вид значков сменился: превью заново, но старые видны, пока новые не готовы
    pub fn sets_redraw(&mut self) {
        if self.st.sets.is_some() {
            self.sets_load();
        }
    }

    pub fn sets_free(&mut self) {
        self.st.sets = None;
        self.st.sets_ask = None;
        self.st.sets_note.clear();
    }

    /// свой набор: окно выбора yami-files (настройки на это время закрыты — они слой поверх
    /// окон), потом установка в нити и снова «значки»
    pub fn sets_add(&mut self) {
        self.close_modal();
        let tx = self.tx.clone();
        let from = yami_px::paths::xdg_dir("DOWNLOAD").filter(|d| d.is_dir()).unwrap_or_else(crate::config::home);
        let title = crate::i18n::tr("набор значков или курсоров").to_string();
        std::thread::spawn(move || {
            let pats = ["tar.gz", "tgz", "tar.xz", "txz", "tar.bz2", "tar.zst", "tar", "zip", "7z"].map(|e| format!("*.{e}")).join(";");
            let filter = format!("Archives|{pats}|application/x-compressed-tar;application/x-xz-compressed-tar;application/x-bzip-compressed-tar;application/x-zstd-compressed-tar;application/x-tar;application/zip;application/x-7z-compressed");
            let got = crate::proc::files_pick("open", &from, &["--title", &title, "--filter", &filter]);
            let res = got.map(|p| install(Path::new(&p)));
            let _ = tx.send(Msg::SetAdded(res));
        });
    }

    pub fn sets_added(&mut self, res: Option<Result<Vec<String>, String>>) {
        self.st.sets_note = match res {
            None => String::new(),
            Some(Ok(n)) => crate::tf!("поставлено: {}", "installed: {}", "instalado: {}", n.join(", ")),
            Some(Err(e)) => e,
        };
        self.st.sets = None;
        self.st.sets_busy = false;
        self.open_settings_tab("icons");
    }

    /// убрать свой набор (подтверждено на карточке): папка в корзину, выбранный сменяется, GTK и Qt — следом
    pub fn sets_del(&mut self, name: &str) {
        self.st.sets_ask = None;
        self.st.sets_note = match remove(&mut self.st.set, name) {
            Ok((icons, cursor)) => {
                if icons || cursor {
                    self.settings_changed();
                    self.save_now();
                    std::thread::spawn(move || {
                        let mut a: Vec<&std::ffi::OsStr> = vec![];
                        if icons {
                            a.push("--icons".as_ref());
                        }
                        if cursor {
                            a.push("--cursor".as_ref());
                        }
                        crate::proc::recolor_run(&a);
                    });
                }
                let orphans = heirs(name);
                if orphans.is_empty() {
                    crate::tf!("в корзине: {}", "in the trash: {}", "na lixeira: {}", name)
                } else {
                    crate::tf!("в корзине: {}; без него хуже будет {}", "in the trash: {}; {} relied on it", "na lixeira: {}; {} dependia dele", name, orphans.join(", "))
                }
            }
            Err(e) => e,
        };
        self.st.sets = None;
        self.sets_load();
        self.dirty(&SKind::Modal);
    }

    /// набор значков выбран: шелл сразу, GTK и Qt — recolor --icons
    pub fn icons_apply(&mut self) {
        self.settings_changed();
        let j = self.st.set.to_json();
        let _ = crate::config::write_atomic(&crate::config::settings_path(), &j);
        self.set_saved = j;
        std::thread::spawn(|| {
            crate::proc::recolor_run(&["--icons".as_ref()]);
        });
    }
}

// ── yami icons / yami cursor ────────────────────────────────────────────────

/// yami icons [ИМЯ|auto|add ПУТЬ|remove ИМЯ] и yami cursor [ИМЯ|yami|system|size N|add ПУТЬ|remove ИМЯ]
pub fn cli(y: &crate::cmd::Sty, cursor: bool, args: &[&str]) -> i32 {
    let mut s = crate::config::Settings::load();
    let all = installed();
    let save = |s: &crate::config::Settings, flag: &str| -> i32 {
        if crate::config::write_atomic(&crate::config::settings_path(), &s.to_json()).is_err() {
            return 1;
        }
        crate::proc::recolor_run(&[flag.as_ref()]);
        0
    };
    match args {
        [] => {
            if cursor {
                y.section(&crate::tf!("курсоры", "cursors", "cursores"));
                let cur = if s.cursor.is_empty() { "yami" } else { s.cursor.as_str() };
                let row = |name: &str, note: &str| println!("   {} {}  {}", if name == cur { y.acc("●") } else { " ".into() }, y.bold(&format!("{name:<24}")), y.dim(note));
                row("yami", &crate::tf!("пиксельный, в цвет палитры", "pixel, in the palette", "pixel, na paleta"));
                for f in all.iter().filter(|f| f.cursors) {
                    row(&f.name, &f.dir.display().to_string());
                }
                row("system", &crate::tf!("не трогать", "leave alone", "não mexer"));
                println!("\n   {}\n", y.dim(&crate::tf!("сменить: yami cursor ИМЯ  ·  размер: yami cursor size 32  ·  свой: yami cursor add АРХИВ  ·  убрать: yami cursor remove ИМЯ", "switch: yami cursor NAME  ·  size: yami cursor size 32  ·  your own: yami cursor add ARCHIVE  ·  remove: yami cursor remove NAME", "trocar: yami cursor NOME  ·  tamanho: yami cursor size 32  ·  o seu: yami cursor add ARQUIVO  ·  remover: yami cursor remove NOME")));
            } else {
                y.section(&crate::tf!("наборы значков", "icon sets", "conjuntos de ícones"));
                let row = |name: &str, shown: &str, note: &str| println!("   {} {}  {}", if name == s.icon_theme { y.acc("●") } else { " ".into() }, y.bold(&format!("{shown:<24}")), y.dim(note));
                row("", "auto", &crate::tf!("как в системе: {}", "as the system: {}", "como no sistema: {}", crate::icons::system_theme()));
                for f in all.iter().filter(|f| f.icons) {
                    row(&f.name, &f.name, &f.dir.display().to_string());
                }
                println!("\n   {}\n", y.dim(&crate::tf!("сменить: yami icons ИМЯ  ·  как в системе: yami icons auto  ·  свой: yami icons add АРХИВ  ·  убрать: yami icons remove ИМЯ", "switch: yami icons NAME  ·  as the system: yami icons auto  ·  your own: yami icons add ARCHIVE  ·  remove: yami icons remove NAME", "trocar: yami icons NOME  ·  como no sistema: yami icons auto  ·  o seu: yami icons add ARQUIVO  ·  remover: yami icons remove NOME")));
            }
            0
        }
        ["add", path @ ..] if !path.is_empty() => match install(Path::new(&path.join(" "))) {
            Ok(n) => {
                println!(" {} {}", y.ok("✓"), crate::tf!("поставлено: {}", "installed: {}", "instalado: {}", n.join(", ")));
                0
            }
            Err(e) => {
                eprintln!(" {} {e}", y.bad("✕"));
                1
            }
        },
        ["remove" | "rm", name @ ..] if !name.is_empty() => {
            let name = name.join(" ");
            match remove(&mut s, &name) {
                Ok((icons, cur)) => {
                    println!(" {} {}", y.ok("✓"), crate::tf!("в корзине: {}", "in the trash: {}", "na lixeira: {}", name));
                    let mut code = 0;
                    if icons {
                        code |= save(&s, "--icons");
                    }
                    if cur {
                        code |= save(&s, "--cursor");
                    }
                    code
                }
                Err(e) => {
                    eprintln!(" {} {e}", y.bad("✕"));
                    1
                }
            }
        }
        ["size", n] if cursor => match n.parse::<i32>() {
            Ok(v) if (16..=96).contains(&v) => {
                s.cursor_size = v;
                save(&s, "--cursor")
            }
            _ => {
                eprintln!(" {} yami cursor size 16…96", y.bad("✕"));
                2
            }
        },
        [name] => {
            let name = *name;
            let ok = if cursor { matches!(name, "yami" | "system") || all.iter().any(|f| f.cursors && f.name == name) } else { name == "auto" || all.iter().any(|f| f.icons && f.name == name) };
            if !ok {
                eprintln!(" {} {}", y.bad("✕"), crate::tf!("нет такого набора: {} (список — без аргумента)", "no such set: {} (run without arguments for the list)", "conjunto inexistente: {} (sem argumentos mostra a lista)", name));
                return 1;
            }
            if cursor {
                s.cursor = name.into();
                save(&s, "--cursor")
            } else {
                s.icon_theme = if name == "auto" { String::new() } else { name.into() };
                save(&s, "--icons")
            }
        }
        _ => {
            eprintln!(" {} yami {} [{}]", y.bad("✕"), if cursor { "cursor" } else { "icons" }, if cursor { "NAME | yami | system | size N | add PATH | remove NAME" } else { "NAME | auto | add PATH | remove NAME" });
            2
        }
    }
}
