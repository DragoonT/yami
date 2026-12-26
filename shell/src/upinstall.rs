// Установка и откат обновлений: процесс `yami update apply | to | rollback` (отдельно от шелла),
// его замок, прогресс в update.log, копии прежних бинарей, снимок настроек перед переходом на
// более старый выпуск, возвращение шелла после.

use crate::update::*;
use crate::config::Settings;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

// ── установка и откат (процесс `yami update apply`, отдельно от шелла) ─────
/// замок: две установки сразу не пойдут; хранит PID процесса для чистой отмены (`yami update cancel`)
/// файл держится открытым, пока жив замок: закрытие снимает flock
pub struct Lock {
    _file: std::fs::File,
    pid: PathBuf,
}
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.pid);
    }
}
pub(crate) fn pid_path() -> PathBuf {
    yami_px::paths::cache_dir().join("yami/update.pid")
}
pub fn lock() -> Option<Lock> {
    use std::os::unix::io::AsRawFd;
    let p = yami_px::paths::cache_dir().join("yami/update.lock");
    let _ = std::fs::create_dir_all(p.parent()?);
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&p).ok()?;
    // SAFETY: flock на своём открытом файле; снимается при закрытии
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return None;
    }
    let pidf = pid_path();
    let _ = std::fs::write(&pidf, format!("{}\n", std::process::id()));
    Some(Lock { _file: f, pid: pidf })
}

