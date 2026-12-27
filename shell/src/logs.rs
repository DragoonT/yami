// Общий журнал: сводит по времени файлы ~/.local/state/yami/log/*.log (шелл, службы, модули —
// yami_px::log), выводы установки и обновления и системный журнал (композитор, порталы, звук,
// экран входа, падения). Им пользуются `yami log`, страница «журнал» (logtab.rs) и `yami report`.
// i18n: inline pairs

use crate::cmd::Sty;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use yami_px::log::{self, Level};

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// мс с 1970-го
    pub at: i64,
    pub lvl: Level,
    /// откуда: shell, agents, files… niri, portal, update
    pub src: String,
    pub target: String,
    pub pid: u32,
    pub text: String,
}

impl Row {
    /// строка для терминала, буфера и архива. «[модуль]: » — по нему report::scrub прячет секреты
    pub fn line(&self) -> String {
        let at = log::stamp(self.at);
        let text = self.text.replace('\n', "\n    ");
        format!("{} {} {:<5} {} [{}]: {text}", &at[..10], &at[11..23], self.lvl.key(), self.src, self.target)
    }
}

/// не больше строк за раз: страница и `yami report` смотрят на последнее
pub const KEEP: usize = 8000;
/// строк из системного журнала
const JOURNAL: &str = "1500";

/// чьи строки брать из системного журнала: имя процесса (ядро хранит 15 букв) → источник
const COMMS: &[(&str, &str)] = &[
    ("niri", "niri"),
    ("Hyprland", "hyprland"),
    ("sway", "sway"),
    ("xwayland-satell", "xwayland"),
    ("xdg-desktop-por", "portal"),
    ("pipewire", "pipewire"),
    ("wireplumber", "pipewire"),
    ("greetd", "greet"),
    ("yami-greet", "greet"),
    ("yami-shell", "shell"),
    ("yami-agents", "agents"),
    ("yami-files", "files"),
    ("yami-view", "view"),
    ("yami-play", "play"),
    ("yami-shot", "shot"),
    ("yami-connect", "connect"),
];

/// файлы своих журналов: (источник, путь), старый .1 — раньше нового
fn files() -> Vec<(String, PathBuf)> {
    let mut v: Vec<(String, bool, PathBuf)> = std::fs::read_dir(log::dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_str()?.to_string();
            let old = n.ends_with(".1");
            let src = n.strip_suffix(".1").unwrap_or(&n).strip_suffix(".log")?.to_string();
            Some((src, !old, e.path()))
        })
        .collect();
    v.sort();
    v.into_iter().map(|(s, _, p)| (s, p)).collect()
}

/// выводы установщика и обновления: времени в строках нет, у всех — время файла
fn installs() -> [(&'static str, PathBuf); 2] {
    let d = yami_px::paths::cache_dir();
    [("install", d.join("install.log")), ("update", d.join("update.log"))]
}

fn mtime_ms(p: &std::path::Path) -> i64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64)
}

/// хвост файла, с начала строки. Не больше 2 МБ: свой журнал меньше, а чужой мог разрастись
fn tail(p: &std::path::Path) -> Option<String> {
    const MAX: u64 = 2 << 20;
    let mut f = yami_px::paths::open_regular(p, u64::MAX)?;
    let len = f.metadata().ok()?.len();
    let cut = len > MAX;
    if cut {
        f.seek(SeekFrom::Start(len - MAX)).ok()?;
    }
    let mut b = vec![];
    f.take(MAX).read_to_end(&mut b).ok()?;
    let s = String::from_utf8_lossy(&b).into_owned();
    Some(if cut { s.split_once('\n').map(|x| x.1.to_string()).unwrap_or_default() } else { s })
}

/// отпечаток журналов: сменился — есть что перечитать (системный журнал ради этого не трогаем)
pub fn mark() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for (_, p) in files().into_iter().chain(installs().map(|(s, p)| (s.to_string(), p))) {
        std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0).hash(&mut h);
        mtime_ms(&p).hash(&mut h);
    }
    h.finish()
}

fn clean(s: &str) -> String {
    crate::upinstall::strip_ansi(s).chars().filter(|c| *c == '\n' || !c.is_control()).collect()
}

