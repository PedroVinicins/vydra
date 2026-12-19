//! Despacho de requisições e ciclo de vida do host Native Messaging.

use crate::config::{ensure_download_dir, normalize_config, ConfigStore};
use crate::deps::check_dependencies;
use crate::history::History;
use crate::manager::{EventSink, Manager};
use crate::protocol::{
    ApiError, Config, DownloadIdPayload, DownloadListPayload, DownloadStatus, ErrorCode,
    HistoryQueryPayload, OkPayload, OpenLocationPayload, PongPayload, RemoveDownloadPayload,
    RequestEnvelope, ResponseEnvelope, StartDownloadPayload, StartDownloadResult,
    StatusQueryPayload, UpdateConfigPayload, UrlPayload, VersionPayload, HOST_VERSION,
    PROTOCOL_VERSION,
};
use crate::url_policy::validate_url;
use crate::ytdlp;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::io;
use std::sync::{mpsc, Arc, Mutex};

type SharedWriter = Arc<Mutex<io::Stdout>>;

pub struct Host {
    manager: Arc<Manager>,
    config_store: Arc<ConfigStore>,
    history: Arc<History>,
}

impl Host {
    pub fn new(
        manager: Arc<Manager>,
        config_store: Arc<ConfigStore>,
        history: Arc<History>,
    ) -> Self {
        Self {
            manager,
            config_store,
            history,
        }
    }

    pub fn handle(&self, request: &RequestEnvelope) -> ResponseEnvelope {
        let id = request.id.clone();
        let result = self.dispatch(&request.command, request.payload.clone());
        match result {
            Ok(payload) => ResponseEnvelope::success(id, payload),
            Err(error) => ResponseEnvelope::failure(id, error),
        }
    }