/// отменить идущее обновление (`yami update cancel` / кнопка во вкладке):
/// проверяет, что замок реально занят живым процессом yami-shell, и шлёт SIGTERM его группе
pub fn cancel() -> Result<String, String> {
    use std::os::unix::io::AsRawFd;
    let lp = yami_px::paths::cache_dir().join("yami/update.lock");
    let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(&lp) else {
        return Err(crate::tf!("обновление сейчас не идёт", "no update is currently running", "nenhuma atualização está em andamento"));
    };
    let locked = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0;
    if !locked {
        let _ = std::fs::remove_file(pid_path());
        return Err(crate::tf!("обновление сейчас не идёт", "no update is currently running", "nenhuma atualização está em andamento"));
    }
    let pid: i32 = std::fs::read_to_string(pid_path())
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .ok_or_else(|| crate::tf!("не удалось определить PID обновления", "could not determine the update PID", "não foi possível determinar o PID da atualização"))?;
    let is_shell = pid > 1 && std::fs::read_to_string(format!("/proc/{pid}/comm")).map(|c| c.trim() == "yami-shell").unwrap_or(false);
    if !is_shell {
        return Err(crate::tf!("процесс обновления уже завершился", "the update process has already exited", "o processo de atualização já terminou"));
    }
    // если запущен через setsid, pid == pgid: SIGTERM всей группе снимает и дочерний install.sh/cargo
    let pgid = unsafe { libc::getpgid(pid) };
    if pgid == pid {
        unsafe { libc::kill(-pgid, libc::SIGTERM) };
    } else {
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
    Ok(crate::tf!("обновление отменено", "update cancelled", "atualização cancelada"))
}

/// параметры запуска обновления (`yami update apply` / `to`)
#[derive(Default, Clone, Debug)]
pub struct ApplyOpts {
    pub from_source: bool,
    pub prebuilt_only: bool,
    pub prebuilt: Option<String>,
    pub dry_run: bool,
    pub only: Option<String>,
}

impl ApplyOpts {
    pub fn from_settings(set: &Settings) -> Self {
        Self {
            from_source: set.update_mode == "source",
            prebuilt_only: set.update_mode == "prebuilt",
            ..Default::default()
        }
    }
}

/// свободное место в МБ на файловой системе каталога path
pub(crate) fn free_mb(path: &Path) -> Option<u64> {
    use std::ffi::CString;
    let mut probe = path;
    while !probe.exists() {
        probe = probe.parent()?;
    }
    let c = CString::new(probe.to_string_lossy().as_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    Some((st.f_bavail as u64).saturating_mul(st.f_frsize as u64) / (1024 * 1024))
}

/// краткое описание плана обновления для `--dry-run`
fn format_plan(set: &Settings, st: &Stamp, i: &Info, opts: &ApplyOpts) -> String {
    let from = if st.version.is_empty() { "?" } else { st.version.as_str() };
    let mode = if opts.from_source {
        crate::tf!("сборка из исходников", "build from source", "compilar do código-fonte")
    } else if opts.prebuilt.is_some() || opts.prebuilt_only || i.prebuilt {
        crate::tf!("готовые подписанные бинари", "signed ready binaries", "binários prontos assinados")
    } else {
        crate::tf!("сборка из исходников", "build from source", "compilar do código-fonte")
    };
    let mut lines = vec![
        crate::tf!("план обновления (dry-run, ничего не меняется):", "update plan (dry-run, no changes made):", "plano de atualização (simulação, nada será alterado):"),
        format!("  {} → {} ({})", from, i.latest, i.reference),
        format!("  {}: {}", crate::tf!("подпись", "signature", "assinatura"), sig_text(&i.sig)),
        format!("  {}: {}", crate::tf!("способ", "method", "método"), mode),
    ];
    if let Some(only) = &opts.only {
        lines.push(format!("  {}: {}", crate::tf!("только части", "parts only", "apenas partes"), only));
    } else if !i.modules_changed.is_empty() {
        lines.push(format!("  {}: {}", crate::tf!("обновятся модули", "modules updated", "módulos atualizados"), i.modules_changed.join(", ")));
    }
    if let Some(mb) = free_mb(&yami_px::paths::cache_dir()) {
        lines.push(format!("  {}: {} MB", crate::tf!("свободно на диске", "free disk space", "espaço livre em disco"), mb));
    }
    lines.push(format!(
        "  {}: {}",
        crate::tf!("автооткат при сбое", "auto-rollback on failure", "reversão automática em falha"),
        if set.update_auto_rollback { crate::tf!("вкл", "on", "ligado") } else { crate::tf!("выкл", "off", "desligado") }
    ));
    lines.join("\n")
}

/// шаг установки: в терминал и в шелл (вкладка показывает, где мы)
pub(crate) fn progress(s: &str) {
    println!("  ▪ {s}");
    let _ = crate::ipc::send(&format!("update-progress {s}"));
}

/// последние строки update.log (без цветов и пустых) и размер файла; читается только хвост
pub fn log_tail() -> (Vec<String>, u64) {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(log_path()) else { return (vec![], 0) };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let from = len.saturating_sub(16 * 1024);
    let mut buf = vec![];
    if f.seek(SeekFrom::Start(from)).is_err() || f.take(16 * 1024).read_to_end(&mut buf).is_err() {
        return (vec![], len);
    }
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<String> = text.lines().skip(usize::from(from > 0)).map(|l| strip_ansi(l).trim().to_string()).filter(|l| !l.is_empty()).collect();
    let keep = lines.len().saturating_sub(40);
    lines.drain(..keep);
    (lines, len)
}

/// «[3/8] шаг» → (3, 8) и текст без счётчика
pub fn step_of(s: &str) -> (Option<(u32, u32)>, &str) {
    let Some(rest) = s.strip_prefix('[') else { return (None, s) };
    let Some((nums, text)) = rest.split_once(']') else { return (None, s) };
    let Some((k, n)) = nums.split_once('/') else { return (None, s) };
    match (k.trim().parse(), n.trim().parse()) {
        (Ok(k), Ok(n)) if n > 0 => (Some((k, n)), text.trim()),
        _ => (None, s),
    }
}

pub(crate) fn copy_bins(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for b in ["yami-shell", "yami-setup", "yami-files", "yami-view", "yami-play", "yami-shot", "yami-connect", "yami-agents"] {
        let src = from.join(b);
        if src.exists() {
            // через временное имя: работающий бинарь подменяется целиком (rename), не переписывается
            let tmp = to.join(format!(".{b}.new"));
            std::fs::copy(&src, &tmp)?;
            std::fs::rename(&tmp, to.join(b))?;
        }
    }
    Ok(())
}

/// очистить update.log после взятия замка (чтобы параллельный запуск не стирал чужой лог)
fn reset_log_locked() {
    let log = log_path();
    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&log) {
        let _ = f.set_len(0);
    }
}

/// поставить найденное обновление; Err — почему нет
#[cfg(all(test, feature = "package-managed"))]
pub fn apply(set: &Settings) -> Result<String, String> {
    apply_with(set, ApplyOpts::from_settings(set))
}

/// поставить найденное обновление с заданными опциями (`--dry-run`, `--from-source`, `--prebuilt`, `--only`)
pub fn apply_with(set: &Settings, opts: ApplyOpts) -> Result<String, String> {
    require_enabled()?;
    if opts.dry_run {
        let st = installed();
        let i = check(set);
        if !i.err.is_empty() {
            return Err(i.err);
        }
        if !i.available {
            return Ok(crate::tf!("уже свежее: {}", "already up to date: {}", "já está atualizado: {}", st.version));
        }
        if !i.sig_ok(&set.update_verify) {
            return Err(crate::tf!("{} — не ставлю (настройки → обновления → подписи)", "{}: not installing (settings → updates → signatures)", "{}: não será instalado (configurações → atualizações → assinaturas)", sig_text(&i.sig)));
        }
        return Ok(format_plan(set, &st, &i, &opts));
    }
    let Some(_l) = lock() else { return Err(crate::tf!("обновление уже идёт", "an update is already running", "uma atualização já está em andamento")) };
    reset_log_locked();
    progress(&crate::tf!("проверяю, что нового", "checking what is new", "verificando novidades"));
    let st = installed();
    let i = check(set);
    if !i.err.is_empty() {
        return Err(i.err);
    }
    if !i.available {
        return Ok(crate::tf!("уже свежее: {}", "already up to date: {}", "já está atualizado: {}", st.version));
    }
    if set.update_channel != "main" && older(&i.latest, &st.version) {
        return Err(crate::tf!("защита от отката: {} старше установленной {}", "downgrade blocked: {} is older than installed {}", "rebaixamento bloqueado: {} é mais antiga que {}", i.latest, st.version));
    }
    if !i.sig_ok(&set.update_verify) {
        return Err(crate::tf!("{} — не ставлю (настройки → обновления → подписи)", "{}: not installing (settings → updates → signatures)", "{}: não será instalado (configurações → atualizações → assinaturas)", sig_text(&i.sig)));
    }
    build_install_with(set, &i, &opts)?;
    Ok(crate::tf!("установлено: {}", "installed: {}", "instalado: {}", i.latest))
}

/// перейти на выбранный выпуск (тег vX.Y.Z или X.Y.Z-rc.1), старее или новее установленного.
/// Ставится только то, что проходит правило подписей, как и обычное обновление
#[cfg(all(test, feature = "package-managed"))]
pub fn install_tag(set: &Settings, want: &str) -> Result<String, String> {
    install_tag_with(set, want, ApplyOpts::from_settings(set))
}

pub fn install_tag_with(set: &Settings, want: &str, opts: ApplyOpts) -> Result<String, String> {
    require_enabled()?;
    let tag = format!("v{}", want.trim().trim_start_matches('v'));
    if ver(&tag).is_empty() || !tag[1..].chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')) {
        return Err(crate::tf!("нет такой версии: {}", "no such version: {}", "versão inexistente: {}", want));
    }
    let _l = if opts.dry_run {
        None
    } else {
        let Some(l) = lock() else { return Err(crate::tf!("обновление уже идёт", "an update is already running", "uma atualização já está em andamento")) };
        reset_log_locked();
        Some(l)
    };
    if !opts.dry_run {
        progress(&crate::tf!("ищу {}", "looking for {}", "procurando {}", tag));
    }
    let st = installed();
    let dir = ensure_clone(set, &st)?;
    git(&dir, &["fetch", "-q", "--tags", "origin"]).map_err(explain)?;
    let Ok(target) = git(&dir, &["rev-parse", "-q", "--verify", &format!("refs/tags/{tag}^{{commit}}")]) else {
        return Err(crate::tf!("нет такой версии: {}", "no such version: {}", "versão inexistente: {}", tag));
    };
    let known = has_commit(&dir, &st.commit);
    let mut i = Info { latest: tag[1..].to_string(), reference: tag.clone(), target, available: true, at: now(), prebuilt: prebuilt_capable(), ..Default::default() };
    i.modules_changed = if known { diff_modules(&dir, &st.commit, &i.target) } else { vec![] };
    i.sig = verify(&dir, &st, known, &set.update_verify, "verify-tag", &tag_ref(&tag));
    if !i.sig_ok(&set.update_verify) {
        return Err(crate::tf!("{} — не ставлю (настройки → обновления → подписи)", "{}: not installing (settings → updates → signatures)", "{}: não será instalado (configurações → atualizações → assinaturas)", sig_text(&i.sig)));
    }
    if st.commit == i.target {
        return Ok(crate::tf!("{} уже стоит", "{} is already installed", "{} já está instalado", tag));
    }
    if opts.dry_run {
        return Ok(format_plan(set, &st, &i, &opts));
    }
    build_install_with(set, &i, &opts)?;
    Ok(crate::tf!("установлено: {}", "installed: {}", "instalado: {}", i.latest))
}

