// Файлы для рабочего стола: копия и перенос без перезаписи, списки путей для буфера и перетаскивания,
// вид файла (globs2) и программы, которые его открывают (mimeapps.list). Всё, что пишет на диск, зовут из нити.
// Правила «сперва во временное имя, потом RENAME_NOREPLACE» — как в Hikari (wioletowa).

use std::collections::HashMap;
use std::ffi::CString;
use std::io::{Error, ErrorKind, Result};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use yami_px::icons::App as DApp;

/// имя с номером: «note.txt» → «note 2.txt»; у точечных и у папок номер — в конец
fn numbered(name: &str, n: usize) -> String {
    if n == 0 {
        return name.into();
    }
    match name.rfind('.').filter(|i| *i > 0 && *i + 1 < name.len()) {
        // «архив.tar.gz» не рвётся посередине
        Some(i) => {
            let i = if name[..i].ends_with(".tar") { i - 4 } else { i };
            format!("{} {}{}", &name[..i], n + 1, &name[i..])
        }
        None => format!("{name} {}", n + 1),
    }
}

/// переименовать, не затирая: занятое имя — AlreadyExists. Проверка и перенос — одним вызовом ядра
pub fn rename_new(src: &Path, dst: &Path) -> Result<()> {
    let c = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(|_| Error::from(ErrorKind::InvalidInput));
    let (a, b) = (c(src)?, c(dst)?);
    // SAFETY: обе строки живы и кончаются нулём, путь — от текущей папки
    let r = unsafe { libc::syscall(libc::SYS_renameat2, libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_NOREPLACE) };
    if r == 0 {
        return Ok(());
    }
    let e = Error::last_os_error();
    // старая сетевая или fuse-система не знает флага: проверка отдельно от переноса
    if !matches!(e.raw_os_error(), Some(libc::EINVAL | libc::ENOSYS)) {
        return Err(e);
    }
    if dst.symlink_metadata().is_ok() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(src, dst)
}

/// сделать `make` под первым свободным именем в папке
pub fn with_free_name(dir: &Path, name: &str, make: impl Fn(&Path) -> Result<()>) -> Result<PathBuf> {
    for n in 0..10_000 {
        let p = dir.join(numbered(name, n));
        match make(&p) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            r => return r.map(|_| p),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

fn copy_rec(src: &Path, dst: &Path) -> Result<()> {
    let m = src.symlink_metadata()?;
    if m.is_symlink() {
        return std::os::unix::fs::symlink(std::fs::read_link(src)?, dst);
    }
    if m.is_dir() {
        std::fs::create_dir(dst)?;
        for e in std::fs::read_dir(src)? {
            let e = e?;
            copy_rec(&e.path(), &dst.join(e.file_name()))?;
        }
        return std::fs::set_permissions(dst, m.permissions());
    }
    // чтение именованного канала или устройства ждало бы вечно
    if !m.is_file() {
        return Err(Error::new(ErrorKind::Unsupported, "not a regular file"));
    }
    std::fs::copy(src, dst).map(|_| ())
}

fn remove(p: &Path) -> Result<()> {
    if p.symlink_metadata()?.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) }
}