    fn dispatch(&self, command: &str, payload: Value) -> Result<Value, ApiError> {
        match command {
            "PING" => Ok(json!(PongPayload {
                pong: true,
                host_version: HOST_VERSION.to_string(),
                protocol_version: PROTOCOL_VERSION,
            })),
            "GET_VERSION" => Ok(json!(VersionPayload {
                host_version: HOST_VERSION.to_string(),
                protocol_version: PROTOCOL_VERSION,
                os: std::env::consts::OS.to_string(),
                arch: std::env::consts::ARCH.to_string(),
            })),
            "CHECK_DEPENDENCIES" => {
                let config = self.current_config()?;
                let report = check_dependencies(
                    &config,
                    self.config_store.path(),
                    &self.config_store.history_path(),
                );
                Ok(json!(report))
            }
            "GET_CONFIG" => Ok(json!(self.current_config()?)),
            "SET_CONFIG" => {
                let update: UpdateConfigPayload = parse_payload(payload, "SET_CONFIG")?;
                let normalized = normalize_config(update.config)
                    .map_err(|error| ApiError::new(ErrorCode::ConfigError, error))?;
                ensure_download_dir(&normalized)
                    .map_err(|error| ApiError::new(ErrorCode::ConfigError, error))?;
                let saved = self
                    .config_store
                    .save(&normalized)
                    .map_err(|error| ApiError::new(ErrorCode::ConfigError, error))?;
                self.manager.update_config(saved.clone());
                Ok(json!(saved))
            }
            "EXTRACT_INFO" => {
                let request: UrlPayload = parse_payload(payload, "EXTRACT_INFO")?;
                let url = validate_url(&request.url)?;
                let info = ytdlp::extract_info(&self.current_config()?, url.as_str())?;
                Ok(json!(info))
            }
            "START_DOWNLOAD" => {
                let request: StartDownloadPayload = parse_payload(payload, "START_DOWNLOAD")?;
                let status = self.manager.start(None, request)?;
                Ok(json!(StartDownloadResult { download: status }))
            }
            "CANCEL_DOWNLOAD" => {
                let request: DownloadIdPayload = parse_payload(payload, "CANCEL_DOWNLOAD")?;
                let status = self.manager.cancel(&request.download_id)?;
                Ok(json!(StartDownloadResult { download: status }))
            }
            "PAUSE_DOWNLOAD" => {
                let request: DownloadIdPayload = parse_payload(payload, "PAUSE_DOWNLOAD")?;
                let status = self.manager.pause(&request.download_id)?;
                Ok(json!(StartDownloadResult { download: status }))
            }
            "RESUME_DOWNLOAD" => {
                let request: DownloadIdPayload = parse_payload(payload, "RESUME_DOWNLOAD")?;
                let status = self.manager.resume(&request.download_id)?;
                Ok(json!(StartDownloadResult { download: status }))
            }
            "RESTART_DOWNLOAD" => {
                let request: DownloadIdPayload = parse_payload(payload, "RESTART_DOWNLOAD")?;
                let status = self.manager.restart(&request.download_id)?;
                Ok(json!(StartDownloadResult { download: status }))
            }
            "REMOVE_DOWNLOAD" => {
                let request: RemoveDownloadPayload = parse_payload(payload, "REMOVE_DOWNLOAD")?;
                self.manager
                    .remove(&request.download_id, request.delete_files)?;
                Ok(json!(OkPayload { ok: true }))
            }
            "GET_DOWNLOAD_STATUS" => {
                let query: StatusQueryPayload = parse_payload(payload, "GET_DOWNLOAD_STATUS")?;
                let downloads: Vec<DownloadStatus> = match query.download_id {
                    Some(id) => match self.manager.get(&id) {
                        Some(status) => vec![status],
                        None => {
                            return Err(ApiError::new(
                                ErrorCode::NotFound,
                                "Download não encontrado.",
                            ))
                        }
                    },
                    None => self.manager.list(),
                };
                Ok(json!(DownloadListPayload { downloads }))
            }
            "GET_HISTORY" => {
                let query: HistoryQueryPayload = parse_payload(payload, "GET_HISTORY")?;
                let limit = query.limit.unwrap_or(100).clamp(1, 500);
                let offset = query.offset.unwrap_or(0);
                let page = self
                    .history
                    .list(limit, offset)
                    .map_err(|error| ApiError::new(ErrorCode::HistoryError, error))?;
                Ok(json!(page))
            }
            "DELETE_HISTORY" => {
                let request: DownloadIdPayload = parse_payload(payload, "DELETE_HISTORY")?;
                let deleted = self
                    .history
                    .delete(&request.download_id)
                    .map_err(|error| ApiError::new(ErrorCode::HistoryError, error))?;
                if !deleted {
                    return Err(ApiError::new(
                        ErrorCode::NotFound,
                        "Registro de histórico não encontrado.",
                    ));
                }
                Ok(json!(OkPayload { ok: true }))
            }
            "OPEN_LOCATION" => {
                let request: OpenLocationPayload = parse_payload(payload, "OPEN_LOCATION")?;
                self.manager
                    .open_location(request.download_id.as_deref(), request.path.as_deref())?;
                Ok(json!(OkPayload { ok: true }))
            }
            other => Err(ApiError::new(
                ErrorCode::InvalidRequest,
                format!("Comando desconhecido: {other}"),
            )),
        }
    }

    fn current_config(&self) -> Result<Config, ApiError> {
        self.config_store
            .load()
            .map_err(|error| ApiError::new(ErrorCode::ConfigError, error))
    }
}

fn parse_payload<T: DeserializeOwned>(payload: Value, command: &str) -> Result<T, ApiError> {
    serde_json::from_value(payload).map_err(|error| {
        ApiError::new(
            ErrorCode::InvalidRequest,
            format!("Payload inválido para {command}: {error}"),
        )
    })
}

/// Thread única de escrita de eventos. Respostas usam o mesmo `Mutex` de
/// stdout, garantindo que mensagens nunca se intercalem.
fn spawn_event_writer(
    receiver: mpsc::Receiver<crate::protocol::EventEnvelope>,
    stdout: SharedWriter,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for event in receiver {
            let Ok(mut writer) = stdout.lock() else {
                break;
            };
            if crate::framing::write_message(&mut *writer, &event).is_err() {
                break;
            }
        }
    })
}

