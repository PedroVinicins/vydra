//! Validação de URLs e proteção contra SSRF.
//!
//! O host nativo recusa URLs que apontem para a própria máquina, redes
//! privadas, link-local, metadados de nuvem ou esquemas diferentes de HTTP(S).
//! A resolução DNS é verificada para impedir que um nome público resolva para
//! um endereço interno. (A proteção contra rebinding entre validação e conexão
//! é uma limitação documentada.)

use crate::protocol::{ApiError, ErrorCode};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use url::{Host, Url};

pub const MAX_URL_LENGTH: usize = 2048;

/// Validação puramente sintática: esquema, formato, host e credenciais.
pub fn validate_url_syntax(input: &str) -> Result<Url, ApiError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ApiError::new(ErrorCode::InvalidUrl, "A URL está vazia."));
    }
    if trimmed.len() > MAX_URL_LENGTH {
        return Err(ApiError::new(
            ErrorCode::InvalidUrl,
            format!("A URL excede o limite de {MAX_URL_LENGTH} caracteres."),
        ));
    }

    let url = Url::parse(trimmed)
        .map_err(|e| ApiError::new(ErrorCode::InvalidUrl, format!("URL inválida: {e}")))?;

    match url.scheme() {
        "http" | "https" => {}
        other => {
            return Err(ApiError::new(
                ErrorCode::InvalidUrl,
                format!("Somente URLs HTTP e HTTPS são aceitas (recebido: {other})."),
            ))
        }
    }

    if !url.username().is_empty() || url.password().is_some() {
        return Err(ApiError::new(
            ErrorCode::BlockedUrl,
            "URLs com credenciais embutidas (usuário:senha) não são aceitas.",
        ));
    }

    match url.host() {
        Some(Host::Ipv4(ip)) => {
            if is_blocked_v4(ip) {
                return Err(ApiError::new(
                    ErrorCode::BlockedUrl,
                    "O endereço IP informado é local, privado ou reservado.",
                ));
            }
        }
        Some(Host::Ipv6(ip)) => {
            if is_blocked_v6(ip) {
                return Err(ApiError::new(
                    ErrorCode::BlockedUrl,
                    "O endereço IPv6 informado é local, privado ou reservado.",
                ));
            }
        }
        Some(Host::Domain(domain)) => {
            validate_domain(domain)?;
        }
        None => {
            return Err(ApiError::new(
                ErrorCode::InvalidUrl,
                "A URL não contém um host válido.",
            ))
        }
    }

    Ok(url)
}

/// Validação completa, incluindo resolução DNS.
pub fn validate_url(input: &str) -> Result<Url, ApiError> {
    let url = validate_url_syntax(input)?;
    let host = url
        .host_str()
        .ok_or_else(|| ApiError::new(ErrorCode::InvalidUrl, "A URL não contém um host válido."))?;

    // IPs literais já foram validados; só nomes precisam de DNS.
    if url
        .host()
        .map(|h| matches!(h, Host::Domain(_)))
        .unwrap_or(false)
    {
        let port = url.port_or_known_default().unwrap_or(443);
        let addrs: Vec<_> = (host, port)
            .to_socket_addrs()
            .map_err(|e| {
                ApiError::new(
                    ErrorCode::InvalidUrl,
                    format!("Não foi possível resolver o host {host}: {e}"),
                )
            })?
            .collect();
        if addrs.is_empty() {
            return Err(ApiError::new(
                ErrorCode::InvalidUrl,
                format!("O host {host} não possui endereços resolvíveis."),
            ));
        }
        for addr in addrs {
            let blocked = match addr.ip() {
                IpAddr::V4(ip) => is_blocked_v4(ip),
                IpAddr::V6(ip) => is_blocked_v6(ip),
            };
            if blocked {
                return Err(ApiError::new(
                    ErrorCode::BlockedUrl,
                    format!("O host {host} resolve para um endereço interno ou reservado."),
                ));
            }
        }
    }

    Ok(url)
}

fn validate_domain(domain: &str) -> Result<(), ApiError> {
    let normalized = domain.trim_end_matches('.').to_ascii_lowercase();
    if normalized.is_empty() {
        return Err(ApiError::new(ErrorCode::InvalidUrl, "Host vazio."));
    }

    const BLOCKED_SUFFIXES: [&str; 6] = [
        ".localhost",
        ".local",
        ".internal",
        ".home.arpa",
        ".localdomain",
        ".lan",
    ];
    const BLOCKED_EXACT: [&str; 4] = [
        "localhost",
        "metadata.google.internal",
        "metadata",
        "instance-data",
    ];

    if BLOCKED_EXACT.contains(&normalized.as_str())
        || BLOCKED_SUFFIXES
            .iter()
            .any(|suffix| normalized.ends_with(suffix))
    {
        return Err(ApiError::new(
            ErrorCode::BlockedUrl,
            "Hosts locais ou de metadados não são permitidos.",
        ));
    }

    // Hosts de rótulo único (ex.: "intranet") só fazem sentido em redes locais.
    if !normalized.contains('.') {
        return Err(ApiError::new(
            ErrorCode::BlockedUrl,
            "Hosts de rede local não são permitidos. Use um domínio público.",
        ));
    }

    Ok(())
}

