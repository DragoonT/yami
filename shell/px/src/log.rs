// Общий журнал yami: шелл, службы и модули пишут каждый в свой файл ~/.local/state/yami/log/ИМЯ.log,
// страница «журнал» и `yami log` сводят их по времени.
//
//   2026-12-27T17:24:03.123+03:00 W 4242 [ipc] текст
//       вторая строка того же сообщения — с отступом
//   строка без метки — чужой вывод (библиотеки, запущенные программы): время у неё от строки выше
//
// Пока `init` не звали (команды в терминале, тесты) всё идёт в stderr как есть. Что писать нельзя:
// набранный текст, буфер обмена, уведомления, заголовки окон, пароли и имена сетей — журнал
// прикладывают к issue. Имена программ и ключи настроек можно, значения и аргументы — нет.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    pub const ALL: [Level; 4] = [Level::Debug, Level::Info, Level::Warn, Level::Error];
    pub fn mark(self) -> char {
        match self {
            Level::Debug => 'D',
            Level::Info => 'I',
            Level::Warn => 'W',
            Level::Error => 'E',
        }
    }
    pub fn from_mark(c: &str) -> Option<Level> {
        Self::ALL.into_iter().find(|l| c.len() == 1 && c.starts_with(l.mark()))
    }
    pub fn key(self) -> &'static str {
        match self {
            Level::Debug => "debug",
            Level::Info => "info",
            Level::Warn => "warn",
            Level::Error => "error",
        }
    }
}

/// файл дорос до этого — уходит в ИМЯ.log.1 (прежний .1 пропадает): журнал не больше 2 МБ на программу
const MAX: u64 = 1_000_000;
/// одно и то же подряд пишется не чаще раза за столько секунд
const REPEAT_SECS: u64 = 10;
/// больше строк за десять секунд — буря: лишнее только считаем
const STORM: u32 = 400;

struct Sink {
    path: PathBuf,
    file: File,
    /// stderr никто не видел: чужой вывод тоже забираем в файл
    takes_stderr: bool,
    last: (Level, String, String),
    last_at: u64,
    repeats: u32,
    /// начало десятисекундного окна, строк в нём, выброшено
    window: (u64, u32, u32),
}

static SINK: OnceLock<Mutex<Sink>> = OnceLock::new();
/// для обработчика сигналов: туда можно только write(2)
static CRASH_FD: AtomicI32 = AtomicI32::new(-1);
static DEBUG: AtomicBool = AtomicBool::new(false);
static DEBUG_SEEN: AtomicU64 = AtomicU64::new(0);

pub fn dir() -> PathBuf {
    crate::paths::state_dir().join("log")
}

/// подробный журнал: файл-метка, общая для шелла, служб и модулей
fn debug_flag() -> PathBuf {
    dir().join("debug")
}

pub fn set_debug(on: bool) {
    let f = debug_flag();
    if on {
        make_dir(&dir());
        let _ = OpenOptions::new().create(true).write(true).truncate(false).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(f);
    } else {
        let _ = std::fs::remove_file(f);
    }
    DEBUG.store(on, Ordering::Relaxed);
}

/// включён ли подробный журнал; метку перечитываем не чаще раза в пять секунд
pub fn debug_on() -> bool {
    let now = crate::time::unix_now();
    if now.saturating_sub(DEBUG_SEEN.load(Ordering::Relaxed)) >= 5 {
        DEBUG_SEEN.store(now, Ordering::Relaxed);
        DEBUG.store(debug_flag().exists(), Ordering::Relaxed);
    }
    DEBUG.load(Ordering::Relaxed)
}

fn make_dir(d: &Path) {
    let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(d);
}

/// открыть журнал программы на дозапись; растущий не по дням — сперва в .1
pub fn open(name: &str) -> Option<File> {
    let d = dir();
    make_dir(&d);
    let p = d.join(format!("{name}.log"));
    let f = open_append(&p)?;
    if f.metadata().is_ok_and(|m| m.len() > MAX) {
        return rotate(&p, &f).or(Some(f));
    }
    Some(f)
}

