// YAMI // шелл для Wayland на Rust (niri, Hyprland, sway, wlroots): бар, лаунчер, буфер, питание, настройки, уведомления,
// трей, всплывашки (календарь, звук, сеть, bluetooth, система), виджеты рабочего стола,
// заголовки окон в режиме «стол», блокировка. Рисует сам, пикселями, в shm — без тулкитов.
//
//   yami-shell                запустить (так зовёт niri)
//   yami <команда>            то же, что yami-shell <команда>: справка — `yami help` (cmd.rs)

pub use yami_px::time as clock;
pub use yami_px::{font, gfx, icons, theme};

// eprintln! здесь — свой: команда в терминале пишет как обычно, а шелл в фоне — в общий журнал
// (yami_px::log). Точнее — log_error! log_warn! log_info! log_debug!
macro_rules! eprintln {
    ($($a:tt)*) => { yami_px::log_eprintln!($($a)*) };
}
#[macro_use(log_debug, log_error, log_info, log_warn)]
extern crate yami_px;

mod liquid;
mod shelf;
mod agents;
mod animtab;
mod app;
mod profile;
mod dialfont;
mod hometab;
mod iconsets;
mod newstab;
mod setsearch;
mod spin;
mod restyle;
mod displays;
mod audio;
mod backups;
mod bar;
mod bartab;
mod bathist;
mod bright;
mod bttab;
mod sleep;
mod camera;
mod privacy;
mod recmod;
mod catalog;
mod bundle;
mod calc;
mod cli;
mod clean;
mod click;
mod comp;
mod compcfg;
mod cmd;
mod dbus;
mod ddc;
mod desktop;
mod deskops;
mod dnd;
mod dirs;
mod doctor;
mod dock;
mod craft;
mod scour;
mod squeeze;
mod jail;
mod dockset;
mod fileops;
mod dropper;
mod emoji;
mod festive;
mod finger;
mod flow;
mod fontfiles;
mod fonttab;
mod gameboost;
mod games;
mod gyro;
mod hw;
mod hypr;
mod hypr_borders;
mod hyprcfg;
mod hyprkeys;
mod i18n;
mod config;
mod control;
mod cover;
mod curtain;
mod cutout;
mod ipc;
mod keys;
mod launcher;
mod launchlook;
mod lift;
mod logs;
mod logtab;
mod lite;
mod lyrfind;
mod lyrics;
mod lock;
mod login;
mod maskedit;
mod media;
mod music;
mod musictab;
mod player;
mod menu;
mod msgs;
mod net;
mod nettab;
mod niri;
mod niricfg;
mod notif;
mod need;
mod night;
mod pam;
mod phone;
mod phonetab;
mod outside;
mod panels;
mod glide;
mod input;
mod prefs;
mod proc;
mod qr;
mod render;
mod wayland;
mod plugins;
mod recolor;
mod recolor_apps;
mod recolor_art;
mod recolor_data;
mod recolor_extra;
mod recolor_math;
mod recolor_tpl;
mod reply;
mod report;
mod popups;
mod portals;
mod power;
mod session;
mod setclick;
mod settabs;
mod skwd;
mod scene;
mod songtext;
mod spectrum;
mod screenmap;
mod settings;
mod shot;
mod shotcfg;
mod soundtab;
mod sway;
mod sys;
mod tick;
mod timer;
mod titles;
mod ui;
mod update;
mod updtab;
mod upinstall;
mod viz;
mod wall;
mod wallobj;
mod walls;
mod workspaces;
mod tasks;
mod themetab;
mod wave;
mod weather;
mod welcome;
mod widgets;
mod windrag;
mod winanim;
mod winlook;
mod wizinst;
mod wizpages;
mod wlr;

fn main() {
    // sudo спрашивает пароль для установки модулей из первой настройки (wizinst.rs)
    if wizinst::askpass() {
        return;
    }
    // большие буферы (обои, скриншоты, обложки) — сразу через mmap и обратно системе при
    // освобождении: иначе glibc поднимает порог и держит их в куче нитей после каждого декода
    // (musl так не делает, и настроек этих у него нет)
    #[cfg(target_env = "gnu")]
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, 256 << 10);
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }
    let args: Vec<String> = std::env::args().collect();
    // `yami` (ссылка на этот бинарь) без команды — справка; `yami-shell` без команды — шелл
    let me = args.first().map(|a| a.rsplit('/').next().unwrap_or(a).to_string()).unwrap_or_default();
    if args.len() == 1 && me != "yami" {
        app::run();
        return;
    }
    std::process::exit(cmd::run(&args[1..], &me))
}
