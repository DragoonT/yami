// Порталы: кто открывает программам «сохранить как», «выбрать файл» и показ экрана. Решает файл
// ~/.config/xdg-desktop-portal/<рабочий стол>-portals.conf; пишем его, только если это разрешено в настройках
// и файл наш (первая строка «# yami:»). xdg-desktop-portal читает его один раз, при запуске: сменился файл —
// службу надо перезапустить, иначе до следующего входа диалоги открывает прежняя программа.

use crate::agents::AgentsCfg;
use crate::app::{App, Msg, State};
use crate::comp::Comp;
use crate::config::Settings;
use crate::gfx::R;
use crate::settings::title;
use crate::ui::{Act, Tone, Ui};
use std::path::PathBuf;

const HEAD: &str = "# yami: written by yami-shell (settings → services); edit it there or in ~/.config/yami/shell.json";

fn dir() -> PathBuf {
    crate::config::config_dir().join("xdg-desktop-portal")
}

/// диалоги файлов показывает yami-files: включено и модуль стоит
fn files_on(s: &Settings) -> bool {
    s.manage_portals && s.portal_files && crate::proc::have("yami-files")
}

/// чей портал Secret стоит в системе: gnome-keyring, а нет его — KWallet, oo7 и любой другой (не навязывать
/// связку GNOME тому, у кого своя)
fn secret() -> String {
    let mut dirs: Vec<PathBuf> = std::env::var("XDG_DATA_DIRS").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into()).split(':').map(PathBuf::from).collect();
    dirs.push("/run/current-system/sw/share".into());
    let mut names = vec![];
    for d in dirs {
        for e in std::fs::read_dir(d.join("xdg-desktop-portal/portals")).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "portal") && std::fs::read_to_string(&p).is_ok_and(|t| t.contains("org.freedesktop.impl.portal.Secret")) {
                names.extend(p.file_stem().map(|n| n.to_string_lossy().into_owned()));
            }
        }
    }
    secret_of(names)
}

fn secret_of(mut names: Vec<String>) -> String {
    names.retain(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)));
    names.sort();
    if names.is_empty() || names.iter().any(|n| n == "gnome-keyring") { "gnome-keyring".into() } else { names.swap_remove(0) }
}

/// содержимое файла для рабочего стола. У niri показ экрана — yami-agents или GNOME, остальное как в самом
/// niri. У остальных экран и снимки — их собственный портал `own` (xdg-desktop-portal-hyprland, -wlr).
/// Глобальные клавиши приложений (рация Discord) под niri и Hyprland — yami-agents
fn conf(s: &Settings, own: Option<&str>) -> String {
    let ag = AgentsCfg::load();
    let agents = crate::proc::have("yami-agents");
    let fc = if files_on(s) { "yami;gtk;" } else { "gtk;" };
    let keys = ag.shortcuts && agents;
    let p = "org.freedesktop.impl.portal";
    let secret = secret();
    match own {
        None => {
            let sc = if ag.screencast && agents { "yami-agents;gnome;" } else { "gnome;" };
            let gs = if keys { format!("{p}.GlobalShortcuts=yami-agents;\n") } else { String::new() };
            format!("{HEAD}\n# file dialogs come from yami-files, the screen-share picker from yami-agents;\n# the rest as niri ships it\n[preferred]\ndefault=gnome;gtk;\n{p}.Access=gtk;\n{p}.Notification=gtk;\n{p}.Secret={secret};\n{p}.FileChooser={fc}\n{p}.ScreenCast={sc}\n{gs}")
        }
        Some(own) => {
            let gs = if own == "hyprland" && keys { format!("{p}.GlobalShortcuts=yami-agents;{own};\n") } else { String::new() };
            format!("{HEAD}\n# file dialogs come from yami-files; screen sharing and the rest as {own} ships it\n[preferred]\ndefault={own};gtk;\n{p}.Secret={secret};\n{p}.FileChooser={fc}\n{gs}")
        }
    }
}

/// имя рабочего стола этого сеанса, как его ищет xdg-desktop-portal: первое из XDG_CURRENT_DESKTOP
fn desktop() -> Option<String> {
    let d = std::env::var("XDG_CURRENT_DESKTOP").ok()?;
    let n = d.split(':').next()?.to_ascii_lowercase();
    (!n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))).then_some(n)
}