fn open_append(p: &Path) -> Option<File> {
    let f = OpenOptions::new().create(true).append(true).mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC).open(p).ok()?;
    f.metadata().ok()?.is_file().then_some(f)
}

/// переполнился: переименовать и открыть новый. Второй процесс с тем же журналом (два окна файлов)
/// видит, что имя уже у другого файла, и просто переходит в него
fn rotate(p: &Path, f: &File) -> Option<File> {
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return None;
    }
    let ours = f.metadata().ok()?;
    if std::fs::symlink_metadata(p).is_ok_and(|m| m.ino() == ours.ino() && m.dev() == ours.dev()) {
        let _ = std::fs::rename(p, p.with_extension("log.1"));
    }
    let new = open_append(p);
    unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_UN) };
    new
}

/// stderr идёт в никуда или уже в журнал (достался от шелла или от себя же до перезапуска)
fn stderr_unseen() -> bool {
    std::fs::read_link("/proc/self/fd/2").map_or(true, |p| p == Path::new("/dev/null") || p.starts_with(dir()))
}

/// завести журнал программы (долгоживущей: шелл, служба, окно модуля). Паника и падение по сигналу
/// с этого места тоже попадают в него
pub fn init(name: &str) {
    if SINK.get().is_some() {
        return;
    }
    let Some(file) = open(name) else { return };
    let takes_stderr = stderr_unseen();
    if takes_stderr {
        unsafe { libc::dup2(file.as_raw_fd(), 2) };
    }
    CRASH_FD.store(file.as_raw_fd(), Ordering::Relaxed);
    let sink = Sink { path: dir().join(format!("{name}.log")), file, takes_stderr, last: (Level::Debug, String::new(), String::new()), last_at: 0, repeats: 0, window: (0, 0, 0) };
    if SINK.set(Mutex::new(sink)).is_err() {
        return;
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        let msg = i.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| i.payload().downcast_ref::<String>().cloned()).unwrap_or_else(|| "?".into());
        let at = i.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let th = std::thread::current();
        let trace = std::backtrace::Backtrace::force_capture().to_string();
        write_file(Level::Error, "panic", &format!("{msg}\nat {at}, thread {}{}", th.name().unwrap_or("?"), own_frames(&trace)));
        // stderr не наш файл: обычное сообщение о панике остаётся там, где его ждут
        if !takes_stderr {
            before(i);
        }
    }));
    crash_marks();
}

/// из следа — только свои функции: остальное — внутренности std
fn own_frames(trace: &str) -> String {
    let mut out = String::new();
    for l in trace.lines().map(str::trim) {
        let name = l.split_once(": ").map_or(l, |x| x.1);
        if name.starts_with("yami") && !name.contains("::log::") {
            out.push('\n');
            out.push_str(name);
        }
    }
    out
}

extern "C" fn on_crash(sig: libc::c_int) {
    let line: &[u8] = match sig {
        libc::SIGSEGV => b"!! crashed: SIGSEGV\n",
        libc::SIGBUS => b"!! crashed: SIGBUS\n",
        libc::SIGILL => b"!! crashed: SIGILL\n",
        libc::SIGFPE => b"!! crashed: SIGFPE\n",
        _ => b"!! crashed: SIGABRT\n",
    };
    // SAFETY: только async-signal-safe вызовы; прежний обработчик вернулся на место, и сигнал,
    // повторившись, дойдёт до него (сообщение std о переполнении стека, дамп памяти)
    unsafe {
        libc::write(CRASH_FD.load(Ordering::Relaxed), line.as_ptr().cast(), line.len());
        for (i, s) in FATAL.iter().enumerate() {
            if *s == sig {
                libc::sigaction(sig, (&raw const OLD[i]).cast(), std::ptr::null_mut());
            }
        }
    }
}

const FATAL: [libc::c_int; 5] = [libc::SIGSEGV, libc::SIGBUS, libc::SIGILL, libc::SIGFPE, libc::SIGABRT];
static mut OLD: [std::mem::MaybeUninit<libc::sigaction>; 5] = [const { std::mem::MaybeUninit::zeroed() }; 5];

