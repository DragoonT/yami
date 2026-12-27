// Резервные копии настроек (вкладка «копии»): снимок всего yami этой машины одной кнопкой и сам раз в
// день, список копий с датой и размером, вернуть любую (текущее перед этим тоже сохраняется —
// возврат отменяем), сохранить копию файлом куда угодно и вернуть из файла. Формат — полный файл
// `yami export` (bundle.rs), копии — в ~/.local/share/yami/backups (0700). Внутри: настройки шелла и
// файлов, свои клавиши, niri/user.kdl, скрипты бара и картинка обоев; ключи телефона и пароли — нет.

use crate::app::{App, Msg, SKind, State};
use crate::font::PX;
use crate::gfx::R;
use crate::settings::title;
use crate::ui::{Act, Tone, Ui};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// одна копия в списке
#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub path: PathBuf,
    /// manual, daily или import (копия перед импортом, её снимает сам импорт)
    pub kind: &'static str,
    pub label: String,
    pub at: i64,
    pub size: u64,
    pub yami: String,
}

pub fn dir() -> PathBuf {
    yami_px::paths::data_dir().join("yami/backups")
}

/// итог возврата для окна: файл со стороны вернулся без команд — сказать, без чего и как их вернуть
fn skipped(msg: String, skip: &[String]) -> String {
    if skip.is_empty() {
        return msg;
    }
    msg + &crate::tf!("; без команд из чужого файла ({}): yami import ФАЙЛ --yes", "; without the commands of a file from elsewhere ({}): yami import FILE --yes", "; sem os comandos de um arquivo de fora ({}): yami import ARQUIVO --yes", skip.join(", "))
}

fn ensure() -> Result<PathBuf, String> {
    let d = dir();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
    Ok(d)
}

/// подпись и версия из начала файла (обои внутри весят мегабайты: читается потоком)
fn head(p: &Path) -> (String, String) {
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct H {
        label: String,
        yami: String,
    }
    let h: H = std::fs::File::open(p).ok().and_then(|f| serde_json::from_reader(std::io::BufReader::new(f)).ok()).unwrap_or_default();
    (h.label, h.yami)
}

/// копии, новые первыми: свои (<время>-manual|daily.json) и снятые перед импортом
pub fn list() -> Vec<Entry> {
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir(dir()) {
        for p in rd.flatten().map(|e| e.path()) {
            let Some(n) = p.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".json")).map(String::from) else { continue };
            let Some((t, k)) = n.split_once('-') else { continue };
            let kind = match k {
                "manual" => "manual",
                "daily" => "daily",
                _ => continue,
            };
            let Ok(at) = t.parse::<i64>() else { continue };
            let (label, yami) = head(&p);
            v.push(Entry { size: p.metadata().map(|m| m.len()).unwrap_or(0), path: p, kind, label, at, yami });
        }
    }
    for p in crate::bundle::before_imports() {
        let at = p.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_prefix("before-import-")).and_then(|n| n.split(['-', '.']).next()).and_then(|t| t.parse::<i64>().ok()).unwrap_or(0);
        let (_, yami) = head(&p);
        v.push(Entry { size: p.metadata().map(|m| m.len()).unwrap_or(0), path: p, kind: "import", label: String::new(), at, yami });
    }
    v.sort_by_key(|e| std::cmp::Reverse(e.at));
    v
}

/// снять копию; daily — ещё и убрать лишние ежедневные (держать keep)
pub fn make(kind: &'static str, label: &str, keep: usize) -> Result<PathBuf, String> {
    let d = ensure()?;
    let now = crate::clock::unix_now() as i64;
    let mut p = d.join(format!("{now}-{kind}.json"));
    let mut n = now;
    while p.exists() {
        n += 1;
        p = d.join(format!("{n}-{kind}.json"));
    }
    crate::bundle::snapshot(&p, label, true)?;
    let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
    if kind == "daily" {
        let daily: Vec<Entry> = list().into_iter().filter(|e| e.kind == "daily").collect();
        for e in daily.iter().skip(keep.max(1)) {
            let _ = std::fs::remove_file(&e.path);
        }
    }
    Ok(p)
}