/// всё вместе, по времени. `journal` — с системным журналом (это ещё один процесс, ~0,1 с)
pub fn read(journal: bool) -> Vec<Row> {
    let mut rows = vec![];
    for (src, p) in files() {
        let Some(t) = tail(&p) else { continue };
        rows.extend(log::parse(&t, mtime_ms(&p)).into_iter().map(|e| Row { at: e.at, lvl: e.lvl, src: src.clone(), target: e.target, pid: e.pid, text: clean(&e.text) }));
    }
    for (src, p) in installs() {
        let Some(t) = tail(&p) else { continue };
        let at = mtime_ms(&p);
        rows.extend(t.lines().map(clean).filter(|l| !l.trim().is_empty()).map(|l| Row { at, lvl: log::guess(&l), src: src.into(), target: String::new(), pid: 0, text: l.trim_end().into() }));
    }
    if journal {
        // свои строки шелл пишет и в файл, и в stderr: из системного журнала берём то, чего в файле нет
        let own: HashSet<(String, String)> = rows.iter().map(|r| (r.src.clone(), bare(&r.text).to_string())).collect();
        // чужие отладочные строки (niri пишет две на каждое чтение конфига) — только в подробном журнале
        let all = log::debug_on();
        rows.extend(from_journal().into_iter().filter(|r| (all || r.lvl > Level::Debug) && !own.contains(&(r.src.clone(), bare(&r.text).to_string()))));
    }
    // устойчиво: строки с одним временем (установка, чужой вывод) остаются по порядку
    rows.sort_by_key(|r| r.at);
    if rows.len() > KEEP {
        rows.drain(..rows.len() - KEEP);
    }
    rows
}

/// первая строка без «yami-shell: »
fn bare(t: &str) -> &str {
    let l = t.lines().next().unwrap_or("");
    l.strip_prefix("yami-").and_then(|l| l.split_once(": ")).map_or(l, |x| x.1)
}

fn from_journal() -> Vec<Row> {
    let mut c = Command::new("journalctl");
    c.args(["-q", "-b", "--no-pager", "-o", "json", "-n", JOURNAL, "--output-fields=MESSAGE,PRIORITY,_COMM,_PID,COREDUMP_COMM,COREDUMP_SIGNAL_NAME"]);
    c.args(COMMS.iter().map(|(n, _)| format!("_COMM={n}")));
    c.arg("+").args(COMMS.iter().map(|(n, _)| format!("COREDUMP_COMM={n}")));
    // нет systemd или прав — просто без этих строк
    let Ok(o) = c.stdin(Stdio::null()).stderr(Stdio::null()).output() else { return vec![] };
    String::from_utf8_lossy(&o.stdout).lines().filter_map(journal_row).collect()
}

fn journal_row(l: &str) -> Option<Row> {
    let v: serde_json::Value = serde_json::from_str(l).ok()?;
    let s = |k: &str| v[k].as_str().unwrap_or("");
    let at = s("__REALTIME_TIMESTAMP").parse::<i64>().ok()? / 1000;
    let src_of = |c: &str| COMMS.iter().find(|x| x.0 == c).map(|x| x.1.to_string());
    let pid = s("_PID").parse().unwrap_or(0);
    if let Some(src) = src_of(s("COREDUMP_COMM")) {
        return Some(Row { at, lvl: Level::Error, src, target: "crash".into(), pid, text: format!("{} crashed: {}", s("COREDUMP_COMM"), s("COREDUMP_SIGNAL_NAME")) });
    }
    // не-UTF-8 и управляющие байты systemd отдаёт массивом чисел
    let msg = match &v["MESSAGE"] {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(a) => String::from_utf8_lossy(&a.iter().filter_map(|b| b.as_u64().map(|b| b as u8)).collect::<Vec<_>>()).into_owned(),
        _ => return None,
    };
    let msg = clean(&msg);
    let (lvl, target, text) = foreign(s("PRIORITY").parse().unwrap_or(6), msg.trim());
    (!text.is_empty()).then(|| Row { at, lvl, src: src_of(s("_COMM")).unwrap_or_default(), target, pid, text })
}

