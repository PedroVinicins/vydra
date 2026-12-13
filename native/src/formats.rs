//! Interpretação do JSON do `yt-dlp -J` e construção de opções de qualidade.
//!
//! Nenhuma resolução é inventada: as opções são derivadas dos formatos que o
//! yt-dlp realmente reportou para a URL consultada.

use crate::protocol::{ApiError, ErrorCode, ExtractedInfo, FormatSummary, QualityOption};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, Default)]
pub struct RawInfo {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub uploader: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub webpage_url: Option<String>,
    #[serde(default)]
    pub is_live: Option<bool>,
    #[serde(default)]
    pub formats: Vec<RawFormat>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct RawFormat {
    #[serde(default)]
    pub format_id: Option<String>,
    #[serde(default)]
    pub format_note: Option<String>,
    #[serde(default)]
    pub ext: Option<String>,
    #[serde(default)]
    pub protocol: Option<String>,
    #[serde(default)]
    pub vcodec: Option<String>,
    #[serde(default)]
    pub acodec: Option<String>,
    #[serde(default)]
    pub video_ext: Option<String>,
    #[serde(default)]
    pub audio_ext: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub fps: Option<f64>,
    #[serde(default)]
    pub filesize: Option<u64>,
    #[serde(default)]
    pub filesize_approx: Option<u64>,
    #[serde(default)]
    pub tbr: Option<f64>,
    #[serde(default)]
    pub abr: Option<f64>,
    #[serde(default)]
    pub has_drm: Option<bool>,
}

impl RawFormat {
    pub fn is_drm(&self) -> bool {
        self.has_drm.unwrap_or(false)
    }

    pub fn has_video(&self) -> bool {
        self.vcodec
            .as_deref()
            .map(|codec| !codec.is_empty() && codec != "none")
            .unwrap_or(false)
            || self
                .video_ext
                .as_deref()
                .map(|ext| !ext.is_empty() && ext != "none")
                .unwrap_or(false)
    }

    pub fn has_audio(&self) -> bool {
        self.acodec
            .as_deref()
            .map(|codec| !codec.is_empty() && codec != "none")
            .unwrap_or(false)
            || self
                .audio_ext
                .as_deref()
                .map(|ext| !ext.is_empty() && ext != "none")
                .unwrap_or(false)
    }

    pub fn size(&self) -> Option<u64> {
        self.filesize.or(self.filesize_approx)
    }

    pub fn ext(&self) -> String {
        self.ext.clone().unwrap_or_else(|| "desconhecido".into())
    }

    fn usable(&self) -> bool {
        let Some(id) = self.format_id.as_deref() else {
            return false;
        };
        if id.is_empty() || self.is_drm() {
            return false;
        }
        if self.protocol.as_deref() == Some("mhtml") || self.ext.as_deref() == Some("mhtml") {
            return false;
        }
        self.has_video() || self.has_audio()
    }

