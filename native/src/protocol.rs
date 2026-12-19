//! Definição do protocolo JSON trocado entre a extensão e o host nativo.
//!
//! Todas as mensagens têm um envelope com `id` e `type`. Requisições usam
//! `type: <COMMAND>` e um `payload`; respostas usam `type: "RESPONSE"`; eventos
//! assíncronos usam `type: "EVENT"` e `event: <NAME>`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PROTOCOL_VERSION: u32 = 1;
pub const HOST_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const HOST_NAME: &str = "com.pedro.videodownloader";

/// Códigos de erro estáveis consumidos pela extensão.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    InvalidRequest,
    InvalidUrl,
    BlockedUrl,
    InvalidArguments,
    DependencyMissing,
    ExtractionFailed,
    #[allow(dead_code)]
    DownloadFailed,
    NotFound,
    ConfigError,
    HistoryError,
    Conflict,
    NotResumable,
    Internal,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: None,
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({:?})", self.message, self.code)
    }
}

impl std::error::Error for ApiError {}

/// Envelope recebido do Chrome.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestEnvelope {
    pub id: String,
    #[serde(rename = "type")]
    pub command: String,
    #[serde(default)]
    pub payload: Value,
}

/// Envelope de resposta. `type` é sempre `"RESPONSE"`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResponseEnvelope {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ApiError>,
}

impl ResponseEnvelope {
    pub fn success(id: impl Into<String>, payload: Value) -> Self {
        Self {
            id: id.into(),
            kind: "RESPONSE",
            ok: true,
            payload: Some(payload),
            error: None,
        }
    }

    pub fn failure(id: impl Into<String>, error: ApiError) -> Self {
        Self {
            id: id.into(),
            kind: "RESPONSE",
            ok: false,
            payload: None,
            error: Some(error),
        }
    }
}

/// Evento assíncrono enviado do host para a extensão.
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EventEnvelope {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub event: String,
    pub payload: Value,
}

impl EventEnvelope {
    pub fn new(event: &str, payload: Value) -> Self {
        Self {
            request_id: None,
            kind: "EVENT",
            event: event.to_string(),
            payload,
        }
    }
}