fn crash_marks() {
    // SAFETY: зовётся один раз (SINK.set прошёл), OLD заполнен до того, как обработчик может сработать
    unsafe {
        for (i, s) in FATAL.iter().enumerate() {
            libc::sigaction(*s, std::ptr::null(), (&raw mut OLD[i]).cast());
            let mut a: libc::sigaction = std::mem::zeroed();
            a.sa_sigaction = on_crash as *const () as usize;
            a.sa_flags = libc::SA_ONSTACK;
            libc::sigemptyset(&mut a.sa_mask);
            libc::sigaction(*s, &a, std::ptr::null_mut());
        }
    }
}

/// дни от 1970-01-01 по григорианскому календарю
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

/// метка времени: местная, со смещением — читается глазами и однозначно переводится обратно
pub fn stamp(ms: i64) -> String {
    let t = crate::time::local_tm(ms.div_euclid(1000));
    let local = days(t.year as i64, t.mon as i64, t.day as i64) * 86400 + (t.hour * 3600 + t.min * 60 + t.sec) as i64;
    let off = (local - ms.div_euclid(1000)) / 60;
    let sign = if off < 0 { '-' } else { '+' };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}{sign}{:02}:{:02}", t.year, t.mon, t.day, t.hour, t.min, t.sec, ms.rem_euclid(1000), off.abs() / 60, off.abs() % 60)
}

/// метка → миллисекунды с 1970-го
pub fn unstamp(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 29 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' || b[19] != b'.' || b[26] != b':' {
        return None;
    }
    let n = |a: usize, z: usize| -> Option<i64> { s.get(a..z)?.bytes().try_fold(0i64, |n, c| c.is_ascii_digit().then(|| n * 10 + (c - b'0') as i64)) };
    let off = (n(24, 26)? * 60 + n(27, 29)?) * if b[23] == b'-' { -1 } else { 1 };
    Some(((days(n(0, 4)?, n(5, 7)?, n(8, 10)?) * 1440 + n(11, 13)? * 60 + n(14, 16)? - off) * 60 + n(17, 19)?) * 1000 + n(20, 23)?)
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn line(lvl: Level, target: &str, text: &str) -> String {
    let mut s = format!("{} {} {} [{target}] ", stamp(now_ms()), lvl.mark(), std::process::id());
    let mut rows = text.trim_end().lines();
    s.push_str(rows.next().unwrap_or(""));
    for r in rows {
        s.push_str("\n    ");
        s.push_str(r);
    }
    s.push('\n');
    s
}

/// та же строка ещё n раз подряд
fn again(text: &str, n: u32) -> String {
    let first = text.lines().next().unwrap_or("");
    if n == 1 { first.to_string() } else { format!("{first} ×{n}") }
}

impl Sink {
    fn put(&mut self, s: &str) {
        if self.file.metadata().is_ok_and(|m| m.len() > MAX) {
            if let Some(f) = rotate(&self.path, &self.file) {
                if self.takes_stderr {
                    unsafe { libc::dup2(f.as_raw_fd(), 2) };
                }
                CRASH_FD.store(f.as_raw_fd(), Ordering::Relaxed);
                self.file = f;
            }
        }
        // одной записью: строки двух процессов в одном файле не перемешиваются (O_APPEND)
        let _ = self.file.write_all(s.as_bytes());
    }

    fn log(&mut self, lvl: Level, target: &str, text: &str) {
        let now = crate::time::unix_now();
        let same = self.last.0 == lvl && self.last.1 == target && self.last.2 == text;
        if same && now.saturating_sub(self.last_at) < REPEAT_SECS {
            self.repeats += 1;
            return;
        }
        if self.repeats > 0 {
            let l = line(self.last.0, &self.last.1, &again(&self.last.2, self.repeats));
            self.repeats = 0;
            self.put(&l);
        }
        if now.saturating_sub(self.window.0) >= 10 {
            let lost = self.window.2;
            self.window = (now, 0, 0);
            if lost > 0 {
                self.put(&line(Level::Warn, "log", &format!("too many lines, dropped: {lost}")));
            }
        }
        self.window.1 += 1;
        if self.window.1 > STORM && lvl < Level::Error {
            self.window.2 += 1;
            return;
        }
        self.last = (lvl, target.into(), text.into());
        self.last_at = now;
        self.put(&line(lvl, target, text));
    }
}