/// пора ли снять ежедневную: последней больше суток
pub fn daily_due() -> bool {
    let now = crate::clock::unix_now() as i64;
    !list().iter().any(|e| e.kind == "daily" && now - e.at < 86_400)
}

fn when(at: i64) -> String {
    let t = crate::clock::local_tm(at);
    format!("{:04}-{:02}-{:02} {:02}:{:02}", t.year, t.mon, t.day, t.hour, t.min)
}

fn human(n: u64) -> String {
    let f = n as f64;
    if f >= 1e6 {
        format!("{:.1} MB", f / 1e6)
    } else {
        format!("{:.0} KB", (f / 1e3).max(1.0))
    }
}

const KEEP: &[u32] = &[3, 7, 14, 30];

pub fn tab(ui: &mut Ui, st: &State, b: R) {
    let t = ui.t;
    let s = &st.set;
    let half = (b.w - 20) / 2;
    let x2 = b.x + half + 20;
    let mut y = title(ui, b.x, b.y, b.w, "сохранить сейчас");
    let lf = st.field_focus == Some("bak_label");
    ui.field(R::new(b.x, y, half, 28), &st.bak.label, "подпись: перед экспериментом", lf, false, Act::SField("bak_label"));
    ui.button(R::new(x2, y, half, 28), "сохранить копию", "save", Tone::Primary, false, !st.bak.busy, Act::BakSave);
    y += 40;
    ui.toggle(R::new(b.x, y, half, 40), "каждый день сама", "раз в сутки, пока шелл работает", s.backup_daily, Act::BakAuto);
    crate::settings::opt_btn(ui, R::new(x2, y + 7, half, 26), "хранить", &crate::tf!("{} ежедневных", "{} daily ones", "{} diárias", s.backup_keep), Act::BakKeep);
    y += 48;
    ui.button(R::new(b.x, y, half, 28), "вернуть из файла…", "folder", Tone::Ghost, false, !st.bak.busy && crate::proc::have("yami-files"), Act::BakImport);
    ui.button(R::new(x2, y, half, 28), "сохранить в файл…", "download", Tone::Ghost, false, !st.bak.busy && crate::proc::have("yami-files"), Act::BakExport(String::new()));
    y += 40;
    if !st.bak.note.is_empty() {
        ui.cv.text_in(ui.f, PX, R::new(b.x, y, b.w, 20), &st.bak.note, if st.bak.err { t.warn } else { t.ok });
        y += 26;
    }
    y = title(ui, b.x, y, b.w, "копии");
    if st.bak.list.is_empty() {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), "копий пока нет: «сохранить копию» снимет первую", t.text_faint);
        y += 28;
    }
    for e in st.bak.list.iter().take(40) {
        // две строки: когда и как снята; подпись, размер, версия yami
        let r = R::new(b.x, y, b.w, 46);
        ui.cv.plate(r, t.surface);
        let kind = match e.kind {
            "manual" => crate::i18n::tr("вручную"),
            "daily" => crate::i18n::tr("каждый день"),
            _ => crate::i18n::tr("перед импортом"),
        };
        let bw = 150;
        let tw = r.w - bw - 84;
        let dw = ui.cv.text_in(ui.f, PX, R::new(r.x + 10, r.y + 3, 150, 20), &when(e.at), t.text_hi);
        ui.text_in(PX, R::new(r.x + 22 + dw, r.y + 3, tw - dw - 12, 20), kind, t.text_dim);
        let mut info = vec![human(e.size)];
        if !e.label.is_empty() {
            info.insert(0, e.label.clone());
        }
        if !e.yami.is_empty() {
            info.push(format!("yami {}", e.yami));
        }
        ui.cv.text_in(ui.f, PX, R::new(r.x + 10, r.y + 23, tw, 20), &info.join(" · "), t.text_faint);
        let p = e.path.display().to_string();
        let by = r.y + (r.h - 28) / 2;
        if st.bak.sure.as_deref() == Some(p.as_str()) {
            ui.button(R::new(r.right() - bw - 60, by, bw, 28), "точно вернуть", "check", Tone::Danger, false, !st.bak.busy, Act::BakRestore(p.clone()));
        } else {
            ui.button(R::new(r.right() - bw - 60, by, bw, 28), "вернуть", "rotl", Tone::Plain, false, !st.bak.busy, Act::BakSure(p.clone()));
        }
        let del_sure = st.bak.sure_del.as_deref() == Some(p.as_str());
        ui.button(R::new(r.right() - 56, by + 3, 24, 22), "", "download", Tone::Ghost, false, !st.bak.busy && crate::proc::have("yami-files"), Act::BakExport(p.clone()));
        ui.button(R::new(r.right() - 28, by + 3, 24, 22), "", if del_sure { "check" } else { "trash" }, if del_sure { Tone::Danger } else { Tone::Ghost }, false, !st.bak.busy, Act::BakDelete(p));
        y += 50;
    }
    y += 6;
    // что лежит снаружи и как это убрать одним нажатием
    y = title(ui, b.x, y, b.w, "yami в чужих конфигах");
    if st.bak.outside.is_empty() {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), "ничего: yami пишет только в свои папки", t.text_faint);
        y += 28;
    } else {
        for (what, path, how) in &st.bak.outside {
            ui.text_in(PX, R::new(b.x, y, 116, 20), what, t.text_hi);
            let pw = ui.text_in(PX, R::new(b.x + 124, y, b.w - 124 - 190, 20), path, t.text_dim);
            let x = b.x + 124 + pw + 14;
            ui.text_in(PX, R::new(x, y, b.right() - x, 20), how, t.text_faint);
            y += 22;
        }
        y += 6;
        let sure = st.bak.sure.as_deref() == Some("outside");
        ui.button(R::new(b.x, y, 260, 28), if sure { "точно: вернуть их как были" } else { "отпустить чужие конфиги" }, if sure { "check" } else { "rotl" }, if sure { Tone::Danger } else { Tone::Plain }, false, !st.bak.busy, Act::BakOutside);
        ui.wrap(PX, R::new(b.x + 274, y - 5, b.w - 274, 40), "перед этим снимется копия; строка в конфиге композитора останется: в ней клавиши", t.text_faint, 2);
        y += 44;
    }
    ui.wrap(PX, R::new(b.x, y, b.w, 80), "внутри: настройки шелла и файлов, свои клавиши, niri user.kdl, скрипты бара, обои; ключи телефона и пароли — нет. Вернуть копию — значит заменить нынешние настройки; нынешние перед этим тоже сохраняются (перед импортом)", t.text_faint, 4);
}