/// сборка и установка коммита i.target из своего клона; прежние бинари — в откат
#[cfg(all(test, feature = "package-managed"))]
pub(crate) fn build_install(i: &Info) -> Result<(), String> {
    let set = Settings::load();
    build_install_with(&set, i, &ApplyOpts::from_settings(&set))
}

pub(crate) fn build_install_with(set: &Settings, i: &Info, opts: &ApplyOpts) -> Result<(), String> {
    require_enabled()?;
    let dir = clone_dir();
    // прошлый переход оборвался посреди checkout: это не правки, а его остатки
    checkout_undo(&dir);
    if !git(&dir, &["status", "--porcelain", "--untracked-files=no"]).unwrap_or_default().is_empty() {
        return Err(crate::tf!("в {} есть правки — убери их, и обновлю", "{} has local edits: remove them and update again", "{} tem alterações locais: remova-as e atualize novamente", dir.display()));
    }
    // pre-flight проверка свободного места (готовые бинари ~150 МБ, сборка из исходников ~1200 МБ)
    let will_prebuilt = !opts.from_source && (opts.prebuilt.is_some() || opts.prebuilt_only || i.prebuilt);
    let need_mb = if will_prebuilt { 150 } else { 1200 };
    if let Some(mb) = free_mb(&yami_px::paths::cache_dir()) {
        if mb < need_mb {
            return Err(crate::tf!("мало места на диске: свободно {} МБ, нужно хотя бы {} МБ", "low disk space: {} MB free, need at least {} MB", "pouco espaço em disco: {} MB livres, mínimo {} MB", mb, need_mb));
        }
    }
    let from = installed().version;
    let prev_snap = snapshots().into_iter().next().map(|(d, _)| d);
    progress(&crate::tf!("перехожу на {}", "switching to {}", "trocando para {}", i.reference));
    checkout(&dir, &i.target).map_err(explain)?;
    // прежние бинари и запись об установке — в сторону; точкой отката станут, только если установщик
    // бинари заменил: упавшая сборка не стирает прежнюю точку отката
    let stage = stage_dir();
    let _ = std::fs::remove_dir_all(&stage);
    copy_bins(&bin_dir(), &stage).map_err(|e| e.to_string())?;
    let _ = std::fs::copy(stamp_path(), stage.join("install.json"));
    // старая версия не знает новых настроек и при сохранении их выкинет: снимок, вернутся при обновлении
    if older(&i.latest, &from) {
        snapshot_settings(&from);
    }
    if older(&i.latest, "3.0.0") {
        crate::dirs::back_to_old();
    }
    progress(&if will_prebuilt {
        crate::tf!("установка готовых бинарей", "installing ready binaries", "instalando binários prontos")
    } else {
        crate::tf!("сборка и установка (несколько минут)", "build and install (a few minutes)", "compilar e instalar (alguns minutos)")
    });
    let mut cmd = Command::new("bash");
    cmd.arg(dir.join("install.sh")).arg("--update").env("YAMI_UPDATE", "1").env("YAMI_BUILD_POWER", &crate::config::Settings::load().update_power);
    if opts.from_source {
        cmd.arg("--from-source");
    } else if opts.prebuilt_only {
        cmd.arg("--prebuilt-only");
    }
    if let Some(pb) = &opts.prebuilt {
        cmd.arg("--prebuilt").arg(pb);
    }
    if let Some(only) = &opts.only {
        cmd.arg("--only").arg(only);
    }
    // передаём доверенный файл ключей установленной версии, чтобы новый клон не мог подменить allowed_signers
    if let Some(kf) = trusted_keys_file() {
        cmd.env("YAMI_TRUSTED_SIGNERS", kf);
    }
    let mut ch = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().map_err(|e| e.to_string())?;
    if let Some(out) = ch.stdout.take() {
        use std::io::BufRead;
        for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            // шаги установщика («▪ …») — в шелл, остальное — только в лог
            let clean: String = strip_ansi(&l);
            let c = clean.trim();
            if let Some(s) = c.strip_prefix('▪').or_else(|| c.strip_prefix('▸')).or_else(|| c.strip_prefix('✗')) {
                progress(s.trim());
            } else if !c.is_empty() {
                println!("    {c}");
            }
        }
    }
    let ok = ch.wait().map(|s| s.success()).unwrap_or(false);
    keep_stage(&stage);
    // проверка здоровья нового бинаря и автооткат, если новая версия не смогла подняться
    let healthy = ok && new_binary_healthy() && ensure_shell_ok();
    if ok && !healthy && set.update_auto_rollback {
        let new_snap = snapshots().into_iter().next().filter(|(d, _)| prev_snap.as_ref() != Some(d));
        if let Some((d, old_ver)) = new_snap {
            progress(&crate::tf!("новый шелл не поднялся — откатываю на {}", "new shell failed to start: rolling back to {}", "o novo shell não iniciou: revertendo para {}", old_ver));
            let _ = std::fs::remove_dir_all(crate::config::state_dir().join("built"));
            let _ = snapshot_back(&d);
            let _ = std::fs::remove_dir_all(&d);
            restart_shell();
            reload_after_rollback();
            return Err(crate::tf!("новая версия не запустилась — автоматически откатил на {}", "new version failed to start: rolled back to {}", "a nova versão falhou ao iniciar: revertido para {}", old_ver));
        }
    }
    if !ok {
        ensure_shell();
        return Err(crate::tf!("установка не удалась — подробности в {}", "install failed: details in {}", "falha na instalação: detalhes em {}", log_path().display()));
    }
    if !older(&i.latest, &from) {
        restore_settings(&i.latest);
    }
    Ok(())
}

