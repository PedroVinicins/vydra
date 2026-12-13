//! Configuração persistente do host (JSON em `VD_CONFIG_DIR`).
//!
//! O arquivo é criado com valores padrão no primeiro uso e pode ser editado
//! manualmente. A gravação é atômica.

use crate::paths;
use crate::protocol::Config;
use std::path::{Path, PathBuf};

pub const CONFIG_FILE_NAME: &str = "config.json";
pub const HISTORY_FILE_NAME: &str = "history.sqlite3";

pub const ALLOWED_CONTAINERS: [&str; 4] = ["mp4", "webm", "mkv", "original"];
pub const ALLOWED_AUDIO_FORMATS: [&str; 4] = ["mp3", "m4a", "wav", "original"];
pub const MAX_CONCURRENT_LIMIT: u32 = 6;

pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn from_app_dir() -> Result<Self, String> {
        let dir = paths::config_dir()?;
        Ok(Self::new(dir.join(CONFIG_FILE_NAME)))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<Config, String> {
        if !self.path.exists() {
            let config = Config::default();
            self.save(&config)?;
            return Ok(config);
        }
        let raw = std::fs::read_to_string(&self.path)
            .map_err(|e| format!("Não foi possível ler {}: {e}", self.path.display()))?;
        let config: Config = serde_json::from_str(&raw)
            .map_err(|e| format!("Configuração inválida em {}: {e}", self.path.display()))?;
        normalize_config(config)
    }

    /// Carrega a configuração; se estiver corrompida, preserva o arquivo
    /// original com outro nome e recria os padrões.
    pub fn load_with_recovery(&self) -> (Config, Option<String>) {
        match self.load() {
            Ok(config) => (config, None),
            Err(error) => {
                let backup = self.path.with_extension(format!(
                    "invalid-{}.json",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or_default()
                ));
                let _ = std::fs::rename(&self.path, &backup);
                let config = Config::default();
                let _ = self.save(&config);
                (
                    config,
                    Some(format!(
                        "{error}. O arquivo anterior foi preservado em {} e os padrões foram recriados.",
                        backup.display()
                    )),
                )
            }
        }
    }

    pub fn save(&self, config: &Config) -> Result<Config, String> {
        let normalized = normalize_config(config.clone())?;
        let json = serde_json::to_vec_pretty(&normalized)
            .map_err(|e| format!("Não foi possível serializar a configuração: {e}"))?;
        paths::write_atomic(&self.path, &json)?;
        Ok(normalized)
    }

    pub fn history_path(&self) -> PathBuf {
        self.path
            .parent()
            .map(|parent| parent.join(HISTORY_FILE_NAME))
            .unwrap_or_else(|| PathBuf::from(HISTORY_FILE_NAME))
    }
}

/// Valida e normaliza valores. Retorna erro descritivo para configurações
/// inválidas em vez de aceitar silenciosamente parâmetros inseguros.
pub fn normalize_config(mut config: Config) -> Result<Config, String> {
    config.download_dir = config.download_dir.trim().to_string();
    if config.download_dir.is_empty() {
        return Err("downloadDir não pode ser vazio".to_string());
    }
    config.download_dir = paths::expand_path(&config.download_dir)
        .to_string_lossy()
        .to_string();

    config.yt_dlp_path = normalize_optional_path(config.yt_dlp_path);
    config.ffmpeg_path = normalize_optional_path(config.ffmpeg_path);

    config.max_concurrent_downloads = config
        .max_concurrent_downloads
        .clamp(1, MAX_CONCURRENT_LIMIT);

    let container = config.default_container.trim().to_ascii_lowercase();
    config.default_container = if ALLOWED_CONTAINERS.contains(&container.as_str()) {
        container
    } else {
        "mp4".to_string()
    };

    let quality = config.default_quality.trim();
    config.default_quality = if quality.is_empty() {
        "best".to_string()
    } else if quality.len() <= 40
        && quality
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '_' | '.'))
    {
        quality.to_string()
    } else {
        return Err("defaultQuality contém caracteres inválidos".to_string());
    };

    Ok(config)
}

fn normalize_optional_path(value: Option<String>) -> Option<String> {
    value
        .map(|raw| raw.trim().to_string())
        .filter(|raw| !raw.is_empty())
        .map(|raw| paths::expand_path(&raw).to_string_lossy().to_string())
}

/// Garante que o diretório de downloads exista e seja gravável.
pub fn ensure_download_dir(config: &Config) -> Result<PathBuf, String> {
    let dir = paths::expand_path(&config.download_dir);
    std::fs::create_dir_all(&dir).map_err(|e| {
        format!(
            "Não foi possível criar a pasta de downloads {}: {e}",
            dir.display()
        )
    })?;
    let probe = dir.join(format!(".vd-write-test-{}", std::process::id()));
    std::fs::write(&probe, b"ok").map_err(|e| {
        format!(
            "A pasta de downloads não é gravável ({}): {e}",
            dir.display()
        )
    })?;
    let _ = std::fs::remove_file(probe);
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vd-config-test-{}-{}-{}",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn config_with(dir: &Path) -> Config {
        Config {
            download_dir: dir.to_string_lossy().to_string(),
            ..Config::default()
        }
    }

    #[test]
    fn creates_default_config_file_on_first_load() {
        let dir = temp_dir("default");
        let store = ConfigStore::new(dir.join(CONFIG_FILE_NAME));
        let config = store.load().unwrap();
        assert!(store.path().exists());
        assert_eq!(config.max_concurrent_downloads, 2);
        assert_eq!(config.default_container, "mp4");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn saves_and_reloads_config() {
        let dir = temp_dir("roundtrip");
        let store = ConfigStore::new(dir.join(CONFIG_FILE_NAME));
        let mut config = config_with(&dir);
        config.max_concurrent_downloads = 3;
        config.default_container = "mkv".into();
        store.save(&config).unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.max_concurrent_downloads, 3);
        assert_eq!(loaded.default_container, "mkv");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn clamps_concurrency_and_normalizes_container() {
        let dir = temp_dir("normalize");
        let mut config = config_with(&dir);
        config.max_concurrent_downloads = 99;
        config.default_container = "AVI".into();
        let normalized = normalize_config(config).unwrap();
        assert_eq!(normalized.max_concurrent_downloads, MAX_CONCURRENT_LIMIT);
        assert_eq!(normalized.default_container, "mp4");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rejects_empty_download_dir() {
        let mut config = Config::default();
        config.download_dir = "   ".into();
        assert!(normalize_config(config).is_err());
    }

    #[test]
    fn rejects_invalid_quality_string() {
        let dir = temp_dir("quality");
        let mut config = config_with(&dir);
        config.default_quality = "best; rm -rf /".into();
        assert!(normalize_config(config).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn recovers_from_corrupted_config() {
        let dir = temp_dir("corrupt");
        let path = dir.join(CONFIG_FILE_NAME);
        std::fs::write(&path, b"{ not json").unwrap();
        let store = ConfigStore::new(path.clone());
        let (config, warning) = store.load_with_recovery();
        assert!(warning.is_some());
        assert_eq!(config.default_container, "mp4");
        assert!(path.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn ensures_download_dir_is_writable() {
        let dir = temp_dir("writable");
        let mut config = Config::default();
        config.download_dir = dir.join("downloads").to_string_lossy().to_string();
        let resolved = ensure_download_dir(&config).unwrap();
        assert!(resolved.exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
