//! Integração com o yt-dlp: extração de informações, montagem de argumentos e
//! interpretação estruturada do progresso.

use crate::config::ALLOWED_AUDIO_FORMATS;
use crate::deps::require_binary;
use crate::formats::{build_extracted_info, parse_info, RawInfo};
use crate::paths;
use crate::process::run_with_timeout;
use crate::protocol::{ApiError, Config, ErrorCode, ExtractedInfo};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub const EXTRACT_TIMEOUT: Duration = Duration::from_secs(120);
pub const PROGRESS_MARKER: &str = "@@PROGRESS@@";
pub const FILE_MARKER: &str = "@@FILE@@";
/// Emitido por `before_dl` com o caminho de destino antes da transferência.
/// É a melhor fonte para descobrir o `.part` mesmo se o processo for morto.
pub const DEST_MARKER: &str = "@@DEST@@";

pub fn resolve_yt_dlp(config: &Config) -> Result<PathBuf, ApiError> {
    require_binary(
        "yt-dlp",
        "yt-dlp",
        config.yt_dlp_path.as_deref(),
        ErrorCode::DependencyMissing,
    )
}

pub fn resolve_ffmpeg(config: &Config) -> Option<PathBuf> {
    paths::resolve_executable("ffmpeg", config.ffmpeg_path.as_deref())
        .ok()
        .flatten()
}

/// Algumas instalações do Python/yt-dlp no macOS não encontram o bundle de
/// certificados do sistema quando iniciadas pelo Chrome (ambiente enxuto).
/// Se o usuário já definiu `SSL_CERT_FILE`, nada é sobrescrito; caso contrário,
/// usa-se o bundle do sistema quando ele existe. Isso mantém a verificação TLS
/// ativa em vez de desativá-la.
pub fn apply_tls_environment(command: &mut Command) {
    if std::env::var_os("SSL_CERT_FILE").is_some() {
        return;
    }
    let bundle = Path::new("/etc/ssl/cert.pem");
    if bundle.is_file() {
        command.env("SSL_CERT_FILE", bundle);
    }
}

/// Executa `yt-dlp -J` e converte o resultado em informações prontas para a UI.
pub fn extract_info(config: &Config, url: &str) -> Result<ExtractedInfo, ApiError> {
    let yt_dlp = resolve_yt_dlp(config)?;
    let mut command = Command::new(&yt_dlp);
    crate::paths::apply_child_path(&mut command);
    apply_tls_environment(&mut command);
    command
        .arg("--no-playlist")
        .arg("--no-warnings")
        .arg("-J")
        .arg("--")
        .arg(url);

    let output = run_with_timeout(command, EXTRACT_TIMEOUT).map_err(|error| {
        ApiError::new(
            ErrorCode::ExtractionFailed,
            format!("Falha ao executar yt-dlp: {error}"),
        )
    })?;

    if !output.success() {
        let detail = output
            .last_error_line()
            .map(|line| friendly_yt_dlp_error(&line))
            .unwrap_or_else(|| "O yt-dlp não conseguiu analisar esta URL.".to_string());
        return Err(ApiError::new(ErrorCode::ExtractionFailed, detail));
    }

    let raw: RawInfo = parse_info(&output.stdout)?;
    let warnings = output
        .stderr
        .lines()
        .find(|line| line.starts_with("WARNING:"))
        .map(|line| line.to_string());

    let mut info = build_extracted_info(url, raw);
    if let Some(warning) = warnings {
        if info.notice.is_none() {
            info.notice = Some(warning);
        }
    }
    Ok(info)
}