/// новый бинарь yami-shell реально запускается (не битый ELF, нет отсутствующих библиотек)
fn new_binary_healthy() -> bool {
    let bin = bin_dir().join("yami-shell");
    if !bin.is_file() {
        return false;
    }
    Command::new(&bin).arg("--version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

/// убедиться, что шелл жив после обновления (true, если Wayland не запущен, идёт игра, экран заперт или шелл ответил)
fn ensure_shell_ok() -> bool {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() || crate::niri::game_focused() || crate::lock::is_locked_now() {
        return true;
    }
    let up = || (0..60).any(|_| crate::ipc::send("ping") || { std::thread::sleep(std::time::Duration::from_millis(100)); false });
    if up() {
        return true;
    }
    let bin = bin_dir().join("yami-shell").to_string_lossy().replace('\'', "'\\''");
    println!("  {}", crate::tf!("шелл не ответил — запускаю его снова", "the shell did not answer: starting it again", "o shell não respondeu: iniciando novamente"));
    crate::comp::spawn_sh(&format!("i=0; until '{bin}'; do i=$((i+1)); [ \"$i\" -ge 20 ] && break; sleep 1; done"));
    up()
}

fn stage_dir() -> PathBuf {
    prev_dir().with_file_name("prev.new")
}

/// бинари в bin_dir уже не те, что отложены перед установкой: отложенные — новая точка отката;
/// те же — установка до них не дошла, прежняя точка отката остаётся
pub(crate) fn keep_stage(stage: &Path) {
    let same = |a: &Path, b: &Path| match (std::fs::read(a), std::fs::read(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    };
    let old = stage.join("yami-shell");
    if old.exists() && !same(&old, &bin_dir().join("yami-shell")) {
        let _ = std::fs::remove_dir_all(prev_dir());
        if std::fs::rename(stage, prev_dir()).is_ok() {
            return;
        }
    }
    let _ = std::fs::remove_dir_all(stage);
}

/// строка похожа на номер версии (X.Y, vX.Y.Z, vX.Y.Z-rc.1), а не на hex-хэш коммита
fn is_semver(s: &str) -> bool {
    let core = s.trim_start_matches('v').split('-').next().unwrap_or("");
    let mut parts = core.split('.');
    let Some(first) = parts.next() else { return false };
    let Some(second) = parts.next() else { return false };
    !first.is_empty() && first.bytes().all(|b| b.is_ascii_digit()) && !second.is_empty() && second.bytes().all(|b| b.is_ascii_digit())
}

/// a старее b (по SemVer; пустое или hex-хэш — не старее)
pub(crate) fn older(a: &str, b: &str) -> bool {
    is_semver(a) && is_semver(b) && semver_cmp(a, b) == std::cmp::Ordering::Less
}

/// шелл отвечает на сокете; если нет за ~6 с — новый цикл автозапуска niri (второй экземпляр
/// уходит сам). Игру не трогаем: при ней установщик шелл не перезапускал, он жив
pub(crate) fn ensure_shell() {
    let up = || (0..60).any(|_| crate::ipc::send("ping") || { std::thread::sleep(std::time::Duration::from_millis(100)); false });
    if up() || std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return;
    }
    let bin = bin_dir().join("yami-shell").to_string_lossy().replace('\'', "'\\''");
    println!("  {}", crate::tf!("шелл не ответил — запускаю его снова", "the shell did not answer: starting it again", "o shell não respondeu: iniciando novamente"));
    crate::comp::spawn_sh(&format!("i=0; until '{bin}'; do i=$((i+1)); [ \"$i\" -ge 20 ] && break; sleep 1; done"));
    if !up() {
        println!("  {}", crate::tf!("шелл так и не запустился: yami run в терминале покажет почему", "the shell did not start: yami run in a terminal shows why", "o shell não iniciou: yami run no terminal mostra o motivo"));
    }
}

pub(crate) fn snap_path() -> PathBuf {
    crate::config::state_dir().join("settings-newer.json")
}

/// перед переходом на старую версию: настройки, как есть, с версией, из которой ушли
pub(crate) fn snapshot_settings(from: &str) {
    let Ok(text) = std::fs::read_to_string(crate::config::settings_path()) else { return };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return };
    // снимок уже есть (откат через несколько версий) — первый, самый полный, не трогаем
    if snap_path().exists() {
        return;
    }
    let _ = crate::config::write_atomic(&snap_path(), &(serde_json::json!({ "version": from, "settings": v }).to_string() + "\n"));
}

/// вернулись на версию не старее снимка: ключи, которых нет в настройках, — из снимка
pub(crate) fn restore_settings(now_ver: &str) {
    let Ok(text) = std::fs::read_to_string(snap_path()) else { return };
    let Ok(snap) = serde_json::from_str::<serde_json::Value>(&text) else {
        let _ = std::fs::remove_file(snap_path());
        return;
    };
    if older(now_ver, snap["version"].as_str().unwrap_or("")) {
        return;
    }
    let p = crate::config::settings_path();
    let mut cur = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let mut added = 0;
    if let Some(old) = snap["settings"].as_object() {
        for (k, v) in old {
            if !cur.contains_key(k) {
                cur.insert(k.clone(), v.clone());
                added += 1;
            }
        }
    }
    if added > 0 {
        let _ = crate::config::write_atomic(&p, &(serde_json::to_string_pretty(&serde_json::Value::Object(cur)).unwrap_or_default() + "\n"));
    }
    let _ = std::fs::remove_file(snap_path());
}

/// точки отката установщика (installer/backup.sh), новые первыми: папка и версия
pub fn snapshots() -> Vec<(PathBuf, String)> {
    let root = crate::config::state_dir().join("snapshots");
    let mut v: Vec<PathBuf> = std::fs::read_dir(root).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.join("paths").is_file()).collect()).unwrap_or_default();
    v.sort();
    v.reverse();
    v.into_iter().map(|d| {
        let ver = std::fs::read_to_string(d.join("version")).map(|s| s.trim().to_string()).unwrap_or_default();
        (d, if ver.is_empty() { "?".to_string() } else { ver })
    }).collect()
}

