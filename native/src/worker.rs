//! Worker de download executado em um processo separado do host.
//!
//! O Native Messaging obriga o host a viver enquanto o Chrome está aberto, mas
//! nada garante que ele sobreviva ao fechamento do navegador ou a um reinício
//! do computador. Por isso cada download é executado por
//! `video-downloader-host --worker <id>`:
//!
//! - o worker é destacado do host (nova sessão no Unix, `DETACHED_PROCESS` no
//!   Windows), então fechar o Chrome não interrompe a transferência;
//! - o progresso e o estado são gravados direto no SQLite (WAL), então a UI
//!   reconstrói tudo ao reconectar;
//! - um lock exclusivo por download (`locks/<id>.lock`) impede dois workers
//!   para o mesmo arquivo, mesmo com dois perfis do Chrome/hosts;
//! - o `yt-dlp` roda com `--continue --part`, reaproveitando `.part` e
//!   fragmentos quando o servidor suporta `Range`.

use crate::config::{ensure_download_dir, ConfigStore};
use crate::history::{DownloadRow, History, ProgressWrite, RecoveryUpdate};
use crate::paths;
use crate::platform;
use crate::state::DownloadState;
use crate::ytdlp::{
    build_download_args, parse_destination_line, parse_output_line, resolve_ffmpeg, resolve_yt_dlp,
    DownloadSpec, OutputLine,
};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Estados a partir dos quais um worker pode assumir o download.
pub const RUNNING_FROM: &[DownloadState] = &[
    DownloadState::Queued,
    DownloadState::Preparing,
    DownloadState::Downloading,
    DownloadState::Processing,
    DownloadState::Resuming,
];

/// Lock exclusivo por download. O arquivo permanece aberto durante toda a
/// execução; o sistema operacional libera o lock automaticamente se o processo
/// morrer, o que também torna arquivos de lock obsoletos inofensivos.
pub struct DownloadLock {
    _file: File,
}

impl DownloadLock {
    /// `Ok(None)` significa que outro worker já é dono do download.
    pub fn acquire(download_id: &str) -> Result<Option<Self>, String> {
        let path = lock_path(download_id)?;
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&path)
            .map_err(|e| format!("Não foi possível abrir {}: {e}", path.display()))?;
        match file.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
            Err(std::fs::TryLockError::Error(error)) => {
                return Err(format!(
                    "Não foi possível travar {}: {error}",
                    path.display()
                ));
            }
        }
        let mut file = file;
        let _ = file.set_len(0);
        let _ = file.write_all(std::process::id().to_string().as_bytes());
        let _ = file.flush();
        Ok(Some(Self { _file: file }))
    }
}

fn sanitize_id(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn lock_path(download_id: &str) -> Result<PathBuf, String> {
    let dir = platform::config_dir()?.join("locks");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Não foi possível criar {}: {e}", dir.display()))?;
    Ok(dir.join(format!("{}.lock", sanitize_id(download_id))))
}

/// PID do worker que **realmente** mantém o lock agora.
///
/// Ler o arquivo sem testar o lock é inseguro: o conteúdo pode ser de um
/// worker morto e o PID pode ter sido reutilizado pelo sistema. Se o lock
/// estiver livre, o arquivo é apenas um resíduo e não há worker ativo.
pub fn lock_holder_pid(download_id: &str) -> Option<u32> {
    let path = lock_path(download_id).ok()?;
    let mut file = OpenOptions::new().read(true).write(true).open(path).ok()?;
    match file.try_lock() {
        // Lock livre: ninguém está baixando. O drop libera imediatamente.
        Ok(()) => None,
        Err(std::fs::TryLockError::WouldBlock) => {
            file.seek(SeekFrom::Start(0)).ok()?;
            let mut text = String::new();
            file.read_to_string(&mut text).ok()?;
            text.trim().parse().ok()
        }
        Err(std::fs::TryLockError::Error(_)) => None,
    }
}

/// Arquivos temporários conhecidos de um download. Nunca inclui o arquivo
/// final concluído.
pub fn partial_files(row: &DownloadRow) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    let mut push = |path: PathBuf| {
        let exists = path
            .metadata()
            .map(|meta| meta.is_file() && meta.len() > 0)
            .unwrap_or(false);
        if exists && !found.contains(&path) {
            found.push(path);
        }
    };

    if let Some(temp) = &row.temp_path {
        push(paths::expand_path(temp));
    }
    if let Some(destination) = &row.destination_path {
        let destination = paths::expand_path(destination);
        let text = destination.to_string_lossy();
        push(PathBuf::from(format!("{text}.part")));
        push(PathBuf::from(format!("{text}.ytdl")));
    }
    if let (Some(dir), Some(destination)) = (row.output_dir(), row.destination_path.as_deref()) {
        let destination = paths::expand_path(destination);
        if let Some(name) = destination.file_name().and_then(|name| name.to_str()) {
            // Fragmentos: `arquivo.f137.mp4.part-Frag12`, `arquivo.ytdl` etc.
            // Usa o nome sem a extensão final e exige um separador depois dele,
            // para não casar com outro download cujo título comece igual.
            let stem = destination
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or(name);
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let file_name = entry.file_name().to_string_lossy().to_string();
                    let Some(rest) = file_name.strip_prefix(stem) else {
                        continue;
                    };
                    if !(rest.starts_with('.') || rest.starts_with('-') || rest.starts_with('_')) {
                        continue;
                    }
                    if file_name.contains(".part")
                        || file_name.ends_with(".ytdl")
                        || file_name.ends_with(".temp")
                    {
                        push(entry.path());
                    }
                }
            }
        }
    }
    found
}