/// Mensagem acionável para erros comuns do yt-dlp, sem expor caminhos privados
/// desnecessariamente.
pub fn friendly_yt_dlp_error(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    if lower.contains("unsupported version of python")
        || lower.contains("only python versions")
        || lower.contains("python 3.11 and above")
    {
        return "O yt-dlp foi iniciado com um Python antigo. Instale Python 3.11+ ou use uma versão standalone do yt-dlp; confirme com 'yt-dlp --version' no terminal. O host já prioriza ~/.local/bin, Homebrew e /usr/local/bin no PATH.".into();
    }
    if lower.contains("certificate_verify_failed") || lower.contains("certificate verify failed") {
        return "Falha de certificado TLS no yt-dlp. Reinstale/atualize o yt-dlp ou corrija os certificados do Python (Install Certificates.command). Detalhes em docs/16-solucao-de-problemas.md.".into();
    }
    if lower.contains("sign in to confirm") || lower.contains("login required") {
        return "O site exige autenticação. Esta versão não captura cookies de sessão.".into();
    }
    if lower.contains("drm") {
        return "O conteúdo usa DRM/proteção e não pode ser baixado.".into();
    }
    if lower.contains("unsupported url") {
        return "O yt-dlp não suporta esta URL. Tente a URL da página ou uma URL direta de mídia."
            .into();
    }
    if lower.contains("private video") || lower.contains("unavailable") {
        return "O vídeo está indisponível, é privado ou exige acesso que não foi fornecido."
            .into();
    }
    line.to_string()
}

#[derive(Debug, Clone)]
pub struct DownloadSpec<'a> {
    pub url: &'a str,
    pub selector: &'a str,
    pub container: Option<&'a str>,
    pub audio_format: Option<&'a str>,
    pub output_dir: &'a Path,
    pub ffmpeg: Option<&'a Path>,
}

/// Monta a lista de argumentos do yt-dlp. Nunca há interpolação de shell.
///
/// `--continue` e `--part` são sempre usados: em um download novo são no-op;
/// em uma retomada permitem que o yt-dlp reaproveite o `.part`/fragmentos. Se
/// o servidor não suportar `Range`, o próprio yt-dlp reinicia a transferência
/// do zero em vez de corromper o arquivo.
pub fn build_download_args(spec: &DownloadSpec<'_>) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "--no-playlist".into(),
        "--newline".into(),
        "--progress".into(),
        "--progress-delta".into(),
        "1".into(),
        "--no-warnings".into(),
        "--no-simulate".into(),
        "--windows-filenames".into(),
        "--continue".into(),
        "--part".into(),
        "--progress-template".into(),
        format!("download:{PROGRESS_MARKER}%(progress)j"),
        "--print".into(),
        format!("before_dl:{DEST_MARKER}%(filename)s"),
        "--print".into(),
        format!("after_move:{FILE_MARKER}%(filepath)s"),
        "--paths".into(),
        spec.output_dir.to_string_lossy().to_string(),
        "--output".into(),
        "%(title).150B [%(id)s].%(ext)s".into(),
        "--format".into(),
        spec.selector.to_string(),
    ];

    if let Some(audio_format) = spec.audio_format {
        debug_assert!(ALLOWED_AUDIO_FORMATS.contains(&audio_format));
        args.extend([
            "--extract-audio".into(),
            "--audio-format".into(),
            audio_format.to_string(),
            "--audio-quality".into(),
            "0".into(),
        ]);
    } else if let Some(container) = spec.container {
        args.extend([
            "--merge-output-format".into(),
            container.to_string(),
            "--remux-video".into(),
            container.to_string(),
        ]);
    }

    if let Some(ffmpeg) = spec.ffmpeg {
        args.push("--ffmpeg-location".into());
        args.push(ffmpeg.to_string_lossy().to_string());
    }

    args.push("--".into());
    args.push(spec.url.to_string());
    args
}

