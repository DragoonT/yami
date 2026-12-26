// QR-код без сторонних библиотек (байтовый режим, версии 1–10, коррекция M или L) и «поделиться
// Wi-Fi»: всплывашка сети показывает код текущей сети, телефон подключается камерой. Пароль берётся у
// NetworkManager только по щелчку, живёт до конца нити и стирается; пока экран кому-то показан —
// код не открывается. Идея — из Hikari (wifiqr.rs), кодировщик свой.

use crate::app::{App, Msg, SKind, State};
use crate::font::PX;
use crate::gfx::{C, R};
use crate::ui::Ui;

#[derive(Clone, Debug, PartialEq)]
pub struct Qr {
    pub n: usize,
    dark: Vec<bool>,
}

/// (всего кодовых слов, коррекция на блок L/M, блоков L/M) по версиям 1–10
const VERS: [(usize, [usize; 2], [usize; 2]); 10] = [
    (26, [7, 10], [1, 1]),
    (44, [10, 16], [1, 1]),
    (70, [15, 26], [1, 1]),
    (100, [20, 18], [1, 2]),
    (134, [26, 24], [1, 2]),
    (172, [18, 16], [2, 4]),
    (196, [20, 18], [2, 4]),
    (242, [24, 22], [2, 4]),
    (292, [30, 22], [2, 5]),
    (346, [18, 26], [4, 5]),
];

fn gf_mul(x: u8, y: u8) -> u8 {
    let mut z = 0u16;
    for i in (0..8).rev() {
        z = (z << 1) ^ ((z >> 7) * 0x11d);
        z ^= (y as u16 >> i & 1) * x as u16;
    }
    z as u8
}

/// остаток Рида — Соломона: n слов коррекции
fn rs(data: &[u8], n: usize) -> Vec<u8> {
    let mut gen = vec![0u8; n];
    gen[n - 1] = 1;
    let mut root = 1u8;
    for _ in 0..n {
        for j in 0..n {
            gen[j] = gf_mul(gen[j], root) ^ gen.get(j + 1).copied().unwrap_or(0);
        }
        root = gf_mul(root, 2);
    }
    let mut out = vec![0u8; n];
    for b in data {
        let f = b ^ out.remove(0);
        out.push(0);
        for (o, g) in out.iter_mut().zip(&gen) {
            *o ^= gf_mul(*g, f);
        }
    }
    out
}

impl Qr {
    pub fn dark(&self, x: usize, y: usize) -> bool {
        x < self.n && y < self.n && self.dark[y * self.n + x]
    }

    /// None — не влезает и в версию 10 (больше 271 байта)
    pub fn new(data: &[u8]) -> Option<Qr> {
        // сначала коррекция M (0 в битах формата), не влезло ни в одну версию — L (1)
        for (lvl, fmt) in [(1usize, 0u32), (0, 1)] {
            for (vi, (total, ecc, blocks)) in VERS.iter().enumerate() {
                let ver = vi + 1;
                let cap = total - ecc[lvl] * blocks[lvl];
                let head = if ver < 10 { 12 } else { 20 };
                if data.len() * 8 + head <= cap * 8 {
                    let words = Self::words(data, ver, cap, *total, ecc[lvl], blocks[lvl]);
                    return Some(Self::best(ver, fmt, &words));
                }
            }
        }
        None
    }