/// Existe algum `.part`/`.ytdl` no diretório de saída, mesmo que o banco
/// ainda não conheça o caminho exato? Usado apenas para decidir se vale
/// tentar retomar (o yt-dlp encontra o parcial sozinho), nunca para apagar.
pub fn any_partial_in_dir(row: &DownloadRow) -> bool {
    let Some(dir) = row.output_dir() else {
        return false;
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().to_string();
        let candidate =
            name.contains(".part") || name.ends_with(".ytdl") || name.ends_with(".temp");
        candidate
            && entry
                .metadata()
                .map(|meta| meta.is_file() && meta.len() > 0)
                .unwrap_or(false)
    })
}

fn partial_bytes(row: &DownloadRow) -> Option<u64> {
    partial_files(row)
        .iter()
        .filter_map(|path| std::fs::metadata(path).ok())
        .map(|meta| meta.len())
        .max()
}

fn absolutize(path: &Path, output_dir: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        output_dir.join(path)
    }
}

fn stringify(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

/// Executa um download já reservado no banco pelo host.
pub fn run(download_id: &str) -> Result<(), String> {
    let store = ConfigStore::from_app_dir()?;
    let (config, warning) = store.load_with_recovery();
    if let Some(warning) = warning {
        eprintln!("[worker] aviso de configuração: {warning}");
    }

    let history = Arc::new(History::open(&store.history_path())?);
    let Some(initial) = history.get_row(download_id)? else {
        eprintln!("[worker] {download_id}: registro não encontrado.");
        return Ok(());
    };
    if !matches!(
        initial.status,
        DownloadState::Queued | DownloadState::Preparing | DownloadState::Resuming
    ) {
        eprintln!(
            "[worker] {download_id}: estado {} não requer worker.",
            initial.status
        );
        return Ok(());
    }

    let Some(_lock) = DownloadLock::acquire(download_id)? else {
        eprintln!("[worker] {download_id}: outro worker já está ativo (lock).");
        return Ok(());
    };

    history.set_worker_pid(download_id, std::process::id())?;

    let Some(row) = history.get_row(download_id)? else {
        return Ok(());
    };
    if row.stop_requested {
        finalize_stopped(&history, download_id, &row);
        return Ok(());
    }
    if !matches!(
        row.status,
        DownloadState::Queued | DownloadState::Preparing | DownloadState::Resuming
    ) {
        return Ok(());
    }

    if row.status != DownloadState::Preparing
        && history
            .transition(
                download_id,
                DownloadState::Preparing,
                &[DownloadState::Queued, DownloadState::Resuming],
                None,
            )
            .is_err()
    {
        // O host ou outro worker mudou o estado; não há nada a fazer.
        return Ok(());
    }

    let row = match history.get_row(download_id)? {
        Some(row) => row,
        None => return Ok(()),
    };
    let output_dir = match row.output_dir() {
        Some(dir) => dir,
        None => {
            let dir = ensure_download_dir(&config)
                .map_err(|error| format!("Pasta de downloads inválida: {error}"))?;
            history.set_download_dir(download_id, &stringify(&dir))?;
            dir
        }
    };
    std::fs::create_dir_all(&output_dir)
        .map_err(|e| format!("Não foi possível criar {}: {e}", output_dir.display()))?;

    let yt_dlp = match resolve_yt_dlp(&config) {
        Ok(path) => path,
        Err(error) => {
            finish_failed(&history, download_id, &error.message);
            return Ok(());
        }
    };
    let ffmpeg = resolve_ffmpeg(&config);

    let spec = DownloadSpec {
        url: &row.url,
        selector: &row.selector,
        container: row.container.as_deref(),
        audio_format: row.audio_format.as_deref(),
        output_dir: &output_dir,
        ffmpeg: ffmpeg.as_deref(),
    };
    let args = build_download_args(&spec);

    eprintln!(
        "[worker] {download_id}: iniciando (tentativa {}, yt-dlp={}, ffmpeg={})",
        row.attempt,
        yt_dlp.display(),
        ffmpeg
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "não encontrado".into())
    );

    let mut command = Command::new(&yt_dlp);
    paths::apply_child_path(&mut command);
    crate::ytdlp::apply_tls_environment(&mut command);
    command
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            finish_message(
                &history,
                download_id,
                &format!("Não foi possível iniciar o yt-dlp: {error}"),
            );
            return Ok(());
        }
    };

    let child_pid = child.id();
    let done = Arc::new(AtomicBool::new(false));
    let child_pid_slot = Arc::new(AtomicU32::new(child_pid));

    let watcher = spawn_stop_watcher(
        Arc::clone(&history),
        download_id.to_string(),
        Arc::clone(&done),
        Arc::clone(&child_pid_slot),
    );

    let stderr_lines: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let range_flag = Arc::new(AtomicBool::new(false));
    let stderr_handle = child.stderr.take().map(|stream| {
        let sink = Arc::clone(&stderr_lines);
        let range_flag = Arc::clone(&range_flag);
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                if crate::ytdlp::range_unsupported(&line) {
                    range_flag.store(true, Ordering::SeqCst);
                }
                if line.starts_with("ERROR:") {
                    eprintln!("[yt-dlp] {line}");
                }
                if let Ok(mut lines) = sink.lock() {
                    if lines.len() < 200 {
                        lines.push(line);
                    }
                }
            }
        })
    });

    let mut final_path: Option<PathBuf> = None;
    let mut destination: Option<PathBuf> = None;
    let mut temp_path: Option<PathBuf> = None;

    if let Some(stream) = child.stdout.take() {
        for line in BufReader::new(stream).lines().map_while(Result::ok) {
            match parse_output_line(&line) {
                OutputLine::Progress(progress) => {
                    let state = if progress.status == "finished" {
                        DownloadState::Processing
                    } else {
                        DownloadState::Downloading
                    };
                    if let Some(temp) = progress.temp_path.as_deref() {
                        let path = absolutize(Path::new(temp), &output_dir);
                        temp_path = Some(path);
                    }
                    if let Some(name) = progress.filename.as_deref() {
                        destination = Some(absolutize(Path::new(name), &output_dir));
                    }
                    let destination_text = destination.as_deref().map(stringify);
                    let temp_text = temp_path.as_deref().map(stringify);
                    let _ = history.write_progress(
                        download_id,
                        &ProgressWrite {
                            state,
                            progress: progress.percent,
                            downloaded_bytes: progress.downloaded_bytes,
                            total_bytes: progress.total_bytes,
                            speed_bps: progress.speed,
                            eta_seconds: progress.eta_seconds,
                            filename: progress.filename.as_deref(),
                            destination_path: destination_text.as_deref(),
                            temp_path: temp_text.as_deref(),
                        },
                    );
                }
                OutputLine::Destination(raw) => {
                    let path = absolutize(Path::new(&raw), &output_dir);
                    let _ = history.apply_update(
                        download_id,
                        None,
                        &RecoveryUpdate {
                            destination_path: Some(Some(stringify(&path))),
                            ..RecoveryUpdate::default()
                        },
                    );
                    destination = Some(path);
                }
                OutputLine::FinalFile(raw) => {
                    final_path = Some(absolutize(Path::new(&raw), &output_dir));
                }
                OutputLine::Ignored => {
                    if let Some(raw) = parse_destination_line(&line) {
                        destination = Some(absolutize(Path::new(&raw), &output_dir));
                    }
                }
            }
        }
    }

    let exit_status = child.wait();
    done.store(true, Ordering::SeqCst);
    let _ = watcher.join();
    if let Some(handle) = stderr_handle {
        let _ = handle.join();
    }

    let Some(current) = history.get_row(download_id)? else {
        return Ok(());
    };

    if current.stop_requested {
        finalize_stopped(&history, download_id, &current);
        return Ok(());
    }
    if current.status.is_terminal()
        || matches!(
            current.status,
            DownloadState::Paused | DownloadState::Interrupted | DownloadState::RestartRequired
        )
    {
        let _ = history.release_worker(download_id);
        return Ok(());
    }

    let exit_status = match exit_status {
        Ok(status) => status,
        Err(error) => {
            finish_message(
                &history,
                download_id,
                &format!("Falha ao aguardar o yt-dlp: {error}"),
            );
            return Ok(());
        }
    };

    if exit_status.success() {
        let resolved = final_path
            .or_else(|| destination.clone())
            .or_else(|| current.destination_path.as_deref().map(PathBuf::from))
            .or_else(|| {
                current
                    .filename
                    .as_deref()
                    .map(|name| output_dir.join(name))
            })
            .map(|path| absolutize(&path, &output_dir))
            .filter(|path| {
                paths::is_within(path, &output_dir)
                    && path
                        .metadata()
                        .map(|meta| meta.is_file() && meta.len() > 0)
                        .unwrap_or(false)
            });

        if let Some(path) = resolved {
            let size = path.metadata().map(|meta| meta.len()).unwrap_or(0);
            // Grava o resultado antes da transição: quando a UI observar
            // `completed`, o caminho e o tamanho já estarão consistentes.
            let _ = history.apply_update(
                download_id,
                None,
                &RecoveryUpdate {
                    progress: Some(100.0),
                    downloaded_bytes: Some(Some(size)),
                    file_path: Some(Some(stringify(&path))),
                    file_size: Some(Some(size)),
                    temp_path: Some(None),
                    resume_supported: Some(false),
                    resume_reason: Some(None),
                    ..RecoveryUpdate::default()
                },
            );
            let _ = history.transition(download_id, DownloadState::Completed, RUNNING_FROM, None);
            let _ = history.release_worker(download_id);
            eprintln!("[worker] {download_id}: concluído em {}", path.display());
            return Ok(());
        }

        mark_partial_or_failed(
            &history,
            download_id,
            &current,
            "O yt-dlp terminou, mas o arquivo final não foi encontrado na pasta de downloads.",
            range_flag.load(Ordering::SeqCst),
        );
        return Ok(());
    }

    let detail = stderr_lines
        .lock()
        .ok()
        .and_then(|lines| {
            lines
                .iter()
                .rev()
                .find(|line| line.starts_with("ERROR:"))
                .cloned()
                .or_else(|| {
                    lines
                        .iter()
                        .rev()
                        .find(|line| !line.trim().is_empty())
                        .cloned()
                })
        })
        .map(|line| crate::ytdlp::friendly_yt_dlp_error(&line))
        .unwrap_or_else(|| {
            format!(
                "O yt-dlp terminou com código {}.",
                exit_status.code().unwrap_or(-1)
            )
        });

    mark_partial_or_failed(
        &history,
        download_id,
        &current,
        &detail,
        range_flag.load(Ordering::SeqCst),
    );
    Ok(())
}