/// где лежат описания порталов
fn portal_dirs() -> Vec<PathBuf> {
    let data = std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    data.split(':').filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("xdg-desktop-portal/portals")).collect()
}

/// портал экрана стола `d`: свой, если он у него есть (umbriel), иначе общий для wlroots
fn own_portal(d: &str, have: impl Fn(&str) -> bool) -> String {
    if have(d) { d.into() } else { "wlr".into() }
}

/// файл, который решает в этом сеансе
fn active() -> PathBuf {
    let name = match crate::comp::running() {
        Comp::Niri => "niri".to_string(),
        Comp::Hyprland => "hyprland".into(),
        c => desktop().unwrap_or_else(|| if c == Comp::Sway { "sway".into() } else { "wlroots".into() }),
    };
    dir().join(format!("{name}-portals.conf"))
}

fn ours(p: &std::path::Path) -> bool {
    std::fs::read_to_string(p).is_ok_and(|t| t.starts_with("# yami:"))
}

/// свои файлы порталов, что лежат сейчас
pub fn ours_list() -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir()) else { return vec![] };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with("-portals.conf") && ours(p)).collect();
    v.sort();
    v
}

/// убрать все свои файлы порталов; чужие остаются. true — что-то убрали
pub fn remove_ours() -> bool {
    ours_list().iter().filter(|p| std::fs::remove_file(p).is_ok()).count() > 0
}

/// привести файлы порталов к настройкам; true — файл этого сеанса изменился и службе нужен перезапуск
pub fn write(s: &Settings) -> bool {
    let act = active();
    if !s.manage_portals {
        return remove_ours();
    }
    let mut files: Vec<(String, Option<String>)> = vec![("niri".to_string(), None)];
    if crate::hyprcfg::wanted() {
        files.push(("hyprland".into(), Some("hyprland".into())));
    }
    if crate::comp::running() == Comp::Sway || crate::comp::installed("sway") {
        files.push(("sway".into(), Some("wlr".into())));
    }
    // labwc, wayfire, river и прочие на wlroots
    if let (Comp::Other, Some(d)) = (crate::comp::running(), desktop()) {
        if !files.iter().any(|f| f.0 == d) {
            let own = own_portal(&d, |n| portal_dirs().iter().any(|p| p.join(format!("{n}.portal")).is_file()));
            files.push((d.clone(), Some(own)));
        }
    }
    let mut changed = false;
    for (name, own) in files {
        let p = dir().join(format!("{name}-portals.conf"));
        let text = conf(s, own.as_deref());
        // без наших бэкендов новый файл не заводим; тот же текст не переписываем (сюда приходит каждая настройка)
        let mine = match std::fs::read_to_string(&p) {
            Ok(t) => t.starts_with("# yami:") && t != text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => crate::proc::have("yami-files") || crate::proc::have("yami-agents"),
            Err(_) => false,
        };
        if mine {
            let _ = std::fs::create_dir_all(dir());
            changed |= crate::config::write_atomic(&p, &text).is_ok() && p == act;
        }
    }
    changed
}

/// переменные для программ, которые без просьбы портал не зовут: GTK 3 и Firefox, GTK 4
pub fn env(s: &Settings) -> &'static [(&'static str, &'static str)] {
    if files_on(s) { &[("GTK_USE_PORTAL", "1"), ("GDK_DEBUG", "portals")] } else { &[] }
}

/// xdg-desktop-portal запущен раньше, чем записан его файл: работает по старому
pub fn stale() -> bool {
    let p = active();
    if !ours(&p) {
        return false;
    }
    let Some(wrote) = std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()) else { return false };
    started().is_some_and(|t| t < wrote.as_secs())
}