/// состояние вкладки
#[derive(Default)]
pub struct Bak {
    pub list: Vec<Entry>,
    pub label: crate::ui::Field,
    pub busy: bool,
    pub note: String,
    pub err: bool,
    /// «вернуть» нажато один раз: путь, ждущий подтверждения
    pub sure: Option<String>,
    /// «удалить» нажато один раз: путь, ждущий подтверждения
    pub sure_del: Option<String>,
    /// следы yami вне своих папок (outside.rs): что, где, как
    pub outside: Vec<(String, String, String)>,
}

/// образец для `shot settings:backups`
pub fn mock(st: &mut State) {
    let now = 1_794_600_000;
    let e = |at: i64, kind: &'static str, label: &str, size: u64| Entry { path: PathBuf::from(format!("/tmp/{at}-{kind}.json")), kind, label: label.into(), at, size, yami: "3.1.0".into() };
    st.bak.list = vec![e(now, "manual", "before the new bar", 1_840_000), e(now - 3600 * 5, "daily", "", 1_830_000), e(now - 86_400 * 2, "import", "", 24_000), e(now - 86_400 * 3, "daily", "", 1_790_000)];
    st.bak.outside = [("niri", "~/.config/niri/config.kdl", "одна строка include, остальное твоё"), ("kitty", "~/.config/kitty", "строка include в kitty.conf")].map(|(a, b, c)| (a.into(), b.into(), crate::i18n::tr(c).to_string())).into();
    st.bak.sure = Some(format!("/tmp/{}-daily.json", now - 3600 * 5));
}