/// вернуть из точки отката то, что сгенерировано (G): бинари и конфиги; своё (U) — настройки, раскладка
/// экранов, user.kdl — человек мог поменять после обновления, их не трогаем. Файла, которого в точке
/// не было (модуль поставлен обновлением), быть не должно. Ссылка возвращается ссылкой (установщик
/// копирует их как есть, `cp -a`); один неудачный файл не останавливает остальные — ошибка в конце
fn snapshot_back(d: &Path) -> std::io::Result<()> {
    let list = std::fs::read_to_string(d.join("paths"))?;
    // разрешаем домашнюю папку и явные XDG-корни (если XDG_* вынесены наружу)
    let roots = [yami_px::paths::home(), yami_px::paths::config_dir(), yami_px::paths::data_dir(), yami_px::paths::state_dir(), yami_px::paths::cache_dir()];
    let mut res = Ok(());
    for line in list.lines() {
        let Some(("G", p)) = line.split_once(' ') else { continue };
        let target = Path::new(p);
        // точка отката трогает только пути внутри домашней папки / XDG-корней, без `..`
        if !target.is_absolute()
            || target.components().any(|c| matches!(c, std::path::Component::ParentDir))
            || !roots.iter().any(|r| target.starts_with(r))
        {
            continue;
        }
        let src = d.join(format!("files{p}"));
        let one = || -> std::io::Result<()> {
            let Ok(m) = std::fs::symlink_metadata(&src) else {
                return if std::fs::symlink_metadata(target).is_ok() { std::fs::remove_file(target) } else { Ok(()) };
            };
            if let Some(dir) = target.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = PathBuf::from(format!("{p}.yami-new"));
            let _ = std::fs::remove_file(&tmp);
            if m.file_type().is_symlink() {
                std::os::unix::fs::symlink(std::fs::read_link(&src)?, &tmp)?;
            } else {
                std::fs::copy(&src, &tmp)?;
            }
            std::fs::rename(&tmp, target)
        };
        if let Err(e) = one() {
            if res.is_ok() {
                res = Err(e);
            }
        }
    }
    res
}