/// когда запущен свой xdg-desktop-portal, секунды от 1970
fn started() -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: без аргументов и побочных действий
    let uid = unsafe { libc::getuid() };
    let pid = std::fs::read_dir("/proc").ok()?.flatten().find(|e| {
        e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit())
            && e.metadata().is_ok_and(|m| m.uid() == uid)
            && std::fs::read(e.path().join("cmdline")).is_ok_and(|c| c.split(|b| *b == 0).next().is_some_and(|a| a.ends_with(b"/xdg-desktop-portal")))
    })?;
    let stat = std::fs::read_to_string(pid.path().join("stat")).ok()?;
    let ticks: u64 = stat.rsplit_once(')')?.1.split_whitespace().nth(19)?.parse().ok()?;
    let boot: u64 = std::fs::read_to_string("/proc/stat").ok()?.lines().find_map(|l| l.strip_prefix("btime "))?.trim().parse().ok()?;
    // SAFETY: sysconf только читает константу
    Some(boot + ticks / unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as u64)
}

impl App {
    /// записать файлы порталов и, если служба работает по старым, перезапустить её
    pub fn portals_sync(&mut self) {
        if write(&self.st.set) {
            self.portals_late = true;
        }
        self.portals_apply();
    }

    /// при старте: файл мог смениться без шелла (обновление, `yami portals`) или до перезапуска службы не дошло.
    /// Сам перезапуск — из тика: идущие трансляции niri называет не сразу, и показ экрана оборвался бы
    pub fn portals_start(&mut self) {
        self.portals_late = write(&self.st.set) || stale();
    }

    pub fn portals_tick(&mut self) {
        if self.portals_late && self.st.started.elapsed().as_secs() >= 5 {
            self.portals_apply();
        }
    }