fn write_response(stdout: &SharedWriter, response: &ResponseEnvelope) {
    if let Ok(mut writer) = stdout.lock() {
        let _ = crate::framing::write_message(&mut *writer, response);
    }
}

pub fn run() -> Result<(), String> {
    let config_store = Arc::new(ConfigStore::from_app_dir()?);
    let (config, warning) = config_store.load_with_recovery();
    if let Some(warning) = warning {
        eprintln!("[host] aviso de configuração: {warning}");
    }

    let history = match History::open(&config_store.history_path()) {
        Ok(history) => Arc::new(history),
        Err(error) => {
            eprintln!("[host] aviso: histórico persistente indisponível ({error}). Usando banco em memória.");
            Arc::new(History::in_memory().map_err(|e| format!("Falha ao iniciar histórico: {e}"))?)
        }
    };

    let stdout: SharedWriter = Arc::new(Mutex::new(io::stdout()));
    let (event_sender, event_receiver) = mpsc::channel();
    let writer = spawn_event_writer(event_receiver, Arc::clone(&stdout));

    let manager = Arc::new(Manager::new(
        config,
        Arc::clone(&history),
        EventSink::new(event_sender),
    ));
    // Reconcilia banco x processos antes de aceitar comandos: retoma
    // automaticamente o que pode ser retomado e reenfileira o que perdeu o
    // worker sem deixar downloads cancelados "ressuscitarem".
    manager.recover_startup();
    manager.start_monitor();
    let host = Arc::new(Host::new(
        Arc::clone(&manager),
        Arc::clone(&config_store),
        Arc::clone(&history),
    ));

    eprintln!(
        "[host] Video Downloader host v{HOST_VERSION} (protocolo {PROTOCOL_VERSION}) iniciado"
    );

    let stdin = io::stdin();
    let mut reader = stdin.lock();
    loop {
        match crate::framing::read_message(&mut reader) {
            Ok(Some(bytes)) => {
                let host = Arc::clone(&host);
                let stdout = Arc::clone(&stdout);
                std::thread::spawn(move || {
                    let request: RequestEnvelope = match serde_json::from_slice(&bytes) {
                        Ok(request) => request,
                        Err(error) => {
                            write_response(
                                &stdout,
                                &ResponseEnvelope::failure(
                                    "",
                                    ApiError::new(
                                        ErrorCode::InvalidRequest,
                                        format!("Mensagem inválida: {error}"),
                                    ),
                                ),
                            );
                            return;
                        }
                    };
                    let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        host.handle(&request)
                    }))
                    .unwrap_or_else(|_| {
                        ResponseEnvelope::failure(
                            request.id.clone(),
                            ApiError::new(
                                ErrorCode::Internal,
                                "Erro interno ao processar a solicitação.",
                            ),
                        )
                    });
                    write_response(&stdout, &response);
                });
            }
            Ok(None) => {
                eprintln!("[host] stdin encerrado; finalizando.");
                break;
            }
            Err(error) => {
                eprintln!("[host] erro de enquadramento: {error}");
                write_response(
                    &stdout,
                    &ResponseEnvelope::failure(
                        "",
                        ApiError::new(ErrorCode::InvalidRequest, error.to_string()),
                    ),
                );
                break;
            }
        }
    }

    drop(manager);
    drop(host);
    let _ = writer;
    Ok(())
}

/// Verificação de dependências em modo CLI (`--check`).
pub fn check_cli() -> Result<(), String> {
    let store = ConfigStore::from_app_dir()?;
    let (config, warning) = store.load_with_recovery();
    if let Some(warning) = warning {
        eprintln!("[host] aviso: {warning}");
    }
    let report = check_dependencies(&config, store.path(), &store.history_path());
    println!(
        "{}",
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
    );
    Ok(())
}