    fn words(data: &[u8], ver: usize, cap: usize, total: usize, ecc: usize, blocks: usize) -> Vec<u8> {
        let mut bits: Vec<bool> = Vec::with_capacity(cap * 8);
        let mut put = |v: u32, n: usize| bits.extend((0..n).rev().map(|i| v >> i & 1 == 1));
        put(4, 4);
        put(data.len() as u32, if ver < 10 { 8 } else { 16 });
        data.iter().for_each(|b| put(*b as u32, 8));
        let pad = (cap * 8 - bits.len()).min(4);
        bits.resize(bits.len() + pad, false);
        bits.resize(bits.len().next_multiple_of(8), false);
        let mut bytes: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0, |a, b| a << 1 | *b as u8)).collect();
        for p in [0xec, 0x11].iter().cycle().take(cap - bytes.len()) {
            bytes.push(*p);
        }
        // блоки: короткие, за ними на слово длиннее; слова всех блоков вперемежку
        let short = blocks - total % blocks;
        let len = total / blocks - ecc;
        let (mut at, mut parts) = (0, vec![]);
        for i in 0..blocks {
            let n = len + (i >= short) as usize;
            let d = &bytes[at..at + n];
            at += n;
            parts.push((d.to_vec(), rs(d, ecc)));
        }
        let mut out = Vec::with_capacity(total);
        for i in 0..=len {
            out.extend(parts.iter().filter_map(|p| p.0.get(i)));
        }
        for i in 0..ecc {
            out.extend(parts.iter().map(|p| p.1[i]));
        }
        out
    }

    fn best(ver: usize, fmt: u32, words: &[u8]) -> Qr {
        (0..8).map(|m| Self::lay(ver, fmt, words, m)).min_by_key(Qr::penalty).unwrap_or(Qr { n: 0, dark: vec![] })
    }

    fn lay(ver: usize, fmt: u32, words: &[u8], mask: u32) -> Qr {
        let n = ver * 4 + 17;
        let mut q = vec![false; n * n];
        let mut fixed = vec![false; n * n];
        let mut set = |x: usize, y: usize, v: bool| {
            q[y * n + x] = v;
            fixed[y * n + x] = true;
        };
        for i in 0..n {
            set(6, i, i % 2 == 0);
            set(i, 6, i % 2 == 0);
        }
        for (cx, cy) in [(3i32, 3i32), (n as i32 - 4, 3), (3, n as i32 - 4)] {
            for dy in -4..=4i32 {
                for dx in -4..=4i32 {
                    let (x, y) = (cx + dx, cy + dy);
                    if x >= 0 && y >= 0 && x < n as i32 && y < n as i32 {
                        let d = dx.abs().max(dy.abs());
                        set(x as usize, y as usize, d != 2 && d != 4);
                    }
                }
            }
        }
        // выравнивающие квадраты: 6, середина (с версии 7) и n-7
        let al: Vec<usize> = match ver {
            1 => vec![],
            2..=6 => vec![6, n - 7],
            _ => vec![6, (n - 1) / 2, n - 7],
        };
        for &cy in &al {
            for &cx in &al {
                if (cx == 6 && (cy == 6 || cy == n - 7)) || (cx == n - 7 && cy == 6) {
                    continue;
                }
                for dy in 0..5usize {
                    for dx in 0..5usize {
                        let d = dx.abs_diff(2).max(dy.abs_diff(2));
                        set(cx + dx - 2, cy + dy - 2, d != 1);
                    }
                }
            }
        }
        // формат (коррекция и маска) — дважды, версия (с 7-й) — дважды
        let d = fmt << 3 | mask;
        let r = (0..10).fold(d, |r, _| (r << 1) ^ ((r >> 9) * 0x537));
        let f = (d << 10 | r) ^ 0x5412;
        let bit = |i: usize| f >> i & 1 == 1;
        for i in 0..6 {
            set(8, i, bit(i));
            set(5 - i, 8, bit(9 + i));
        }
        set(8, 7, bit(6));
        set(8, 8, bit(7));
        set(7, 8, bit(8));
        for i in 0..8 {
            set(n - 1 - i, 8, bit(i));
        }
        for i in 8..15 {
            set(8, n - 15 + i, bit(i));
        }
        set(8, n - 8, true);
        if ver >= 7 {
            let r = (0..12).fold(ver as u32, |r, _| (r << 1) ^ ((r >> 11) * 0x1f25));
            let v = (ver as u32) << 12 | r;
            for i in 0..18 {
                let (a, b) = (n - 11 + i % 3, i / 3);
                set(a, b, v >> i & 1 == 1);
                set(b, a, v >> i & 1 == 1);
            }
        }
        // данные змейкой снизу вверх по две колонки, сразу под маской
        let mut i = 0;
        let mut right = n as i32 - 1;
        while right >= 1 {
            if right == 6 {
                right = 5;
            }
            for v in 0..n {
                for j in 0..2 {
                    let x = (right - j) as usize;
                    let y = if (right + 1) & 2 == 0 { n - 1 - v } else { v };
                    if fixed[y * n + x] {
                        continue;
                    }
                    let on = words.get(i >> 3).is_some_and(|w| w >> (7 - (i & 7)) & 1 == 1);
                    i += 1;
                    let flip = match mask {
                        0 => (x + y) % 2 == 0,
                        1 => y % 2 == 0,
                        2 => x % 3 == 0,
                        3 => (x + y) % 3 == 0,
                        4 => (x / 3 + y / 2) % 2 == 0,
                        5 => x * y % 2 + x * y % 3 == 0,
                        6 => (x * y % 2 + x * y % 3) % 2 == 0,
                        _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
                    };
                    q[y * n + x] = on ^ flip;
                }
            }
            right -= 2;
        }
        Qr { n, dark: q }
    }

    /// штраф маски: длинные одноцветные ряды, квадраты 2×2, перевес тёмного
    fn penalty(&self) -> usize {
        let (n, mut p) = (self.n, 0);
        for a in 0..n {
            for by_row in [true, false] {
                let at = |b: usize| if by_row { self.dark(b, a) } else { self.dark(a, b) };
                let mut run = 1;
                for b in 1..=n {
                    if b < n && at(b) == at(b - 1) {
                        run += 1;
                    } else {
                        p += if run >= 5 { run - 2 } else { 0 };
                        run = 1;
                    }
                }
            }
        }
        for y in 1..n {
            for x in 1..n {
                let c = self.dark(x, y);
                p += if c == self.dark(x - 1, y) && c == self.dark(x, y - 1) && c == self.dark(x - 1, y - 1) { 3 } else { 0 };
            }
        }
        let dark = self.dark.iter().filter(|d| **d).count();
        p + (dark * 20).abs_diff(n * n * 10) / (n * n) * 10
    }

    /// сторона рисунка с полями: клетка покрупнее, пока код небольшой
    pub fn side(&self) -> i32 {
        (self.n as i32 + 8) * self.cell()
    }

    fn cell(&self) -> i32 {
        if self.n > 41 { 3 } else { 4 }
    }

    /// тёмное по светлому при любой теме: иначе камеры код не читают
    pub fn draw(&self, ui: &mut Ui, x: i32, y: i32) {
        let t = ui.t;
        let lum = |c: C| {
            let (r, g, b) = c.rgbf();
            r * 0.3 + g * 0.59 + b * 0.11
        };
        let (ink, paper) = if lum(t.bg) < lum(t.text_hi) { (t.bg, t.text_hi) } else { (t.text_hi, t.bg) };
        let (s, k) = (self.side(), self.cell());
        ui.cv.fill(R::new(x, y, s, s), paper);
        for j in 0..self.n {
            for i in 0..self.n {
                if self.dark(i, j) {
                    ui.cv.fill(R::new(x + (i as i32 + 4) * k, y + (j as i32 + 4) * k, k, k), ink);
                }
            }
        }
    }
}