/// скопировать в папку: сперва под скрытым именем рядом, потом — на место. Недокопированное не видно
pub fn copy_into(src: &Path, dir: &Path) -> Result<PathBuf> {
    static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let name = src.file_name().ok_or(ErrorKind::InvalidInput)?.to_string_lossy().into_owned();
    inside(src, dir)?;
    let tmp = dir.join(format!(".yami-copy-{}-{}", std::process::id(), SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let r = copy_rec(src, &tmp).and_then(|_| with_free_name(dir, &name, |p| rename_new(&tmp, p)));
    if r.is_err() {
        let _ = remove(&tmp);
    }
    r
}

/// перенести в папку; на другой диск — копией, а исходник убрать, только когда копия цела
pub fn move_into(src: &Path, dir: &Path) -> Result<PathBuf> {
    if src.parent().and_then(|p| p.canonicalize().ok()) == dir.canonicalize().ok() {
        return Ok(src.into());
    }
    inside(src, dir)?;
    let name = src.file_name().ok_or(ErrorKind::InvalidInput)?.to_string_lossy().into_owned();
    match with_free_name(dir, &name, |p| rename_new(src, p)) {
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
            let p = copy_into(src, dir)?;
            remove(src)?;
            Ok(p)
        }
        r => r,
    }
}

/// папку нельзя положить в саму себя
fn inside(src: &Path, dir: &Path) -> Result<()> {
    let link = src.symlink_metadata()?.is_symlink();
    if !link && dir.canonicalize()?.starts_with(src.canonicalize()?) {
        return Err(Error::new(ErrorKind::InvalidInput, "folder into itself"));
    }
    Ok(())
}

/// вернуть из корзины туда, где лежало, вместе с её записью .trashinfo
pub fn untrash(now: &Path, was: &Path) -> Result<()> {
    rename_new(now, was)?;
    if let (Some(files), Some(name)) = (now.parent().filter(|p| p.ends_with("files")), now.file_name()) {
        let mut info = name.to_os_string();
        info.push(".trashinfo");
        let _ = std::fs::remove_file(files.with_file_name("info").join(info));
    }
    Ok(())
}

/// пути из text/uri-list, x-special/gnome-copied-files и просто текста; true — вырезано
pub fn parse_paths(data: &str) -> (Vec<PathBuf>, bool) {
    let mut cut = false;
    let mut out = vec![];
    for (i, l) in data.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).enumerate() {
        if i == 0 && matches!(l, "copy" | "cut") {
            cut = l == "cut";
        } else if l.starts_with('/') {
            out.push(PathBuf::from(l));
        } else {
            out.extend(yami_px::icons::uri_path(l));
        }
    }
    (out, cut)
}

pub fn uri_list(paths: &[PathBuf]) -> String {
    paths.iter().map(|p| yami_px::icons::file_uri(p) + "\r\n").collect()
}

/// размер словами: 1023 Б, 1.5 КБ
pub fn human(b: u64) -> String {
    let units = [crate::i18n::tr("Б"), crate::i18n::tr("КБ"), crate::i18n::tr("МБ"), crate::i18n::tr("ГБ"), crate::i18n::tr("ТБ")];
    let (mut v, mut i) = (b as f64, 0);
    while v >= 1024.0 && i + 1 < units.len() {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 || v >= 100.0 { format!("{v:.0} {}", units[i]) } else { format!("{v:.1} {}", units[i]) }
}

/// вид файла по имени: самое длинное подходящее расширение из globs2 всех папок данных
pub fn mime_of(path: &Path, dir: bool) -> String {
    static GLOBS: OnceLock<HashMap<String, (u32, String)>> = OnceLock::new();
    if dir {
        return "inode/directory".into();
    }
    let globs = GLOBS.get_or_init(|| {
        let mut m = HashMap::new();
        for d in data_roots() {
            add_globs(&mut m, &std::fs::read_to_string(d.join("mime/globs2")).unwrap_or_default());
        }
        m
    });
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    // с первой точки: «архив.tar.gz» — это tar.gz, а не gz
    name.match_indices('.').find_map(|(i, _)| globs.get(&name[i + 1..])).map_or_else(|| "application/octet-stream".into(), |m| m.1.clone())
}

/// строки «вес:вид:*.расширение»; тяжелее — главнее
fn add_globs(m: &mut HashMap<String, (u32, String)>, text: &str) {
    for l in text.lines().filter(|l| !l.starts_with('#')) {
        let mut p = l.splitn(4, ':');
        let (Some(w), Some(mime), Some(ext)) = (p.next().and_then(|w| w.parse().ok()), p.next(), p.next().and_then(|g| g.strip_prefix("*."))) else { continue };
        let old = m.get(&ext.to_lowercase()).map_or(0, |o| o.0);
        if w > old && !ext.contains(['*', '?', '[']) {
            m.insert(ext.to_lowercase(), (w, mime.into()));
        }
    }
}

fn data_roots() -> Vec<PathBuf> {
    std::iter::once(crate::config::data_dir()).chain(yami_px::paths::data_dirs()).collect()
}

/// программы для вида файла: сперва выбранная по умолчанию, потом добавленные, потом те, что сами его называют
pub fn apps_for<'a>(apps: &'a [DApp], mime: &str) -> Vec<&'a DApp> {
    let conf = yami_px::paths::config_dir().join("mimeapps.list");
    let lists: Vec<String> = std::iter::once(conf).chain(data_roots().into_iter().map(|d| d.join("applications/mimeapps.list"))).filter_map(|p| std::fs::read_to_string(p).ok()).collect();
    let ids = assoc(&lists, mime);
    let own = |a: &DApp| a.mime.iter().any(|m| m == mime);
    // любой текст открывает и тот, кто умеет просто text/plain
    let text = |a: &DApp| mime.starts_with("text/") && a.mime.iter().any(|m| m == "text/plain");
    let mut out: Vec<&DApp> = ids.iter().filter_map(|id| apps.iter().find(|a| a.id == *id)).collect();
    for a in apps.iter().filter(|a| own(a)).chain(apps.iter().filter(|a| text(a))) {
        if !out.iter().any(|o| o.id == a.id) {
            out.push(a);
        }
    }
    out
}

