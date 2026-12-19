//! Camada de abstração do sistema operacional.
//!
//! Tudo que muda entre macOS, Linux e Windows fica centralizado aqui:
//! diretórios de configuração/dados, descoberta de executáveis, `PATH` dos
//! processos filhos, abertura do gerenciador de arquivos, criação de processos
//! destacados, encerramento de árvores de processos e registro do Native
//! Messaging Host.

use crate::paths;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const APP_DIR_NAME: &str = "VideoDownloader";

pub fn is_windows() -> bool {
    cfg!(target_os = "windows")
}

pub fn os_name() -> &'static str {
    std::env::consts::OS
}

pub fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            let path = PathBuf::from(profile);
            if !path.as_os_str().is_empty() {
                return Some(path);
            }
        }
        let drive = std::env::var_os("HOMEDRIVE")?;
        let path = std::env::var_os("HOMEPATH")?;
        let mut combined = PathBuf::from(drive);
        combined.push(path);
        return (!combined.as_os_str().is_empty()).then_some(combined);
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|path| !path.as_os_str().is_empty())
    }
}

/// Diretório de configuração/estado do aplicativo.
pub fn config_dir() -> Result<PathBuf, String> {
    let path = if let Some(custom) = std::env::var_os("VD_CONFIG_DIR") {
        PathBuf::from(custom)
    } else {
        #[cfg(target_os = "macos")]
        {
            let home = home_dir().ok_or("Não foi possível localizar a pasta pessoal")?;
            home.join("Library")
                .join("Application Support")
                .join(APP_DIR_NAME)
        }
        #[cfg(windows)]
        {
            let base = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
                .or_else(|| home_dir().map(|home| home.join("AppData").join("Local")))
                .ok_or("Não foi possível localizar LOCALAPPDATA")?;
            base.join(APP_DIR_NAME)
        }
        #[cfg(all(not(target_os = "macos"), not(windows)))]
        {
            if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
                PathBuf::from(xdg).join("video-downloader")
            } else {
                let home = home_dir().ok_or("Não foi possível localizar a pasta pessoal")?;
                home.join(".config").join("video-downloader")
            }
        }
    };

    std::fs::create_dir_all(&path)
        .map_err(|e| format!("Não foi possível criar o diretório de configuração: {e}"))?;
    Ok(path)
}

/// Pasta de downloads padrão: `~/Downloads/VideoDownloader`.
pub fn default_download_dir() -> Result<PathBuf, String> {
    let home = home_dir().ok_or("Não foi possível localizar a pasta pessoal")?;
    Ok(home.join("Downloads").join(APP_DIR_NAME))
}

/// Diretório onde o binário e o manifesto podem ser instalados.
pub fn install_bin_dir() -> Result<PathBuf, String> {
    Ok(config_dir()?.join("bin"))
}

/// Nome real do executável na plataforma (`yt-dlp` → `yt-dlp.exe`).
pub fn executable_name(name: &str) -> String {
    #[cfg(windows)]
    {
        let path = Path::new(name);
        if path.extension().is_some() {
            name.to_string()
        } else {
            format!("{name}.exe")
        }
    }
    #[cfg(not(windows))]
    {
        name.to_string()
    }
}

fn push_unique(entries: &mut Vec<PathBuf>, path: PathBuf) {
    if !path.as_os_str().is_empty() && !entries.iter().any(|entry| entry == &path) {
        entries.push(path);
    }
}

