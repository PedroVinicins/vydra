//! Utilidades de caminho compartilhadas por todas as plataformas.
//!
//! Diretórios específicos do sistema, descoberta de executáveis e integração
//! com o gerenciador de arquivos ficam em [`crate::platform`]. Aqui ficam
//! apenas operações puramente de caminho.

use std::path::{Path, PathBuf};

pub use crate::platform::{
    apply_child_path, config_dir, default_download_dir, find_executable, home_dir,
    is_executable_file,
};

/// Expande `~`, `~/` e variáveis de ambiente simples.
///
/// No Windows aceita também `%LOCALAPPDATA%` e `%USERPROFILE%`, que aparecem
/// com frequência em caminhos colados pelo usuário.
pub fn expand_path(input: &str) -> PathBuf {
    let trimmed = input.trim().trim_matches('"');
    if trimmed == "~" {
        if let Some(home) = home_dir() {
            return home;
        }
    }
    if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        if let Some(home) = home_dir() {
            return home.join(rest);
        }
    }

    let expanded = expand_environment(trimmed);
    PathBuf::from(expanded)
}

fn expand_environment(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        let (before, after_start) = rest.split_at(start);
        output.push_str(before);
        let after = after_start.trim_start_matches('%');
        if let Some(end) = after.find('%') {
            let name = &after[..end];
            if !name.is_empty() {
                if let Some(value) = std::env::var_os(name) {
                    output.push_str(&value.to_string_lossy());
                    rest = &after[end + 1..];
                    continue;
                }
            }
        }
        output.push('%');
        rest = after;
    }
    output.push_str(rest);
    output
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

/// Confirma que `path` está contido em `base` (comparação canônica quando
/// possível, lexical como fallback para arquivos que ainda não existem).
pub fn is_within(path: &Path, base: &Path) -> bool {
    let canonical = |p: &Path| -> PathBuf {
        p.canonicalize().unwrap_or_else(|_| {
            let absolute = if p.is_absolute() {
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
            normalized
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
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(rename_error) => {
            // No Windows, rename não substitui um arquivo existente. O remove
            // só acontece após a gravação do temporário ter sido concluída.
            if path.exists() {
                std::fs::remove_file(path).map_err(|e| {
                    format!(
                        "Não foi possível substituir {}: {e} (rename anterior: {rename_error})",
                        path.display()
                    )
                })?;
                std::fs::rename(&tmp, path).map_err(|e| {
                    format!(
                        "Não foi possível concluir a gravação de {}: {e}",
                        path.display()
                    )
                })
            } else {
                Err(format!(
                    "Não foi possível concluir a gravação de {}: {rename_error}",
                    path.display()
                ))
            }
        }
    }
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
        let absolute = if cfg!(windows) {
            "C:\\Videos"
        } else {
            "/tmp/video"
        };
        assert_eq!(expand_path(absolute), PathBuf::from(absolute));
    }

    #[test]
    fn expand_path_expands_percent_variables() {
        let expanded = expand_path("%VD_TEST_EXPAND%");
        // Variável inexistente é mantida literalmente.
        assert_eq!(expanded, PathBuf::from("%VD_TEST_EXPAND%"));
        unsafe {
            std::env::set_var("VD_TEST_EXPAND", "/tmp/vd-expand");
        }
        assert_eq!(
            expand_path("%VD_TEST_EXPAND%/file"),
            PathBuf::from("/tmp/vd-expand/file")
        );
        unsafe {
            std::env::remove_var("VD_TEST_EXPAND");
        }
    }

    #[test]
    fn find_executable_accepts_absolute_path() {
        let exe = std::env::current_exe().expect("executável dos testes");
        assert_eq!(find_executable(&exe.to_string_lossy()), Some(exe));
    }

    #[test]
    fn resolve_rejects_invalid_configured_path() {
        let missing = std::env::temp_dir().join("definitely-not-here-yt-dlp");
        let error = resolve_executable("yt-dlp", Some(&missing.to_string_lossy()))
            .expect_err("deveria falhar");
        assert!(error.contains("não é um executável válido"));
    }

    #[test]
    fn is_within_rejects_parent_traversal() {
        let base = if cfg!(windows) {
            PathBuf::from("C:\\vd-base")
        } else {
            PathBuf::from("/tmp/vd-base")
        };
        let inside = base.join("file.mp4");
        let outside = base.join("..").join("other").join("file.mp4");
        assert!(is_within(&inside, &base));
        assert!(!is_within(&outside, &base));
    }

    #[cfg(unix)]
    #[test]
    fn command_path_prefers_user_and_homebrew_dirs() {
        let raw = crate::platform::command_path();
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
    fn write_atomic_creates_and_replaces_file() {
        let dir = std::env::temp_dir().join(format!("vd-paths-test-{}", std::process::id()));
        let file = dir.join("nested").join("config.json");
        write_atomic(&file, b"{}").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}");
        write_atomic(&file, b"{\"a\":1}").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\"a\":1}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