/// откат возможен: есть точка отката или прошлые бинари
pub fn can_rollback() -> bool {
    !snapshots().is_empty() || prev_dir().join("yami-shell").exists()
}

/// версия прошлой сборки (для мгновенного отката), если она есть
pub fn prev_version() -> Option<String> {
    if let Some((_, v)) = snapshots().first() {
        return Some(v.clone());
    }
    if !prev_dir().join("yami-shell").exists() {
        return None;
    }
    let s: Stamp = std::fs::read_to_string(prev_dir().join("install.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    Some(if s.version.is_empty() { "?".into() } else { s.version })
}

pub(crate) fn strip_ansi(s: &str) -> String {
    let mut out = String::new();
    let mut esc = false;
    for c in s.chars() {
        match c {
            '\x1b' => esc = true,
            c if esc && c.is_ascii_alphabetic() => esc = false,
            _ if esc => {}
            '\r' => {}
            _ => out.push(c),
        }
    }
    out
}

/// перезагрузить службы и композитор после отката, чтобы они не держали старые бинари/конфиги
fn reload_after_rollback() {
    let quiet = |bin: &Path, args: &[&str]| {
        if bin.is_file() {
            let _ = Command::new(bin).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
    };
    let bins = bin_dir();
    if bins.join("yami-agents").is_file() {
        quiet(&bins.join("yami-agents"), &["--reload"]);
    } else if let Some(rd) = yami_px::paths::runtime_dir() {
        // откат на версию без yami-agents (2.7): шлём SIGTERM только если lock реально занят живым yami-agents
        use std::os::unix::io::AsRawFd;
        let p = rd.join("yami-agents.lock");
        if let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(&p) {
            let locked = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0;
            if locked {
                if let Ok(s) = std::fs::read_to_string(&p) {
                    if let Ok(pid) = s.trim().parse::<i32>() {
                        let is_agents = pid > 1 && std::fs::read_to_string(format!("/proc/{pid}/comm")).map(|c| c.trim() == "yami-agents").unwrap_or(false);
                        if is_agents {
                            unsafe { libc::kill(pid, libc::SIGTERM) };
                        }
                    }
                }
            }
        }
    }
    quiet(&bins.join("yami-files"), &["--portal-reload"]);
    quiet(&bins.join("yami-connect"), &["quit"]);
    let _ = Command::new("busctl").args(["--user", "call", "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "ReloadConfig"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let _ = Command::new("systemctl").args(["--user", "try-restart", "xdg-desktop-portal.service"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    if crate::comp::running() == crate::comp::Comp::Hyprland {
        crate::hyprcfg::reload();
    }
}

/// вернуть бинари, что стояли до последнего обновления (или конкретный снимок по имени/номеру)
#[cfg(all(test, feature = "package-managed"))]
pub fn rollback() -> Result<String, String> {
    rollback_to(None)
}

/// выбрать снимок по имени папки, префиксу или 1-based индексу (None — самый новый)
fn pick_snapshot(target: Option<&str>) -> Option<(PathBuf, String)> {
    let list = snapshots();
    let Some(want) = target.map(str::trim).filter(|s| !s.is_empty()) else {
        return list.into_iter().next();
    };
    if let Ok(idx) = want.parse::<usize>() {
        if idx >= 1 && idx <= list.len() {
            return list.into_iter().nth(idx - 1);
        }
    }
    list.into_iter().find(|(d, v)| {
        let name = d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        name == want || name.starts_with(want) || v == want
    })
}

/// вручную снять точку отката (бинари и install.json) перед экспериментом (`yami update snapshot create`)
pub fn snapshot_create() -> Result<String, String> {
    require_enabled()?;
    let Some(_l) = lock() else { return Err(crate::tf!("обновление уже идёт", "an update is already running", "uma atualização já está em andamento")) };
    let st = installed();
    let tm = crate::clock::local_now();
    let name = format!("{:04}{:02}{:02}-{:02}{:02}{:02}", tm.year, tm.mon, tm.day, tm.hour, tm.min, tm.sec);
    let root = crate::config::state_dir().join("snapshots");
    let d = root.join(&name);
    std::fs::create_dir_all(d.join("files")).map_err(|e| e.to_string())?;
    let mut paths = String::new();
    let bins = bin_dir();
    let mut list: Vec<PathBuf> = ["yami-shell", "yami", "yami-files", "yami-view", "yami-play", "yami-shot", "yami-connect", "yami-agents"]
        .into_iter()
        .map(|b| bins.join(b))
        .collect();
    list.push(stamp_path());
    for p in list {
        paths.push_str(&format!("G {}\n", p.display()));
        if let Ok(m) = std::fs::symlink_metadata(&p) {
            let dst = d.join(format!("files{}", p.display()));
            if let Some(par) = dst.parent() {
                let _ = std::fs::create_dir_all(par);
            }
            if m.file_type().is_symlink() {
                if let Ok(link) = std::fs::read_link(&p) {
                    let _ = std::os::unix::fs::symlink(link, &dst);
                }
            } else {
                let _ = std::fs::copy(&p, &dst);
            }
        }
    }
    std::fs::write(d.join("paths"), paths).map_err(|e| e.to_string())?;
    let ver = if st.version.is_empty() { env!("CARGO_PKG_VERSION").to_string() } else { st.version };
    let _ = std::fs::write(d.join("version"), format!("{ver}\n"));
    let _ = std::fs::write(d.join("commit"), format!("{}\n", st.commit));
    Ok(name)
}

/// удалить лишние снимки, оставив keep последних (`yami update snapshot prune`)
pub fn snapshot_prune(keep: usize) -> usize {
    let list = snapshots();
    let mut removed = 0;
    for (d, _) in list.into_iter().skip(keep) {
        if std::fs::remove_dir_all(&d).is_ok() {
            removed += 1;
        }
    }
    removed
}

pub fn rollback_to(target: Option<&str>) -> Result<String, String> {
    require_enabled()?;
    let Some(_l) = lock() else { return Err(crate::tf!("обновление уже идёт", "an update is already running", "uma atualização já está em andamento")) };
    reset_log_locked();
    if target.is_some() && pick_snapshot(target).is_none() {
        return Err(crate::tf!("снимок не найден: {} (список: yami update snapshots)", "snapshot not found: {} (list: yami update snapshots)", "ponto não encontrado: {} (lista: yami update snapshots)", target.unwrap_or("")));
    }
    if let Some((d, ver)) = pick_snapshot(target) {
        // бинари станут старыми: сбрасываем built только когда точка отката реально найдена
        let _ = std::fs::remove_dir_all(crate::config::state_dir().join("built"));
        let from = installed().version;
        if older(&ver, &from) {
            snapshot_settings(&from);
        }
        if let Err(e) = snapshot_back(&d) {
            // вернулось всё, что смогло (бинари в их числе): шелл — на них; точка отката остаётся для повтора
            restart_shell();
            reload_after_rollback();
            return Err(e.to_string());
        }
        if older(&ver, "3.0.0") {
            crate::dirs::back_to_old();
        }
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(prev_dir());
        if !older(&ver, &from) {
            restore_settings(&ver);
        }
        restart_shell();
        reload_after_rollback();
        return Ok(crate::tf!("вернул {}", "rolled back to {}", "revertido para {}", installed().version));
    }
    let p = prev_dir();
    if !p.join("yami-shell").exists() {
        return Err(crate::tf!("откатывать не на что: прежней сборки нет", "nothing to roll back to: no previous build", "não há como reverter: sem compilação anterior"));
    }
    let _ = std::fs::remove_dir_all(crate::config::state_dir().join("built"));
    let from = installed().version;
    let to = prev_version().unwrap_or_default();
    if older(&to, &from) {
        snapshot_settings(&from);
    }
    copy_bins(&p, &bin_dir()).map_err(|e| e.to_string())?;
    if older(&to, "3.0.0") {
        crate::dirs::back_to_old();
    }
    if p.join("install.json").exists() {
        let _ = std::fs::copy(p.join("install.json"), stamp_path());
    }
    let _ = std::fs::remove_dir_all(&p);
    if !older(&to, &from) {
        restore_settings(&to);
    }
    restart_shell();
    reload_after_rollback();
    Ok(crate::tf!("вернул {}", "rolled back to {}", "revertido para {}", installed().version))
}

/// перезапуск шелла, если он работает и игра не в фокусе
/// перезапустить шелл новым бинарём и дождаться именно нового: сокет создаётся заново (другой
/// inode) и отвечает. Не дождались за ~8 с — ensure_shell. При игре не трогаем
pub fn restart_shell() {
    if crate::niri::game_focused() {
        println!("{}", crate::tf!("  игра в фокусе — шелл перезапустится сам при следующем входе (или: yami restart)", "  a game has focus: the shell restarts at the next login (or: yami restart)", "  um jogo está em foco: o shell reinicia no próximo login (ou: yami restart)"));
        return;
    }
    // экран заперт: перезапуск на миг уносит поверхности замка, а Hyprland без allow_session_lock_restore
    // нового замка не берёт и держит экран «lockscreen app died», пока не помогут из tty
    if crate::lock::is_locked_now() {
        println!("{}", crate::tf!("  экран заперт — шелл перезапустится сам при следующем входе (или: yami restart)", "  the screen is locked: the shell restarts at the next login (or: yami restart)", "  a tela está bloqueada: o shell reinicia no próximo login (ou: yami restart)"));
        return;
    }
    use std::os::unix::fs::MetadataExt;
    let ino = || std::fs::metadata(crate::ipc::path()).map(|m| m.ino()).ok();
    let before = ino();
    if !crate::ipc::send("restart") {
        ensure_shell();
        return;
    }
    for _ in 0..80 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if ino() != before && crate::ipc::send("ping") {
            return;
        }
    }
    ensure_shell();
}

/// записать, что установлено (из дерева dir): установщик и tools/deploy.sh
pub fn stamp(dir: &Path, components: &str) -> Result<(), String> {
    let version = std::fs::read_to_string(dir.join("VERSION")).map(|v| v.trim().to_string()).unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_string());
    let commit = git(dir, &["rev-parse", "HEAD"]).unwrap_or_default();
    let dirty = !git(dir, &["status", "--porcelain", "--untracked-files=no"]).unwrap_or_default().is_empty();
    let mut repo = git(dir, &["remote", "get-url", "origin"]).unwrap_or_default();
    // свой клон обновлений: адрес тот же, что у исходной установки
    if repo.is_empty() || repo.starts_with('/') {
        repo = installed().repo;
    }
    let old = installed();
    let components = if components.is_empty() { old.components } else { components.to_string() };
    save_json(&stamp_path(), &Stamp { version, commit, dirty, repo, components, date: now() });
    Ok(())
}