/// код открытой всплывашки сети: имя сети и сам код (None — пароль ещё спрашивается)
pub type Share = Option<(String, Option<Qr>)>;

/// строка для камеры телефона; спецсимволы экранируются
fn wifi_text(ssid: &str, psk: &str, mgmt: &str) -> String {
    let esc = |s: &str| s.chars().flat_map(|c| if "\\;,:\"".contains(c) { vec!['\\', c] } else { vec![c] }).collect::<String>();
    match mgmt {
        "" | "none" | "owe" => format!("WIFI:T:nopass;S:{};;", esc(ssid)),
        m => format!("WIFI:T:{};S:{};P:{};;", if m == "sae" { "SAE" } else { "WPA" }, esc(ssid), esc(psk)),
    }
}

/// сеть, которой можно поделиться: подключена, профиль сохранён, без входа по логину (802.1X)
pub fn target(st: &State) -> Option<&crate::net::WifiNet> {
    st.net.nets.iter().find(|n| n.active && !n.uuid.is_empty() && matches!(n.mgmt.as_str(), "" | "none" | "owe" | "wpa-psk" | "sae"))
}

/// сколько места во всплывашке занимает код
pub fn height(st: &State) -> i32 {
    match &st.wifi_qr {
        Some((_, Some(q))) => q.side() + 30,
        Some(_) => 26,
        None => 0,
    }
}