    fn score(&self) -> f64 {
        self.tbr.or(self.abr).or(Some(0.0)).unwrap_or(0.0) + self.fps.unwrap_or(0.0) / 1000.0
    }
}

pub fn parse_info(raw: &str) -> Result<RawInfo, ApiError> {
    // `yt-dlp -J` ocasionalmente imprime avisos antes do JSON. Recortamos do
    // primeiro `{` até o fim para tolerar esse comportamento.
    let trimmed = raw.trim();
    let json_slice = if trimmed.starts_with('{') {
        trimmed
    } else {
        let start = trimmed.find('{').ok_or_else(|| {
            ApiError::new(
                ErrorCode::ExtractionFailed,
                "O yt-dlp não retornou JSON válido.",
            )
        })?;
        &trimmed[start..]
    };
    serde_json::from_str(json_slice).map_err(|e| {
        ApiError::new(
            ErrorCode::ExtractionFailed,
            format!("Não foi possível interpretar a resposta do yt-dlp: {e}"),
        )
    })
}

pub fn build_extracted_info(source_url: &str, info: RawInfo) -> ExtractedInfo {
    let mut usable: Vec<&RawFormat> = info.formats.iter().filter(|f| f.usable()).collect();
    usable.sort_by(|a, b| {
        b.height
            .unwrap_or(0)
            .cmp(&a.height.unwrap_or(0))
            .then_with(|| {
                b.score()
                    .partial_cmp(&a.score())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });

    let formats: Vec<FormatSummary> = usable
        .iter()
        .take(60)
        .map(|format| FormatSummary {
            id: format.format_id.clone().unwrap_or_default(),
            ext: format.ext(),
            height: format.height,
            width: format.width,
            fps: format.fps,
            vcodec: format.vcodec.clone().filter(|c| c != "none"),
            acodec: format.acodec.clone().filter(|c| c != "none"),
            file_size: format.size(),
            format_note: format.format_note.clone(),
        })
        .collect();

    let has_drm = info.formats.iter().any(|f| f.is_drm());
    let mut qualities = build_quality_options(&info.formats);

    let max_height = qualities.iter().filter_map(|q| q.height).max();

    // Opção "melhor qualidade" sempre presente quando há vídeo.
    if qualities.iter().any(|q| q.kind == "video") {
        let has_video_only = info
            .formats
            .iter()
            .any(|f| f.usable() && f.has_video() && !f.has_audio());
        let has_audio_only = info
            .formats
            .iter()
            .any(|f| f.usable() && !f.has_video() && f.has_audio());
        let progressive_at_max = info
            .formats
            .iter()
            .filter(|f| f.usable() && f.has_video() && f.has_audio())
            .any(|f| f.height == max_height);
        let needs_merging = has_video_only && has_audio_only && !progressive_at_max;
        qualities.insert(
            0,
            QualityOption {
                id: "best".into(),
                label: "Melhor qualidade".into(),
                kind: "video".into(),
                height: max_height,
                fps: None,
                ext: "auto".into(),
                selector: "bestvideo*+bestaudio/best".into(),
                needs_merging,
                file_size: None,
                hint: Some(
                    "Resolução máxima disponível, com combinação automática quando necessário."
                        .into(),
                ),
            },
        );
    }

    let notice = if info.formats.is_empty() {
        Some("O yt-dlp não retornou formatos para esta URL.".to_string())
    } else if usable.is_empty() && has_drm {
        Some("O conteúdo usa DRM e não pode ser baixado por esta ferramenta.".to_string())
    } else if usable.is_empty() {
        Some("Nenhum formato de mídia acessível foi encontrado.".to_string())
    } else if info.is_live.unwrap_or(false) {
        Some("Esta é uma transmissão ao vivo; o resultado pode ser parcial.".to_string())
    } else if has_drm {
        Some("Alguns formatos usam DRM e foram omitidos das opções.".to_string())
    } else {
        None
    };

    ExtractedInfo {
        source_url: source_url.to_string(),
        webpage_url: info.webpage_url.unwrap_or_else(|| source_url.to_string()),
        title: info
            .title
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| "Sem título".into()),
        uploader: info.uploader,
        duration_seconds: info.duration,
        thumbnail: info.thumbnail,
        is_live: info.is_live.unwrap_or(false),
        has_drm,
        qualities,
        formats,
        notice,
    }
}

fn build_quality_options(formats: &[RawFormat]) -> Vec<QualityOption> {
    let mut options = Vec::new();
    let mut used_selectors = std::collections::HashSet::new();

    let audio_only: Vec<&RawFormat> = formats
        .iter()
        .filter(|f| f.usable() && !f.has_video() && f.has_audio())
        .collect();
    let best_audio = audio_only.iter().copied().max_by(|a, b| {
        a.score()
            .partial_cmp(&b.score())
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut heights: Vec<u32> = formats
        .iter()
        .filter(|f| f.usable() && f.has_video())
        .filter_map(|f| f.height)
        .filter(|h| *h > 0)
        .collect();
    heights.sort_unstable_by(|a, b| b.cmp(a));
    heights.dedup();

    for height in heights.into_iter().take(10) {
        let candidates: Vec<&RawFormat> = formats
            .iter()
            .filter(|f| f.usable() && f.has_video() && f.height == Some(height))
            .collect();
        let Some(video) = candidates.iter().copied().max_by(|a, b| {
            a.score()
                .partial_cmp(&b.score())
                .unwrap_or(std::cmp::Ordering::Equal)
        }) else {
            continue;
        };

        let video_id = match video.format_id.as_deref() {
            Some(id) if !id.is_empty() => id,
            _ => continue,
        };

        let (selector, needs_merging, size, hint) = if video.has_audio() {
            (
                video_id.to_string(),
                false,
                video.size(),
                video.format_note.clone(),
            )
        } else if let Some(audio) = best_audio {
            let audio_id = audio.format_id.as_deref().unwrap_or("bestaudio");
            let size = match (video.size(), audio.size()) {
                (Some(v), Some(a)) => Some(v + a),
                (Some(v), None) => Some(v),
                _ => None,
            };
            (
                format!("{video_id}+{audio_id}"),
                true,
                size,
                Some(format!(
                    "Vídeo e áudio separados; o FFmpeg fará a combinação ({} + {}).",
                    video.ext(),
                    audio.ext()
                )),
            )
        } else {
            (
                video_id.to_string(),
                false,
                video.size(),
                Some("Formato sem faixa de áudio detectada.".into()),
            )
        };

        if !used_selectors.insert(selector.clone()) {
            continue;
        }

        let fps = video.fps.filter(|fps| *fps >= 50.0);
        options.push(QualityOption {
            id: format!(
                "{}p{}",
                height,
                fps.map(|f| format!("{}", f.round() as u32))
                    .unwrap_or_default()
            ),
            label: format!(
                "{}p{}{}",
                height,
                fps.map(|f| format!("{}", f.round() as u32))
                    .unwrap_or_default(),
                if needs_merging { " (mesclar)" } else { "" }
            ),
            kind: "video".into(),
            height: Some(height),
            fps: video.fps,
            ext: video.ext(),
            selector,
            needs_merging,
            file_size: size,
            hint,
        });
    }

    if let Some(audio) = best_audio {
        let selector = audio
            .format_id
            .clone()
            .unwrap_or_else(|| "bestaudio/best".to_string());
        if used_selectors.insert(format!("bestaudio:{selector}")) {
            options.push(QualityOption {
                id: "audio-only".into(),
                label: "Somente áudio".into(),
                kind: "audio".into(),
                height: None,
                fps: None,
                ext: audio.ext(),
                selector,
                needs_merging: false,
                file_size: audio.size(),
                hint: Some("Faixa de áudio original, sem vídeo.".into()),
            });
        }
    }

    // URLs diretas (extractor genérico) podem não informar resolução. Nesse
    // caso oferecemos o arquivo original como opção explícita.
    if !options.iter().any(|option| option.kind == "video") {
        if let Some(video) = formats
            .iter()
            .filter(|format| format.usable() && format.has_video())
            .max_by(|a, b| {
                a.score()
                    .partial_cmp(&b.score())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        {
            if let Some(id) = video.format_id.as_deref() {
                options.push(QualityOption {
                    id: "original".into(),
                    label: "Qualidade original".into(),
                    kind: "video".into(),
                    height: video.height,
                    fps: video.fps,
                    ext: video.ext(),
                    selector: id.to_string(),
                    needs_merging: false,
                    file_size: video.size(),
                    hint: Some("Arquivo direto; resolução não informada pelo yt-dlp.".into()),
                });
            }
        }
    }

    options
}

/// Valida um seletor de formato antes de passá-lo ao yt-dlp.
pub fn validate_selector(selector: &str) -> Result<(), ApiError> {
    let trimmed = selector.trim();
    if trimmed.is_empty() || trimmed.len() > 200 {
        return Err(ApiError::new(
            ErrorCode::InvalidArguments,
            "Seletor de formato vazio ou muito longo.",
        ));
    }
    if trimmed.starts_with('-') || trimmed.contains("--") || trimmed.contains(char::is_whitespace) {
        return Err(ApiError::new(
            ErrorCode::InvalidArguments,
            "Seletor de formato inválido.",
        ));
    }
    let allowed = |c: char| {
        c.is_ascii_alphanumeric()
            || matches!(
                c,
                '_' | '.'
                    | '+'
                    | '-'
                    | ':'
                    | '/'
                    | '*'
                    | '['
                    | ']'
                    | '('
                    | ')'
                    | '='
                    | '<'
                    | '>'
                    | '?'
                    | ','
            )
    };
    if !trimmed.chars().all(allowed) {
        return Err(ApiError::new(
            ErrorCode::InvalidArguments,
            "O seletor contém caracteres não permitidos.",
        ));
    }
    Ok(())
}

pub fn validate_container(container: Option<&str>) -> Result<Option<String>, ApiError> {
    match container.map(str::trim).filter(|c| !c.is_empty()) {
        None => Ok(None),
        Some(value) => {
            let value = value.to_ascii_lowercase();
            if crate::config::ALLOWED_CONTAINERS.contains(&value.as_str()) {
                if value == "original" {
                    Ok(None)
                } else {
                    Ok(Some(value))
                }
            } else {
                Err(ApiError::new(
                    ErrorCode::InvalidArguments,
                    format!("Contêiner não suportado: {value}"),
                ))
            }
        }
    }
}

pub fn validate_audio_format(audio_format: Option<&str>) -> Result<Option<String>, ApiError> {
    match audio_format.map(str::trim).filter(|c| !c.is_empty()) {
        None => Ok(None),
        Some(value) => {
            let value = value.to_ascii_lowercase();
            if crate::config::ALLOWED_AUDIO_FORMATS.contains(&value.as_str()) {
                if value == "original" {
                    Ok(None)
                } else {
                    Ok(Some(value))
                }
            } else {
                Err(ApiError::new(
                    ErrorCode::InvalidArguments,
                    format!("Formato de áudio não suportado: {value}"),
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> RawInfo {
        serde_json::from_value(serde_json::json!({
            "id": "abc123",
            "title": "Vídeo de teste",
            "uploader": "Canal",
            "duration": 120.5,
            "webpage_url": "https://example.com/watch?v=abc123",
            "formats": [
                {
                    "format_id": "137",
                    "ext": "mp4",
                    "height": 1080,
                    "fps": 30,
                    "vcodec": "avc1.640028",
                    "acodec": "none",
                    "tbr": 4500.0,
                    "filesize": 1000000,
                    "protocol": "https"
                },
                {
                    "format_id": "140",
                    "ext": "m4a",
                    "vcodec": "none",
                    "acodec": "mp4a.40.2",
                    "abr": 128.0,
                    "filesize": 500000,
                    "protocol": "https"
                },
                {
                    "format_id": "18",
                    "ext": "mp4",
                    "height": 360,
                    "vcodec": "avc1.42001E",
                    "acodec": "mp4a.40.2",
                    "tbr": 500.0,
                    "filesize": 200000,
                    "protocol": "https"
                },
                {
                    "format_id": "drm-1",
                    "ext": "mp4",
                    "height": 2160,
                    "vcodec": "avc1",
                    "acodec": "none",
                    "has_drm": true
                },
                {
                    "format_id": "storyboard",
                    "ext": "mhtml",
                    "vcodec": "none",
                    "acodec": "none"
                }
            ]
        }))
        .unwrap()
    }

    #[test]
    fn offers_original_option_for_direct_media_without_resolution() {
        let info: RawInfo = serde_json::from_value(serde_json::json!({
            "title": "Direto",
            "formats": [{
                "format_id": "mp4",
                "ext": "mp4",
                "vcodec": null,
                "acodec": null,
                "video_ext": "mp4",
                "audio_ext": "none",
                "protocol": "https"
            }]
        }))
        .unwrap();
        let info = build_extracted_info("https://example.com/video.mp4", info);
        let original = info
            .qualities
            .iter()
            .find(|q| q.id == "original")
            .expect("opção original");
        assert_eq!(original.selector, "mp4");
        assert!(!original.needs_merging);
        assert!(!info.qualities[0].needs_merging);
        assert_eq!(info.qualities[0].label, "Melhor qualidade");
    }

    #[test]
    fn parses_info_tolerating_leading_warnings() {
        let raw = "WARNING: algo\n{\"title\":\"T\",\"formats\":[]}";
        let info = parse_info(raw).unwrap();
        assert_eq!(info.title.as_deref(), Some("T"));
    }

    #[test]
    fn parse_info_rejects_invalid_json() {
        let error = parse_info("não é json").unwrap_err();
        assert_eq!(error.code, ErrorCode::ExtractionFailed);
    }

    #[test]
    fn builds_best_option_first() {
        let info = build_extracted_info("https://example.com/v", fixture());
        assert_eq!(info.qualities.first().unwrap().id, "best");
        assert_eq!(
            info.qualities.first().unwrap().selector,
            "bestvideo*+bestaudio/best"
        );
    }

    #[test]
    fn builds_1080p_merging_option_from_real_formats() {
        let info = build_extracted_info("https://example.com/v", fixture());
        let full = info
            .qualities
            .iter()
            .find(|q| q.id == "1080p")
            .expect("opção 1080p");
        assert_eq!(full.selector, "137+140");
        assert!(full.needs_merging);
        assert_eq!(full.file_size, Some(1_500_000));
    }

    #[test]
    fn builds_progressive_360p_option_without_merging() {
        let info = build_extracted_info("https://example.com/v", fixture());
        let sd = info
            .qualities
            .iter()
            .find(|q| q.height == Some(360))
            .expect("opção 360p");
        assert_eq!(sd.selector, "18");
        assert!(!sd.needs_merging);
    }

    #[test]
    fn excludes_drm_and_storyboard_formats() {
        let info = build_extracted_info("https://example.com/v", fixture());
        assert!(info.has_drm);
        assert!(!info.qualities.iter().any(|q| q.selector.contains("drm-1")));
        assert!(!info.formats.iter().any(|f| f.ext == "mhtml"));
        assert!(info.notice.unwrap().contains("DRM"));
    }

    #[test]
    fn includes_audio_only_option() {
        let info = build_extracted_info("https://example.com/v", fixture());
        let audio = info
            .qualities
            .iter()
            .find(|q| q.kind == "audio")
            .expect("opção de áudio");
        assert_eq!(audio.selector, "140");
    }

    #[test]
    fn handles_empty_formats_with_notice() {
        let info = build_extracted_info(
            "https://example.com/v",
            RawInfo {
                formats: vec![],
                ..RawInfo::default()
            },
        );
        assert!(info.qualities.is_empty());
        assert!(info.notice.unwrap().contains("não retornou formatos"));
    }

    #[test]
    fn validates_safe_selectors() {
        assert!(validate_selector("bestvideo*+bestaudio/best").is_ok());
        assert!(validate_selector("137+140").is_ok());
        assert!(validate_selector("best[height<=1080]").is_ok());
    }

    #[test]
    fn rejects_injection_attempts_in_selector() {
        for selector in [
            "",
            "-f",
            "best --exec rm",
            "best;rm",
            "best$(whoami)",
            "best\nrm",
            &"a".repeat(201),
        ] {
            assert!(validate_selector(selector).is_err(), "{selector}");
        }
    }

    #[test]
    fn validates_containers_and_audio_formats() {
        assert_eq!(validate_container(Some("MP4")).unwrap(), Some("mp4".into()));
        assert_eq!(validate_container(Some("original")).unwrap(), None);
        assert!(validate_container(Some("exe")).is_err());
        assert_eq!(
            validate_audio_format(Some("MP3")).unwrap(),
            Some("mp3".into())
        );
        assert!(validate_audio_format(Some("flac")).is_err());
    }
}
