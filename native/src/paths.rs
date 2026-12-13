//! Resolução de diretórios e localização de executáveis.
//!
//! O Chrome pode iniciar o host nativo com um `PATH` reduzido (frequentemente
//! apenas `/usr/bin:/bin`). Portanto não confiamos exclusivamente no `PATH`:
//! procuramos também em locais conhecidos do usuário e do Homebrew.

use std::path::{Path, PathBuf};

pub const APP_DIR_NAME: &str = "VideoDownloader";

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
}

/// Diretório de configuração/estado do aplicativo.
pub fn config_dir() -> Result<PathBuf, String> {
    if let Some(custom) = std::env::var_os("VD_CONFIG_DIR") {
        let path = PathBuf::from(custom);
        std::fs::create_dir_all(&path)
            .map_err(|e| format!("Não foi possível criar VD_CONFIG_DIR: {e}"))?;
        return Ok(path);
    }

    let path = if cfg!(target_os = "macos") {
        let home = home_dir().ok_or("Não foi possível localizar a pasta pessoal")?;
        home.join("Library")
            .join("Application Support")
            .join(APP_DIR_NAME)
    } else if cfg!(target_os = "windows") {
        let appdata = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(home_dir)
            .ok_or("Não foi possível localizar APPDATA")?;
        appdata.join(APP_DIR_NAME)
    } else {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            PathBuf::from(xdg).join("video-downloader")
        } else {
            let home = home_dir().ok_or("Não foi possível localizar a pasta pessoal")?;
            home.join(".config").join("video-downloader")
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

/// Expande `~` e variáveis de ambiente simples (`$HOME`).
pub fn expand_path(input: &str) -> PathBuf {
    let trimmed = input.trim();
    if trimmed == "~" {
        if let Some(home) = home_dir() {
            return home;
        }
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Some(home) = home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(trimmed)
}

fn path_entries() -> Vec<PathBuf> {
    let mut entries = Vec::new();
    if let Ok(path) = std::env::var("PATH") {
        entries.extend(
            path.split(':')
                .filter(|entry| !entry.is_empty())
                .map(PathBuf::from),
        );
    }
    if let Some(home) = home_dir() {
        entries.push(home.join(".local").join("bin"));
        entries.push(home.join(".cargo").join("bin"));
    }
    entries.push(PathBuf::from("/opt/homebrew/bin"));
    entries.push(PathBuf::from("/usr/local/bin"));
    entries.push(PathBuf::from("/usr/bin"));
    entries.push(PathBuf::from("/bin"));
    entries
}

/// Procura um executável nos diretórios conhecidos.
pub fn find_executable(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        let path = expand_path(name);
        return path.is_file().then_some(path);
    }
    path_entries()
        .into_iter()
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable_file(candidate))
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

/// Resolve o caminho configurado. Um caminho configurado inválido gera erro
/// explícito em vez de cair silenciosamente para outra instalação.
pub fn resolve_executable(name: &str, configured: Option<&str>) -> Result<Option<PathBuf>, String> {
    if let Some(raw) = configured.map(str::trim).filter(|value| !value.is_empty()) {
        let path = expand_path(raw);
        if is_executable_file(&path) {
            return Ok(Some(path));
        }
        return Err(format!(
            "O caminho configurado para {name} não é um executável válido: {}",
            path.display()
        ));
    }
    Ok(find_executable(name))
}

/// `PATH` usado pelos processos filhos (yt-dlp e FFmpeg).
///
/// O Chrome pode iniciar o host com um `PATH` reduzido (`/usr/bin:/bin`). Nesse
/// caso, o shebang `#!/usr/bin/env python3` do yt-dlp resolve para o Python
/// antigo do sistema (3.9 no macOS) e o yt-dlp recusa iniciar. Colocamos
/// primeiro os diretórios onde costuma haver um Python compatível e os
/// binários do usuário/Homebrew, e só depois o `PATH` herdado e `/usr/bin`.
pub fn command_path() -> std::ffi::OsString {
    let mut entries: Vec<PathBuf> = Vec::new();
    let mut add = |path: PathBuf| {
        if !path.as_os_str().is_empty() && !entries.iter().any(|entry| entry == &path) {
            entries.push(path);
        }
    };

    if let Some(home) = home_dir() {
        add(home.join(".local").join("bin"));
        add(home.join(".cargo").join("bin"));
        add(home.join(".pyenv").join("shims"));
    }
    if let Some(root) = std::env::var_os("PYENV_ROOT") {
        add(PathBuf::from(root).join("shims"));
    }
    add(PathBuf::from("/opt/homebrew/bin"));
    add(PathBuf::from("/usr/local/bin"));

    if let Ok(current) = std::env::var("PATH") {
        for entry in current.split(':').filter(|entry| !entry.is_empty()) {
            add(PathBuf::from(entry));
        }
    }
    for dir in ["/usr/bin", "/bin", "/usr/sbin", "/sbin"] {
        add(PathBuf::from(dir));
    }

    std::env::join_paths(entries).unwrap_or_else(|_| std::env::var_os("PATH").unwrap_or_default())
}

/// Aplica o `PATH` mínimo/seguro aos processos filhos.
pub fn apply_child_path(command: &mut std::process::Command) {
    command.env("PATH", command_path());
}

/// Confirma que `path` está contido em `base` (comparação canônica quando
/// possível, lexical como fallback para arquivos que ainda não existem).
pub fn is_within(path: &Path, base: &Path) -> bool {
    let canonical = |p: &Path| -> PathBuf {
        p.canonicalize().unwrap_or_else(|_| {
            let mut absolute = if p.is_absolute() {
                p.to_path_buf()
            } else {
                std::env::current_dir().unwrap_or_default().join(p)
            };
            // Normaliza componentes `..` sem tocar no sistema de arquivos.
            let mut normalized = PathBuf::new();
            for component in absolute.components() {
                match component {
                    std::path::Component::ParentDir => {
                        normalized.pop();
                    }
                    std::path::Component::CurDir => {}
                    other => normalized.push(other.as_os_str()),
                }
            }
            absolute = normalized;
            absolute
        })
    };
    canonical(path).starts_with(canonical(base))
}

/// Grava um arquivo de forma atômica (tmp + rename) para evitar corrupção
/// quando o processo é encerrado durante a escrita.
pub fn write_atomic(path: &Path, contents: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "Caminho de destino inválido".to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("Não foi possível criar {}: {e}", parent.display()))?;
    let tmp = path.with_extension("tmp-write");
    std::fs::write(&tmp, contents)
        .map_err(|e| format!("Não foi possível gravar {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        format!(
            "Não foi possível concluir a gravação de {}: {e}",
            path.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_path_expands_home_prefix() {
        let expanded = expand_path("~/Downloads/VideoDownloader");
        let home = home_dir().expect("HOME deve existir nos testes");
        assert_eq!(expanded, home.join("Downloads/VideoDownloader"));
    }

    #[test]
    fn expand_path_keeps_absolute_paths() {
        assert_eq!(expand_path("/tmp/video"), PathBuf::from("/tmp/video"));
    }

    #[test]
    fn find_executable_accepts_absolute_path() {
        let found = find_executable("/bin/sh");
        assert_eq!(found, Some(PathBuf::from("/bin/sh")));
    }

    #[test]
    fn resolve_rejects_invalid_configured_path() {
        let error = resolve_executable("yt-dlp", Some("/definitely/not/here/yt-dlp"))
            .expect_err("deveria falhar");
        assert!(error.contains("não é um executável válido"));
    }

    #[test]
    fn is_within_rejects_parent_traversal() {
        let base = PathBuf::from("/tmp/vd-base");
        assert!(is_within(Path::new("/tmp/vd-base/file.mp4"), &base));
        assert!(!is_within(Path::new("/tmp/vd-base/../etc/passwd"), &base));
        assert!(!is_within(Path::new("/tmp/other/file.mp4"), &base));
    }

    #[cfg(unix)]
    #[test]
    fn command_path_prefers_user_and_homebrew_dirs() {
        let raw = command_path();
        let text = raw.to_string_lossy();
        let parts: Vec<&str> = text.split(':').collect();
        let usr_local = parts.iter().position(|part| *part == "/usr/local/bin");
        let usr_bin = parts.iter().position(|part| *part == "/usr/bin");
        assert!(usr_local.is_some(), "PATH deve conter /usr/local/bin");
        assert!(usr_bin.is_some(), "PATH deve conter /usr/bin");
        assert!(
            usr_local.unwrap() < usr_bin.unwrap(),
            "um Python mais novo em /usr/local/bin deve vir antes de /usr/bin"
        );
        assert_eq!(
            parts.iter().filter(|part| **part == "/usr/bin").count(),
            1,
            "PATH não deve conter entradas duplicadas"
        );
    }

    #[test]
    fn write_atomic_creates_file() {
        let dir = std::env::temp_dir().join(format!("vd-paths-test-{}", std::process::id()));
        let file = dir.join("nested").join("config.json");
        write_atomic(&file, b"{}").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