pub fn draw(ui: &mut Ui, st: &State, b: R, y: i32) -> i32 {
    let Some((ssid, code)) = &st.wifi_qr else { return y };
    let t = ui.t;
    let Some(q) = code else {
        ui.text_in(PX, R::new(b.x, y, b.w, 20), "смотрю…", t.text_faint);
        return y + 26;
    };
    q.draw(ui, b.x + (b.w - q.side()) / 2, y);
    ui.text_center(PX, R::new(b.x, y + q.side() + 4, b.w, 20), &crate::tf!("наведи камеру: {}", "point a camera: {}", "aponte a câmera: {}", ssid), t.text_dim);
    y + q.side() + 30
}

impl App {
    pub fn wifi_qr_toggle(&mut self) {
        if self.st.wifi_qr.take().is_some() {
            self.dirty(&SKind::Popup);
            return;
        }
        if !self.st.niri.casts.is_empty() {
            self.toast_note("экран показан другим", "код Wi-Fi откроется, когда трансляция кончится");
            return;
        }
        let Some((ssid, uuid, mgmt)) = target(&self.st).map(|n| (n.ssid.clone(), n.uuid.clone(), n.mgmt.clone())) else { return };
        self.st.wifi_qr = Some((ssid.clone(), None));
        self.dirty(&SKind::Popup);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let mut psk = if matches!(mgmt.as_str(), "wpa-psk" | "sae") { crate::net::wifi_psk(&uuid) } else { String::new() };
            let need = matches!(mgmt.as_str(), "wpa-psk" | "sae");
            let code = if need && psk.is_empty() {
                None
            } else {
                let mut s = wifi_text(&ssid, &psk, &mgmt);
                let q = Qr::new(s.as_bytes());
                yami_px::ui::wipe(&mut s);
                q
            };
            yami_px::ui::wipe(&mut psk);
            let _ = tx.send(Msg::WifiQr(ssid, code));
        });
    }

    pub fn wifi_qr_got(&mut self, ssid: String, code: Option<Qr>) {
        // всплывашку закрыли или сеть сменилась, пока NetworkManager отвечал
        if self.st.wifi_qr.as_ref().is_none_or(|w| w.0 != ssid) {
            return;
        }
        if code.is_none() {
            self.st.wifi_qr = None;
            self.toast_note("пароль сети не прочитать", "он хранится не у NetworkManager");
        } else {
            self.st.wifi_qr = Some((ssid, code));
        }
        self.dirty(&SKind::Popup);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// код картинкой PBM: ею тест кормит zbarimg, если он стоит
    fn pbm(q: &Qr) -> String {
        let (k, side) = (4, (q.n + 8) * 4);
        let mut s = format!("P1\n{side} {side}\n");
        for y in 0..side {
            for x in 0..side {
                let (i, j) = ((x / k).wrapping_sub(4), (y / k).wrapping_sub(4));
                s.push_str(if q.dark(i, j) { "1 " } else { "0 " });
            }
            s.push('\n');
        }
        s
    }

    #[test]
    fn sizes_and_limits() {
        assert_eq!(Qr::new(b"yami").unwrap().n, 21);
        assert_eq!(Qr::new(&[b'a'; 213]).unwrap().n, 57);
        // не влезает с коррекцией M — берётся L, больше — отказ, а не паника
        assert_eq!(Qr::new(&[b'a'; 271]).unwrap().n, 57);
        assert!(Qr::new(&[b'a'; 272]).is_none());
    }

    #[test]
    fn wifi_string_is_escaped() {
        assert_eq!(wifi_text("a;b", "p:\"\\", "wpa-psk"), "WIFI:T:WPA;S:a\\;b;P:p\\:\\\"\\\\;;");
        assert_eq!(wifi_text("cafe", "", ""), "WIFI:T:nopass;S:cafe;;");
    }

    #[test]
    fn a_real_reader_decodes_every_version() {
        let dir = std::env::temp_dir().join(format!("yami-qr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in [5usize, 20, 38, 60, 80, 100, 118, 150, 178, 210, 260] {
            let text: String = (0..n).map(|i| (b'a' + (i * 7 % 26) as u8) as char).collect();
            let f = dir.join(format!("{n}.pbm"));
            std::fs::write(&f, pbm(&Qr::new(text.as_bytes()).unwrap())).unwrap();
            let Ok(o) = std::process::Command::new("zbarimg").args(["-q", "--raw"]).arg(&f).output() else { break };
            assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), text, "{n} bytes");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