fn write_file(lvl: Level, target: &str, text: &str) -> bool {
    let Some(m) = SINK.get() else { return false };
    // паника внутри самой записи не должна запереть журнал насовсем, а паника во время записи — повиснуть
    let mut s = match m.try_lock() {
        Ok(s) => s,
        Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) if target == "panic" => {
            unsafe {
                let l = line(lvl, target, text);
                libc::write(CRASH_FD.load(Ordering::Relaxed), l.as_ptr().cast(), l.len());
            }
            return true;
        }
        Err(_) => match m.lock() {
            Ok(s) => s,
            Err(p) => p.into_inner(),
        },
    };
    s.log(lvl, target, text);
    !s.takes_stderr
}

/// строка в журнал. `module` — module_path!(): в журнал идёт последнее имя («yami_shell::ipc» → «ipc»)
pub fn say(lvl: Level, module: &str, text: std::fmt::Arguments) {
    if lvl == Level::Debug && !(SINK.get().is_some() && debug_on()) {
        return;
    }
    if SINK.get().is_none() {
        // команда в терминале: то же, что eprintln!; служебное там ни к чему
        if lvl >= Level::Warn {
            eprintln!("{text}");
        }
        return;
    }
    let target = module.rsplit("::").next().unwrap_or(module);
    let text = text.to_string();
    // «yami-agents: …» нужно в терминале, а в журнале источник и так известен
    let text = text.strip_prefix("yami-").and_then(|t| t.split_once(": ")).filter(|t| !t.0.contains(' ')).map_or(text.as_str(), |t| t.1);
    if write_file(lvl, target, text) && lvl >= Level::Warn {
        eprintln!("{text}");
    }
}

/// журнал заведён: программа работает фоном, а не командой в терминале
pub fn on() -> bool {
    SINK.get().is_some()
}

/// eprintln! для долгоживущей программы: в терминале как обычно, а фоном — строкой журнала
#[macro_export]
macro_rules! log_eprintln {
    () => { $crate::log::say($crate::log::Level::Warn, module_path!(), format_args!("")) };
    ($($a:tt)*) => { $crate::log::say($crate::log::Level::Warn, module_path!(), format_args!($($a)*)) };
}
#[macro_export]
macro_rules! log_error { ($($a:tt)*) => { $crate::log::say($crate::log::Level::Error, module_path!(), format_args!($($a)*)) } }
#[macro_export]
macro_rules! log_warn { ($($a:tt)*) => { $crate::log::say($crate::log::Level::Warn, module_path!(), format_args!($($a)*)) } }
#[macro_export]
macro_rules! log_info { ($($a:tt)*) => { $crate::log::say($crate::log::Level::Info, module_path!(), format_args!($($a)*)) } }
#[macro_export]
macro_rules! log_debug { ($($a:tt)*) => { $crate::log::say($crate::log::Level::Debug, module_path!(), format_args!($($a)*)) } }

/// одна запись журнала
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// мс с 1970-го
    pub at: i64,
    pub lvl: Level,
    pub pid: u32,
    pub target: String,
    pub text: String,
}

/// уровень строки без метки: её написали не мы, судим по словам
pub fn guess(text: &str) -> Level {
    let l = text.get(..text.len().min(300)).unwrap_or(text).to_lowercase();
    let word = |w: &str| l.match_indices(w).any(|(i, _)| !l[..i].ends_with(|c: char| c.is_alphanumeric()));
    // «0 errors», «no error» — это как раз хорошо
    let fine = ["0 error", "no error", "without error"].iter().any(|w| l.contains(w));
    if !fine && ["error", "fatal", "panic", "!! crashed", "segfault", "critical", "failed", "✕"].iter().any(|w| word(w)) {
        Level::Error
    } else if word("warn") || word("cannot") || word("could not") {
        Level::Warn
    } else {
        Level::Info
    }
}