/// Testa a extração em modo CLI (`--extract <url>`), útil para diagnóstico.
pub fn extract_cli(url: &str) -> Result<(), String> {
    let store = ConfigStore::from_app_dir()?;
    let (config, _) = store.load_with_recovery();
    let url = validate_url(url).map_err(|error| error.message)?;
    let info = ytdlp::extract_info(&config, url.as_str()).map_err(|error| error.message)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&info).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn validate_extension_id(extension_id: &str) -> Result<(), String> {
    if extension_id.len() != 32 || !extension_id.chars().all(|c| ('a'..='p').contains(&c)) {
        return Err(
            "ID de extensão inválido. Use os 32 caracteres exibidos em chrome://extensions.".into(),
        );
    }
    Ok(())
}

fn manifest_json(extension_id: &str) -> Result<serde_json::Value, String> {
    validate_extension_id(extension_id)?;
    let host_path = std::env::current_exe()
        .map_err(|e| format!("Não foi possível localizar o executável: {e}"))?;
    Ok(json!({
        "name": "com.pedro.videodownloader",
        "description": "Video Downloader local native host",
        "path": host_path.to_string_lossy(),
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{extension_id}/")]
    }))
}

/// Gera o manifesto de instalação apenas com o ID de extensão informado.
pub fn print_manifest(extension_id: &str) -> Result<(), String> {
    let manifest = manifest_json(extension_id)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?
    );
    Ok(())
}

/// Instala o manifesto no local padrão da plataforma e, no Windows, registra
/// a chave HKCU do Chrome. Não requer privilégios administrativos.
pub fn install_host(extension_id: &str) -> Result<(), String> {
    let manifest = manifest_json(extension_id)?;
    let contents =
        serde_json::to_vec_pretty(&manifest).map_err(|e| format!("Manifesto inválido: {e}"))?;
    let paths = crate::platform::manifest_paths(crate::protocol::HOST_NAME)?;
    for path in &paths {
        crate::paths::write_atomic(path, &contents)?;
    }
    let primary = paths
        .first()
        .ok_or("Nenhum caminho de manifesto disponível")?;
    crate::platform::register_manifest(crate::protocol::HOST_NAME, primary)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "ok": true,
            "hostName": crate::protocol::HOST_NAME,
            "manifests": paths.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>(),
            "registryKey": if crate::platform::is_windows() {
                Some(crate::platform::registry_key(crate::protocol::HOST_NAME))
            } else {
                None
            },
            "host": std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_default()
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}