impl App {
    pub fn bak_open(&mut self) {
        self.st.bak.outside = crate::outside::traces(&self.st.set).into_iter().map(|t| (t.what, t.path, t.how)).collect();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Backups(list(), None));
        });
    }

    pub fn bak_got(&mut self, l: Vec<Entry>, r: Option<Result<String, String>>) {
        if r.is_some() {
            self.st.bak.outside = crate::outside::traces(&crate::config::Settings::load()).into_iter().map(|t| (t.what, t.path, t.how)).collect();
        }
        let b = &mut self.st.bak;
        b.list = l;
        if let Some(r) = r {
            b.busy = false;
            match r {
                Ok(n) if n.is_empty() => {}
                Ok(n) => {
                    b.note = n;
                    b.err = false;
                }
                Err(e) => {
                    b.note = e;
                    b.err = true;
                }
            }
        }
        self.dirty(&SKind::Modal);
    }

    /// дело в нити, по концу — новый список и итог словами
    fn bak_job(&mut self, job: impl FnOnce() -> Result<String, String> + Send + 'static) {
        if self.st.bak.busy {
            return;
        }
        self.st.bak.busy = true;
        self.st.bak.sure = None;
        self.st.bak.sure_del = None;
        self.save_now();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = job();
            let _ = tx.send(Msg::Backups(list(), Some(r)));
            yami_px::trim_heap();
        });
        self.dirty(&SKind::Modal);
    }

    pub fn bak_click(&mut self, a: Act) {
        match a {
            Act::BakSave => {
                let label = self.st.bak.label.text.trim().to_string();
                self.st.bak.label.clear();
                self.st.field_focus = None;
                let keep = self.st.set.backup_keep as usize;
                self.bak_job(move || make("manual", &label, keep).map(|_| crate::tf!("копия сохранена", "backup saved", "cópia salva")));
            }
            Act::BakOutside if self.st.bak.sure.as_deref() != Some("outside") => {
                self.st.bak.sure = Some("outside".into());
                self.dirty(&SKind::Modal);
            }
            Act::BakOutside => self.bak_job(|| crate::outside::off(false)),
            Act::BakAuto => {
                self.st.set.backup_daily = !self.st.set.backup_daily;
                self.settings_changed();
            }
            Act::BakKeep => {
                let cur = self.st.set.backup_keep;
                self.st.set.backup_keep = KEEP.iter().copied().find(|&k| k > cur).unwrap_or(KEEP[0]);
                self.settings_changed();
            }
            Act::BakSure(p) => {
                self.st.bak.sure = Some(p);
                self.st.bak.sure_del = None;
                self.dirty(&SKind::Modal);
            }
            Act::BakRestore(p) => {
                // возврат меняет настройки на диске: шелл перечитает их сам (файл настроек изменился)
                self.bak_job(move || crate::bundle::restore(Path::new(&p)).map(|(_, skip)| skipped(crate::tf!("копия возвращена: прежнее — в «перед импортом»", "backup restored: what was there is under «before import»", "cópia restaurada: o anterior está em «antes da importação»"), &skip)));
            }
            Act::BakDelete(p) => {
                if self.st.bak.busy {
                    return;
                }
                if self.st.bak.sure_del.as_deref() != Some(p.as_str()) {
                    self.st.bak.sure_del = Some(p);
                    self.st.bak.sure = None;
                    self.dirty(&SKind::Modal);
                    return;
                }
                self.st.bak.sure_del = None;
                let p = PathBuf::from(p);
                // только свои копии и копии перед импортом
                let ok = p.starts_with(dir()) || p.starts_with(crate::config::state_dir());
                if ok {
                    let _ = std::fs::remove_file(&p);
                }
                self.st.bak.sure = None;
                self.bak_open();
            }
            Act::BakExport(src) => {
                // куда сохранить — окно yami-files; пустой src — снять копию прямо туда
                self.bak_job(move || {
                    let name = format!("yami-{}.json", when(crate::clock::unix_now() as i64).replace([' ', ':'], "-"));
                    let o = std::process::Command::new("yami-files").args(["--pick", "save", "--name", &name, "--filter", "yami|*.json"]).output().map_err(|e| e.to_string())?;
                    let to = String::from_utf8_lossy(&o.stdout).trim().to_string();
                    if !o.status.success() || to.is_empty() {
                        return Ok(String::new());
                    }
                    let to = crate::icons::uri_path(&to).unwrap_or_else(|| PathBuf::from(&to));
                    if src.is_empty() {
                        crate::bundle::snapshot(&to, "", true)?;
                    } else {
                        std::fs::copy(&src, &to).map_err(|e| e.to_string())?;
                    }
                    Ok(crate::tf!("сохранено: {}", "saved: {}", "salvo: {}", yami_px::paths::pretty(&to)))
                });
            }
            Act::BakImport => {
                self.bak_job(move || {
                    let o = std::process::Command::new("yami-files").args(["--pick", "open", "--filter", "yami|*.json"]).output().map_err(|e| e.to_string())?;
                    let from = String::from_utf8_lossy(&o.stdout).trim().to_string();
                    if !o.status.success() || from.is_empty() {
                        return Ok(String::new());
                    }
                    let from = crate::icons::uri_path(&from).unwrap_or_else(|| PathBuf::from(&from));
                    crate::bundle::restore(&from).map(|(_, skip)| skipped(crate::tf!("вернул из {}: прежнее — в «перед импортом»", "restored from {}: what was there is under «before import»", "restaurado de {}: o anterior está em «antes da importação»", yami_px::paths::pretty(&from)), &skip))
                });
            }
            _ => {}
        }
    }

    /// раз в час: ежедневная копия, если включена и прошлой больше суток
    pub fn bak_tick(&mut self) {
        if !self.st.set.backup_daily || self.st.bak.busy {
            return;
        }
        let keep = self.st.set.backup_keep as usize;
        std::thread::spawn(move || {
            if daily_due() {
                let _ = make("daily", "", keep);
            }
            yami_px::trim_heap();
        });
    }
}

