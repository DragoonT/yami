// Клетка для чужих разборщиков (ffmpeg, bsdtar): файл мог прийти откуда угодно, а кодеки ошибаются. Программа
// читает, что ей дали, пишет только в свою папку, не ходит в сеть, не получает новых прав, не забивает диск и
// уступает остальным процессор и диск. Держит это Landlock ядра; без него (ядро до 5.13) остаётся прочее.

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::process::Command;

const CREATE: libc::c_long = 444;
const ADD_RULE: libc::c_long = 445;
const RESTRICT: libc::c_long = 446;

const WRITE_FILE: u64 = 1 << 1;
/// удалить папку и файл, создать папку и обычный файл
const PLAIN: u64 = 1 << 4 | 1 << 5 | 1 << 7 | 1 << 8;
/// устройства, сокеты, каналы, ссылки: не нужны никому
const ODD: u64 = 1 << 6 | 1 << 9 | 1 << 10 | 1 << 11 | 1 << 12;
/// символьная ссылка и жёсткая ссылка в соседнюю папку (ABI 2): бывают в архивах
const SYMLINK: u64 = 1 << 12;
const REFER: u64 = 1 << 13;
const TRUNCATE: u64 = 1 << 14;
/// открыть порт и подключиться (ABI 4)
const NET: u64 = 0b11;

#[repr(C)]
struct Attr {
    fs: u64,
    net: u64,
}

#[repr(C, packed)]
struct Beneath {
    allowed: u64,
    fd: i32,
}

/// набор правил: писать можно только в dir (None — никуда) и в /dev/null; links — и ссылки в ней создавать
fn rules(dir: Option<&Path>, links: bool) -> Option<OwnedFd> {
    // SAFETY: запрос версии: пустой указатель, нулевой размер, флаг 1
    let abi = unsafe { libc::syscall(CREATE, std::ptr::null::<Attr>(), 0usize, 1u32) };
    if abi < 1 {
        return None;
    }
    let trunc = if abi >= 3 { TRUNCATE } else { 0 };
    let more = if links { SYMLINK | if abi >= 2 { REFER } else { 0 } } else { 0 };
    let a = Attr { fs: WRITE_FILE | PLAIN | ODD | more | trunc, net: if abi >= 4 { NET } else { 0 } };
    let size = if abi >= 4 { std::mem::size_of::<Attr>() } else { 8 };
    // SAFETY: структура живёт до конца вызова, размер — её же
    let fd = unsafe { libc::syscall(CREATE, &a, size, 0u32) } as i32;
    if fd < 0 {
        return None;
    }
    // SAFETY: дескриптор только что получен и больше никому не принадлежит
    let set = unsafe { OwnedFd::from_raw_fd(fd) };
    let allow = |p: &Path, allowed: u64| {
        let Ok(f) = std::fs::File::open(p) else { return false };
        let b = Beneath { allowed, fd: f.as_raw_fd() };
        // SAFETY: правило и оба дескриптора живы до конца вызова
        unsafe { libc::syscall(ADD_RULE, set.as_raw_fd(), 1u32, &b, 0u32) == 0 }
    };
    allow(Path::new("/dev/null"), WRITE_FILE | trunc);
    if dir.is_some_and(|d| !allow(d, WRITE_FILE | PLAIN | more | trunc)) {
        return None;
    }
    Some(set)
}

/// запереть будущую программу; room — сколько байт ей можно записать в один файл
pub fn lock<'a>(cmd: &'a mut Command, dir: Option<&Path>, room: u64) -> &'a mut Command {
    cage(cmd, rules(dir, false), room)
}

/// то же для распаковки: в своей папке можно и ссылки. Наружу по ним всё равно не записать — ядро смотрит,
/// куда путь привёл, а не как он назван
pub fn lock_links<'a>(cmd: &'a mut Command, dir: &Path, room: u64) -> &'a mut Command {
    cage(cmd, rules(Some(dir), true), room)
}

fn cage(cmd: &mut Command, set: Option<OwnedFd>, room: u64) -> &mut Command {
    use std::os::unix::process::CommandExt;
    crate::proc::owned(cmd);
    // SAFETY: между fork и exec — только системные вызовы, память не выделяется
    unsafe {
        cmd.pre_exec(move || {
            libc::setpriority(libc::PRIO_PROCESS, 0, 10);
            // диск — когда он никому не нужен (класс idle)
            libc::syscall(libc::SYS_ioprio_set, 1, 0, 3 << 13);
            let cap = |v: u64| libc::rlimit { rlim_cur: v, rlim_max: v };
            libc::setrlimit(libc::RLIMIT_FSIZE, &cap(room));
            libc::setrlimit(libc::RLIMIT_CORE, &cap(0));
            libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
            if let Some(s) = &set {
                if libc::syscall(RESTRICT, s.as_raw_fd(), 0u32) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(dir: Option<&Path>, room: u64, script: &str, arg: &Path) -> bool {
        lock(Command::new("sh").args(["-c", script, "sh"]).arg(arg).stderr(std::process::Stdio::null()), dir, room).status().unwrap().success()
    }

    #[test]
    fn writes_only_where_told() {
        if rules(None, false).is_none() {
            return; // ядро без Landlock
        }
        let d = std::env::temp_dir().join(format!("yami-jail-{}", std::process::id()));
        let (own, other) = (d.join("own"), d.join("other"));
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        assert!(sh(Some(&own), 1 << 20, "echo x > \"$1/a\" && mv \"$1/a\" \"$1/b\" && rm \"$1/b\"", &own));
        assert!(!sh(Some(&own), 1 << 20, "echo x > \"$1/a\"", &other));
        assert!(!sh(None, 1 << 20, "echo x > \"$1/a\"", &own));
        assert!(!sh(Some(&own), 1 << 20, "ln -s / \"$1/l\"", &own));
        assert!(sh(None, 1 << 20, "echo x > /dev/null", &own));
        // распаковка ссылки создаёт, но сквозь них наружу не пишет
        let links = |script: &str| lock_links(Command::new("sh").args(["-c", script, "sh"]).arg(&own).arg(&other).stderr(std::process::Stdio::null()), &own, 1 << 20).status().unwrap().success();
        assert!(links("ln -s \"$2\" \"$1/l\" && mkdir \"$1/d\" && echo x > \"$1/a\" && ln \"$1/a\" \"$1/d/a\""));
        assert!(!links("echo x > \"$1/l/file\"") && std::fs::read_dir(&other).unwrap().next().is_none());
        // больше отведённого не записать
        assert!(!sh(Some(&own), 4096, "head -c 9000 /dev/zero > \"$1/big\"", &own));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