/// Remove o manifesto e a chave de registro. Configuração, banco e downloads
/// NÃO são apagados.
pub fn uninstall_host() -> Result<(), String> {
    crate::platform::unregister_manifest(crate::protocol::HOST_NAME)?;
    let mut removed = Vec::new();
    for path in crate::platform::manifest_paths(crate::protocol::HOST_NAME)? {
        if path.exists() {
            std::fs::remove_file(&path)
                .map_err(|e| format!("Não foi possível remover {}: {e}", path.display()))?;
            removed.push(path.to_string_lossy().to_string());
        }
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "ok": true,
            "removedManifests": removed,
            "registryRemoved": crate::platform::is_windows(),
            "note": "Configuração, banco e downloads foram preservados."
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}

/// Diagnóstico de instalação (caminhos + presença da chave HKCU).
pub fn install_status() -> Result<(), String> {
    let paths = crate::platform::manifest_paths(crate::protocol::HOST_NAME)?;
    let manifests: Vec<serde_json::Value> = paths
        .iter()
        .map(|path| {
            json!({
                "path": path.to_string_lossy(),
                "exists": path.exists()
            })
        })
        .collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "hostName": crate::protocol::HOST_NAME,
            "os": crate::platform::os_name(),
            "binDir": crate::platform::install_bin_dir().map(|p| p.to_string_lossy().to_string()).ok(),
            "manifests": manifests,
            "registryKey": crate::platform::registry_key(crate::protocol::HOST_NAME),
            "registryInstalled": crate::platform::registry_installed(crate::protocol::HOST_NAME),
            "host": std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_default()
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Config;
    use std::path::PathBuf;

    fn temp_store() -> (ConfigStore, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "vd-host-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        (ConfigStore::new(dir.join("config.json")), dir)
    }

    fn host() -> (Arc<Host>, PathBuf) {
        let (store, dir) = temp_store();
        let mut config = Config::default();
        config.download_dir = dir.join("downloads").to_string_lossy().to_string();
        store.save(&config).unwrap();
        let history = Arc::new(History::in_memory().unwrap());
        let (sender, _receiver) = mpsc::channel();
        let manager = Arc::new(Manager::new(
            config,
            Arc::clone(&history),
            EventSink::new(sender),
        ));
        (Arc::new(Host::new(manager, Arc::new(store), history)), dir)
    }

    fn request(command: &str, payload: Value) -> RequestEnvelope {
        RequestEnvelope {
            id: "req-1".into(),
            command: command.into(),
            payload,
        }
    }

    #[test]
    fn handles_ping() {
        let (host, dir) = host();
        let response = host.handle(&request("PING", json!({})));
        assert!(response.ok);
        let payload = response.payload.unwrap();
        assert_eq!(payload["pong"], true);
        assert_eq!(payload["protocolVersion"], PROTOCOL_VERSION);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn handles_version_and_unknown_command() {
        let (host, dir) = host();
        let response = host.handle(&request("GET_VERSION", json!({})));
        assert!(response.ok);
        assert_eq!(response.payload.unwrap()["os"], std::env::consts::OS);

        let response = host.handle(&request("DO_SOMETHING_ELSE", json!({})));
        assert!(!response.ok);
        assert_eq!(response.error.unwrap().code, ErrorCode::InvalidRequest);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn blocks_internal_url_in_extract_info() {
        let (host, dir) = host();
        let response = host.handle(&request(
            "EXTRACT_INFO",
            json!({ "url": "http://127.0.0.1/video" }),
        ));
        assert!(!response.ok);
        assert_eq!(response.error.unwrap().code, ErrorCode::BlockedUrl);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn validates_set_config() {
        let (host, dir) = host();
        let response = host.handle(&request(
            "SET_CONFIG",
            json!({ "config": { "downloadDir": "", "maxConcurrentDownloads": 2 } }),
        ));
        assert!(!response.ok);
        assert_eq!(response.error.unwrap().code, ErrorCode::ConfigError);

        let response = host.handle(&request(
            "SET_CONFIG",
            json!({
                "config": {
                    "downloadDir": dir.join("downloads").to_string_lossy(),
                    "maxConcurrentDownloads": 3,
                    "defaultContainer": "mkv",
                    "defaultQuality": "best",
                    "ytDlpPath": null,
                    "ffmpegPath": null
                }
            }),
        ));
        assert!(response.ok);
        assert_eq!(response.payload.unwrap()["maxConcurrentDownloads"], 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn history_and_download_status_are_empty_initially() {
        let (host, dir) = host();
        let response = host.handle(&request("GET_HISTORY", json!({})));
        assert!(response.ok);
        assert_eq!(
            response.payload.unwrap()["items"].as_array().unwrap().len(),
            0
        );

        let response = host.handle(&request("GET_DOWNLOAD_STATUS", json!({})));
        assert!(response.ok);
        assert_eq!(
            response.payload.unwrap()["downloads"]
                .as_array()
                .unwrap()
                .len(),
            0
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn delete_missing_history_is_not_found() {
        let (host, dir) = host();
        let response = host.handle(&request("DELETE_HISTORY", json!({ "downloadId": "nope" })));
        assert!(!response.ok);
        assert_eq!(response.error.unwrap().code, ErrorCode::NotFound);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rejects_malformed_payloads() {
        let (host, dir) = host();
        let response = host.handle(&request("START_DOWNLOAD", json!({ "nope": true })));
        assert!(!response.ok);
        assert_eq!(response.error.unwrap().code, ErrorCode::InvalidRequest);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn validates_manifest_extension_id() {
        assert!(print_manifest("invalido").is_err());
        assert!(print_manifest("abcdefghijklmnopabcdefghijklmnop").is_ok());
    }
}