/// Diretórios pesquisados para dependências (yt-dlp/FFmpeg).
pub fn search_dirs() -> Vec<PathBuf> {
    let mut entries: Vec<PathBuf> = Vec::new();

    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            push_unique(&mut entries, parent.to_path_buf());
        }
    }
    if let Ok(dir) = config_dir() {
        push_unique(&mut entries, dir.join("bin"));
    }
    if let Some(home) = home_dir() {
        push_unique(&mut entries, home.join(".local").join("bin"));
        push_unique(&mut entries, home.join(".cargo").join("bin"));
        #[cfg(windows)]
        {
            push_unique(&mut entries, home.join("scoop").join("shims"));
            push_unique(
                &mut entries,
                home.join(".pyenv").join("pyenv-win").join("shims"),
            );
        }
        #[cfg(not(windows))]
        {
            push_unique(&mut entries, home.join(".pyenv").join("shims"));
        }
    }
    if let Some(root) = std::env::var_os("PYENV_ROOT") {
        push_unique(&mut entries, PathBuf::from(root).join("shims"));
    }

    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            push_unique(
                &mut entries,
                PathBuf::from(local)
                    .join("Microsoft")
                    .join("WinGet")
                    .join("Links"),
            );
        }
        if let Some(program_data) = std::env::var_os("ProgramData") {
            push_unique(
                &mut entries,
                PathBuf::from(program_data).join("chocolatey").join("bin"),
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        push_unique(&mut entries, PathBuf::from("/opt/homebrew/bin"));
        push_unique(&mut entries, PathBuf::from("/usr/local/bin"));
    }
    #[cfg(all(not(target_os = "macos"), not(windows)))]
    {
        push_unique(&mut entries, PathBuf::from("/usr/local/bin"));
        push_unique(&mut entries, PathBuf::from("/snap/bin"));
    }

    if let Some(path) = std::env::var_os("PATH") {
        for entry in std::env::split_paths(&path) {
            push_unique(&mut entries, entry);
        }
    }

    #[cfg(windows)]
    {
        // Não há diretórios fixos equivalentes a /usr/bin; o PATH herdado já
        // cobre o WindowsApps/System32.
    }
    #[cfg(not(windows))]
    {
        for dir in ["/usr/bin", "/bin", "/usr/sbin", "/sbin"] {
            push_unique(&mut entries, PathBuf::from(dir));
        }
    }

    entries
}

/// `PATH` aplicado aos processos filhos (yt-dlp e FFmpeg).
pub fn command_path() -> OsString {
    let entries = search_dirs();
    std::env::join_paths(entries).unwrap_or_else(|_| std::env::var_os("PATH").unwrap_or_default())
}

pub fn apply_child_path(command: &mut Command) {
    command.env("PATH", command_path());
}

/// Procura um executável nos diretórios conhecidos.
pub fn find_executable(name: &str) -> Option<PathBuf> {
    let expanded = paths::expand_path(name);
    let direct = if expanded.components().count() > 1 || expanded.is_absolute() {
        direct_candidates(&expanded)
    } else {
        Vec::new()
    };
    if let Some(found) = direct
        .into_iter()
        .find(|candidate| is_executable_file(candidate))
    {
        return Some(found);
    }
    if expanded.components().count() > 1 || expanded.is_absolute() {
        return None;
    }

    let candidate_names = candidate_names(name);
    for dir in search_dirs() {
        for candidate in &candidate_names {
            let path = dir.join(candidate);
            if is_executable_file(&path) {
                return Some(path);
            }
        }
    }
    None
}

fn candidate_names(name: &str) -> Vec<String> {
    let mut names = vec![name.to_string()];
    let with_extension = executable_name(name);
    if with_extension != name {
        names.push(with_extension);
    }
    #[cfg(windows)]
    {
        // Shims e scripts não são executáveis diretos pelo CreateProcess, mas
        // `.cmd`/`.bat` existem em instalações antigas. O host só aceita
        // binários reais; ainda assim vale localizar `.exe` primeiro.
        let _ = &names;
    }
    names
}

fn direct_candidates(path: &Path) -> Vec<PathBuf> {
    let mut candidates = vec![path.to_path_buf()];
    let with_extension = executable_name(&path.to_string_lossy());
    let candidate = PathBuf::from(with_extension);
    if candidate != path {
        candidates.push(candidate);
    }
    candidates
}

pub fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        match std::fs::metadata(path) {
            Ok(meta) => meta.is_file() && (meta.permissions().mode() & 0o111 != 0),
            Err(_) => false,
        }
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

// ---------------------------------------------------------------------------
// Manifesto do Native Messaging
// ---------------------------------------------------------------------------