/// разобрать журнал. `at` — время строк, перед которыми ни одной метки нет
pub fn parse(text: &str, at: i64) -> Vec<Entry> {
    let mut out: Vec<Entry> = vec![];
    let mut raw = false;
    for l in text.lines() {
        if let Some(e) = head(l) {
            out.push(e);
            raw = false;
        } else if let (Some(more), false, Some(last)) = (l.strip_prefix("    "), raw, out.last_mut()) {
            last.text.push('\n');
            last.text.push_str(more);
        } else if !l.trim().is_empty() {
            let (at, pid) = out.last().map_or((at, 0), |e| (e.at, e.pid));
            out.push(Entry { at, lvl: guess(l), pid, target: String::new(), text: l.trim_end().into() });
            raw = true;
        }
    }
    out
}

fn head(l: &str) -> Option<Entry> {
    let mut w = l.splitn(4, ' ');
    let at = unstamp(w.next()?)?;
    let lvl = Level::from_mark(w.next()?)?;
    let pid = w.next()?.parse().ok()?;
    let (target, text) = w.next()?.strip_prefix('[')?.split_once("] ").or_else(|| l.rsplit_once('[').and_then(|x| x.1.strip_suffix(']')).map(|t| (t, "")))?;
    Some(Entry { at, lvl, pid, target: target.into(), text: text.into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_goes_there_and_back() {
        for ms in [0, 1_798_381_443_123, 951_782_400_007, 1_709_164_799_999] {
            assert_eq!(unstamp(&stamp(ms)), Some(ms), "{}", stamp(ms));
        }
        assert_eq!(unstamp("2026-12-27T17:24:03.123+03:00"), Some(1_798_381_443_123));
        assert_eq!(unstamp("2026-12-27T10:54:03.123-03:30"), Some(1_798_381_443_123));
        assert_eq!(unstamp("2026-12-27 17:24"), None);
        assert_eq!(unstamp("2026-12-27T17:24:0ы.12+03:00"), None);
    }

    #[test]
    fn lines_parse_with_their_tails_and_foreign_ones() {
        let a = line(Level::Warn, "ipc", "first\nsecond\n");
        let t = format!("early noise\n{a}libpng error: bad file\n    indented foreign\n{}", line(Level::Info, "app", "start"));
        let e = parse(&t, 5);
        assert_eq!(e.len(), 5);
        assert_eq!((e[0].at, e[0].lvl), (5, Level::Info));
        assert_eq!((e[1].lvl, e[1].target.as_str(), e[1].text.as_str(), e[1].pid), (Level::Warn, "ipc", "first\nsecond", std::process::id()));
        assert_eq!((e[2].lvl, e[2].at), (Level::Error, e[1].at));
        assert_eq!(e[3].text, "    indented foreign");
        assert_eq!(e[4].text, "start");
    }

    #[test]
    fn repeats_collapse_and_the_file_turns_over() {
        let d = crate::paths::private_tmp("yami-log-test").unwrap();
        let path = d.join("x.log");
        let mut s = Sink { file: open_append(&path).unwrap(), path: path.clone(), takes_stderr: false, last: (Level::Debug, String::new(), String::new()), last_at: 0, repeats: 0, window: (0, 0, 0) };
        for _ in 0..50 {
            s.log(Level::Warn, "a", "same");
        }
        s.log(Level::Warn, "a", "other");
        let e = parse(&std::fs::read_to_string(&path).unwrap(), 0);
        assert_eq!(e.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(), ["same", "same ×49", "other"]);
        s.put(&"x".repeat(MAX as usize + 1));
        s.log(Level::Info, "a", "fresh");
        assert_eq!(parse(&std::fs::read_to_string(&path).unwrap(), 0).len(), 1);
        assert!(std::fs::metadata(d.join("x.log.1")).unwrap().len() > MAX);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn foreign_lines_are_judged_by_words() {
        assert_eq!(guess("curl: (6) Could not resolve host"), Level::Warn);
        assert_eq!(guess("build finished, 0 errors"), Level::Info);
        assert_eq!(guess("thread panicked"), Level::Error);
        assert_eq!(guess("terror"), Level::Info);
    }
}
