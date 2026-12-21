// История заряда батареи за последние 24 часа: читает журнал UPower (/var/lib/upower/history-charge-*.dat)
// и дополняет собственными замерами (~/.local/state/yami/bat-history.tsv) раз в 2 минуты.
// Для систем без батареи ничего не читает и не пишет на диск.

use crate::sys::Bat;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// максимальный размер одного читаемого файла истории (защита от аномальных файлов)
const MAX_READ_BYTES: u64 = 1024 * 1024;
/// сколько хранить в локальном журнале (28 часов с запасом)
const KEEP_SECS: u64 = 28 * 3600;
/// разрыв больше 20 минут считаем сном/выключением — график прерывается
pub const GAP_SECS: u64 = 20 * 60;
/// минимальный шаг записи собственной точки
const RECORD_STEP_SECS: u64 = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatState {
    Charge,
    Discharge,
    Pause,
    Mixed,
}

impl BatState {
    fn from_str(s: &str) -> Self {
        match s.trim() {
            "charging" | "c" => Self::Charge,
            "discharging" | "d" => Self::Discharge,
            "mixed" | "m" => Self::Mixed,
            _ => Self::Pause,
        }
    }
    fn code(self) -> &'static str {
        match self {
            Self::Charge => "c",
            Self::Discharge => "d",
            Self::Pause => "p",
            Self::Mixed => "m",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BatSample {
    pub ts: u64,
    pub pct: f32,
    pub state: BatState,
}

#[derive(Default, Clone)]
pub struct BatHistory {
    pub samples: Vec<BatSample>,
    pub last_record: u64,
    pub loaded: bool,
    pub loading: bool,
    /// диапазон графика в часах: 24 или 6
    pub hours: u8,
    /// вид графика: false = линия, true = столбики
    pub bars: bool,
}

impl BatHistory {
    pub fn window_hours(&self) -> u8 {
        if self.hours == 6 { 6 } else { 24 }
    }

    /// прочитать историю с диска (UPower + локальный журнал) — для вызова в фоне
    fn read_disk() -> Vec<BatSample> {
        let now = now_unix();
        let cutoff = now.saturating_sub(KEEP_SECS);
        let mut all = read_upower(cutoff);
        all.extend(read_local(&local_path(), cutoff));
        merge_samples(&mut all);
        all
    }

    /// влить фоновую загрузку с диска поверх уже накопленных свежих замеров
    pub fn merge_loaded(&mut self, mut disk: Vec<BatSample>) {
        disk.extend(self.samples.iter().copied());
        merge_samples(&mut disk);
        self.samples = disk;
        self.last_record = self.samples.last().map(|s| s.ts).unwrap_or(0);
        self.loaded = true;
        self.loading = false;
    }

    /// запустить фоновую загрузку истории с диска (не блокируя главный поток)
    pub fn load_async(&mut self, tx: &calloop::channel::Sender<crate::app::Msg>) {
        if self.loaded || self.loading {
            return;
        }
        self.loading = true;
        let tx = tx.clone();
        let _ = std::thread::Builder::new().name("bathist-load".into()).spawn(move || {
            let _ = tx.send(crate::app::Msg::BatHist(Self::read_disk()));
        });
    }

    /// неблокирующая запись замера батареи: чтение истории и сохранение TSV идут в фоне
    pub fn record_async(&mut self, bat: Bat, tx: &calloop::channel::Sender<crate::app::Msg>) {
        self.load_async(tx);
        let now = now_unix();
        let state = if bat.charging {
            BatState::Charge
        } else if bat.plugged {
            BatState::Pause
        } else {
            BatState::Discharge
        };
        let pct = bat.pct.min(100) as f32;
        let changed_state = self.samples.last().is_some_and(|s| s.state != state || (s.pct - pct).abs() >= 2.0);
        if !changed_state && now.saturating_sub(self.last_record) < RECORD_STEP_SECS {
            return;
        }
        self.last_record = now;
        let cutoff = now.saturating_sub(KEEP_SECS);
        self.samples.retain(|s| s.ts >= cutoff);
        self.samples.push(BatSample { ts: now, pct, state });
        if self.loaded {
            let snap = self.samples.clone();
            let path = local_path();
            spawn_write(path, snap);
        }
    }

    /// построить корзины графика по оси X (от -hours до сейчас): None — пусто/сон
    pub fn buckets(&self, now: u64, bins: usize) -> Vec<Option<(f32, BatState)>> {
        build_buckets(&self.samples, now, self.window_hours() as u64 * 3600, bins)
    }

    /// реалистичная история для тестовых снимков (`shot popup:profile`)
    pub fn mock(now: u64) -> Self {
        let h = 3600u64;
        let mut s = Vec::new();
        // -24ч .. -17ч: плавный разряд 92% -> 50%
        for i in 0..=28 {
            let t = now - 24 * h + i * 900;
            let p = 92.0 - (i as f32 / 28.0) * 42.0;
            s.push(BatSample { ts: t, pct: p, state: BatState::Discharge });
        }
        // -17ч .. -12ч: зарядка 50% -> 84%
        for i in 1..=20 {
            let t = now - 17 * h + i * 900;
            let p = 50.0 + (i as f32 / 20.0) * 34.0;
            s.push(BatSample { ts: t, pct: p, state: BatState::Charge });
        }
        // -12ч .. -9.5ч: пауза на пороге ~84%
        for i in 1..=10 {
            let t = now - 12 * h + i * 900;
            s.push(BatSample { ts: t, pct: 84.0 - (i as f32 * 0.15), state: BatState::Pause });
        }
        // -9.5ч .. -7.5ч: сон (разрыв линии)
        // -7.5ч .. -4.5ч: разряд 82% -> 62%
        for i in 0..=12 {
            let t = now - 7 * h - 1800 + i * 900;
            let p = 82.0 - (i as f32 / 12.0) * 20.0;
            s.push(BatSample { ts: t, pct: p, state: BatState::Discharge });
        }
        // -4.5ч .. -2.5ч: смешанная подзарядка 62% -> 72%
        for i in 1..=8 {
            let t = now - 4 * h - 1800 + i * 900;
            let p = 62.0 + (i as f32 / 8.0) * 10.0;
            s.push(BatSample { ts: t, pct: p, state: BatState::Mixed });
        }
        // -2.5ч .. сейчас: разряд 72% -> 47%
        for i in 1..=10 {
            let t = now - 2 * h - 1800 + i * 900;
            let p = 72.0 - (i as f32 / 10.0) * 25.0;
            s.push(BatSample { ts: t, pct: p, state: BatState::Discharge });
        }
        Self { samples: s, last_record: now, loaded: true, loading: false, hours: 24, bars: false }
    }
}

pub fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn local_path() -> PathBuf {
    let base = std::env::var("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|_| {
        let home = std::env::var("HOME").unwrap_or_default();
        PathBuf::from(home).join(".local/state")
    });
    base.join("yami/bat-history.tsv")
}

/// безопасное ограниченное чтение обычного файла (без симлинков и огромных файлов)
fn read_capped_regular(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.len() > MAX_READ_BYTES {
        return None;
    }
    let f = fs::File::open(path).ok()?;
    let mut buf = String::with_capacity(meta.len().min(65536) as usize);
    f.take(MAX_READ_BYTES).read_to_string(&mut buf).ok()?;
    Some(buf)
}

fn parse_tsv(text: &str, cutoff: u64) -> Vec<BatSample> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let (Some(ts_s), Some(pct_s), Some(st_s)) = (it.next(), it.next(), it.next()) else { continue };
        let (Ok(ts), Ok(pct)) = (ts_s.parse::<u64>(), pct_s.parse::<f32>()) else { continue };
        if ts < cutoff || !pct.is_finite() || !(0.0..=100.5).contains(&pct) {
            continue;
        }
        // UPower пишет 0.0 при «unknown» во время просыпания — пропускаем мусор
        if st_s == "unknown" && pct <= 0.1 {
            continue;
        }
        out.push(BatSample { ts, pct: pct.clamp(0.0, 100.0), state: BatState::from_str(st_s) });
    }
    out
}