/// Caminhos onde o manifesto é gravado. No Windows o local é livre; o
/// Registry aponta para ele. No macOS/Linux o Chrome lê diretórios fixos.
pub fn manifest_paths(host_name: &str) -> Result<Vec<PathBuf>, String> {
    let file_name = format!("{host_name}.json");
    #[cfg(windows)]
    {
        Ok(vec![config_dir()?.join("manifests").join(file_name)])
    }
    #[cfg(target_os = "macos")]
    {
        let home = home_dir().ok_or("Não foi possível localizar a pasta pessoal")?;
        Ok(vec![home
            .join("Library")
            .join("Application Support")
            .join("Google")
            .join("Chrome")
            .join("NativeMessagingHosts")
            .join(file_name)])
    }
    #[cfg(all(not(target_os = "macos"), not(windows)))]
    {
        let home = home_dir().ok_or("Não foi possível localizar a pasta pessoal")?;
        let mut paths = vec![home
            .join(".config")
            .join("google-chrome")
            .join("NativeMessagingHosts")
            .join(&file_name)];
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            paths.push(
                PathBuf::from(xdg)
                    .join("google-chrome")
                    .join("NativeMessagingHosts")
                    .join(&file_name),
            );
        }
        paths.push(
            home.join(".config")
                .join("chromium")
                .join("NativeMessagingHosts")
                .join(file_name),
        );
        Ok(paths)
    }
}

pub fn registry_key(host_name: &str) -> String {
    format!(r"HKCU\Software\Google\Chrome\NativeMessagingHosts\{host_name}")
}

