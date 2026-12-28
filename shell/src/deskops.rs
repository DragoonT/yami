// Рабочий стол — действия: щелчки и рамка, перетаскивание, клавиши, меню, операции с файлами и отмена.
// Диск трогает только нить (desk_job): копия на гигабайт или спящий диск не останавливают шелл.

use crate::app::{App, Msg, SKind};
use crate::click::RMB;
use crate::desktop::*;
use crate::fileops;
use crate::menu::{MAct, MItem, MenuState};
use crate::ui::Field;
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
use std::path::{Path, PathBuf};

/// сколько последних действий помнит Ctrl+Z
const UNDO: usize = 20;

/// итог операции: что вернуть отменой, новые имена на столе, первая ошибка
#[derive(Default)]
pub struct Done {
    pub undo: Undo,
    pub made: Vec<PathBuf>,
    pub trash: bool,
    /// клетка стола, куда бросили
    pub at: Option<(i32, i32)>,
    pub err: Option<String>,
}

impl Done {
    fn fail(&mut self, p: &Path, e: impl std::fmt::Display) {
        let name = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy();
        self.err.get_or_insert_with(|| format!("{name}: {e}"));
    }
}

/// ярлык программы на стол: исполняемый — его сделал сам человек
fn create_shortcut(dir: &Path, app: &yami_px::icons::App) -> std::io::Result<PathBuf> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let stem: String = app.id.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect();
    let line = |s: &str| s.replace(['\n', '\r'], " ");
    let text = format!("[Desktop Entry]\nType=Application\nName={}\nExec={}\nIcon={}\nTerminal={}\n", line(&app.name), line(&app.exec), line(&app.icon), app.terminal);
    fileops::with_free_name(dir, &format!("{stem}.desktop"), |p| std::fs::File::options().write(true).create_new(true).mode(0o755).open(p)?.write_all(text.as_bytes()))
}

