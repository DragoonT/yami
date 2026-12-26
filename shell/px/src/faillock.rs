// Блокировка учётки за неверные пароли (pam_faillock): после deny промахов подряд система
// отклоняет и ВЕРНЫЙ пароль, пока не пройдёт unlock_time, — со стороны это выглядит как «пишет
// неправильно, хотя пароль правильный». Файл с промахами (/run/faillock/<имя>) принадлежит самому
// пользователю, читается без root. Здесь только чтение: снимать блокировку — не дело шелла.

use std::time::{SystemTime, UNIX_EPOCH};

struct Conf {
    dir: String,
    deny: usize,
    /// 0 — не отпирается сама
    unlock: u64,
    interval: u64,
}

fn conf(text: &str) -> Conf {
    let mut c = Conf { dir: "/run/faillock".into(), deny: 3, unlock: 600, interval: 900 };
    for l in text.lines() {
        let l = l.split('#').next().unwrap_or("");
        let Some((k, v)) = l.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "dir" if v.starts_with('/') => c.dir = v.into(),
            "deny" => c.deny = v.parse().unwrap_or(c.deny),
            "unlock_time" => c.unlock = if v == "never" { 0 } else { v.parse().unwrap_or(c.unlock) },
            "fail_interval" => c.interval = v.parse().unwrap_or(c.interval),
            _ => {}
        }
    }
    c
}

/// записи файла: по 64 байта — источник (52), запас (2), статус (2), время (8)
fn fails(data: &[u8]) -> Vec<u64> {
    data.as_chunks::<64>().0.iter().filter(|r| u16::from_ne_bytes([r[54], r[55]]) & 1 != 0).map(|r| u64::from_ne_bytes([r[56], r[57], r[58], r[59], r[60], r[61], r[62], r[63]])).collect()
}

/// сколько секунд учётка ещё заперта; u64::MAX — пока её не отопрёт root
fn left(c: &Conf, mut at: Vec<u64>, now: u64) -> Option<u64> {
    at.sort_unstable();
    let last = *at.last()?;
    let recent = at.iter().filter(|t| last.saturating_sub(**t) < c.interval).count();
    if c.deny == 0 || recent < c.deny {
        return None;
    }
    if c.unlock == 0 {
        return Some(u64::MAX);
    }
    (last + c.unlock).checked_sub(now).filter(|s| *s > 0)
}

/// учётка сейчас заперта pam_faillock: сколько секунд ждать (u64::MAX — само не пройдёт)
pub fn locked(user: &str) -> Option<u64> {
    if user.is_empty() || user.contains('/') || user.starts_with('.') {
        return None;
    }
    let c = conf(&std::fs::read_to_string("/etc/security/faillock.conf").unwrap_or_default());
    let data = crate::paths::read_capped(&std::path::Path::new(&c.dir).join(user), 1 << 16)?;
    left(&c, fails(&data), SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(status: u16, at: u64) -> Vec<u8> {
        let mut r = vec![0u8; 64];
        r[54..56].copy_from_slice(&status.to_ne_bytes());
        r[56..64].copy_from_slice(&at.to_ne_bytes());
        r
    }

    #[test]
    fn three_valid_fails_lock_for_ten_minutes() {
        let c = conf("# deny = 9\n  deny = 3\nunlock_time=600 # ten\n");
        let data: Vec<u8> = [rec(1, 1000), rec(1, 1001), rec(1, 1003)].concat();
        assert_eq!(left(&c, fails(&data), 1100), Some(503));
        assert_eq!(left(&c, fails(&data), 1603), None);
        // сброшенная запись (без VALID) не считается
        let data: Vec<u8> = [rec(1, 1000), rec(0, 1001), rec(1, 1003)].concat();
        assert_eq!(left(&c, fails(&data), 1100), None);
    }

    #[test]
    fn settings_of_the_admin_count() {
        let c = conf("deny = 5\nunlock_time = never\n");
        let two: Vec<u8> = [rec(1, 10), rec(1, 11)].concat();
        assert_eq!(left(&c, fails(&two), 12), None);
        let five: Vec<u8> = (0..5).flat_map(|i| rec(1, 10 + i)).collect();
        assert_eq!(left(&c, fails(&five), 1_000_000), Some(u64::MAX));
        assert_eq!(left(&conf("deny = 0"), fails(&five), 12), None);
    }
}
