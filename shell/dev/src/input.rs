// Виртуальные мышь и клавиатура для tools/nest.sh: команды построчно из stdin, пока он открыт (устройства живут,
// пока жив процесс). Каждая выполненная команда — строка «ok» в stdout.
//   move X Y · down [right|middle] · up [right|middle] · wheel N · key [ctrl+shift+…]ИМЯ · text СТРОКА · sleep МС

use std::io::{BufRead, Seek, Write};
use std::os::fd::AsFd;
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_keyboard, wl_pointer, wl_registry, wl_seat};
use wayland_client::{delegate_noop, Connection, Dispatch, QueueHandle};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{zwp_virtual_keyboard_manager_v1 as kmgr, zwp_virtual_keyboard_v1 as vkbd};
use wayland_protocols_wlr::virtual_pointer::v1::client::{zwlr_virtual_pointer_manager_v1 as pmgr, zwlr_virtual_pointer_v1 as vptr};

const KEYMAP: &str = "xkb_keymap { xkb_keycodes { include \"evdev+aliases(qwerty)\" }; xkb_types { include \"complete\" }; xkb_compat { include \"complete\" }; xkb_symbols { include \"pc+us+inet(evdev)\" }; };";
/// номера клавиш evdev подряд, начиная с указанного
const ROWS: &[(u32, &str)] = &[(2, "1234567890-="), (16, "qwertyuiop[]"), (30, "asdfghjkl;'`"), (44, "zxcvbnm,./")];
const NAMED: &[(&str, u32)] = &[
    ("esc", 1), ("backspace", 14), ("tab", 15), ("enter", 28), ("space", 57), ("f1", 59), ("f2", 60), ("f3", 61), ("f4", 62), ("f5", 63), ("f10", 68),
    ("home", 102), ("up", 103), ("left", 105), ("right", 106), ("end", 107), ("down", 108), ("delete", 111), ("menu", 127),
];
/// модификатор: клавиша и бит маски xkb
const MODS: &[(&str, u32, u32)] = &[("shift", 42, 1), ("ctrl", 29, 4), ("alt", 56, 8), ("super", 125, 64)];