fn spawn_stop_watcher(
    history: Arc<History>,
    download_id: String,
    done: Arc<AtomicBool>,
    child_pid: Arc<AtomicU32>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut killed = false;
        while !done.load(Ordering::SeqCst) {
            if !killed {
                if let Ok(Some(row)) = history.get_row(&download_id) {
                    if row.stop_requested {
                        let pid = child_pid.load(Ordering::SeqCst);
                        if pid > 0 {
                            let _ = platform::kill_process_tree(pid);
                        }
                        killed = true;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    })
}

fn finish_failed(history: &History, id: &str, message: &str) {
    let _ = history.transition(id, DownloadState::Failed, RUNNING_FROM, Some(message));
    let _ = history.release_worker(id);
}

fn finish_message(history: &History, id: &str, message: &str) {
    finish_failed(history, id, message);
}

fn finalize_stopped(history: &History, id: &str, row: &DownloadRow) {
    let target = row.stop_state.unwrap_or(DownloadState::Interrupted);
    match target {
        DownloadState::Cancelled => {
            let _ = history.transition(
                id,
                DownloadState::Cancelled,
                RUNNING_FROM,
                Some("Cancelado pelo usuário."),
            );
            let _ = history.release_worker(id);
        }
        DownloadState::Paused | DownloadState::Interrupted => {
            let partials = partial_files(row);
            let has_partial = !partials.is_empty() || any_partial_in_dir(row);
            // Pausa explícita do usuário sempre pode ser retomada; sem parcial,
            // o yt-dlp recomeça do zero. Já um `interrupted` forçado sem
            // parcial não deve fingir retomada. `Range` recusado vence ambos.
            let supported = row.resume_supported != Some(false)
                && (target == DownloadState::Paused || has_partial);
            let reason = if supported {
                Some("Arquivo parcial preservado; use Retomar para continuar.")
            } else if !has_partial {
                Some("Nenhum arquivo parcial encontrado; use Reiniciar.")
            } else {
                Some("O servidor não suporta Range; a transferência precisa recomeçar.")
            };
            // Metadados antes do estado: a UI só vê `paused`/`interrupted`
            // depois de saber se a retomada é possível.
            let _ = history.set_resume_metadata(id, supported, reason, partial_bytes(row));
            if !supported && has_partial {
                let _ =
                    history.transition(id, DownloadState::RestartRequired, RUNNING_FROM, reason);
            } else {
                let _ = history.transition(id, target, RUNNING_FROM, None);
            }
            let _ = history.release_worker(id);
        }
        _ => {
            let _ = history.release_worker(id);
        }
    }
}

fn mark_partial_or_failed(
    history: &History,
    id: &str,
    row: &DownloadRow,
    message: &str,
    range_unsupported: bool,
) {
    let partials = partial_files(row);
    if partials.is_empty() {
        let _ = history.transition(id, DownloadState::Failed, RUNNING_FROM, Some(message));
        let _ = history.release_worker(id);
        return;
    }

    if range_unsupported {
        let reason = "O servidor não suporta Range/retomada. Use Reiniciar para baixar novamente.";
        let _ = history.set_resume_metadata(id, false, Some(reason), partial_bytes(row));
        let _ = history.transition(
            id,
            DownloadState::RestartRequired,
            RUNNING_FROM,
            Some(reason),
        );
        let _ = history.release_worker(id);
        return;
    }

    let reason =
        "Download interrompido; o arquivo parcial foi preservado. Use Retomar para continuar.";
    let _ = history.set_resume_metadata(id, true, Some(reason), partial_bytes(row));
    let _ = history.transition(id, DownloadState::Interrupted, RUNNING_FROM, Some(message));
    let _ = history.release_worker(id);
    eprintln!(
        "[worker] {id}: interrompido; {} arquivo(s) temporário(s) preservado(s)",
        partials.len()
    );
}

/// Informações úteis para o host decidir entre retomar e reiniciar.
#[derive(Debug, Clone, PartialEq)]
pub struct PartialState {
    pub files: Vec<PathBuf>,
    pub bytes: Option<u64>,
}

pub fn inspect_partials(row: &DownloadRow) -> PartialState {
    PartialState {
        files: partial_files(row),
        bytes: partial_bytes(row),
    }
}

/// Usado pela recuperação do host para montar o status de um download que
/// perdeu o worker sem uma atualização final do banco.
pub fn interrupted_metadata(row: &DownloadRow) -> (bool, String, Option<u64>) {
    let partial = inspect_partials(row);
    // Um `.part` pode existir antes de o banco registrar o caminho exato
    // (corrida entre o início do yt-dlp e a morte do worker). Nesse caso a
    // retomada ainda é segura: o yt-dlp encontra o parcial pelo template.
    if !partial.files.is_empty() || any_partial_in_dir(row) {
        let supported = row.resume_supported != Some(false);
        let reason = if supported {
            "Worker encerrado inesperadamente; o arquivo parcial foi preservado. Retomada automática."
                .to_string()
        } else {
            "Worker encerrado, mas o servidor não suporta Range; é preciso reiniciar.".to_string()
        };
        return (supported, reason, partial.bytes);
    }

    (
        false,
        "Worker encerrado sem arquivo parcial. Use Reiniciar para começar de novo.".to_string(),
        None,
    )
}