fn key_of(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// от начала имени до расширения: при переименовании выделено оно, а не «.txt»
pub(crate) fn stem_len(name: &str, dir: bool) -> usize {
    let cut = if dir { None } else { name.rfind('.').filter(|i| *i > 0) };
    name[..cut.unwrap_or(name.len())].chars().count()
}

impl App {
    /// сделать `job` в нити; итог придёт в desk_done
    fn desk_job(&mut self, job: impl FnOnce(&mut Done) + Send + 'static) {
        let tx = self.tx.clone();
        let _ = std::thread::Builder::new().name("desk-job".into()).spawn(move || {
            let mut d = Done::default();
            job(&mut d);
            let _ = tx.send(Msg::DeskDone(d));
        });
    }

    pub fn desk_done(&mut self, d: Done) {
        if let Some(e) = &d.err {
            self.toast_note("не вышло", e);
        }
        if !d.undo.is_empty() {
            let u = &mut self.st.desk.undo;
            u.push(d.undo);
            let extra = u.len().saturating_sub(UNDO);
            u.drain(..extra);
        }
        // удаление наполняет корзину, отмена — опустошает
        let full = d.trash || trash_has_files();
        if full != self.st.trash_full {
            self.st.trash_full = full;
            self.sync_dock();
            self.dirty(&SKind::Dock);
        }
        let desk = &mut self.st.desk;
        // брошенное и вставленное на стол — выделено
        let made: Vec<PathBuf> = d.made.into_iter().filter(|p| p.parent() == Some(desk.dir.as_path())).collect();
        if !made.is_empty() {
            desk.sel = made.iter().map(|p| key_of(p)).collect();
            if let Some(at) = d.at {
                self.desk_place(&made, at);
            }
        }
        self.desktop_reload();
        self.dirty(&SKind::Desktop);
    }

    /// поставить файлы стола у клетки `at`: место указано одно, остальные — рядом
    pub fn desk_place(&mut self, files: &[PathBuf], at: (i32, i32)) {
        if files.is_empty() {
            return;
        }
        let g = self.desk_grid();
        let keys: Vec<String> = files.iter().map(|p| key_of(p)).collect();
        let d = &mut self.st.desk;
        let mut used: Vec<(i32, i32)> = d.placed.iter().filter(|(k, _)| !keys.contains(k)).map(|(_, c)| *c).collect();
        for k in keys {
            let Some(c) = g.nearest(at, |c| !used.contains(&c)) else { break };
            used.push(c);
            d.pos.insert(k, c);
        }
        save_positions(&d.pos);
        self.desktop_relayout();
        self.dirty(&SKind::Desktop);
    }

    // ── мышь ────────────────────────────────────────────────────────────────
    pub fn desktop_click(&mut self, key: Option<String>, button: u32, double: bool, out: &str, x: i32, y: i32) {
        self.close_menu();
        self.close_popup();
        self.st.desk.want = None;
        if self.st.desk.renaming.as_ref().is_some_and(|(k, _)| key.as_ref() != Some(k)) {
            self.desktop_rename_commit();
        }
        let (ctrl, shift) = (self.mods.ctrl, self.mods.shift);
        let d = &mut self.st.desk;
        match key {
            None => {
                if !ctrl && !shift {
                    d.sel.clear();
                    (d.cur, d.anchor) = (None, None);
                }
                if button == RMB {
                    self.open_desktop_bg_menu(out, x, y);
                }
            }
            Some(k) if button == RMB => {
                if !d.sel.contains(&k) {
                    d.select_one(&k);
                }
                self.open_desktop_item_menu(&k, out, x, y);
            }
            Some(k) if ctrl => {
                if !d.sel.remove(&k) {
                    d.sel.insert(k.clone());
                }
                (d.cur, d.anchor) = (Some(k.clone()), Some(k));
            }
            Some(k) if shift => self.desk_range(&k),
            Some(k) => {
                d.select_one(&k);
                if double || self.st.set.desk_single_click {
                    self.desktop_open_item(&k, (x, y));
                }
            }
        }
        self.dirty(&SKind::Desktop);
    }

    /// Shift: всё от края выделения до этого значка — в порядке раскладки
    fn desk_range(&mut self, to: &str) {
        let top = self.st.set.desk_align == "top";
        let d = &mut self.st.desk;
        let from = d.anchor.clone().unwrap_or_else(|| to.into());
        let ord = |c: &(i32, i32)| if top { (c.1, c.0) } else { *c };
        if let (Some(a), Some(b)) = (d.placed.get(&from).map(ord), d.placed.get(to).map(ord)) {
            d.sel = d.placed.iter().filter(|(_, c)| (a.min(b)..=a.max(b)).contains(&ord(c))).map(|(k, _)| k.clone()).collect();
        }
        (d.cur, d.anchor) = (Some(to.into()), Some(from));
    }

    /// рамка от пустого места: что она накрыла, то и выделено
    pub fn desk_band(&mut self, from: (f64, f64), x: f64, y: f64) {
        if self.st.desk.renaming.is_some() {
            self.desktop_rename_commit();
        }
        let keep = self.mods.ctrl || self.mods.shift;
        let g = self.desk_grid();
        let d = &mut self.st.desk;
        let base = if keep { d.sel.clone() } else { Default::default() };
        let b = d.band.get_or_insert_with(|| Band { from: (from.0 as i32, from.1 as i32), to: (0, 0), base });
        b.to = (x as i32, y as i32);
        let r = band_rect(b);
        let hit = |c: &(i32, i32)| {
            let q = g.rect(*c);
            // задеть надо сам значок, а не пустые поля клетки
            !crate::gfx::R::new(q.x + 10, q.y + 6, q.w - 20, q.h - 12).inter(&r).empty()
        };
        d.sel = d.placed.iter().filter(|(_, c)| hit(c)).map(|(k, _)| k.clone()).chain(b.base.iter().cloned()).collect();
        // рамка начала новое выделение: прежний значок больше не «в фокусе»
        d.cur = d.cur.take().filter(|k| d.sel.contains(k));
        self.dirty(&SKind::Desktop);
    }

    pub fn desk_band_end(&mut self) {
        self.st.desk.band = None;
        self.dirty(&SKind::Desktop);
    }

    /// значок потянули: в руке вся выделенная группа. Протокол есть — дальше ведёт композитор, и файлы
    /// можно отдать в чужое окно; нет — двигаем внутри стола
    pub fn desktop_drag(&mut self, key: &str, press: (f64, f64), x: f64, y: f64) {
        if self.st.desk.renaming.is_some() {
            return;
        }
        if self.st.desk.drag.is_none() {
            let d = &mut self.st.desk;
            if !d.sel.contains(key) {
                d.select_one(key);
            }
            let keys: Vec<String> = d.items.iter().filter(|i| d.sel.contains(&i.key)).map(|i| i.key.clone()).collect();
            let at = |p: (f64, f64)| (p.0 as i32, p.1 as i32);
            d.drag = Some(DeskDrag { keys, grab: key.into(), press: at(press), at: at((x, y)), over: true, native: false });
            if self.dnd_start() {
                return;
            }
        }
        self.desk_drag_to(x, y);
    }

    /// курсор с грузом над столом
    pub fn desk_drag_to(&mut self, x: f64, y: f64) {
        if let Some(d) = self.st.desk.drag.as_mut() {
            (d.at, d.over) = ((x as i32, y as i32), true);
            self.dirty(&SKind::Desktop);
        }
    }

    /// отпустили над столом свои значки: в папку, в корзину, программе — или на новое место
    pub fn desktop_drag_end(&mut self) {
        let Some(x) = self.st.desk.drag.take() else { return };
        self.dirty(&SKind::Desktop);
        if !x.over {
            return;
        }
        let g = self.desk_grid();
        if let Some(k) = drop_target(&self.st, g, &x) {
            let files = x.keys.iter().filter_map(|k| self.st.desk.item(k)).filter(|i| !i.system()).map(|i| i.path.clone()).collect();
            return self.desk_drop_on(&k, files, true);
        }
        let to = g.cell_at(x.at.0, x.at.1);
        let d = &mut self.st.desk;
        let Some(from) = d.placed.get(&x.grab).copied() else { return };
        let plan = plan_move(&d.placed, &x.keys, (to.0 - from.0, to.1 - from.1), g);
        d.pos.extend(plan);
        save_positions(&d.pos);
        self.desktop_relayout();
    }

    /// файлы бросили на значок `key`
    pub fn desk_drop_on(&mut self, key: &str, files: Vec<PathBuf>, mv: bool) {
        let Some(it) = self.st.desk.item(key).cloned() else { return };
        match it.kind {
            ItemKind::Dir | ItemKind::Home => self.desk_transfer(files, it.path, mv, None),
            ItemKind::Trash => self.desk_trash(files),
            ItemKind::DesktopApp { exec, terminal, trusted: true, .. } => self.open_files_with(&exec, terminal, &files),
            _ => {}
        }
    }

    pub fn open_files_with(&self, exec: &str, terminal: bool, files: &[PathBuf]) {
        for argv in yami_px::icons::exec_with(exec, files) {
            App::spawn(&if terminal { crate::proc::in_term(argv) } else { argv });
        }
    }

    /// положить файлы в папку: копией или переносом; `cell` — куда на столе
    pub fn desk_transfer(&mut self, files: Vec<PathBuf>, dir: PathBuf, mv: bool, cell: Option<(i32, i32)>) {
        if files.is_empty() {
            return;
        }
        self.desk_job(move |d| {
            d.at = cell;
            for f in files {
                match if mv { fileops::move_into(&f, &dir) } else { fileops::copy_into(&f, &dir) } {
                    Ok(p) => {
                        if mv && p != f {
                            d.undo.push((p.clone(), f));
                        }
                        d.made.push(p);
                    }
                    Err(e) => d.fail(&f, e),
                }
            }
        });
    }

    /// в корзину: значки тают на месте, вернуть — Ctrl+Z
    pub fn desk_trash(&mut self, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        let g = self.desk_grid();
        let d = &mut self.st.desk;
        for it in d.items.iter().filter(|i| files.contains(&i.path)) {
            if let Some(c) = d.placed.get(&it.key) {
                d.ghosts.push(Ghost { item: it.clone(), cell: g.rect(*c), at: std::time::Instant::now() });
            }
        }
        self.desk_job(move |d| {
            for f in files {
                match yami_px::trash::put(&f) {
                    Ok(p) => {
                        d.trash = true;
                        d.undo.push((p, f));
                    }
                    Err(yami_px::trash::PutErr::NoTrash) => d.fail(&f, crate::i18n::tr("на этом диске нет корзины")),
                    Err(yami_px::trash::PutErr::Io(e)) => d.fail(&f, e),
                }
            }
        });
    }

    /// очистить корзину — тоже в нити: на больших папках это секунды
    pub fn trash_wipe(&mut self) {
        let tx = self.tx.clone();
        // вернуть из пустой корзины нечего
        let trash = yami_px::trash::home_trash();
        self.st.desk.undo.retain(|u| !u.iter().any(|(now, _)| now.starts_with(&trash)));
        let _ = std::thread::Builder::new().name("trash".into()).spawn(move || {
            let _ = tx.send(Msg::TrashWiped(yami_px::trash::empty().err().map(|e| e.to_string())));
        });
    }

    fn desk_undo(&mut self) {
        let Some(u) = self.st.desk.undo.pop() else { return };
        self.desk_job(move |d| {
            for (now, was) in u.into_iter().rev() {
                match fileops::untrash(&now, &was) {
                    Ok(()) => d.made.push(was),
                    Err(e) => d.fail(&was, e),
                }
            }
        });
    }

    // ── открыть ─────────────────────────────────────────────────────────────
    pub fn desktop_open_item(&mut self, key: &str, at: (i32, i32)) {
        let Some(it) = self.st.desk.item(key).cloned() else { return };
        let path = it.path.to_string_lossy().into_owned();
        match it.kind {
            ItemKind::Home | ItemKind::Dir => App::open_dir(path),
            ItemKind::Trash => App::open_dir("trash:///".into()),
            // ссылка — только на сайт или файл: свою схему мог подставить кто угодно
            ItemKind::DesktopApp { url, .. } if !url.is_empty() => {
                if ["http://", "https://", "file://"].iter().any(|s| url.starts_with(s)) {
                    App::spawn(&["xdg-open".into(), url]);
                }
            }
            ItemKind::DesktopApp { exec, trusted: false, .. } => {
                // команда целиком, а не её приличное начало; невидимых и управляющих знаков в ней быть не должно
                let shown: Vec<char> = exec.chars().map(|c| if c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}') { '�' } else { c }).collect();
                let mut items: Vec<MItem> = shown.chunks(48).take(8).map(|c| MItem::head(&c.iter().collect::<String>())).collect();
                items.push(MItem::sep());
                // не поместилась — запускать вслепую не предлагаем, только показать
                if shown.len() <= 48 * 8 {
                    items.push(MItem::new("доверять и запустить", "check", MAct::DeskItemOp(key.into(), "trust")));
                }
                items.push(MItem::new("открыть как текст", "file", MAct::DeskItemOp(key.into(), "as_text")));
                let out = self.st.desk.out.clone();
                self.open_menu(MenuState::new(&out, at.0, at.1, "неизвестный ярлык запустит:", items));
            }
            ItemKind::DesktopApp { exec, terminal, .. } => {
                let argv = yami_px::icons::exec_argv(&exec);
                App::spawn(&if terminal { crate::proc::in_term(argv) } else { argv });
            }
            ItemKind::File { .. } => App::spawn(&["xdg-open".into(), path]),
        }
    }

    fn desk_open_all(&mut self) {
        // десяток окон разом открывают нарочно, сотню — случайно
        let keys: Vec<String> = self.st.desk.items.iter().filter(|i| self.st.desk.sel.contains(&i.key)).take(12).map(|i| i.key.clone()).collect();
        let g = self.desk_grid();
        for k in keys {
            let at = self.st.desk.placed.get(&k).map_or((0, 0), |c| (g.rect(*c).x + 20, g.rect(*c).y + 40));
            self.desktop_open_item(&k, at);
        }
    }

    // ── меню ────────────────────────────────────────────────────────────────
    fn open_desktop_bg_menu(&mut self, out: &str, x: i32, y: i32) {
        if self.st.apps.is_empty() {
            yami_px::icons::refresh_apps(&mut self.st.apps, &mut self.st.apps_stamp);
        }
        let op = |label: &str, icon: &str, op: &str| MItem::new(label, icon, MAct::DeskOp(op.into()));
        let (sort, align) = (&self.st.set.desk_sort, &self.st.set.desk_align);
        let mut new = vec![op("папка", "folder", "new_dir"), op("текстовый файл", "file", "new_file")];
        // шаблоны человека (~/Шаблоны, XDG_TEMPLATES_DIR)
        let templates = yami_px::paths::xdg_dir("TEMPLATES").filter(|d| *d != crate::config::home());
        let mut files: Vec<PathBuf> = templates.and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).take(12).collect();
        files.sort();
        if !files.is_empty() {
            new.push(MItem::sep());
            new.extend(files.iter().map(|p| op(&p.file_stem().unwrap_or_default().to_string_lossy(), "copy", &format!("template:{}", p.display()))));
        }
        let apps: Vec<MItem> = self.st.apps.iter().take(24).map(|a| MItem::new(&a.name, "", MAct::DeskApp(a.id.clone()))).collect();
        if !apps.is_empty() {
            new.extend([MItem::sep(), MItem::sub("ярлык программы", "plus", apps)]);
        }
        let chip = |v: &str, name: &str, cur: &str, key: &str| (crate::i18n::tr(name).to_string(), MAct::DeskOp(format!("{key}:{v}")), v == cur);
        let mut items = vec![MItem::sub("создать", "plus", new)];
        if self.clip_has_files() {
            items.push(op("вставить", "copy", "paste").key("Ctrl+V"));
        }
        if !self.st.desk.undo.is_empty() {
            items.push(op("отменить", "undo", "undo").key("Ctrl+Z"));
        }
        items.extend([
            MItem::sep(),
            MItem::chips("сортировка", vec![chip("name", "имя", sort, "sort"), chip("kind", "тип", sort, "sort"), chip("mtime", "дата", sort, "sort"), chip("size", "размер", sort, "sort")]),
            MItem::chips("раскладка", vec![chip("left", "слева", align, "align"), chip("top", "сверху", align, "align"), chip("right", "справа", align, "align")]),
            op("выровнять по сетке", "grid", "arrange"),
            MItem::sep(),
            op("открыть папку стола", "folder", "open_dir"),
            op("терминал здесь", "term", "term"),
            MItem::sep(),
            op("сменить обои…", "image", "walls"),
            op("расставить виджеты", "grid", "widgets"),
            op("настройки стола…", "gear", "settings"),
        ]);
        self.open_menu(MenuState::new(out, x, y, "рабочий стол", items));
    }

    fn open_desktop_item_menu(&mut self, key: &str, out: &str, x: i32, y: i32) {
        let Some(it) = self.st.desk.item(key).cloned() else { return };
        let op = |label: &str, icon: &str, op: &'static str| MItem::new(label, icon, MAct::DeskItemOp(key.into(), op));
        let n = self.st.desk.sel.len();
        let mut items = vec![op("открыть", "right", "open").key("Enter")];
        let one = n < 2;
        if one && it.kind == ItemKind::Trash && self.st.trash_full {
            items.extend([MItem::sep(), MItem::sub("очистить корзину", "trash", vec![MItem::new("удалить всё навсегда", "trash", MAct::DeskOp("empty_trash".into())).danger()])]);
        }
        if one && matches!(it.kind, ItemKind::File { .. }) {
            if self.st.apps.is_empty() {
                yami_px::icons::refresh_apps(&mut self.st.apps, &mut self.st.apps_stamp);
            }
            let with: Vec<MItem> = fileops::apps_for(&self.st.apps, &it.mime).into_iter().take(12).map(|a| MItem::new(&a.name, "", MAct::DeskWith(key.into(), a.id.clone()))).collect();
            if !with.is_empty() {
                items.push(MItem::sub("открыть с помощью", "grid", with));
            }
        }
        if one && matches!(it.kind, ItemKind::Dir | ItemKind::Home) {
            items.push(op("терминал здесь", "term", "term"));
            if self.clip_has_files() {
                items.push(op("вставить в папку", "copy", "paste_into"));
            }
        }
        if !self.st.desk.files().is_empty() {
            items.extend([MItem::sep(), op("вырезать", "crop", "cut").key("Ctrl+X"), op("копировать", "copy", "copy").key("Ctrl+C")]);
            if one {
                items.extend([op("переименовать", "pen", "rename").key("F2"), op("копировать путь", "copy", "copy_path")]);
            } else {
                items.push(op("собрать в новую папку", "folder", "group"));
            }
            items.push(MItem::sep());
            if one {
                items.push(MItem::sub("свойства", "about", props(&it)));
            }
            items.push(op("в корзину", "trash", "trash").key("Del").danger());
        }
        let title = if one { it.label.clone() } else { crate::tf!("выбрано: {}", "{} selected", "selecionados: {}", n) };
        self.open_menu(MenuState::new(out, x, y, &title, items));
    }

    // ── операции ────────────────────────────────────────────────────────────
    /// создать на столе под первым свободным именем и сразу дать его назвать
    fn desk_create(&mut self, name: &str, make: impl Fn(&Path) -> std::io::Result<()>) {
        let dir = desktop_dir(&self.st.set);
        let r = std::fs::create_dir_all(&dir).and_then(|_| fileops::with_free_name(&dir, name, make));
        match r {
            Ok(p) => {
                self.st.desk.want = p.file_name().map(|n| n.to_string_lossy().into_owned());
                self.desktop_reload();
            }
            Err(e) => self.toast_note("не вышло", &e.to_string()),
        }
    }

    pub fn desktop_op(&mut self, op: &str) {
        let dir = desktop_dir(&self.st.set);
        let empty = |p: &Path| std::fs::File::options().write(true).create_new(true).open(p).map(|_| ());
        match op.split_once(':').unwrap_or((op, "")) {
            ("new_dir", _) => self.desk_create(crate::i18n::tr("Новая папка"), |p| std::fs::create_dir(p)),
            ("new_file", _) => self.desk_create(&format!("{}.txt", crate::i18n::tr("Новый файл")), empty),
            ("template", p) => self.desk_transfer(vec![p.into()], dir, false, None),
            ("arrange", _) => self.desktop_arrange(),
            ("sort", v) => {
                self.st.set.desk_sort = v.into();
                self.settings_changed();
                self.desktop_arrange();
            }
            ("align", v) => {
                self.st.set.desk_align = v.into();
                self.settings_changed();
                self.desktop_arrange();
            }
            ("open_dir", _) => App::open_dir(dir.to_string_lossy().into_owned()),
            ("term", _) => term_in(&dir),
            ("paste", _) => {
                let at = self.st.desk.cur.as_ref().and_then(|k| self.st.desk.placed.get(k)).copied();
                self.clip_paste(dir, at);
            }
            ("undo", _) => self.desk_undo(),
            ("walls", _) => self.walls_open(false),
            ("widgets", _) => self.set_editing(true),
            ("settings", _) => self.open_settings_tab("windows"),
            ("empty_trash", _) => self.trash_wipe(),
            _ => {}
        }
        self.dirty(&SKind::Desktop);
    }

    pub fn desktop_add_app(&mut self, app_id: &str) {
        let Some(app) = self.st.apps.iter().find(|a| a.id == app_id).cloned() else { return };
        let dir = desktop_dir(&self.st.set);
        self.desk_job(move |d| match std::fs::create_dir_all(&dir).and_then(|_| create_shortcut(&dir, &app)) {
            Ok(p) => d.made.push(p),
            Err(e) => d.fail(&dir, e),
        });
    }

    pub fn desk_open_with(&mut self, key: &str, app: &str) {
        let (Some(it), Some(a)) = (self.st.desk.item(key), self.st.apps.iter().find(|a| a.id == app)) else { return };
        self.open_files_with(&a.exec, a.terminal, std::slice::from_ref(&it.path));
    }

    pub fn desktop_item_op(&mut self, key: &str, op: &str) {
        let Some(it) = self.st.desk.item(key).cloned() else { return };
        let files: Vec<PathBuf> = self.st.desk.files().into_iter().map(|i| i.path).collect();
        match op {
            "open" => self.desk_open_all(),
            "rename" => self.desktop_rename(key),
            "term" => term_in(&it.path),
            "cut" | "copy" => self.clip_files(files, op == "cut"),
            "paste_into" => self.clip_paste(it.path, None),
            "copy_path" => {
                let p = it.path.to_string_lossy().into_owned();
                std::thread::spawn(move || crate::launcher::wl_copy(p.into_bytes(), "text/plain;charset=utf-8"));
            }
            "group" => {
                let dir = self.st.desk.dir.clone();
                let name = crate::i18n::tr("Новая папка").to_string();
                match fileops::with_free_name(&dir, &name, |p| std::fs::create_dir(p)) {
                    Ok(p) => {
                        self.st.desk.want = p.file_name().map(|n| n.to_string_lossy().into_owned());
                        self.desk_transfer(files, p, true, None);
                    }
                    Err(e) => self.toast_note("не вышло", &e.to_string()),
                }
            }
            "trust" => {
                use std::os::unix::fs::PermissionsExt;
                let ok = std::fs::metadata(&it.path).and_then(|m| std::fs::set_permissions(&it.path, std::fs::Permissions::from_mode(m.permissions().mode() | 0o100)));
                match (ok, it.kind) {
                    (Ok(()), ItemKind::DesktopApp { exec, terminal, .. }) => {
                        self.open_files_with(&exec, terminal, &[]);
                        self.desktop_reload();
                    }
                    (Err(e), _) => self.toast_note("не вышло", &e.to_string()),
                    _ => {}
                }
            }
            "as_text" => {
                let app = fileops::apps_for(&self.st.apps, "text/plain").first().map(|a| (a.exec.clone(), a.terminal));
                if let Some((exec, term)) = app {
                    self.open_files_with(&exec, term, &[it.path]);
                }
            }
            "trash" => self.desk_trash(files),
            _ => {}
        }
        self.dirty(&SKind::Desktop);
    }

    pub fn desktop_rename(&mut self, key: &str) {
        let Some(it) = self.st.desk.item(key).filter(|i| !i.system()) else { return };
        let mut f = Field::default();
        f.set(&it.key);
        f.place(0, false);
        f.place(stem_len(&it.key, it.kind == ItemKind::Dir), true);
        self.st.desk.renaming = Some((it.key.clone(), f));
        self.st.desk.rename_w.set(None);
        self.desk_name_open();
        self.dirty(&SKind::Desktop);
    }

    pub fn desktop_rename_commit(&mut self) {
        let Some((old, field)) = self.desk_name_close() else { return };
        let new = field.text.trim().to_string();
        let Some(from) = self.st.desk.item(&old).map(|i| i.path.clone()).filter(|_| new != old && !new.is_empty()) else { return };
        if new.contains('/') || new == "." || new == ".." {
            return self.toast_note("не вышло", crate::i18n::tr("такое имя нельзя"));
        }
        let to = from.with_file_name(&new);
        match fileops::rename_new(&from, &to) {
            Ok(()) => {
                let d = &mut self.st.desk;
                if let Some(c) = d.pos.remove(&old) {
                    d.pos.insert(new.clone(), c);
                    save_positions(&d.pos);
                }
                d.undo.push(vec![(to, from)]);
                // место и выделение — по новому имени, не дожидаясь чтения папки
                if let Some(it) = d.items.iter_mut().find(|i| i.key == old) {
                    (it.path, it.key) = (it.path.with_file_name(&new), new.clone());
                    if !matches!(it.kind, ItemKind::DesktopApp { .. }) {
                        it.label = new.clone();
                    }
                }
                d.select_one(&new);
                self.desktop_relayout();
                self.desktop_reload();
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => self.toast_note("не вышло", crate::i18n::tr("такое имя уже занято")),
            Err(e) => self.toast_note("не вышло", &e.to_string()),
        }
    }

    // ── клавиши ─────────────────────────────────────────────────────────────
    /// поле имени: Enter и Tab — назвать (Tab — и сразу к следующему значку), Esc — оставить как было
    pub fn desk_name_key(&mut self, e: &KeyEvent) {
        match e.keysym {
            Keysym::Escape => {
                self.desk_name_close();
            }
            Keysym::Return | Keysym::KP_Enter => self.desktop_rename_commit(),
            Keysym::Tab => {
                let from = self.st.desk.renaming.as_ref().map(|r| r.0.clone()).unwrap_or_default();
                let next = [(0, 1), (1, 0)].into_iter().find_map(|d| step(&self.st.desk.placed, &from, d)).filter(|k| self.st.desk.item(k).is_some_and(|i| !i.system()));
                self.desktop_rename_commit();
                if let Some(k) = next {
                    self.st.desk.select_one(&k);
                    self.desktop_rename(&k);
                }
            }
            _ => {
                let mods = self.mods;
                if let Some((_, field)) = self.st.desk.renaming.as_mut() {
                    App::edit_text(field, e, &mods);
                }
            }
        }
        self.dirty(&SKind::DeskName);
    }

    /// клавиатура пришла к столу или ушла от него: выделение ярче или бледнее
    pub fn desk_focus(&mut self) {
        let on = self.kb_surf.is_some_and(|s| matches!(self.surf_kind(s), Some(SKind::Desktop | SKind::DeskName)));
        if on != self.st.desk.focus {
            self.st.desk.focus = on;
            self.dirty(&SKind::Desktop);
        }
    }

    pub fn desktop_key(&mut self, e: &KeyEvent) {
        self.dirty(&SKind::Desktop);
        // поле имени ещё не получило клавиатуру (первые миллисекунды): буквы — в него, а не в поиск значка
        if self.st.desk.renaming.is_some() {
            return self.desk_name_key(e);
        }
        let (ctrl, shift) = (self.mods.ctrl, self.mods.shift);
        let cur = self.st.desk.cur.clone();
        if ctrl {
            match crate::keys::latin_letter(e) {
                Some('A') => self.st.desk.sel = self.st.desk.items.iter().map(|i| i.key.clone()).collect(),
                Some('C') | Some('X') => {
                    let files = self.st.desk.files().into_iter().map(|i| i.path).collect();
                    self.clip_files(files, crate::keys::latin_letter(e) == Some('X'));
                }
                Some('V') => self.desktop_op("paste"),
                Some('Z') => self.desk_undo(),
                Some('N') if shift => self.desktop_op("new_dir"),
                _ => {}
            }
            return;
        }
        let arrow = match e.keysym {
            Keysym::Left => Some((-1, 0)),
            Keysym::Right => Some((1, 0)),
            Keysym::Up => Some((0, -1)),
            Keysym::Down => Some((0, 1)),
            _ => None,
        };
        if let Some(dir) = arrow {
            let next = match &cur {
                Some(k) => step(&self.st.desk.placed, k, dir),
                None => self.st.desk.items.first().map(|i| i.key.clone()),
            };
            match next {
                Some(k) if shift => self.desk_range(&k),
                Some(k) => self.st.desk.select_one(&k),
                None => {}
            }
            return;
        }
        match e.keysym {
            Keysym::Escape => {
                let d = &mut self.st.desk;
                d.sel.clear();
                d.cut.clear();
                (d.cur, d.anchor) = (None, None);
            }
            Keysym::F5 => self.desktop_reload(),
            Keysym::Return | Keysym::KP_Enter => self.desk_open_all(),
            Keysym::F2 => {
                // выделили рамкой — «в фокусе» никого, но единственный выделенный понятен и так
                let only = |s: &std::collections::HashSet<String>| (s.len() == 1).then(|| s.iter().next().cloned()).flatten();
                if let Some(k) = cur.or_else(|| only(&self.st.desk.sel)) {
                    self.desktop_rename(&k);
                }
            }
            Keysym::Delete => {
                let files = self.st.desk.files().into_iter().map(|i| i.path).collect();
                self.desk_trash(files);
            }
            Keysym::Menu | Keysym::F10 if e.keysym == Keysym::Menu || shift => {
                let (g, out) = (self.desk_grid(), self.st.desk.out.clone());
                match cur.and_then(|k| Some((g.rect(*self.st.desk.placed.get(&k)?), k))) {
                    Some((r, k)) => self.open_desktop_item_menu(&k, &out, r.x + r.w / 2, r.y + r.h / 2),
                    None => self.open_desktop_bg_menu(&out, g.area.x + 20, g.area.y + 20),
                }
            }
            _ => {
                // печать — поиск по началу имени
                if let Some(s) = e.utf8.as_ref().filter(|s| !s.is_empty() && !s.chars().any(char::is_control)) {
                    let d = &mut self.st.desk;
                    if d.typed.1.is_none_or(|t| t.elapsed().as_millis() > 900) {
                        d.typed.0.clear();
                    }
                    d.typed.0.push_str(&s.to_lowercase());
                    d.typed.1 = Some(std::time::Instant::now());
                    if let Some(k) = d.items.iter().find(|i| i.label.to_lowercase().starts_with(&d.typed.0)).map(|i| i.key.clone()) {
                        d.select_one(&k);
                    }
                }
            }
        }
    }
}

/// время изменения: 26.12.2026 14:05
fn stamp(t: i64) -> String {
    let m = yami_px::time::local_tm(t);
    format!("{:02}.{:02}.{} {:02}:{:02}", m.day, m.mon, m.year, m.hour, m.min)
}

fn term_in(dir: &Path) {
    // свой терминал — в нужной папке, без разбора ключей каждого
    let _ = std::process::Command::new("setsid").args(["-f", "--", crate::proc::terminal()]).current_dir(dir).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
}

/// свойства файла — строками меню: вид, размер, время, права, где лежит
fn props(it: &DeskItem) -> Vec<MItem> {
    use std::os::unix::fs::PermissionsExt;
    let meta = it.path.symlink_metadata().ok();
    let size = if it.kind == ItemKind::Dir { crate::tf!("внутри: {}", "items: {}", "itens: {}", std::fs::read_dir(&it.path).map_or(0, |d| d.count())) } else { fileops::human(it.size) };
    let mode = meta.map_or(0, |m| m.permissions().mode());
    let bits: String = (0..9).rev().map(|i| if mode >> i & 1 == 1 { ['x', 'w', 'r'][i % 3] } else { '-' }).collect();
    let mut rows = vec![it.mime.clone(), size, stamp(it.mtime as i64), bits];
    if it.link {
        rows.push(format!("→ {}", std::fs::read_link(&it.path).unwrap_or_default().display()));
    }
    rows.push(yami_px::paths::pretty(it.path.parent().unwrap_or(&it.path)));
    rows.iter().map(|r| MItem::head(r)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_selects_the_name_without_extension() {
        assert_eq!([stem_len("отчёт.pdf", false), stem_len(".bashrc", false), stem_len("v1.2", true), stem_len("Makefile", false)], [5, 7, 4, 8]); // i18n-ok
    }

    #[test]
    fn shortcut_is_executable_and_one_line_per_field() {
        let d = yami_px::paths::private_tmp("yami-desk-short").unwrap();
        let app = yami_px::icons::App { id: "a b".into(), name: "A\nExec=evil".into(), exec: "true".into(), ..Default::default() };
        let p = create_shortcut(&d, &app).unwrap();
        assert_eq!(p.file_name().unwrap(), "a_b.desktop");
        assert!(matches!(parse_desktop_file(&p), Some((n, ItemKind::DesktopApp { exec, trusted: true, .. })) if exec == "true" && n == "A Exec=evil"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