fn read_upower(cutoff: u64) -> Vec<BatSample> {
    let dir = Path::new("/var/lib/upower");
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    // берём самый свежий history-charge-*.dat (обычно батарея одна: BAT0/BAT1)
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for e in rd.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("history-charge-") || !name.ends_with(".dat") {
            continue;
        }
        let p = e.path();
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if !m.file_type().is_file() {
            continue;
        }
        let mtime = m.modified().unwrap_or(UNIX_EPOCH);
        if best.as_ref().is_none_or(|(bt, _)| mtime > *bt) {
            best = Some((mtime, p));
        }
    }
    let Some((_, path)) = best else { return Vec::new() };
    read_capped_regular(&path).map(|s| parse_tsv(&s, cutoff)).unwrap_or_default()
}

fn read_local(path: &Path, cutoff: u64) -> Vec<BatSample> {
    read_capped_regular(path).map(|s| parse_tsv(&s, cutoff)).unwrap_or_default()
}

/// сериализованная фоновая запись TSV через атомарный write_atomic
fn spawn_write(path: PathBuf, samples: Vec<BatSample>) {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _ = std::thread::Builder::new().name("bathist-save".into()).spawn(move || {
        let _g = LOCK.lock();
        let _ = write_local(&path, &samples);
    });
}

fn write_local(path: &Path, samples: &[BatSample]) -> std::io::Result<()> {
    let mut out = String::with_capacity(samples.len() * 20);
    for s in samples.iter().rev().take(1200).collect::<Vec<_>>().into_iter().rev() {
        use std::fmt::Write;
        let _ = writeln!(out, "{}\t{:.1}\t{}", s.ts, s.pct, s.state.code());
    }
    yami_px::paths::write_atomic(path, &out)
}