// ---------------------------------------------------------------------------
// Payloads de requisição
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UrlPayload {
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartDownloadPayload {
    pub url: String,
    #[serde(default)]
    pub selector: Option<String>,
    #[serde(default)]
    pub container: Option<String>,
    #[serde(default)]
    pub audio_format: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadIdPayload {
    pub download_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveDownloadPayload {
    pub download_id: String,
    /// Remove também `.part`/fragmentos. O arquivo final nunca é apagado.
    #[serde(default)]
    pub delete_files: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusQueryPayload {
    #[serde(default)]
    pub download_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryQueryPayload {
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenLocationPayload {
    #[serde(default)]
    pub download_id: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    #[serde(default = "default_download_dir")]
    pub download_dir: String,
    #[serde(default)]
    pub yt_dlp_path: Option<String>,
    #[serde(default)]
    pub ffmpeg_path: Option<String>,
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent_downloads: u32,
    #[serde(default = "default_container")]
    pub default_container: String,
    #[serde(default = "default_quality")]
    pub default_quality: String,
}

fn default_download_dir() -> String {
    crate::paths::default_download_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default()
}

fn default_max_concurrent() -> u32 {
    2
}

fn default_container() -> String {
    "mp4".to_string()
}

fn default_quality() -> String {
    "best".to_string()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            download_dir: default_download_dir(),
            yt_dlp_path: None,
            ffmpeg_path: None,
            max_concurrent_downloads: default_max_concurrent(),
            default_container: default_container(),
            default_quality: default_quality(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateConfigPayload {
    pub config: Config,
}

// ---------------------------------------------------------------------------
// Payloads de resposta
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PongPayload {
    pub pong: bool,
    pub host_version: String,
    pub protocol_version: u32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionPayload {
    pub host_version: String,
    pub protocol_version: u32,
    pub os: String,
    pub arch: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencyInfo {
    pub name: String,
    pub available: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DependenciesReport {
    pub yt_dlp: DependencyInfo,
    pub ffmpeg: DependencyInfo,
    pub download_dir: String,
    pub download_dir_writable: bool,
    pub config_path: String,
    pub history_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatSummary {
    pub id: String,
    pub ext: String,
    pub height: Option<u32>,
    pub width: Option<u32>,
    pub fps: Option<f64>,
    pub vcodec: Option<String>,
    pub acodec: Option<String>,
    pub file_size: Option<u64>,
    pub format_note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityOption {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub ext: String,
    pub selector: String,
    pub needs_merging: bool,
    pub file_size: Option<u64>,
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedInfo {
    pub source_url: String,
    pub webpage_url: String,
    pub title: String,
    pub uploader: Option<String>,
    pub duration_seconds: Option<f64>,
    pub thumbnail: Option<String>,
    pub is_live: bool,
    pub has_drm: bool,
    pub qualities: Vec<QualityOption>,
    pub formats: Vec<FormatSummary>,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DownloadStatus {
    pub id: String,
    pub url: String,
    pub title: String,
    pub state: String,
    pub progress: f64,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed_bytes_per_second: Option<f64>,
    pub eta_seconds: Option<i64>,
    pub filename: Option<String>,
    pub file_path: Option<String>,
    pub file_size: Option<u64>,
    pub selector: String,
    pub container: Option<String>,
    pub audio_format: Option<String>,
    /// Diretório escolhido no momento em que o download foi criado. É usado
    /// para retomar mesmo que a configuração global mude depois.
    pub download_dir: Option<String>,
    /// Arquivo temporário conhecido (`.part`, fragmento ou `.ytdl`).
    pub temp_path: Option<String>,
    /// `Some(true)` quando a retomada é possível, `Some(false)` quando um
    /// reinício é obrigatório e `None` quando ainda não foi avaliado.
    pub resume_supported: Option<bool>,
    /// Motivo legível quando a retomada não é possível.
    pub resume_reason: Option<String>,
    /// Número da tentativa atual (1 na criação, incrementado em cada reinício).
    pub attempt: u32,
    pub error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadListPayload {
    pub downloads: Vec<DownloadStatus>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartDownloadResult {
    pub download: DownloadStatus,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: String,
    pub title: String,
    pub url: String,
    pub selector: String,
    pub container: Option<String>,
    pub audio_format: Option<String>,
    pub file_path: Option<String>,
    pub file_size: Option<u64>,
    pub status: String,
    pub error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryListPayload {
    pub items: Vec<HistoryItem>,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OkPayload {
    pub ok: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_envelope_parses_conceptual_example() {
        let raw = r#"{
            "id": "download-001",
            "type": "START_DOWNLOAD",
            "payload": { "url": "https://example.com/video", "selector": "best" }
        }"#;
        let request: RequestEnvelope = serde_json::from_str(raw).unwrap();
        assert_eq!(request.id, "download-001");
        assert_eq!(request.command, "START_DOWNLOAD");
        assert_eq!(request.payload["selector"], "best");
    }

    #[test]
    fn response_serializes_camel_case_fields() {
        let response =
            ResponseEnvelope::success("abc", serde_json::json!({ "downloadId": "dl-1" }));
        let json = serde_json::to_value(&response).unwrap();
        assert_eq!(json["type"], "RESPONSE");
        assert_eq!(json["ok"], true);
        assert_eq!(json["id"], "abc");
        assert!(json.get("error").is_none());
    }

    #[test]
    fn error_code_is_screaming_snake_case() {
        let error = ApiError::new(ErrorCode::BlockedUrl, "bloqueado");
        let json = serde_json::to_value(error).unwrap();
        assert_eq!(json["code"], "BLOCKED_URL");
    }

    #[test]
    fn start_payload_defaults_optional_fields() {
        let payload: StartDownloadPayload =
            serde_json::from_value(serde_json::json!({ "url": "https://example.com/v" })).unwrap();
        assert!(payload.selector.is_none());
        assert!(payload.audio_format.is_none());
    }

    #[test]
    fn config_defaults_are_sane() {
        let config = Config::default();
        assert_eq!(config.max_concurrent_downloads, 2);
        assert_eq!(config.default_container, "mp4");
        assert_eq!(config.default_quality, "best");
    }

    #[test]
    fn event_envelope_has_type_event() {
        let event = EventEnvelope::new("DOWNLOAD_PROGRESS", serde_json::json!({ "id": "dl-1" }));
        let json = serde_json::to_value(event).unwrap();
        assert_eq!(json["type"], "EVENT");
        assert_eq!(json["event"], "DOWNLOAD_PROGRESS");
        assert_eq!(json["payload"]["id"], "dl-1");
    }
}