pub fn is_blocked_v4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_documentation()
        || octets[0] == 0
        || (octets[0] == 100 && (64..=127).contains(&octets[1])) // 100.64.0.0/10
        || (octets[0] == 192 && octets[1] == 0 && octets[2] == 0) // 192.0.0.0/24
        || (octets[0] == 198 && (18..=19).contains(&octets[1])) // 198.18.0.0/15
        || octets[0] >= 240 // 240.0.0.0/4
}

pub fn is_blocked_v6(ip: Ipv6Addr) -> bool {
    if ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_unique_local()
        || ip.is_unicast_link_local()
    {
        return true;
    }

    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_blocked_v4(v4);
    }

    let segments = ip.segments();
    // 2001:db8::/32 (documentação), 2002::/16 (6to4), 2001::/32 (Teredo),
    // 64:ff9b::/96 (NAT64) podem encapsular destinos internos.
    (segments[0] == 0x2001 && segments[1] == 0x0db8)
        || segments[0] == 0x2002
        || (segments[0] == 0x2001 && segments[1] == 0)
        || (segments[0] == 0x0064 && segments[1] == 0xff9b)
}

/// Sanitiza um título apenas para exibição; nunca é usado como caminho.
pub fn sanitize_label(input: &str, max_chars: usize) -> String {
    let cleaned: String = input
        .chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect();
    if cleaned.trim().is_empty() {
        "Vídeo".to_string()
    } else {
        cleaned.trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_public_https_urls() {
        assert!(validate_url_syntax("https://example.com/watch?v=1").is_ok());
        assert!(validate_url_syntax("http://media.example.org/video.mp4").is_ok());
    }

    #[test]
    fn rejects_non_http_schemes() {
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ftp://example.com/a",
            "data:text/html,hi",
            "chrome://settings",
        ] {
            let error = validate_url_syntax(url).unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidUrl, "{url}");
        }
    }

    #[test]
    fn rejects_credentials_in_url() {
        let error = validate_url_syntax("https://user:pass@example.com/video").unwrap_err();
        assert_eq!(error.code, ErrorCode::BlockedUrl);
    }

    #[test]
    fn rejects_private_and_loopback_ipv4() {
        for url in [
            "http://127.0.0.1/video",
            "http://10.0.0.5/video",
            "http://172.16.0.1/video",
            "http://192.168.1.1/video",
            "http://169.254.169.254/latest/meta-data",
            "http://0.0.0.0/video",
            "http://255.255.255.255/",
            "http://100.64.0.1/",
            "http://240.0.0.1/",
        ] {
            let error = validate_url_syntax(url).unwrap_err();
            assert_eq!(error.code, ErrorCode::BlockedUrl, "{url}");
        }
    }

    #[test]
    fn rejects_private_and_loopback_ipv6() {
        for url in [
            "http://[::1]/video",
            "http://[::]/video",
            "http://[fc00::1]/video",
            "http://[fe80::1]/video",
            "http://[::ffff:192.168.0.1]/video",
            "http://[2002:7f00:1::]/video",
        ] {
            let error = validate_url_syntax(url).unwrap_err();
            assert_eq!(error.code, ErrorCode::BlockedUrl, "{url}");
        }
    }

    #[test]
    fn rejects_local_and_metadata_hostnames() {
        for url in [
            "http://localhost:8080/video",
            "http://app.localhost/video",
            "http://printer.local/video",
            "http://metadata.google.internal/computeMetadata/v1/",
            "http://intranet/video",
            "http://something.internal/video",
        ] {
            let error = validate_url_syntax(url).unwrap_err();
            assert_eq!(error.code, ErrorCode::BlockedUrl, "{url}");
        }
    }

    #[test]
    fn rejects_overlong_urls() {
        let url = format!("https://example.com/{}", "a".repeat(MAX_URL_LENGTH));
        assert!(validate_url_syntax(&url).is_err());
    }

    #[test]
    fn sanitize_label_strips_control_characters() {
        let label = sanitize_label("Título\u{0}\n com controle", 100);
        assert!(!label.contains('\u{0}'));
        assert!(!label.contains('\n'));
        assert_eq!(sanitize_label("   ", 10), "Vídeo");
    }
}