/// niri и другие программы на Rust пишут «время УРОВЕНЬ модуль: текст» одним приоритетом
fn foreign(prio: u8, msg: &str) -> (Level, String, String) {
    let mut w = msg.splitn(2, ' ');
    let rest = match w.next() {
        Some(t) if t.len() > 18 && t.as_bytes()[4] == b'-' && t.contains('T') => w.next().unwrap_or("").trim_start(),
        _ => msg,
    };
    let lvl = [("ERROR", Level::Error), ("WARN", Level::Warn), ("INFO", Level::Info), ("DEBUG", Level::Debug), ("TRACE", Level::Debug)];
    if let Some((l, r)) = lvl.iter().find_map(|(n, l)| Some((*l, rest.strip_prefix(n)?.strip_prefix(' ')?.trim_start()))) {
        // необязательная часть конфига (outputs.kdl) чаще всего и не нужна, а пишется это при каждом его чтении
        let l = if r.contains("optional include not found") { Level::Debug } else { l };
        return match r.split_once(": ") {
            Some((t, x)) if !t.contains(' ') => (l, t.into(), x.into()),
            _ => (l, String::new(), r.into()),
        };
    }
    let l = match prio {
        0..=3 => Level::Error,
        4 => Level::Warn,
        7 => Level::Debug,
        _ => log::guess(msg),
    };
    (l, String::new(), msg.into())
}

/// стереть свои журналы. Файлы открыты программами на дозапись, поэтому обрезаются, а не удаляются
pub fn clear() {
    for (_, p) in files() {
        if p.extension().is_some_and(|e| e == "1") {
            let _ = std::fs::remove_file(p);
        } else if let Ok(f) = std::fs::OpenOptions::new().write(true).open(p) {
            let _ = f.set_len(0);
        }
    }
}

/// строки текстом, без секретов: в буфер обмена и в архив для issue
pub fn text(rows: &[&Row]) -> String {
    let raw = rows.iter().map(|r| r.line() + "\n").collect::<String>();
    let home = yami_px::paths::home().to_string_lossy().to_string();
    let user = yami_px::paths::passwd_name(unsafe { libc::getuid() }).unwrap_or_default();
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default().trim().to_string();
    crate::report::scrub(&raw, &home, &user, &host, true)
}

/// `yami log`
pub fn run(y: &Sty, a: &[&str]) -> i32 {
    let (mut follow, mut n, mut src, mut min) = (false, 100usize, None::<String>, Level::Debug);
    let mut it = a.iter();
    while let Some(x) = it.next() {
        match *x {
            "-f" | "--follow" => follow = true,
            "-n" | "--source" | "--level" => {
                let v = it.next().copied().unwrap_or("");
                let ok = match *x {
                    "-n" => v.parse().map(|v| n = v).is_ok(),
                    "--source" => {
                        src = Some(v.to_string());
                        !v.is_empty()
                    }
                    _ => Level::ALL.iter().find(|l| l.key() == v).map(|l| min = *l).is_some(),
                };
                if !ok {
                    return usage(y);
                }
            }
            "path" => {
                println!("{}", log::dir().display());
                return 0;
            }
            "clear" => {
                clear();
                println!(" {} {}", y.ok("✓"), crate::tf!("журнал пуст", "the log is empty", "o registro está vazio"));
                return 0;
            }
            "debug" => {
                match it.next().copied() {
                    Some("on") => log::set_debug(true),
                    Some("off") => log::set_debug(false),
                    None => {}
                    _ => return usage(y),
                }
                println!("{}", if log::debug_on() { "on" } else { "off" });
                return 0;
            }
            _ => return usage(y),
        }
    }
    let fits = |r: &Row| r.lvl >= min && src.as_ref().is_none_or(|s| *s == r.src);
    // где кончается уже показанное: сначала запомнить, потом читать — строка между ними не потеряется
    let mut seen: HashMap<PathBuf, u64> = files().into_iter().map(|(_, p)| (p.clone(), std::fs::metadata(&p).map_or(0, |m| m.len()))).collect();
    let rows: Vec<Row> = read(true).into_iter().filter(|r| fits(r)).collect();
    let out = std::io::stdout();
    let show = |r: &Row| writeln!(out.lock(), "{}", paint(y, r)).is_ok();
    for r in &rows[rows.len().saturating_sub(n)..] {
        // `yami log | head`: читатель ушёл — и мы тоже
        if !show(r) {
            return 0;
        }
    }
    if !follow {
        return 0;
    }
    loop {
        std::thread::sleep(std::time::Duration::from_millis(400));
        let mut new = vec![];
        for (s, p) in files() {
            if p.extension().is_some_and(|e| e == "1") {
                continue;
            }
            let len = std::fs::metadata(&p).map_or(0, |m| m.len());
            let from = seen.insert(p.clone(), len).unwrap_or(0);
            // файл начат заново — с начала
            let from = if len < from { 0 } else { from };
            if len == from {
                continue;
            }
            let Some(mut f) = yami_px::paths::open_regular(&p, u64::MAX) else { continue };
            let mut b = vec![];
            if f.seek(SeekFrom::Start(from)).is_ok() && f.take(len - from).read_to_end(&mut b).is_ok() {
                new.extend(log::parse(&String::from_utf8_lossy(&b), log::now_ms()).into_iter().map(|e| Row { at: e.at, lvl: e.lvl, src: s.clone(), target: e.target, pid: e.pid, text: clean(&e.text) }));
            }
        }
        new.sort_by_key(|r| r.at);
        if !new.iter().filter(|r| fits(r)).all(&show) {
            return 0;
        }
    }
}