    /// перезапуск обрывает идущую трансляцию экрана: ждём, пока она кончится (casts_changed зовёт сюда же)
    pub fn portals_apply(&mut self) {
        if !self.portals_late || !self.st.niri.casts.is_empty() {
            return;
        }
        self.portals_late = false;
        let _ = std::thread::Builder::new().name("portals".into()).spawn(|| {
            use std::process::{Command, Stdio};
            // бэкенды из новых файлов .portal шина узнаёт только после перечитывания
            for argv in [&["busctl", "--user", "call", "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "ReloadConfig"][..], &["systemctl", "--user", "try-restart", "xdg-desktop-portal.service"][..]] {
                let _ = Command::new(argv[0]).args(&argv[1..]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
            }
        });
    }

    /// «проверить»: попросить у портала «сохранить как», как это делает браузер
    pub fn portals_test(&mut self) {
        if self.st.portal_test == Some(Test::Open) {
            return;
        }
        self.st.portal_test = Some(Test::Open);
        let tx = self.tx.clone();
        let _ = std::thread::Builder::new().name("portal-test".into()).spawn(move || {
            let r = match ask() {
                Ok(()) => Test::Fine,
                Err(e) => {
                    log_warn!("screen sharing test: {e}");
                    Test::Failed(e.to_string())
                }
            };
            let _ = tx.send(Msg::PortalTest(r));
        });
    }
}

/// чем кончилась проверка диалога
#[derive(Clone, PartialEq, Debug)]
pub enum Test {
    Open,
    Fine,
    Failed(String),
}

/// открыть диалог сохранения через портал и дождаться, пока его закроют. Файл при этом не создаётся
fn ask() -> zbus::Result<()> {
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
    type Opts = std::collections::HashMap<String, OwnedValue>;
    let c = zbus::blocking::Connection::session()?;
    let mut o: std::collections::HashMap<&str, Value> = std::collections::HashMap::new();
    o.insert("current_name", Value::from("yami.txt"));
    let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).interface("org.freedesktop.portal.Request")?.member("Response")?.build();
    let it = zbus::blocking::MessageIterator::for_match_rule(rule, &c, Some(8))?;
    let m = c.call_method(Some("org.freedesktop.portal.Desktop"), "/org/freedesktop/portal/desktop", Some("org.freedesktop.portal.FileChooser"), "SaveFile", &("", "yami", o))?;
    let req: OwnedObjectPath = m.body().deserialize()?;
    for m in it {
        let m = m?;
        if m.header().path().is_some_and(|p| *p == *req) {
            // 0 — выбрали, 1 — закрыли сами, 2 — диалог не открылся
            let (code, _): (u32, Opts) = m.body().deserialize()?;
            return if code < 2 { Ok(()) } else { Err(zbus::Error::Failure("the dialog did not open".into())) };
        }
    }
    Err(zbus::Error::Failure("the bus closed".into()))
}

/// настройки → службы → «порталы»
pub fn section(ui: &mut Ui, st: &State, ag: &AgentsCfg, b: R) -> i32 {
    let (s, here, t) = (&st.set, st.mods_here, ui.t);
    let half = (b.w - 20) / 2;
    let x2 = b.x + half + 20;
    let mut y = title(ui, b.x, b.y, b.w, "порталы");
    let mut x = b.x;
    if here.files {
        ui.toggle(R::new(x, y, half, 40), "диалог файлов yami-files", "«открыть» и «сохранить как»", s.manage_portals && s.portal_files, Act::SBool("portal_files"));
        x = x2;
    }
    if here.agents && s.manage_portals {
        ui.toggle(R::new(x, y, half, 40), "выбор экрана для трансляций", "выкл — окно GNOME", ag.screencast, Act::SBool("agent_cast"));
    }
    y += 46;
    ui.toggle(R::new(b.x, y, half, 40), "управлять файлами порталов", "выкл — порталы настраиваешь сам", s.manage_portals, Act::SBool("manage_portals"));
    if here.files && s.manage_portals && s.portal_files {
        ui.button(R::new(x2, y + 6, 120, 28), "проверить", "folder", Tone::Plain, st.portal_test == Some(Test::Open), st.portal_test != Some(Test::Open), Act::SCycle("portal_test"));
        let r = R::new(x2 + 130, y, half - 130, 40);
        let say = match &st.portal_test {
            None => None,
            Some(Test::Open) => Some(("диалог открыт — закрой его", t.text_dim)),
            Some(Test::Fine) => Some(("портал отвечает", t.text_hi)),
            Some(Test::Failed(e)) => Some((e.as_str(), t.ember)),
        };
        if let Some((what, c)) = say {
            ui.wrap(crate::font::PX, r, what, c, 2);
        }
    }
    y += 46;
    // свой файл человека сильнее настроек: сказать об этом, а не молчать
    let p = active();
    if s.manage_portals && p.exists() && !st.portal_ours {
        let f = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        ui.wrap(crate::font::PX, R::new(b.x, y - 4, b.w, 36), &crate::tf!("решает твой файл {}: yami его не меняет. Впиши в [preferred] строку org.freedesktop.impl.portal.FileChooser=yami;gtk;", "your own {} decides: yami leaves it alone. Add org.freedesktop.impl.portal.FileChooser=yami;gtk; under [preferred]", "o seu {} decide: o yami não o altera. Adicione org.freedesktop.impl.portal.FileChooser=yami;gtk; em [preferred]", f), t.ember, 2);
        y += 40;
    }
    y
}

/// файл порталов этого сеанса наш или его ещё нет
pub fn is_ours() -> bool {
    let p = active();
    !p.exists() || ours(&p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_portal_is_the_one_there_is() {
        let v = |x: &[&str]| secret_of(x.iter().map(|s| s.to_string()).collect());
        assert_eq!(v(&[]), "gnome-keyring");
        assert_eq!(v(&["kwallet", "gnome-keyring"]), "gnome-keyring");
        assert_eq!(v(&["oo7-portal", "bad;name"]), "oo7-portal");
    }

    #[test]
    fn a_compositor_with_a_portal_of_its_own_keeps_it() {
        let have = |n: &str| n == "umbriel";
        assert_eq!((own_portal("umbriel", have).as_str(), own_portal("labwc", have).as_str()), ("umbriel", "wlr"));
    }

    #[test]
    fn the_switch_decides_who_opens_file_dialogs() {
        let mut s = Settings { manage_portals: false, portal_files: true, ..Default::default() };
        assert!(env(&s).is_empty() && conf(&s, None).contains("FileChooser=gtk;"));
        // одно нажатие включает и файл порталов, следующее выключает только диалог
        assert!(crate::agents::toggle(&mut s, "portal_files") && s.manage_portals && s.portal_files);
        assert!(crate::agents::toggle(&mut s, "portal_files") && s.manage_portals && !s.portal_files);
        // у каждого стола остальное — своё
        assert!(conf(&s, Some("hyprland")).contains("default=hyprland;gtk;") && conf(&s, None).contains("default=gnome;gtk;"));
        assert!(conf(&s, Some("wlr")).starts_with("# yami:"));
    }
}
