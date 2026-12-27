// Живые цвета рамок Hyprland через IPC (.socket.sock): никаких правок пользовательских
// конфигов. При включении запоминаем исходный градиент (цвета, угол, whole_monitor), применяем
// цвета палитры и повторяем после configreloaded; при выключении или штатном выходе шелла
// возвращаем исходные рамки (если пользователь сам их не поменял поверх нас).

use std::sync::Mutex;

const KEYS: [&str; 2] = ["active_border", "inactive_border"];

#[derive(Clone, Debug, PartialEq)]
struct Gradient {
    colors: Vec<u32>,
    angle: i32,
    whole: bool,
}

impl Gradient {
    /// getoption выдаёт AARRGGBB без ведущих нулей и угол в градусах
    fn parse(text: &str) -> Option<Self> {
        let mut words = text.split_whitespace();
        let angle = words.next_back()?.strip_suffix("deg")?.parse().ok()?;
        let mut whole = false;
        let mut colors = Vec::new();
        for word in words {
            if word == "whole_monitor" {
                whole = true;
            } else {
                colors.push(u32::from_str_radix(word, 16).ok()?);
            }
        }
        (!colors.is_empty()).then_some(Self { colors, angle, whole })
    }

    /// один цвет — ровная рамка, несколько — переход под углом, как у niri; цвета — AARRGGBB
    fn of(colors: &[u32]) -> Self {
        Self { colors: colors.to_vec(), angle: if colors.len() > 1 { 45 } else { 0 }, whole: false }
    }

    fn command(&self, key: &str, lua: bool) -> String {
        let colors = self.colors.iter().map(|argb| format!("rgba({:08x})", argb.rotate_left(8)));
        if lua {
            let values = colors.map(|c| format!("'{c}'")).collect::<Vec<_>>().join(",");
            let whole = if self.whole { ",whole_monitor=true" } else { "" };
            let gradient = format!("{{colors={{{values}}},angle={}{whole}}}", self.angle);
            format!("/eval hl.config({{['general.col.{key}']={gradient}}})")
        } else {
            let values = colors.collect::<Vec<_>>().join(" ");
            format!("/keyword general:col.{key} {values} {}deg", self.angle)
        }
    }
}

struct Applied {
    original: Gradient,
    current: Gradient,
}

#[derive(Default)]
struct Borders {
    stopped: bool,
    desired: Option<[Vec<u32>; 2]>,
    applied: [Option<Applied>; 2],
}

static STATE: Mutex<Borders> = Mutex::new(Borders { stopped: false, desired: None, applied: [None, None] });

/// задать живые цвета рамок `[active, inactive]` или `None` для отката к исходным
pub fn set_borders(colors: Option<[Vec<u32>; 2]>) {
    if !crate::comp::hyprland() {
        return;
    }
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if !state.stopped && state.desired != colors {
        state.desired = colors;
        state.sync(crate::hypr::request);
    }
}

/// восстановить исходные рамки при штатном выходе или перезапуске шелла
pub fn reset_borders() {
    if !crate::comp::hyprland() {
        return;
    }
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.stopped = true;
    state.desired = None;
    state.sync(crate::hypr::request);
}

/// после перечитывания конфига Hyprland базовые цвета могли измениться — снимаем новый снимок
pub fn on_reload() {
    if !crate::comp::hyprland() {
        return;
    }
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if state.stopped {
        return;
    }
    state.applied = [None, None];
    state.sync(crate::hypr::request);
}

impl Borders {
    fn sync(&mut self, mut ipc: impl FnMut(&str) -> Option<String>) {
        for (i, key) in KEYS.iter().enumerate() {
            let target = self.desired.as_ref().map(|colors| Gradient::of(&colors[i]));
            let _ = update(key, &mut self.applied[i], target, &mut ipc);
        }
    }
}

fn read_option(key: &str, ipc: &mut impl FnMut(&str) -> Option<String>) -> Option<(Gradient, bool)> {
    for name in [format!("general.col.{key}"), format!("general:col.{key}")] {
        let Some(reply) = ipc(&format!("j/getoption {name}")) else { continue };
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&reply) {
            let lua = v.get("gradient").is_some();
            if let Some(g) = v.get("gradient").or_else(|| v.get("custom")).and_then(|v| v.as_str()).and_then(Gradient::parse) {
                return Some((g, lua));
            }
        }
    }
    None
}

fn update(key: &str, saved: &mut Option<Applied>, target: Option<Gradient>, ipc: &mut impl FnMut(&str) -> Option<String>) -> Result<(), &'static str> {
    if target.is_none() && saved.is_none() {
        return Ok(());
    }
    let (live, lua) = read_option(key, ipc).ok_or("getoption")?;
    match target {
        Some(want) => {
            if saved.as_ref().is_some_and(|a| a.current == want && live == want) {
                return Ok(());
            }
            let original = match saved.take() {
                Some(a) if live == a.current => a.original,
                _ => live,
            };
            let cmd = want.command(key, lua);
            let reply = ipc(&cmd).ok_or("ipc")?;
            if !reply.trim().starts_with("ok") && !reply.trim().is_empty() {
                return Err("rejected");
            }
            *saved = Some(Applied { original, current: want });
        }
        None => {
            if let Some(a) = saved.take() {
                // восстанавливаем только если рамку всё ещё красили мы
                if live == a.current {
                    let cmd = a.original.command(key, lua);
                    let _ = ipc(&cmd);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multi_color_gradient_and_formats_both_dialects() {
        let g = Gradient::parse("ff112233 ff445566 45deg").unwrap();
        assert_eq!(g.colors, vec![0xff112233, 0xff445566]);
        assert_eq!(g.angle, 45);
        assert!(!g.whole);
        assert_eq!(g.command("active_border", false), "/keyword general:col.active_border rgba(112233ff) rgba(445566ff) 45deg");
        assert_eq!(g.command("active_border", true), "/eval hl.config({['general.col.active_border']={colors={'rgba(112233ff)','rgba(445566ff)'},angle=45}})");
    }

    #[test]
    fn applies_and_restores_only_unmodified_border() {
        let live = std::cell::RefCell::new("ff112233 0deg".to_string());
        let mut applied = None;
        let mut ipc = |cmd: &str| -> Option<String> {
            if cmd.starts_with("j/getoption general:col.") {
                return Some(format!(r#"{{"custom":"{}"}}"#, live.borrow()));
            }
            if let Some(rest) = cmd.strip_prefix("/keyword general:col.active_border ") {
                let mut parts = rest.split_whitespace();
                let c = parts.next()?.strip_prefix("rgba(")?.strip_suffix(')')?;
                let rgba = u32::from_str_radix(c, 16).ok()?;
                let argb = rgba.rotate_right(8);
                *live.borrow_mut() = format!("{argb:08x} {}", parts.next().unwrap_or("0deg"));
                return Some("ok".into());
            }
            None
        };
        update("active_border", &mut applied, Some(Gradient::of(&[0xffc4161c])), &mut ipc).unwrap();
        assert_eq!(*live.borrow(), "ffc4161c 0deg");
        // откат возвращает исходный цвет
        update("active_border", &mut applied, None, &mut ipc).unwrap();
        assert_eq!(*live.borrow(), "ff112233 0deg");
    }
}
