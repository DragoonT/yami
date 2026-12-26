// Свои файлы шрифтов: один файл или архив с ними уходит в ~/.local/share/fonts/yami-own, где его видят
// и шелл, и остальные программы. Файл проверяет fc-scan отдельным процессом: битый или не шрифт в папку
// не попадёт. Убранный шрифт едет в корзину. Здесь же загрузка Monocraft (шрифт Minecraft) кнопкой.

use crate::app::{App, Msg};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// что открывает и FreeType, и fontconfig
const EXT: &[&str] = &["ttf", "otf", "ttc", "otc", "otb", "pcf", "bdf"];
const ARCH: &[&str] = &["zip", "7z", "tar", "tar.gz", "tgz", "tar.xz", "txz", "tar.zst", "tar.bz2"];
const MAX_FILE: u64 = 64 << 20;
const MAX_FILES: usize = 400;

/// та же сборка и та же сумма, что у install.sh: проверка в тесте ниже
const MONOCRAFT_URL: &str = "https://github.com/IdreesInc/Monocraft/releases/download/v4.2.1/Monocraft-nerd-fonts-patched.ttc";
const MONOCRAFT_SHA: &str = "67f88ff9e7c6560f6cf60fb062fd353a72f62dc2654462950c65b63ed53d9754";
pub const MONOCRAFT_MB: u32 = 31;

type Added = Result<Vec<String>, String>;

pub fn dir() -> PathBuf {
    yami_px::paths::data_dir().join("fonts/yami-own")
}

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// семейства и первое начертание файла; пусто — это не шрифт
fn scan(file: &Path) -> Option<(Vec<String>, String)> {
    let out = Command::new("fc-scan").args(["-f", "%{family[0]}\x1f%{style[0]}\n"]).arg(file).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    let txt = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut fams: Vec<String> = vec![];
    let mut style = String::new();
    for l in txt.lines() {
        let (f, s) = l.split_once('\x1f').unwrap_or((l, ""));
        let f = f.trim();
        if f.is_empty() || fams.iter().any(|x| x == f) {
            continue;
        }
        if fams.is_empty() {
            style = s.trim().to_string();
        }
        fams.push(f.to_string());
    }
    (!fams.is_empty()).then_some((fams, style))
}

/// файлы шрифтов в папке, вглубь до шести уровней; ссылки не берём
fn walk(d: &Path, deep: usize, out: &mut Vec<PathBuf>) {
    let mut v: Vec<_> = std::fs::read_dir(d).into_iter().flatten().flatten().collect();
    v.sort_by_key(|e| e.file_name());
    for e in v {
        let Ok(t) = e.file_type() else { continue };
        let hidden = e.file_name().to_string_lossy().starts_with(['.', '_']);
        if t.is_dir() && deep > 0 && !hidden {
            walk(&e.path(), deep - 1, out);
        } else if t.is_file() && !hidden && EXT.contains(&ext(&e.path()).as_str()) && out.len() < MAX_FILES {
            out.push(e.path());
        }
    }
}

/// имя файла по имени шрифта: «Regular.ttf» из двух архивов не затрут друг друга
fn file_name(family: &str, style: &str, ext: &str) -> String {
    let clean = |s: &str| s.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).take(48).collect::<String>();
    let s = clean(style);
    format!("{}{}{s}.{ext}", clean(family), if s.is_empty() { "" } else { "-" })
}

/// файл, папка или архив → семейства, которые теперь есть
fn install(src: &Path, to: &Path) -> Added {
    let meta = std::fs::metadata(src).map_err(|e| format!("{}: {e}", src.display()))?;
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    let work = to.join(format!(".add-{}-{}", std::process::id(), crate::clock::unix_now()));
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(&work).map_err(|e| e.to_string())?;
    }
    let res = (|| {
        let mut files = vec![];
        if meta.is_dir() {
            walk(src, 6, &mut files);
        } else if EXT.contains(&ext(src).as_str()) {
            files.push(src.to_path_buf());
        } else {
            crate::iconsets::unpack(src, &work)?;
            walk(&work, 6, &mut files);
        }
        let mut fams = BTreeSet::new();
        for f in files {
            if std::fs::metadata(&f).is_ok_and(|m| m.len() == 0 || m.len() > MAX_FILE) {
                continue;
            }
            // имя, которое не переживёт настройки, поставить можно, а выбрать нельзя
            let Some((names, style)) = scan(&f).filter(|(n, _)| n.iter().any(|x| crate::dialfont::good_name(x))) else { continue };
            // сперва рядом, потом на место: fontconfig не увидит полфайла
            let name = file_name(&names[0], &style, &ext(&f));
            let part = work.join(format!(".part-{name}"));
            std::fs::copy(&f, &part).map_err(|e| e.to_string())?;
            let _ = std::fs::set_permissions(&part, std::os::unix::fs::PermissionsExt::from_mode(0o644));
            std::fs::rename(&part, to.join(&name)).map_err(|e| e.to_string())?;
            fams.extend(names.into_iter().filter(|x| crate::dialfont::good_name(x)));
        }
        if fams.is_empty() {
            return Err(crate::tf!("здесь нет шрифта, который открывается (ttf, otf, ttc, pcf, bdf)", "no usable font in there (ttf, otf, ttc, pcf, bdf)", "nenhuma fonte utilizável aqui (ttf, otf, ttc, pcf, bdf)"));
        }
        Ok(fams.into_iter().collect())
    })();
    let _ = std::fs::remove_dir_all(&work);
    res
}