fn assoc(lists: &[String], mime: &str) -> Vec<String> {
    let inis: Vec<_> = lists.iter().map(|t| yami_px::icons::parse_ini(t)).collect();
    let get = |group: &str| inis.iter().flat_map(move |i| i.iter().filter(move |(g, _)| g == group)).filter_map(|(_, m)| m.get(mime)).flat_map(|v| v.split(';')).map(|s| s.trim().trim_end_matches(".desktop").to_string()).filter(|s| !s.is_empty()).collect::<Vec<_>>();
    let mut out: Vec<String> = vec![];
    for id in get("Default Applications").into_iter().chain(get("Added Associations")) {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_go_before_the_extension() {
        let go = |n| numbered(n, 1);
        assert_eq!([go("a.txt"), go("b.tar.gz"), go(".bashrc"), go("Папка"), go("x.")], ["a 2.txt", "b 2.tar.gz", ".bashrc 2", "Папка 2", "x. 2"]); // i18n-ok
    }

    #[test]
    fn copies_and_moves_never_overwrite() {
        let d = yami_px::paths::private_tmp("yami-fileops").unwrap();
        let (a, b) = (d.join("a"), d.join("b"));
        std::fs::create_dir_all(a.join("sub/deep")).unwrap();
        std::fs::create_dir(&b).unwrap();
        std::fs::write(a.join("f.txt"), "new").unwrap();
        std::fs::write(b.join("f.txt"), "old").unwrap();
        std::os::unix::fs::symlink("/nowhere", a.join("sub/link")).unwrap();
        assert_eq!(copy_into(&a.join("f.txt"), &b).unwrap(), b.join("f 2.txt"));
        assert_eq!(move_into(&a.join("f.txt"), &b).unwrap(), b.join("f 3.txt"));
        assert_eq!(std::fs::read_to_string(b.join("f.txt")).unwrap(), "old");
        assert!(!a.join("f.txt").exists());
        copy_into(&a.join("sub"), &b).unwrap();
        assert!(b.join("sub/deep").is_dir() && b.join("sub/link").symlink_metadata().unwrap().is_symlink());
        // папка в саму себя — отказ, и временного мусора не остаётся
        assert!(copy_into(&a, &a.join("sub")).is_err() && move_into(&a, &a.join("sub/deep")).is_err());
        assert!(!std::fs::read_dir(a.join("sub")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with(".yami")));
        // перенос туда же — ничего не меняет
        assert_eq!(move_into(&b.join("f.txt"), &b).unwrap(), b.join("f.txt"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn clipboard_formats_parse() {
        let (p, cut) = parse_paths("cut\nfile:///home/u/a%20b.txt\nfile:///tmp/c");
        assert!(cut && p == [PathBuf::from("/home/u/a b.txt"), PathBuf::from("/tmp/c")]);
        let (p, cut) = parse_paths("# comment\r\nfile:///tmp/x\r\n/tmp/y\r\nhttps://a.b/c\r\n");
        assert!(!cut && p == [PathBuf::from("/tmp/x"), PathBuf::from("/tmp/y")]);
        assert_eq!(parse_paths(&uri_list(&p)).0, p);
    }

    #[test]
    fn default_app_comes_first() {
        let lists = ["[Added Associations]\ntext/plain=b.desktop;c.desktop;\n[Default Applications]\ntext/plain=c.desktop\n".to_string()];
        assert_eq!(assoc(&lists, "text/plain"), ["c", "b"]);
        let mut m = HashMap::new();
        add_globs(&mut m, "50:application/gzip:*.gz\n50:application/x-tar:*.tar.gz\n80:text/x-readme:readme*\n");
        assert_eq!(m.len(), 2);
    }
}
