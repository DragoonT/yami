// Что yami пишет за пределами своих папок (~/.config/yami, ~/.local/{share,state}/yami) и чем это выключается.
// Без согласия человека снаружи нет ничего: каждая строка здесь — включённый им переключатель. Список — в
// настройках (система → копии) и в `yami outside`; `yami outside off` отпускает всё разом.
//
// Новая правка чужого файла обязана появиться в traces(): иначе её не видно и не убрать.

use crate::config::Settings;

/// один след снаружи
pub struct Trace {
    /// что это: имя программы или части
    pub what: String,
    /// где лежит, как это пишут люди
    pub path: String,
    /// что именно там наше
    pub how: String,
}

/// файлы программ из «цвета → программы» (config::THEME_APPS): куда смотреть
fn app_path(id: &str) -> Option<&'static str> {
    Some(match id {
        "gtk" => "~/.config/gtk-3.0, ~/.config/gtk-4.0, gsettings",
        "qt" => "~/.config/qt6ct",
        "kitty" => "~/.config/kitty",
        "ghostty" => "~/.config/ghostty",
        "foot" => "~/.config/foot",
        "fastfetch" => "~/.config/fastfetch",
        "btop" => "~/.config/btop",
        "cava" => "~/.config/cava",
        "starship" => "~/.config/starship.toml",
        "mangohud" => "~/.config/MangoHud",
        "alacritty" => "~/.config/alacritty",
        "fuzzel" => "~/.config/fuzzel",
        "tmux" => "~/.config/tmux",
        "firefox" => "…/chrome/userChrome.css, user.js",
        "nvim" => "~/.config/nvim/colors",
        "zed" => "~/.config/zed/themes",
        "vscode" => "~/.vscode/extensions",
        "yazi" => "~/.config/yazi/flavors",
        "bat" => "~/.config/bat/themes",
        "discord" => "~/.config/{Vencord,vesktop,…}/themes",
        "spicetify" => "~/.config/spicetify/Themes",
        // пишутся в папки yami: снаружи их нет
        "niri" | "hyprland" | "telegram" => return None,
        _ => "?",
    })
}

pub fn traces(s: &Settings) -> Vec<Trace> {
    let mut v = vec![];
    let line = crate::tf!("одна строка include, остальное твоё", "one include line, the rest is yours", "uma linha de include, o resto é seu");
    for (name, st) in [("niri", crate::niricfg::status()), ("Hyprland", crate::hyprcfg::status())] {
        if st.connected {
            v.push(Trace { what: name.into(), path: yami_px::paths::pretty(&st.path), how: line.clone() });
        }
    }
    for (id, name, how) in crate::config::THEME_APPS.iter().filter(|a| s.theme_enabled(a.0)) {
        let Some(path) = app_path(id) else { continue };
        v.push(Trace { what: crate::i18n::tr(name).to_string(), path: path.into(), how: crate::i18n::tr(how).to_string() });
    }
    if s.cursor != "system" {
        v.push(Trace { what: crate::tf!("курсор", "cursor", "cursor"), path: "~/.local/share/icons/default".into(), how: s.cursor.clone() });
    }
    for p in crate::portals::ours_list() {
        v.push(Trace { what: crate::tf!("порталы", "portals", "portais"), path: yami_px::paths::pretty(&p), how: crate::tf!("файл целиком", "the whole file", "o arquivo inteiro") });
    }
    v
}

/// отпустить всё, что снаружи: настройки выключены, правки убраны. Прежнее состояние — в «копиях».
/// comp — и строку в конфиге композитора: с ней уйдут и клавиши yami
pub fn off(comp: bool) -> Result<String, String> {
    crate::backups::make("manual", "outside off", u32::MAX as usize)?;
    let mut s = Settings::load();
    s.theme_apps.clear();
    s.cursor = "system".into();
    s.manage_portals = false;
    crate::config::save_preserving_unknown(&s).map_err(|e| e.to_string())?;
    crate::portals::write(&s);
    crate::proc::recolor_run(&["--revert".as_ref()]);
    if comp {
        crate::niricfg::disconnect()?;
        crate::hyprcfg::disconnect()?;
    }
    Ok(crate::tf!("чужие конфиги отпущены: прежнее — в копиях", "outside configs released: what was there is in the backups", "configurações externas liberadas: o anterior está nas cópias"))
}

/// `yami outside [off [--all]]`
pub fn cli(y: &crate::cmd::Sty, args: &[&str]) -> i32 {
    match args {
        [] | ["list"] => {
            let l = traces(&Settings::load());
            y.section(&crate::tf!("yami вне своих папок", "yami outside its own folders", "yami fora das próprias pastas"));
            if l.is_empty() {
                println!("   {}", y.dim(&crate::tf!("ничего", "nothing", "nada")));
                return 0;
            }
            for t in &l {
                println!("   {:<14} {}  {}", t.what, t.path, y.dim(&t.how));
            }
            println!("\n   {}", y.dim(&crate::tf!("отпустить всё, кроме композитора: yami outside off; вместе с ним: yami outside off --all", "let go of all but the compositor: yami outside off; with it: yami outside off --all", "soltar tudo menos o compositor: yami outside off; com ele: yami outside off --all")));
            0
        }
        ["off"] | ["off", "--all"] => match off(args.len() == 2) {
            Ok(m) => {
                println!(" {} {m}", y.ok("✓"));
                0
            }
            Err(e) => {
                eprintln!(" {} {e}", y.bad("✕"));
                1
            }
        },
        _ => {
            eprintln!("yami outside [off [--all]]");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_restyled_app_names_its_files() {
        // программа без пути в списке — след, который человеку не найти
        let line = |t: &Trace| matches!(t.what.as_str(), "niri" | "Hyprland" | "порталы" | "portals");
        assert!(traces(&Settings::default()).iter().all(line), "the defaults must not touch other programs");
        for (id, ..) in crate::config::THEME_APPS {
            assert_ne!(app_path(id), Some("?"), "{id}: no path in outside::app_path");
        }
    }
}