fn merge_samples(v: &mut Vec<BatSample>) {
    v.sort_by_key(|s| s.ts);
    // схлопываем дубликаты в пределах 30 секунд
    let mut dedup: Vec<BatSample> = Vec::with_capacity(v.len());
    for s in v.drain(..) {
        if let Some(last) = dedup.last_mut() {
            if s.ts.saturating_sub(last.ts) < 30 {
                *last = s;
                continue;
            }
        }
        dedup.push(s);
    }
    *v = dedup;
}

/// разложить точки на `bins` корзин в окне `[now - span_secs, now]`.
/// Соседние точки с шагом <= GAP_SECS интерполируются, чтобы линия была ровной без «дыр» при редких замерах,
/// а паузы длиннее GAP_SECS (сон/выключение) оставляют `None` — видимый разрыв на графике.
pub fn build_buckets(samples: &[BatSample], now: u64, span_secs: u64, bins: usize) -> Vec<Option<(f32, BatState)>> {
    if bins == 0 || span_secs == 0 || samples.is_empty() {
        return vec![None; bins];
    }
    let start = now.saturating_sub(span_secs);
    let mut acc: Vec<(f32, u32, bool, bool, bool, bool)> = vec![(0.0, 0, false, false, false, false); bins];
    let push_bin = |acc: &mut [(f32, u32, bool, bool, bool, bool)], idx: usize, pct: f32, st: BatState| {
        let e = &mut acc[idx];
        e.0 += pct;
        e.1 += 1;
        match st {
            BatState::Charge => e.2 = true,
            BatState::Discharge => e.3 = true,
            BatState::Pause => e.4 = true,
            BatState::Mixed => e.5 = true,
        }
    };
    let bin_of = |ts: u64| -> usize {
        let rel = ts.saturating_sub(start).min(span_secs);
        ((rel as f64 / span_secs as f64) * (bins - 1) as f64).round() as usize
    };
    for (i, s) in samples.iter().enumerate() {
        if s.ts < start || s.ts > now {
            continue;
        }
        let b = bin_of(s.ts);
        push_bin(&mut acc, b, s.pct, s.state);
        if i > 0 {
            let prev = samples[i - 1];
            if prev.ts >= start && s.ts > prev.ts && s.ts - prev.ts <= GAP_SECS {
                let pb = bin_of(prev.ts);
                if b > pb + 1 {
                    let steps = (b - pb) as f32;
                    for k in 1..(b - pb) {
                        let t = k as f32 / steps;
                        let p = prev.pct + (s.pct - prev.pct) * t;
                        push_bin(&mut acc, pb + k, p, s.state);
                    }
                }
            }
        }
    }
    acc.into_iter()
        .map(|(sum, cnt, c, d, p, m)| {
            if cnt == 0 {
                return None;
            }
            let st = if m || (c && d) {
                BatState::Mixed
            } else if c {
                BatState::Charge
            } else if d {
                BatState::Discharge
            } else {
                let _ = p;
                BatState::Pause
            };
            Some((sum / cnt as f32, st))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_upower_and_local_tsv() {
        let raw = "1000\t88.5\tdischarging\n1300\t90.0\tcharging\n1600\t0.0\tunknown\n1900\t90.0\tfully-charged\n";
        let got = parse_tsv(raw, 900);
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].state, BatState::Discharge);
        assert_eq!(got[1].state, BatState::Charge);
        assert_eq!(got[2].state, BatState::Pause);
    }

    #[test]
    fn sleep_gap_leaves_break_in_buckets() {
        let now = 100_000u64;
        let samples = vec![
            BatSample { ts: now - 10 * 3600, pct: 80.0, state: BatState::Discharge },
            BatSample { ts: now - 9 * 3600, pct: 70.0, state: BatState::Discharge },
            // 4 часа сна (> GAP_SECS)
            BatSample { ts: now - 5 * 3600, pct: 68.0, state: BatState::Charge },
            BatSample { ts: now, pct: 95.0, state: BatState::Charge },
        ];
        let bins = build_buckets(&samples, now, 24 * 3600, 48);
        assert_eq!(bins.len(), 48);
        // в середине 4-часового сна (-7 ч -> бин ~34) должно быть None
        let mid_sleep = ((17.0f64 / 24.0) * 47.0).round() as usize;
        assert!(bins[mid_sleep].is_none(), "expected sleep gap at bin {mid_sleep}");
        assert!(bins[47].is_some());
    }

    #[test]
    fn mixed_state_detected_when_charge_and_discharge_share_bucket() {
        let now = 200_000u64;
        let samples = vec![
            BatSample { ts: now - 60, pct: 50.0, state: BatState::Discharge },
            BatSample { ts: now - 10, pct: 52.0, state: BatState::Charge },
        ];
        let bins = build_buckets(&samples, now, 24 * 3600, 12);
        assert_eq!(bins[11].map(|x| x.1), Some(BatState::Mixed));
    }
}