fn paint(y: &Sty, r: &Row) -> String {
    let l = r.line();
    match r.lvl {
        Level::Error => y.bad(&l),
        Level::Warn => y.warn(&l),
        Level::Info => l,
        Level::Debug => y.dim(&l),
    }
}

fn usage(y: &Sty) -> i32 {
    eprintln!("yami log [-f] [-n N] [--source shell|agents|files|niri|…] [--level error|warn|info|debug]\nyami log debug [on|off] | clear | path");
    eprintln!(" {}", y.dim(&crate::tf!("то же в окне: настройки → обновления → журнал", "the same in a window: settings → updates → log", "o mesmo em uma janela: configurações → atualizações → registro")));
    2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foreign_lines_keep_their_level_and_module() {
        let f = |s| foreign(6, s);
        assert_eq!(f("2026-12-27T10:00:00.123456Z  WARN niri::backend: no frame"), (Level::Warn, "niri::backend".into(), "no frame".into()));
        assert_eq!(f("2026-12-27T10:00:00.123456Z ERROR it is all bad"), (Level::Error, String::new(), "it is all bad".into()));
        assert_eq!(f("plain words").0, Level::Info);
        assert_eq!(foreign(3, "plain words").0, Level::Error);
        assert_eq!(foreign(6, "ё").2, "ё"); // i18n-ok
    }

    #[test]
    fn journal_rows_and_crashes() {
        let r = journal_row(r#"{"__REALTIME_TIMESTAMP":"1798381443123456","_COMM":"xdg-desktop-por","_PID":"7","PRIORITY":"4","MESSAGE":[104,105,27]}"#).unwrap();
        assert_eq!((r.at, r.src.as_str(), r.lvl, r.text.as_str()), (1_798_381_443_123, "portal", Level::Warn, "hi"));
        let r = journal_row(r#"{"__REALTIME_TIMESTAMP":"1","COREDUMP_COMM":"niri","COREDUMP_SIGNAL_NAME":"SIGSEGV","_COMM":"systemd-coredum","MESSAGE":"x"}"#).unwrap();
        assert_eq!((r.src.as_str(), r.target.as_str(), r.lvl), ("niri", "crash", Level::Error));
    }

    #[test]
    fn secrets_do_not_leave() {
        let r = Row { at: 0, lvl: Level::Warn, src: "shell".into(), target: "net".into(), pid: 1, text: "password=hunter2".into() };
        let t = crate::report::scrub(&r.line(), "/home/ann", "ann", "box", true);
        assert!(!t.contains("hunter2") && t.contains("shell [net]"), "{t}");
        assert_eq!(bare("yami-shell: one\ntwo"), "one");
    }
}
