//! Video Downloader — host Native Messaging.
//!
//! A comunicação com o Chrome acontece exclusivamente via stdin/stdout usando
//! o enquadramento do Native Messaging. Logs vão para stderr.

mod config;
mod deps;
mod formats;
mod framing;
mod history;
mod host;
mod manager;
mod paths;
mod platform;
mod process;
mod protocol;
mod state;
mod url_policy;
mod worker;
mod ytdlp;

use std::process::ExitCode;

fn print_usage() {
    eprintln!(
        "Video Downloader host\n\n\
         Uso:\n  \
         video-downloader-host                 Inicia o host Native Messaging\n  \
         video-downloader-host --version       Mostra a versão\n  \
         video-downloader-host --check         Verifica dependências e configuração (JSON)\n  \
         video-downloader-host --extract <URL> Testa a extração de uma URL (JSON)\n  \
         video-downloader-host --print-manifest <ID_DA_EXTENSAO>\n                                        Gera o manifesto do host\n  \
         video-downloader-host --install-host <ID_DA_EXTENSAO>\n                                        Instala o manifesto (e HKCU no Windows)\n  \
         video-downloader-host --uninstall-host\n                                        Remove manifesto/registro, preservando dados\n  \
         video-downloader-host --install-status\n                                        Mostra o estado da instalação (JSON)\n  \
         video-downloader-host --worker <ID_DOWNLOAD>\n                                        Executa um worker de download (uso interno)\n"
    );
}

/// O Chrome inicia o host passando a origem da extensão como primeiro
/// argumento (`chrome-extension://<id>/`). Esse argumento não é uma opção da
/// CLI e deve ser ignorado, mantendo o modo Native Messaging.
fn is_extension_origin(argument: &str) -> bool {
    let Some(rest) = argument.strip_prefix("chrome-extension://") else {
        return false;
    };
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    rest.len() == 32
        && rest
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() && (b'a'..=b'p').contains(&byte))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.as_slice() {
        [] => host::run(),
        [origin] if is_extension_origin(origin) => host::run(),
        [flag] if flag == "--version" => {
            println!("{}", protocol::HOST_VERSION);
            Ok(())
        }
        [flag] if flag == "--check" => host::check_cli(),
        [flag, url] if flag == "--extract" => host::extract_cli(url),
        [flag, id] if flag == "--print-manifest" => host::print_manifest(id),
        [flag, id] if flag == "--install-host" => host::install_host(id),
        [flag] if flag == "--uninstall-host" => host::uninstall_host(),
        [flag] if flag == "--install-status" => host::install_status(),
        [flag, id] if flag == "--worker" => worker::run(id),
        [flag] if flag == "--help" || flag == "-h" => {
            print_usage();
            Ok(())
        }
        _ => {
            print_usage();
            return ExitCode::from(2);
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("[host] erro: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_extension_origin;

    #[test]
    fn accepts_chrome_extension_origin() {
        assert!(is_extension_origin(
            "chrome-extension://aemhipleomkaondklbhkejoagkjibmcm/"
        ));
        assert!(is_extension_origin(
            "chrome-extension://aemhipleomkaondklbhkejoagkjibmcm"
        ));
    }

    #[test]
    fn rejects_cli_flags_and_other_origins() {
        assert!(!is_extension_origin("--version"));
        assert!(!is_extension_origin("https://example.com/"));
        assert!(!is_extension_origin("chrome-extension://curto/"));
        assert!(!is_extension_origin(
            "chrome-extension://zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz/"
        ));
    }
}