/// файлы семейства из своей папки — в корзину
fn remove(from: &Path, family: &str) -> Result<(), String> {
    let mut files = vec![];
    walk(from, 2, &mut files);
    let mut n = 0;
    for f in files.into_iter().filter(|f| scan(f).is_some_and(|(names, _)| names.iter().any(|x| x == family))) {
        yami_px::trash::put(&f).map_err(|e| match e {
            yami_px::trash::PutErr::NoTrash => crate::tf!("на этом диске нет корзины: {}", "no trash on this disk: {}", "sem lixeira neste disco: {}", f.display()),
            yami_px::trash::PutErr::Io(e) => e.to_string(),
        })?;
        n += 1;
    }
    if n == 0 {
        return Err(crate::tf!("файла этого шрифта в своей папке нет: {}", "no file of this font in your folder: {}", "não há arquivo desta fonte na sua pasta: {}", family));
    }
    Ok(())
}

/// шрифты сменились: кеш fontconfig и всё, что запомнил шелл
fn refresh(d: &Path) {
    let _ = Command::new("fc-cache").arg("-f").arg(d).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    yami_px::font::forget();
    crate::fonttab::forget();
}

/// Monocraft туда же, куда его кладёт установщик: его обновление найдёт файл и второй раз не скачает
fn monocraft() -> Added {
    let to = yami_px::paths::data_dir().join("fonts/yami");
    let part = yami_px::paths::private_tmp("monocraft").map_err(|e| e.to_string())?;
    let res = (|| {
        let f = part.join("m.ttc");
        let mut c = Command::new("curl");
        c.args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--retry", "2", "--connect-timeout", "15", "--max-time", "600", "--max-filesize", "67108864", "-o"]).arg(&f).arg(MONOCRAFT_URL);
        let ok = crate::proc::owned(&mut c).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
        if !ok {
            return Err(crate::tf!("Monocraft не скачался: проверь сеть", "Monocraft did not download: check the network", "o Monocraft não baixou: verifique a rede"));
        }
        let data = yami_px::paths::read_capped(&f, MAX_FILE).unwrap_or_default();
        if crate::recolor_tpl::sha256(&data) != MONOCRAFT_SHA {
            return Err(crate::tf!("Monocraft: контрольная сумма не сошлась, файл выброшен", "Monocraft: the checksum does not match, the file was discarded", "Monocraft: a soma não confere, o arquivo foi descartado"));
        }
        std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
        yami_px::paths::write_atomic_bytes(&to.join("Monocraft-nerd-fonts-patched.ttc"), &data).map_err(|e| e.to_string())?;
        // пометка установщика «Monocraft не нужен» убрала бы его при обновлении
        let _ = std::fs::remove_file(crate::config::state_dir().join("no-monocraft"));
        Ok(vec!["Monocraft".to_string()])
    })();
    let _ = std::fs::remove_dir_all(&part);
    if res.is_ok() {
        refresh(&to);
    }
    res
}

impl App {
    /// выбрать файл. Настройки на это время закрыты (они слой поверх окон), потом откроются там же;
    /// target — кому шрифт достанется сразу, None — только поставить
    pub fn font_add(&mut self, target: Option<u32>) {
        if !crate::proc::have("yami-files") {
            self.st.font_note = crate::tf!("окно выбора — это yami-files; без него положи файл в {}", "the file picker is yami-files; without it put the file into {}", "o seletor é o yami-files; sem ele, coloque o arquivo em {}", "~/.local/share/fonts");
            return;
        }
        self.close_modal();
        let tx = self.tx.clone();
        let from = yami_px::paths::xdg_dir("DOWNLOAD").filter(|d| d.is_dir()).unwrap_or_else(crate::config::home);
        let title = crate::i18n::tr("файл шрифта или архив").to_string();
        std::thread::spawn(move || {
            // регистр в именах бывает любой: у старых шрифтов .TTF
            let pats = EXT.iter().chain(ARCH).flat_map(|e| [format!("*.{e}"), format!("*.{}", e.to_uppercase())]).collect::<Vec<_>>().join(";");
            let filter = format!("Fonts|{pats}|font/ttf;font/otf;font/collection");
            let got = crate::proc::files_pick("open", &from, &["--title", &title, "--filter", &filter]);
            let res = got.map(|p| install(Path::new(&p), &dir()));
            if matches!(res, Some(Ok(_))) {
                refresh(&dir());
            }
            let _ = tx.send(Msg::FontAdded(target, res, true));
        });
    }