#[derive(Debug, Default, Deserialize)]
pub struct RawProgress {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub downloaded_bytes: Option<u64>,
    #[serde(default)]
    pub total_bytes: Option<u64>,
    #[serde(default)]
    pub total_bytes_estimate: Option<u64>,
    #[serde(default)]
    pub speed: Option<f64>,
    #[serde(default)]
    pub eta: Option<f64>,
    #[serde(default)]
    pub filename: Option<String>,
    /// Caminho do arquivo temporário (`.part`) informado pelo progresso.
    #[serde(default)]
    pub tmpfilename: Option<String>,
    #[serde(default, rename = "_percent")]
    pub percent: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProgressUpdate {
    pub status: String,
    pub percent: f64,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed: Option<f64>,
    pub eta_seconds: Option<i64>,
    pub filename: Option<String>,
    pub temp_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum OutputLine {
    Progress(ProgressUpdate),
    Destination(String),
    FinalFile(String),
    Ignored,
}

pub fn parse_output_line(line: &str) -> OutputLine {
    let trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix(DEST_MARKER) {
        let path = rest.trim();
        if !path.is_empty() {
            return OutputLine::Destination(path.to_string());
        }
        return OutputLine::Ignored;
    }
    if let Some(rest) = trimmed.strip_prefix(FILE_MARKER) {
        let path = rest.trim();
        if !path.is_empty() {
            return OutputLine::FinalFile(path.to_string());
        }
        return OutputLine::Ignored;
    }
    if let Some(rest) = trimmed.strip_prefix(PROGRESS_MARKER) {
        let parsed: RawProgress = match serde_json::from_str(rest) {
            Ok(value) => value,
            Err(_) => return OutputLine::Ignored,
        };
        let total = parsed.total_bytes.or(parsed.total_bytes_estimate);
        let percent = match (parsed.downloaded_bytes, total) {
            (Some(downloaded), Some(total)) if total > 0 => {
                (downloaded as f64 / total as f64 * 100.0).clamp(0.0, 100.0)
            }
            _ => parsed.percent.unwrap_or(0.0),
        };
        return OutputLine::Progress(ProgressUpdate {
            status: parsed.status.unwrap_or_else(|| "downloading".into()),
            percent,
            downloaded_bytes: parsed.downloaded_bytes,
            total_bytes: total,
            speed: parsed.speed,
            eta_seconds: parsed.eta.map(|eta| eta.round() as i64),
            filename: parsed.filename,
            temp_path: parsed.tmpfilename,
        });
    }
    OutputLine::Ignored
}

/// Detecta se o servidor recusou `Range`/retomada. Nesse caso o `.part` não
/// pode ser continuado e o estado correto é `restart_required`.
pub fn range_unsupported(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    (lower.contains("range")
        && (lower.contains("not support") || lower.contains("doesn't support")))
        || lower.contains("unable to resume")
        || lower.contains("http error 416")
}

/// Extrai um possível caminho de arquivo final de linhas de destino emitidas
/// pelo yt-dlp quando `--print` não estiver disponível em versões antigas.
pub fn parse_destination_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let rest = trimmed
        .strip_prefix("[download] Destination:")
        .or_else(|| trimmed.strip_prefix("[Merger] Merging formats into "))
        .or_else(|| trimmed.strip_prefix("[ExtractAudio] Destination:"))?;
    let cleaned = rest.trim().trim_matches('"').trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_secure_download_args() {
        let args = build_download_args(&DownloadSpec {
            url: "https://example.com/watch?v=1",
            selector: "137+140",
            container: Some("mp4"),
            audio_format: None,
            output_dir: Path::new("/tmp/downloads"),
            ffmpeg: Some(Path::new("/usr/local/bin/ffmpeg")),
        });
        assert!(args.contains(&"--format".to_string()));
        assert!(args.contains(&"137+140".to_string()));
        assert!(args.contains(&"--merge-output-format".to_string()));
        assert!(args.contains(&"--ffmpeg-location".to_string()));
        assert_eq!(args.last().unwrap(), "https://example.com/watch?v=1");
        assert!(args.iter().any(|a| a == "--"));
        assert!(!args.iter().any(|a| a.contains(';')));
        assert!(args.iter().any(|a| a == "--continue"));
        assert!(args.iter().any(|a| a == "--part"));
        assert!(args.iter().any(|a| a.starts_with("before_dl:@@DEST@@")));
    }

    #[test]
    fn parses_destination_marker_and_temp_file() {
        match parse_output_line("@@DEST@@/tmp/downloads/video.mp4") {
            OutputLine::Destination(path) => {
                assert_eq!(path, "/tmp/downloads/video.mp4");
            }
            other => panic!("esperava destino, veio {other:?}"),
        }
        let line = r#"@@PROGRESS@@{"status":"downloading","downloaded_bytes":10,"total_bytes":100,"tmpfilename":"/tmp/downloads/video.mp4.part"}"#;
        match parse_output_line(line) {
            OutputLine::Progress(progress) => {
                assert_eq!(
                    progress.temp_path.as_deref(),
                    Some("/tmp/downloads/video.mp4.part")
                );
            }
            other => panic!("esperava progresso, veio {other:?}"),
        }
    }

    #[test]
    fn detects_unsupported_range_servers() {
        assert!(range_unsupported(
            "ERROR: Unable to resume: server doesn't support Range requests"
        ));
        assert!(range_unsupported(
            "HTTP Error 416: Requested Range Not Satisfiable"
        ));
        assert!(range_unsupported(
            "The server does not support range requests"
        ));
        assert!(!range_unsupported("ERROR: Video unavailable"));
    }

    #[test]
    fn audio_format_adds_extract_audio_flags() {
        let args = build_download_args(&DownloadSpec {
            url: "https://example.com/v",
            selector: "bestaudio/best",
            container: None,
            audio_format: Some("mp3"),
            output_dir: Path::new("/tmp"),
            ffmpeg: None,
        });
        assert!(args.contains(&"--extract-audio".to_string()));
        assert!(args.contains(&"--audio-format".to_string()));
        assert!(args.contains(&"mp3".to_string()));
        assert!(!args.contains(&"--merge-output-format".to_string()));
    }

    #[test]
    fn parses_download_progress_json() {
        let line = r#"@@PROGRESS@@{"status": "downloading", "downloaded_bytes": 5242880, "total_bytes": 10485760, "speed": 2097152.0, "eta": 3, "filename": "video.mp4", "_percent": 0.5}"#;
        match parse_output_line(line) {
            OutputLine::Progress(progress) => {
                assert_eq!(progress.status, "downloading");
                assert!((progress.percent - 50.0).abs() < 0.01);
                assert_eq!(progress.total_bytes, Some(10_485_760));
                assert_eq!(progress.speed, Some(2_097_152.0));
                assert_eq!(progress.eta_seconds, Some(3));
                assert_eq!(progress.filename.as_deref(), Some("video.mp4"));
            }
            other => panic!("esperava progresso, veio {other:?}"),
        }
    }

    #[test]
    fn parses_finished_progress_with_percent_field() {
        let line = r#"@@PROGRESS@@{"status": "finished", "downloaded_bytes": 100, "total_bytes": 100, "speed": 10.0}"#;
        match parse_output_line(line) {
            OutputLine::Progress(progress) => {
                assert_eq!(progress.percent, 100.0);
                assert_eq!(progress.status, "finished");
                assert_eq!(progress.eta_seconds, None);
            }
            other => panic!("esperava progresso, veio {other:?}"),
        }
    }

    #[test]
    fn parses_final_file_marker() {
        match parse_output_line("@@FILE@@/Users/me/Downloads/VideoDownloader/a.mp4") {
            OutputLine::FinalFile(path) => {
                assert_eq!(path, "/Users/me/Downloads/VideoDownloader/a.mp4")
            }
            other => panic!("esperava arquivo final, veio {other:?}"),
        }
    }

    #[test]
    fn maps_old_python_error_to_actionable_message() {
        let message = friendly_yt_dlp_error(
            "ImportError: You are using an unsupported version of Python. Only Python versions 3.11 and above are supported by yt-dlp",
        );
        assert!(message.contains("Python 3.11+"));
        assert!(!message.starts_with("ImportError"));
    }

    #[test]
    fn ignores_unstructured_lines() {
        assert_eq!(
            parse_output_line("[download] 10% of 1MiB"),
            OutputLine::Ignored
        );
        assert_eq!(
            parse_output_line("@@PROGRESS@@not-json"),
            OutputLine::Ignored
        );
    }

    #[test]
    fn parses_destination_and_merger_lines() {
        assert_eq!(
            parse_destination_line("[download] Destination: video.mp4"),
            Some("video.mp4".into())
        );
        assert_eq!(
            parse_destination_line("[Merger] Merging formats into \"video.mkv\""),
            Some("video.mkv".into())
        );
    }

    #[test]
    fn friendly_errors_are_actionable() {
        assert!(friendly_yt_dlp_error("ERROR: certificate verify failed").contains("certificado"));
        assert!(
            friendly_yt_dlp_error("ERROR: Sign in to confirm your age").contains("autenticação")
        );
        assert!(friendly_yt_dlp_error("ERROR: Unsupported URL").contains("não suporta"));
    }
}