/// `yami backup [list | save [ПОДПИСЬ] | restore ФАЙЛ]`
pub fn cli(y: &crate::cmd::Sty, args: &[&str]) -> i32 {
    match args {
        [] | ["list"] => {
            y.section(&crate::tf!("резервные копии · {}", "backups · {}", "cópias · {}", yami_px::paths::pretty(&dir())));
            let l = list();
            if l.is_empty() {
                println!("   {}", y.dim(&crate::tf!("нет: yami backup save", "none: yami backup save", "nenhuma: yami backup save")));
            }
            for e in l {
                let kind = match e.kind {
                    "manual" => crate::i18n::tr("вручную"),
                    "daily" => crate::i18n::tr("каждый день"),
                    _ => crate::i18n::tr("перед импортом"),
                };
                println!("   {}  {:<14} {}  {}", when(e.at), kind, human(e.size), y.dim(&yami_px::paths::pretty(&e.path)));
            }
            0
        }
        ["save", rest @ ..] => match make("manual", &rest.join(" "), 7) {
            Ok(p) => {
                println!(" {} {}", y.ok("✓"), yami_px::paths::pretty(&p));
                0
            }
            Err(e) => {
                eprintln!(" {} {e}", y.bad("✕"));
                1
            }
        },
        ["restore", file] => match crate::bundle::restore(Path::new(file)) {
            Ok((before, skip)) => {
                println!(" {} {}", y.ok("✓"), crate::tf!("вернул; прежнее — {}", "restored; what was there: {}", "restaurado; o anterior: {}", yami_px::paths::pretty(&before)));
                if !skip.is_empty() {
                    println!("   {} {}", y.warn(&crate::tf!("файл не из своих копий — без команд:", "not one of your own backups, so without commands:", "não é uma cópia sua, então sem comandos:")), skip.join(", "));
                    println!("   {}", crate::tf!("прочитай файл и верни их: yami import {} --yes", "read the file, then bring them back: yami import {} --yes", "leia o arquivo e traga-os de volta: yami import {} --yes", file));
                }
                0
            }
            Err(e) => {
                eprintln!(" {} {e}", y.bad("✕"));
                1
            }
        },
        _ => {
            eprintln!(" {} yami backup [list | save [LABEL] | restore FILE]", y.bad("✕"));
            2
        }
    }
}