    pub fn font_get(&mut self) {
        let Some(target) = self.st.dial_pick.as_ref().map(|p| p.target).filter(|_| !self.st.font_busy) else { return };
        self.st.font_busy = true;
        self.st.font_note.clear();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::FontAdded(Some(target), Some(monocraft()), false));
        });
    }

    /// шрифт поставлен (или нет, или передумали); reopen — настройки закрывались на время выбора
    pub fn font_added(&mut self, target: Option<u32>, res: Option<Added>, reopen: bool) {
        if !reopen {
            self.st.font_busy = false;
        }
        self.st.dials.borrow_mut().clear();
        if reopen {
            match target {
                Some(id) if !crate::dialfont::special(id) => {
                    self.st.sel_widget = id;
                    self.open_settings_tab("widgets");
                }
                _ => self.open_settings_tab("fonts"),
            }
        }
        // пока качалось, могли открыть список для другого места или закрыть совсем
        let same = reopen || self.st.dial_pick.as_ref().map(|p| p.target) == target;
        if let Some(t) = target.filter(|_| same) {
            self.dial_pick(t);
            if let Some(Ok(v)) = &res {
                self.dial_set(v[0].clone());
            }
        }
        self.st.font_note = match res {
            None => String::new(),
            Some(Ok(v)) => crate::tf!("поставлено: {}", "installed: {}", "instalado: {}", v.join(", ")),
            Some(Err(e)) => e,
        };
        if !same {
            let n = self.st.font_note.clone();
            self.toast_note("шрифт", &n);
        }
        self.dirty(&crate::app::SKind::Modal);
    }

    /// убрать свой шрифт (подтверждено на карточке): где он стоял, вернётся обычный
    pub fn font_del(&mut self, family: &str) {
        self.st.font_ask.clear();
        let (tx, family) = (self.tx.clone(), family.to_string());
        std::thread::spawn(move || {
            let res = remove(&dir(), &family);
            refresh(&dir());
            let _ = tx.send(Msg::FontGone(family, res));
        });
    }

    pub fn font_gone(&mut self, family: &str, res: Result<(), String>) {
        self.st.dials.borrow_mut().clear();
        if res.is_ok() && crate::dialfont::leave(&mut self.st.set, family) {
            self.settings_changed();
            self.apply_fonts();
        }
        if let Some(t) = self.st.dial_pick.as_ref().map(|p| p.target) {
            self.dial_pick(t);
        }
        self.st.font_note = match res {
            Ok(()) => crate::tf!("в корзине: {}", "in the trash: {}", "na lixeira: {}", family),
            Err(e) => e,
        };
        self.dirty(&crate::app::SKind::Modal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TINY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/px/fonts/Tiny5.ttf");

    #[test]
    fn a_font_is_installed_under_its_own_name_and_rubbish_is_not() {
        let root = std::env::temp_dir().join(format!("yami-own-font-{}", std::process::id()));
        let (src, to) = (root.join("src/deep"), root.join("own"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::copy(TINY, src.join("REGULAR.TTF")).unwrap();
        std::fs::write(src.join("fake.ttf"), "not a font").unwrap();
        std::os::unix::fs::symlink("/etc/passwd", src.join("link.ttf")).unwrap();
        if crate::proc::have("fc-scan") {
            assert_eq!(install(&root.join("src"), &to).unwrap(), ["Tiny5"]);
            let names: Vec<String> = std::fs::read_dir(&to).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            assert_eq!(names.len(), 1, "{names:?}");
            assert!(names[0].starts_with("Tiny5") && names[0].ends_with(".ttf"), "{names:?}");
            assert!(install(&src.join("fake.ttf"), &to).is_err());
            assert!(remove(&to, "Другой").is_err()); // i18n-ok
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn file_names_are_plain() {
        assert_eq!(file_name("My Font", "Bold Italic", "ttf"), "My-Font-Bold-Italic.ttf");
        assert_eq!(file_name("../../x", "", "otf"), "------x.otf");
    }

    #[test]
    fn monocraft_is_the_build_the_installer_uses() {
        let sh = include_str!("../../install.sh");
        assert!(sh.contains(MONOCRAFT_URL) && sh.contains(MONOCRAFT_SHA));
    }
}
