//! Verificação de dependências externas (yt-dlp e FFmpeg).

use crate::config::{ensure_download_dir, ConfigStore};
use crate::paths;
use crate::process::run_with_timeout;
use crate::protocol::{Config, DependenciesReport, DependencyInfo};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

pub fn check_dependencies(
    config: &Config,
    config_path: &Path,
    history_path: &Path,
) -> DependenciesReport {
    let yt_dlp = check_yt_dlp(config);
    let ffmpeg = check_ffmpeg(config);

    let dir = paths::expand_path(&config.download_dir);
    let writable = ensure_download_dir(config).is_ok();

    DependenciesReport {
        yt_dlp,
        ffmpeg,
        download_dir: dir.to_string_lossy().to_string(),
        download_dir_writable: writable,
        config_path: config_path.to_string_lossy().to_string(),
        history_path: history_path.to_string_lossy().to_string(),
    }
}

pub fn check_yt_dlp(config: &Config) -> DependencyInfo {
    check_binary(
        "yt-dlp",
        config.yt_dlp_path.as_deref(),
        "yt-dlp",
        &["--version"],
    )
}

pub fn check_ffmpeg(config: &Config) -> DependencyInfo {
    check_binary(
        "ffmpeg",
        config.ffmpeg_path.as_deref(),
        "ffmpeg",
        &["-version"],
    )
}

fn check_binary(
    display_name: &str,
    configured: Option<&str>,
    executable: &str,
    version_args: &[&str],
) -> DependencyInfo {
    let resolved = match paths::resolve_executable(executable, configured) {
        Ok(Some(path)) => path,
        Ok(None) => {
            return DependencyInfo {
                name: display_name.to_string(),
                available: false,
                path: None,
                version: None,
                error: Some(format!(
                    "{display_name} não encontrado. Instale-o ou configure o caminho nas configurações."
                )),
            }
        }
        Err(error) => {
            return DependencyInfo {
                name: display_name.to_string(),
                available: false,
                path: configured.map(str::to_string),
                version: None,
                error: Some(error),
            }
        }
    };

    let mut command = Command::new(&resolved);
    paths::apply_child_path(&mut command);
    command.args(version_args);
    let result = run_with_timeout(command, Duration::from_secs(10));

    match result {
        Ok(output) if output.success() => {
            let raw = if output.stdout.trim().is_empty() {
                output.stderr
            } else {
                output.stdout
            };
            DependencyInfo {
                name: display_name.to_string(),
                available: true,
                path: Some(resolved.to_string_lossy().to_string()),
                version: parse_version(&raw),
                error: None,
            }
        }
        Ok(output) => DependencyInfo {
            name: display_name.to_string(),
            available: false,
            path: Some(resolved.to_string_lossy().to_string()),
            version: None,
            error: Some(
                output
                    .last_error_line()
                    .unwrap_or_else(|| format!("{display_name} retornou um erro.")),
            ),
        },
        Err(error) => DependencyInfo {
            name: display_name.to_string(),
            available: false,
            path: Some(resolved.to_string_lossy().to_string()),
            version: None,
            error: Some(error),
        },
    }
}

/// Extrai a primeira linha não vazia e limita o tamanho para exibição.
pub fn parse_version(raw: &str) -> Option<String> {
    raw.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(160).collect())
}

/// Resolve o executável ou devolve erro amigável para operações de download.
pub fn require_binary(
    display_name: &str,
    executable: &str,
    configured: Option<&str>,
    code: crate::protocol::ErrorCode,
) -> Result<std::path::PathBuf, crate::protocol::ApiError> {
    match paths::resolve_executable(executable, configured) {
        Ok(Some(path)) => Ok(path),
        Ok(None) => Err(crate::protocol::ApiError::new(
            code,
            format!("{display_name} não encontrado. Verifique as dependências nas configurações."),
        )),
        Err(error) => Err(crate::protocol::ApiError::new(code, error)),
    }
}

/// Usado apenas em testes para localizar um binário real sem depender do PATH.
#[allow(dead_code)]
pub fn config_store_for_dir(dir: &Path) -> ConfigStore {
    ConfigStore::new(dir.join(crate::config::CONFIG_FILE_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn parses_first_non_empty_version_line() {
        assert_eq!(
            parse_version("\n  2026.12.12  \n"),
            Some("2026.12.12".into())
        );
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn truncates_long_version_output() {
        let long = "x".repeat(300);
        let version = parse_version(&long).unwrap();
        assert_eq!(version.len(), 160);
    }

    #[test]
    fn detects_missing_configured_binary() {
        let config = Config {
            yt_dlp_path: Some("/nope/yt-dlp".into()),
            ..Config::default()
        };
        let info = check_yt_dlp(&config);
        assert!(!info.available);
        assert!(info.error.unwrap().contains("não é um executável válido"));
    }

    #[test]
    fn detects_real_yt_dlp_when_installed() {
        // Teste tolerante: em ambientes sem yt-dlp apenas verifica a estrutura.
        let config = Config::default();
        let info = check_yt_dlp(&config);
        if info.available {
            assert!(info.path.is_some());
            assert!(info.version.is_some());
        } else {
            assert!(info.error.is_some());
        }
    }

    #[test]
    fn dependency_report_includes_paths() {
        let dir = std::env::temp_dir().join(format!("vd-deps-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut config = Config::default();
        config.download_dir = dir.join("downloads").to_string_lossy().to_string();
        let report = check_dependencies(
            &config,
            &PathBuf::from("/tmp/config.json"),
            &PathBuf::from("/tmp/history.sqlite3"),
        );
        assert!(report.download_dir_writable);
        assert!(!report.config_path.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