struct S;
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for S {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
delegate_noop!(S: ignore wl_seat::WlSeat);
delegate_noop!(S: pmgr::ZwlrVirtualPointerManagerV1);
delegate_noop!(S: vptr::ZwlrVirtualPointerV1);
delegate_noop!(S: kmgr::ZwpVirtualKeyboardManagerV1);
delegate_noop!(S: vkbd::ZwpVirtualKeyboardV1);

fn code(name: &str) -> Option<u32> {
    let mut one = name.chars();
    if let (Some(c), None) = (one.next(), one.next()) {
        if let Some(n) = ROWS.iter().find_map(|(from, row)| row.chars().position(|x| x == c).map(|i| from + i as u32)) {
            return Some(n);
        }
    }
    NAMED.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

fn button(name: Option<&str>) -> u32 {
    match name {
        Some("right") => 0x111,
        Some("middle") => 0x112,
        _ => 0x110,
    }
}

pub fn run(args: &[String]) -> i32 {
    let size: Vec<u32> = args.first().map(|s| s.split('x').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
    let [w, h] = size[..] else {
        eprintln!("yami-dev input: WxH, commands on stdin");
        return 2;
    };
    match serve(w, h) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("yami-dev input: {e}");
            1
        }
    }
}

fn serve(w: u32, h: u32) -> Result<(), Box<dyn std::error::Error>> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<S>(&conn)?;
    let qh = queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=7, ())?;
    let ptr = globals.bind::<pmgr::ZwlrVirtualPointerManagerV1, _, _>(&qh, 1..=2, ())?.create_virtual_pointer(Some(&seat), &qh, ());
    let kb = globals.bind::<kmgr::ZwpVirtualKeyboardManagerV1, _, _>(&qh, 1..=1, ())?.create_virtual_keyboard(&seat, &qh, ());
    // SAFETY: имя — постоянная строка с нулём; дескриптор сразу во владении File
    let mut map = unsafe { <std::fs::File as std::os::fd::FromRawFd>::from_raw_fd(libc::memfd_create(c"keymap".as_ptr(), 0)) };
    map.write_all(KEYMAP.as_bytes())?;
    map.write_all(&[0])?;
    map.rewind()?;
    kb.keymap(wl_keyboard::KeymapFormat::XkbV1 as u32, map.as_fd(), KEYMAP.len() as u32 + 1);
    queue.roundtrip(&mut S)?;
    println!("ready");
    let t0 = std::time::Instant::now();
    let now = || t0.elapsed().as_millis() as u32;
    let nap = |ms: u64| std::thread::sleep(std::time::Duration::from_millis(ms));
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let (cmd, rest) = line.split_once(' ').unwrap_or((&line, ""));
        let mut a = rest.split_whitespace();
        let mut press = |mods: &[&(&str, u32, u32)], key: u32| -> Result<(), Box<dyn std::error::Error>> {
            let mask = mods.iter().fold(0, |m, x| m | x.2);
            mods.iter().for_each(|m| kb.key(now(), m.1, 1));
            kb.modifiers(mask, 0, 0, 0);
            kb.key(now(), key, 1);
            kb.key(now(), key, 0);
            mods.iter().for_each(|m| kb.key(now(), m.1, 0));
            kb.modifiers(0, 0, 0, 0);
            queue.roundtrip(&mut S)?;
            nap(12);
            Ok(())
        };
        match cmd {
            "move" => {
                let mut n = || a.next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0).max(0.0) as u32;
                let (x, y) = (n(), n());
                ptr.motion_absolute(now(), x.min(w - 1), y.min(h - 1), w, h);
                ptr.frame();
            }
            "down" | "up" => {
                ptr.button(now(), button(a.next()), if cmd == "down" { wl_pointer::ButtonState::Pressed } else { wl_pointer::ButtonState::Released });
                ptr.frame();
            }
            "wheel" => {
                let n: i32 = rest.trim().parse().unwrap_or(1);
                ptr.axis_source(wl_pointer::AxisSource::Wheel);
                ptr.axis_discrete(now(), wl_pointer::Axis::VerticalScroll, n as f64 * 15.0, n);
                ptr.frame();
            }
            "key" => {
                let mut parts: Vec<&str> = rest.trim().split('+').collect();
                let name = parts.pop().unwrap_or("");
                let mods: Vec<_> = MODS.iter().filter(|m| parts.contains(&m.0)).collect();
                match code(&name.to_lowercase()) {
                    Some(k) => press(&mods, k)?,
                    None => eprintln!("yami-dev input: no key {name}"),
                }
            }
            // модификатор держат, пока двигают мышь: keydown alt … keyup alt
            "keydown" | "keyup" => match MODS.iter().find(|m| m.0 == rest.trim()) {
                Some(m) => {
                    let on = cmd == "keydown";
                    kb.key(now(), m.1, on as u32);
                    kb.modifiers(if on { m.2 } else { 0 }, 0, 0, 0);
                }
                None => eprintln!("yami-dev input: no modifier {rest}"),
            },
            "text" => {
                for c in rest.chars() {
                    let mods: Vec<_> = MODS.iter().filter(|m| c.is_ascii_uppercase() && m.0 == "shift").collect();
                    let name = if c == ' ' { "space".into() } else { c.to_ascii_lowercase().to_string() };
                    if let Some(k) = code(&name) {
                        press(&mods, k)?;
                    }
                }
            }
            "sleep" => nap(rest.trim().parse().unwrap_or(0)),
            _ => eprintln!("yami-dev input: what is «{cmd}»?"),
        }
        queue.roundtrip(&mut S)?;
        println!("ok");
    }
    Ok(())
}