/// Registra o manifesto no Windows Registry (HKCU, sem privilégios
/// administrativos). Em outras plataformas é no-op.
pub fn register_manifest(host_name: &str, manifest_path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let key = registry_key(host_name);
        let output = Command::new("reg")
            .args([
                "add",
                &key,
                "/ve",
                "/t",
                "REG_SZ",
                "/d",
                &manifest_path.to_string_lossy(),
                "/f",
            ])
            .output()
            .map_err(|e| format!("Não foi possível executar reg.exe: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "Falha ao registrar o host no Windows Registry: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (host_name, manifest_path);
        Ok(())
    }
}

pub fn unregister_manifest(host_name: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        if !registry_installed(host_name) {
            // Chave inexistente não é erro de desinstalação.
            return Ok(());
        }
        let key = registry_key(host_name);
        let output = Command::new("reg")
            .args(["delete", &key, "/f"])
            .output()
            .map_err(|e| format!("Não foi possível executar reg.exe: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "Falha ao remover o registro do host: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = host_name;
        Ok(())
    }
}

pub fn registry_installed(host_name: &str) -> bool {
    #[cfg(windows)]
    {
        Command::new("reg")
            .args(["query", &registry_key(host_name), "/ve"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        let _ = host_name;
        false
    }
}

// ---------------------------------------------------------------------------
// Processos e integração com o sistema
// ---------------------------------------------------------------------------

/// Configura um processo para sobreviver ao encerramento do host.
pub fn configure_detached(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // setsid cria uma nova sessão/grupo de processos. Assim, encerrar o
        // host (ou o grupo dele) não interrompe o worker, e o cancelamento
        // pode sinalizar a árvore inteira.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        // CREATE_BREAKAWAY_FROM_JOB evita que o Job Object do Chrome encerre o
        // worker quando o navegador fecha. Se o job não permitir breakaway, o
        // spawn falha e o Manager tenta novamente sem esse flag.
        command.creation_flags(
            DETACHED_PROCESS
                | CREATE_NEW_PROCESS_GROUP
                | CREATE_NO_WINDOW
                | CREATE_BREAKAWAY_FROM_JOB,
        );
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = command;
    }
}

/// Variante sem `CREATE_BREAKAWAY_FROM_JOB`, usada quando o Job Object do
/// Chrome não permite que o processo saia dele. Ainda cria um processo
/// destacado e sem janela.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn configure_detached_without_breakaway(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}

/// Encerra o worker e seus filhos. No Unix o worker é líder de sessão, então o
/// sinal é enviado ao grupo. No Windows, `taskkill /T` encerra a árvore.
pub fn kill_process_tree(pid: u32) -> Result<(), String> {
    if pid == 0 {
        return Ok(());
    }
    #[cfg(unix)]
    {
        let pid = pid as i32;
        let group_result = unsafe { libc::kill(-pid, libc::SIGTERM) };
        if group_result == 0 {
            return Ok(());
        }
        let single = unsafe { libc::kill(pid, libc::SIGTERM) };
        if single == 0 {
            Ok(())
        } else {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() == Some(libc::ESRCH) {
                Ok(())
            } else {
                Err(format!("Falha ao encerrar o processo {pid}: {error}"))
            }
        }
    }
    #[cfg(windows)]
    {
        let output = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .output()
            .map_err(|e| format!("Não foi possível executar taskkill: {e}"))?;
        if output.status.success() {
            Ok(())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.to_ascii_lowercase().contains("not found")
                || stderr.to_ascii_lowercase().contains("não encontrado")
            {
                Ok(())
            } else {
                Err(format!(
                    "Falha ao encerrar o processo {pid}: {}",
                    stderr.trim()
                ))
            }
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
        Ok(())
    }
}

/// Abre o arquivo no Finder/Explorer ou a pasta no gerenciador de arquivos.
pub fn open_path(target: &Path) -> Result<(), String> {
    let is_file = target.is_file();
    #[cfg(target_os = "macos")]
    let (program, args): (&str, Vec<String>) = if is_file {
        (
            "open",
            vec!["-R".into(), target.to_string_lossy().to_string()],
        )
    } else {
        ("open", vec![target.to_string_lossy().to_string()])
    };
    #[cfg(windows)]
    let (program, args): (&str, Vec<String>) = if is_file {
        (
            "explorer",
            vec![format!("/select,{}", target.to_string_lossy())],
        )
    } else {
        ("explorer", vec![target.to_string_lossy().to_string()])
    };
    #[cfg(all(not(target_os = "macos"), not(windows)))]
    let (program, args): (&str, Vec<String>) = if is_file {
        let parent = target
            .parent()
            .map(|path| path.to_string_lossy().to_string())
            .unwrap_or_else(|| target.to_string_lossy().to_string());
        ("xdg-open", vec![parent])
    } else {
        ("xdg-open", vec![target.to_string_lossy().to_string()])
    };

    Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Não foi possível abrir o local: {error}"))
}

pub fn process_is_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        let result = unsafe { libc::kill(pid as i32, 0) };
        if result == 0 {
            return true;
        }
        std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(windows)]
    {
        Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .map(|output| {
                let text = String::from_utf8_lossy(&output.stdout);
                text.contains(&pid.to_string())
            })
            .unwrap_or(false)
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_executable_extension_per_platform() {
        let name = executable_name("yt-dlp");
        if cfg!(windows) {
            assert_eq!(name, "yt-dlp.exe");
        } else {
            assert_eq!(name, "yt-dlp");
        }
        assert_eq!(executable_name("ffmpeg.exe"), "ffmpeg.exe");
    }

    #[test]
    fn config_dir_respects_environment_override() {
        let dir = std::env::temp_dir().join(format!("vd-platform-{}", std::process::id()));
        let previous = std::env::var_os("VD_CONFIG_DIR");
        unsafe {
            std::env::set_var("VD_CONFIG_DIR", &dir);
        }
        let resolved = config_dir().unwrap();
        assert_eq!(resolved, dir);
        match previous {
            Some(value) => unsafe { std::env::set_var("VD_CONFIG_DIR", value) },
            None => unsafe { std::env::remove_var("VD_CONFIG_DIR") },
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn search_dirs_include_app_bin_and_home_bin() {
        let dirs = search_dirs();
        assert!(dirs.iter().any(|dir| dir.ends_with("bin")));
        assert!(dirs.iter().all(|dir| !dir.as_os_str().is_empty()));
    }

    #[test]
    fn manifest_paths_end_with_host_name() {
        let paths = manifest_paths("com.pedro.videodownloader").unwrap();
        assert!(!paths.is_empty());
        assert!(paths[0].ends_with("com.pedro.videodownloader.json"));
    }

    #[test]
    fn registry_key_uses_current_user() {
        let key = registry_key("com.pedro.videodownloader");
        assert!(key.starts_with("HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\"));
    }
}
