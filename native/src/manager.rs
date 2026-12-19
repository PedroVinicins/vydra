//! Gerenciador de downloads: fila, concorrência, recuperação e persistência.
//!
//! O host não executa o `yt-dlp` diretamente. Ele agenda workers
//! (`video-downloader-host --worker <id>`) que sobrevivem ao fechamento do
//! Chrome, e usa o SQLite como fonte de verdade. O monitor interno reconcilia
//! o banco com os processos reais, retoma downloads interrompidos e emite
//! eventos para a extensão.

use crate::config::ensure_download_dir;
use crate::formats::{validate_audio_format, validate_container, validate_selector};
use crate::history::{
    now_millis, DownloadRow, History, InsertOutcome, NewDownload, RecoveryUpdate,
};
use crate::paths;
use crate::platform;
use crate::protocol::{
    ApiError, Config, DownloadStatus, ErrorCode, EventEnvelope, StartDownloadPayload,
};
use crate::state::{self, DownloadState};
use crate::url_policy::sanitize_label;
use crate::worker::{self, RUNNING_FROM};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, RwLock, Weak};
use std::time::Duration;

#[derive(Clone)]
pub struct EventSink {
    sender: mpsc::Sender<EventEnvelope>,
}

impl EventSink {
    pub fn new(sender: mpsc::Sender<EventEnvelope>) -> Self {
        Self { sender }
    }

    pub fn emit(&self, event: &str, payload: serde_json::Value) {
        let _ = self.sender.send(EventEnvelope::new(event, payload));
    }
}

#[derive(Debug, Clone, PartialEq)]
struct EmittedSnapshot {
    state: String,
    updated_at: i64,
    downloaded: Option<u64>,
    error: Option<String>,
}

pub struct Manager {
    config: RwLock<Config>,
    history: Arc<History>,
    sink: EventSink,
    counter: AtomicU64,
    children: Mutex<HashMap<String, Child>>,
    spawning: Mutex<HashSet<String>>,
    last_emitted: Mutex<HashMap<String, EmittedSnapshot>>,
    spawn_workers: bool,
    monitor_started: AtomicBool,
}

impl Manager {
    pub fn new(config: Config, history: Arc<History>, sink: EventSink) -> Self {
        Self::with_spawn(config, history, sink, true)
    }

    fn with_spawn(
        config: Config,
        history: Arc<History>,
        sink: EventSink,
        spawn_workers: bool,
    ) -> Self {
        Self {
            config: RwLock::new(config),
            history,
            sink,
            counter: AtomicU64::new(1),
            children: Mutex::new(HashMap::new()),
            spawning: Mutex::new(HashSet::new()),
            last_emitted: Mutex::new(HashMap::new()),
            spawn_workers,
            monitor_started: AtomicBool::new(false),
        }
    }

    pub fn config(&self) -> Config {
        self.config
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    pub fn update_config(&self, config: Config) {
        if let Ok(mut guard) = self.config.write() {
            *guard = config;
        }
    }

    // -----------------------------------------------------------------
    // Comandos públicos
    // -----------------------------------------------------------------

    pub fn start(
        self: &Arc<Self>,
        _request_id: Option<String>,
        payload: StartDownloadPayload,
    ) -> Result<DownloadStatus, ApiError> {
        let url = crate::url_policy::validate_url(&payload.url)?;
        let selector = payload
            .selector
            .as_deref()
            .unwrap_or("bestvideo*+bestaudio/best");
        validate_selector(selector)?;
        let container = validate_container(payload.container.as_deref())?;
        let audio_format = validate_audio_format(payload.audio_format.as_deref())?;
        if audio_format.is_some() && container.is_some() {
            return Err(ApiError::new(
                ErrorCode::InvalidArguments,
                "Escolha conversão de áudio ou contêiner de vídeo, não ambos.",
            ));
        }

        let config = self.config();
        let output_dir = ensure_download_dir(&config)
            .map_err(|error| ApiError::new(ErrorCode::ConfigError, error))?;
        let output_text = output_dir.to_string_lossy().to_string();
        let now = now_millis();
        let id = format!("dl-{now}-{}", self.counter.fetch_add(1, Ordering::Relaxed));
        let title = sanitize_label(payload.title.as_deref().unwrap_or("Download"), 160);
        let dedupe_key = dedupe_key(
            url.as_str(),
            selector,
            container.as_deref(),
            audio_format.as_deref(),
            &output_text,
        );

        let new = NewDownload {
            id: id.clone(),
            title,
            url: url.to_string(),
            selector: selector.to_string(),
            container,
            audio_format,
            download_dir: output_text,
            ytdlp_args: "[]".to_string(),
            dedupe_key,
            created_at: now,
        };

        let outcome = self
            .history
            .insert_new(&new)
            .map_err(|error| ApiError::new(ErrorCode::HistoryError, error))?;
        let (row, created) = match outcome {
            InsertOutcome::Existing(row) => (row, false),
            InsertOutcome::Created => (self.row(&id)?, true),
        };

        if created {
            self.emit_status(&row.to_status());
        }
        self.pump();
        Ok(self
            .history
            .get_row(&row.id)
            .ok()
            .flatten()
            .map(|current| current.to_status())
            .unwrap_or_else(|| row.to_status()))
    }

    pub fn cancel(&self, id: &str) -> Result<DownloadStatus, ApiError> {
        self.stop_with_state(id, DownloadState::Cancelled)
    }

    pub fn pause(&self, id: &str) -> Result<DownloadStatus, ApiError> {
        self.stop_with_state(id, DownloadState::Paused)
    }

    pub fn resume(&self, id: &str) -> Result<DownloadStatus, ApiError> {
        let row = self.row(id)?;
        if row.status.is_terminal() {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "O download já terminou. Use Reiniciar para baixar novamente.",
            ));
        }
        if row.status == DownloadState::Resuming {
            self.pump();
            return Ok(row.to_status());
        }
        if !row.status.can_resume() {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                format!(
                    "O estado atual ({}) não permite retomar. Use Reiniciar.",
                    row.status
                ),
            ));
        }
        if row.resume_supported == Some(false) {
            return Err(ApiError::new(
                ErrorCode::NotResumable,
                row.resume_reason.clone().unwrap_or_else(|| {
                    "Este download não pode ser retomado. Use Reiniciar.".into()
                }),
            ));
        }
        if let Some(pid) = self.effective_pid(&row) {
            // Um worker pausado pode levar alguns instantes para morrer. Não se
            // pode iniciar outro em paralelo; confirme o encerramento.
            let _ = platform::kill_process_tree(pid);
            if !wait_worker_exit(pid, Duration::from_secs(2)) {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "O worker anterior ainda está encerrando; tente novamente em instantes.",
                ));
            }
        }
        let updated = self
            .history
            .transition(id, DownloadState::Resuming, &[row.status], None)
            .map_err(|error| ApiError::new(ErrorCode::Conflict, error))?;
        let _ = self.history.clear_stop(id);
        let _ = self.history.clear_worker_pid(id);
        self.pump();
        Ok(self
            .history
            .get_row(id)
            .ok()
            .flatten()
            .map(|current| current.to_status())
            .unwrap_or_else(|| updated.to_status()))
    }

    pub fn restart(&self, id: &str) -> Result<DownloadStatus, ApiError> {
        let row = self.row(id)?;
        if let Some(pid) = self.effective_pid(&row) {
            if row.status.is_running() {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "Cancele ou pause o download antes de reiniciar.",
                ));
            }
            // O worker pode ter gravado um estado final e ainda estar saindo.
            // Esperar evita apagar temporários enquanto o processo os escreve.
            if !wait_worker_exit(pid, Duration::from_secs(2)) {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "O worker anterior ainda está encerrando; tente novamente em instantes.",
                ));
            }
        }
        let output_dir = row
            .output_dir()
            .or_else(|| ensure_download_dir(&self.config()).ok());

        if let (Some(dir), Some(_)) = (&output_dir, row.destination_path.as_ref()) {
            remove_partial_files(&row, dir);
        }

        let dir_text = output_dir
            .as_ref()
            .map(|path| path.to_string_lossy().to_string());
        self.history
            .reset_for_restart(
                id,
                dir_text.as_deref(),
                Some("Reiniciado pelo usuário; recomeçando do zero."),
            )
            .map_err(|error| ApiError::new(ErrorCode::HistoryError, error))?;
        self.pump();
        let updated = self.row(id)?;
        self.emit_status(&updated.to_status());
        Ok(updated.to_status())
    }

    /// Remove o registro. Com `delete_files`, remove apenas arquivos
    /// temporários; o arquivo final concluído nunca é apagado por aqui.
    pub fn remove(&self, id: &str, delete_files: bool) -> Result<(), ApiError> {
        let row = self.row(id)?;
        if let Some(pid) = self.effective_pid(&row) {
            if row.status.is_running() {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "Cancele o download antes de remover.",
                ));
            }
            if !wait_worker_exit(pid, Duration::from_secs(2)) {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "O worker anterior ainda está encerrando; tente novamente em instantes.",
                ));
            }
        }
        if delete_files {
            if let Some(dir) = row.output_dir() {
                remove_partial_files(&row, &dir);
            }
        }
        let deleted = self
            .history
            .delete(id)
            .map_err(|error| ApiError::new(ErrorCode::HistoryError, error))?;
        if !deleted {
            return Err(ApiError::new(
                ErrorCode::NotFound,
                "Download não encontrado.",
            ));
        }
        if let Ok(mut map) = self.last_emitted.lock() {
            map.remove(id);
        }
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<DownloadStatus> {
        self.history
            .get_row(id)
            .ok()
            .flatten()
            .map(|row| row.to_status())
    }

    pub fn list(&self) -> Vec<DownloadStatus> {
        self.history.list_statuses(200).unwrap_or_default()
    }

    pub fn open_location(
        &self,
        download_id: Option<&str>,
        explicit_path: Option<&str>,
    ) -> Result<(), ApiError> {
        let config = self.config();
        let output_dir = paths::expand_path(&config.download_dir);

        let target: PathBuf = if let Some(id) = download_id {
            let row = self.row(id)?;
            let path = row
                .file_path
                .or_else(|| {
                    row.destination_path
                        .clone()
                        .filter(|path| Path::new(path).exists())
                })
                .ok_or_else(|| {
                    ApiError::new(
                        ErrorCode::NotFound,
                        "O caminho do arquivo ainda não está disponível.",
                    )
                })?;
            PathBuf::from(path)
        } else if let Some(raw) = explicit_path {
            let path = paths::expand_path(raw);
            if !paths::is_within(&path, &output_dir) {
                return Err(ApiError::new(
                    ErrorCode::InvalidArguments,
                    "Somente arquivos dentro da pasta de downloads podem ser abertos.",
                ));
            }
            path
        } else {
            output_dir
        };

        if download_id.is_some() && !target.exists() {
            return Err(ApiError::new(
                ErrorCode::NotFound,
                "O arquivo não existe mais no disco.",
            ));
        }

        platform::open_path(&target).map_err(|error| ApiError::new(ErrorCode::Internal, error))
    }

    // -----------------------------------------------------------------
    // Recuperação e monitor
    // -----------------------------------------------------------------

    /// Reconciliação síncrona executada antes de o host aceitar comandos.
    pub fn recover_startup(&self) {
        self.reap_children();
        self.recover_stalled();
        self.auto_resume();
        self.pump();
    }

    pub fn start_monitor(self: &Arc<Self>) {
        if self.monitor_started.swap(true, Ordering::SeqCst) {
            return;
        }
        let weak: Weak<Manager> = Arc::downgrade(self);
        std::thread::spawn(move || loop {
            let Some(manager) = weak.upgrade() else {
                break;
            };
            manager.tick();
            drop(manager);
            std::thread::sleep(Duration::from_millis(700));
        });
    }

    fn tick(&self) {
        self.reap_children();
        self.recover_stalled();
        self.auto_resume();
        self.pump();
        self.emit_changes();
        self.cleanup_stopped();
    }

    fn reap_children(&self) {
        let Ok(mut children) = self.children.lock() else {
            return;
        };
        let mut finished = Vec::new();
        for (id, child) in children.iter_mut() {
            match child.try_wait() {
                Ok(Some(_)) | Err(_) => finished.push(id.clone()),
                Ok(None) => {}
            }
        }
        for id in finished {
            children.remove(&id);
        }
    }

    /// Parente vivo do download: PID do banco ou PID gravado no lock.
    fn effective_pid(&self, row: &DownloadRow) -> Option<u32> {
        if let Some(pid) = row.worker_pid {
            if platform::process_is_alive(pid) {
                return Some(pid);
            }
        }
        // O lock é a prova mais forte: se está livre, o PID gravado é resíduo
        // (inclusive após o processo virar zumbi até o reaping).
        if let Some(pid) = worker::lock_holder_pid(&row.id) {
            return Some(pid);
        }
        None
    }

    fn recover_stalled(&self) {
        let Ok(rows) = self.history.list_rows_by_states(state::LIVE_STATES) else {
            return;
        };
        for row in rows {
            if let Some(pid) = self.effective_pid(&row) {
                if row.worker_pid != Some(pid) {
                    let _ = self.history.set_worker_pid(&row.id, pid);
                }
                continue;
            }
            if !row.status.is_running() {
                continue;
            }
            // Nunca iniciados: o scheduler cuida deles.
            if row.worker_pid.is_none()
                && matches!(row.status, DownloadState::Queued | DownloadState::Resuming)
            {
                continue;
            }
            self.recover_crashed(&row);
        }
    }

    fn recover_crashed(&self, row: &DownloadRow) {
        // Caso especial: o merge/renomeação terminou, mas o worker morreu antes
        // de gravar o estado final. O arquivo no disco é a prova.
        if row.status == DownloadState::Processing {
            if let Some(path) = finished_file_on_disk(row) {
                let size = path.metadata().map(|meta| meta.len()).unwrap_or(0);
                let _ = self.history.apply_update(
                    &row.id,
                    None,
                    &RecoveryUpdate {
                        progress: Some(100.0),
                        downloaded_bytes: Some(Some(size)),
                        file_path: Some(Some(path.to_string_lossy().to_string())),
                        file_size: Some(Some(size)),
                        temp_path: Some(None),
                        resume_supported: Some(false),
                        resume_reason: Some(None),
                        ..RecoveryUpdate::default()
                    },
                );
                let _ =
                    self.history
                        .transition(&row.id, DownloadState::Completed, RUNNING_FROM, None);
                let _ = self.history.release_worker(&row.id);
                return;
            }
        }

        let (supported, reason, bytes) = worker::interrupted_metadata(row);
        if bytes.is_some() || supported {
            if supported {
                let _ = self
                    .history
                    .set_resume_metadata(&row.id, true, Some(&reason), bytes);
                let _ = self.history.transition(
                    &row.id,
                    DownloadState::Interrupted,
                    RUNNING_FROM,
                    Some("Download interrompido inesperadamente; retomando automaticamente."),
                );
            } else {
                let _ = self
                    .history
                    .set_resume_metadata(&row.id, false, Some(&reason), bytes);
                let _ = self.history.transition(
                    &row.id,
                    DownloadState::RestartRequired,
                    RUNNING_FROM,
                    Some(&reason),
                );
            }
            return;
        }

        // Sem arquivo parcial e sem progresso: recomeçar é seguro e idempotente.
        if row.progress <= 0.0 && row.attempt < 3 {
            let _ = self.history.reset_for_restart(
                &row.id,
                row.download_dir.as_deref(),
                Some("Recomeçando após encerramento inesperado do worker."),
            );
        } else {
            let _ = self
                .history
                .set_resume_metadata(&row.id, false, Some(&reason), None);
            let _ = self.history.transition(
                &row.id,
                DownloadState::Interrupted,
                RUNNING_FROM,
                Some("Download interrompido sem arquivo temporário reutilizável. Use Reiniciar."),
            );
        }
    }

    fn auto_resume(&self) {
        let Ok(rows) = self
            .history
            .list_rows_by_states(&[DownloadState::Interrupted])
        else {
            return;
        };
        for row in rows {
            if row.resume_supported == Some(true) && self.effective_pid(&row).is_none() {
                let _ = self.history.transition(
                    &row.id,
                    DownloadState::Resuming,
                    &[DownloadState::Interrupted],
                    None,
                );
                let _ = self.history.clear_stop(&row.id);
                let _ = self.history.clear_worker_pid(&row.id);
            }
        }
    }

    fn cleanup_stopped(&self) {
        let Ok(rows) = self.history.list_stop_requested() else {
            return;
        };
        for row in rows {
            if self.effective_pid(&row).is_none() {
                let _ = self.history.clear_stop(&row.id);
                let _ = self.history.clear_worker_pid(&row.id);
            }
        }
    }

    /// Inicia workers para downloads na fila enquanto houver vagas.
    fn pump(&self) {
        if !self.spawn_workers {
            return;
        }
        let max = self.config().max_concurrent_downloads.max(1) as usize;
        let running = self.history.count_running().unwrap_or(0) as usize;
        if running >= max {
            return;
        }
        let Ok(pending) = self.history.list_pending() else {
            return;
        };
        for row in pending.into_iter().take(max.saturating_sub(running)) {
            if let Err(error) = self.spawn_worker(&row) {
                eprintln!("[host] falha ao iniciar worker para {}: {error}", row.id);
                let _ = self.history.transition(
                    &row.id,
                    DownloadState::Failed,
                    RUNNING_FROM,
                    Some(&error),
                );
            }
        }
    }

    fn spawn_worker(&self, row: &DownloadRow) -> Result<(), String> {
        {
            let Ok(mut spawning) = self.spawning.lock() else {
                return Err("Controle de workers indisponível.".into());
            };
            if !spawning.insert(row.id.clone()) {
                return Ok(());
            }
        }
        let result = self.spawn_worker_inner(row);
        if let Ok(mut spawning) = self.spawning.lock() {
            spawning.remove(&row.id);
        }
        result
    }

    fn spawn_worker_inner(&self, row: &DownloadRow) -> Result<(), String> {
        let exe = std::env::current_exe()
            .map_err(|error| format!("Não foi possível localizar o executável do host: {error}"))?;
        let mut command = Command::new(exe);
        command
            .arg("--worker")
            .arg(&row.id)
            .stdin(Stdio::null())
            .stdout(Stdio::null());

        let log = platform::config_dir()
            .ok()
            .map(|dir| dir.join("logs"))
            .and_then(|dir| {
                std::fs::create_dir_all(&dir).ok()?;
                let safe: String = row
                    .id
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || c == '-' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dir.join(format!("worker-{safe}.log")))
                    .ok()
            });
        match log {
            Some(file) => {
                command.stderr(Stdio::from(file));
            }
            None => {
                command.stderr(Stdio::null());
            }
        }

        platform::configure_detached(&mut command);
        let child = match command.spawn() {
            Ok(child) => child,
            Err(first_error) => {
                #[cfg(windows)]
                {
                    platform::configure_detached_without_breakaway(&mut command);
                    command.spawn().map_err(|second_error| {
                        format!("Não foi possível iniciar o worker: {first_error} / {second_error}")
                    })?
                }
                #[cfg(not(windows))]
                {
                    return Err(format!("Não foi possível iniciar o worker: {first_error}"));
                }
            }
        };

        let pid = child.id();
        let reserved = self
            .history
            .mark_worker_started(&row.id, pid)
            .map_err(|error| format!("Falha ao reservar o download: {error}"))?;
        if !reserved {
            // Outro host/worker assumiu; o lock garante que não haja duplicata.
            let _ = platform::kill_process_tree(pid);
            return Ok(());
        }
        if let Ok(mut children) = self.children.lock() {
            children.insert(row.id.clone(), child);
        }
        eprintln!("[host] worker {} iniciado para {}", pid, row.id);
        Ok(())
    }

    // -----------------------------------------------------------------
    // Parada, eventos e utilidades
    // -----------------------------------------------------------------

    fn stop_with_state(&self, id: &str, target: DownloadState) -> Result<DownloadStatus, ApiError> {
        let row = self.row(id)?;
        if row.status == target {
            return Ok(row.to_status());
        }
        if row.status.is_terminal() {
            if target == DownloadState::Cancelled {
                return Ok(row.to_status());
            }
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "O download já terminou.",
            ));
        }
        if !row.status.is_running() {
            if target == DownloadState::Cancelled {
                let updated = self
                    .history
                    .transition(
                        id,
                        DownloadState::Cancelled,
                        &[row.status],
                        Some("Cancelado pelo usuário."),
                    )
                    .map_err(|error| ApiError::new(ErrorCode::Conflict, error))?;
                return Ok(updated.to_status());
            }
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "O download não está em execução.",
            ));
        }

        let message = if target == DownloadState::Paused {
            "Pausado pelo usuário; o arquivo parcial foi preservado."
        } else {
            "Cancelado pelo usuário."
        };
        let _ = self.history.request_stop(id, target);
        if let Some(pid) = self.effective_pid(&row) {
            if let Err(error) = platform::kill_process_tree(pid) {
                eprintln!("[host] aviso ao encerrar worker {pid}: {error}");
            }
        }

        let updated = match self
            .history
            .transition(id, target, RUNNING_FROM, Some(message))
        {
            Ok(row) => row,
            Err(_) => self.row(id)?,
        };

        if updated.status == DownloadState::Paused {
            let partial = worker::inspect_partials(&updated);
            let has_partial = !partial.files.is_empty() || worker::any_partial_in_dir(&updated);
            // Sem parcial, retomar ainda é válido: o yt-dlp recomeça do zero.
            // Só recusamos quando já sabemos que o servidor não aceita Range
            // (nesse caso o worker teria gravado `resume_supported = false`).
            let supported = has_partial || updated.resume_supported != Some(false);
            let reason = if has_partial {
                "Arquivo parcial preservado; use Retomar para continuar."
            } else if supported {
                "Pausado; Retomar recomeça a transferência se não houver parcial."
            } else {
                "O servidor não aceita Range; use Reiniciar."
            };
            let _ = self
                .history
                .set_resume_metadata(id, supported, Some(reason), partial.bytes);
        }

        // A UI não deve continuar mostrando um worker para um download pausado
        // ou cancelado; a flag de parada permanece até o processo morrer.
        let _ = self.history.clear_worker_pid_only(id);
        if self.effective_pid(&updated).is_none() {
            let _ = self.history.clear_stop(id);
        }
        let final_row = self.row(id).unwrap_or(updated);
        self.emit_status(&final_row.to_status());
        Ok(final_row.to_status())
    }

    fn row(&self, id: &str) -> Result<DownloadRow, ApiError> {
        self.history
            .get_row(id)
            .map_err(|error| ApiError::new(ErrorCode::HistoryError, error))?
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "Download não encontrado."))
    }

    fn emit_status(&self, status: &DownloadStatus) {
        let snapshot = EmittedSnapshot {
            state: status.state.clone(),
            updated_at: status.updated_at,
            downloaded: status.downloaded_bytes,
            error: status.error.clone(),
        };
        let previous = self
            .last_emitted
            .lock()
            .ok()
            .and_then(|mut map| map.insert(status.id.clone(), snapshot));
        let event = match previous {
            Some(ref old) if old.state != status.state => "DOWNLOAD_STATE",
            Some(_) => "DOWNLOAD_PROGRESS",
            None => "DOWNLOAD_STATE",
        };
        self.sink.emit(event, json!(status));
    }

    fn emit_changes(&self) {
        let Ok(rows) = self.history.list_rows_by_states(state::LIVE_STATES) else {
            return;
        };
        let live_ids: HashSet<String> = rows.iter().map(|row| row.id.clone()).collect();
        for row in &rows {
            let status = row.to_status();
            let snapshot = EmittedSnapshot {
                state: status.state.clone(),
                updated_at: status.updated_at,
                downloaded: status.downloaded_bytes,
                error: status.error.clone(),
            };
            let changed = self
                .last_emitted
                .lock()
                .ok()
                .map(|map| map.get(&status.id) != Some(&snapshot))
                .unwrap_or(false);
            if changed {
                self.emit_status(&status);
            }
        }

        let stale: Vec<String> = self
            .last_emitted
            .lock()
            .ok()
            .map(|map| {
                map.keys()
                    .filter(|id| !live_ids.contains(*id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        for id in stale {
            match self.history.get_row(&id) {
                Ok(Some(row)) => {
                    if row.status.is_terminal()
                        || matches!(
                            row.status,
                            DownloadState::Paused
                                | DownloadState::Interrupted
                                | DownloadState::RestartRequired
                        )
                    {
                        self.emit_status(&row.to_status());
                    }
                }
                _ => {
                    if let Ok(mut map) = self.last_emitted.lock() {
                        map.remove(&id);
                    }
                }
            }
        }
    }
}

fn dedupe_key(
    url: &str,
    selector: &str,
    container: Option<&str>,
    audio_format: Option<&str>,
    download_dir: &str,
) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut hasher);
    selector.hash(&mut hasher);
    container.hash(&mut hasher);
    audio_format.hash(&mut hasher);
    download_dir.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn wait_worker_exit(pid: u32, timeout: Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        if !platform::process_is_alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    !platform::process_is_alive(pid)
}

fn finished_file_on_disk(row: &DownloadRow) -> Option<PathBuf> {
    for candidate in [row.file_path.as_deref(), row.destination_path.as_deref()] {
        let Some(candidate) = candidate else {
            continue;
        };
        let path = PathBuf::from(candidate);
        if path
            .metadata()
            .map(|meta| meta.is_file() && meta.len() > 0)
            .unwrap_or(false)
            && worker::partial_files(row).is_empty()
        {
            return Some(path);
        }
    }
    None
}

fn remove_partial_files(row: &DownloadRow, output_dir: &Path) {
    for path in worker::partial_files(row) {
        if paths::is_within(&path, output_dir) {
            let _ = std::fs::remove_file(&path);
        }
    }
    if let Some(destination) = row.destination_path.as_deref() {
        let destination = paths::expand_path(destination);
        for suffix in [".part", ".ytdl"] {
            let path = PathBuf::from(format!("{}{suffix}", destination.to_string_lossy()));
            if paths::is_within(&path, output_dir) && path.is_file() {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{History, ProgressWrite};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vd-manager-{name}-{}-{}",
            std::process::id(),
            now_millis()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn manager(dir: &Path) -> (Arc<Manager>, Arc<History>) {
        let mut config = Config::default();
        config.download_dir = dir.join("downloads").to_string_lossy().to_string();
        config.max_concurrent_downloads = 1;
        let history = Arc::new(History::open(&dir.join("history.sqlite3")).unwrap());
        let (sender, _receiver) = mpsc::channel();
        let manager = Arc::new(Manager::with_spawn(
            config,
            Arc::clone(&history),
            EventSink::new(sender),
            false,
        ));
        (manager, history)
    }

    fn payload(url: &str) -> StartDownloadPayload {
        StartDownloadPayload {
            url: url.into(),
            selector: Some("best".into()),
            container: Some("mp4".into()),
            audio_format: None,
            title: Some("Teste".into()),
        }
    }

    fn seed_running(history: &History, id: &str, state: DownloadState, pid: u32) {
        history
            .transition(id, DownloadState::Preparing, &[DownloadState::Queued], None)
            .unwrap();
        history
            .transition(
                id,
                DownloadState::Downloading,
                &[DownloadState::Preparing],
                None,
            )
            .unwrap();
        if state == DownloadState::Processing {
            history
                .transition(
                    id,
                    DownloadState::Processing,
                    &[DownloadState::Downloading],
                    None,
                )
                .unwrap();
        }
        history.set_worker_pid(id, pid).unwrap();
    }

    #[test]
    fn start_persists_and_deduplicates_identical_downloads() {
        let dir = temp_dir("dedupe");
        let (manager, history) = manager(&dir);
        let first = manager
            .start(None, payload("https://1.1.1.1/a.mp4"))
            .unwrap();
        let second = manager
            .start(None, payload("https://1.1.1.1/a.mp4"))
            .unwrap();
        assert_eq!(first.id, second.id);
        assert_eq!(history.list(10, 0).unwrap().total, 1);
        assert_eq!(manager.list().len(), 1);
        assert_eq!(first.state, "queued");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn cancelling_queued_download_is_permanent() {
        let dir = temp_dir("cancel");
        let (manager, history) = manager(&dir);
        let started = manager
            .start(None, payload("https://1.1.1.1/a.mp4"))
            .unwrap();
        let cancelled = manager.cancel(&started.id).unwrap();
        assert_eq!(cancelled.state, "cancelled");
        manager.recover_startup();
        assert_eq!(manager.get(&started.id).unwrap().state, "cancelled");
        // Cancelar novamente é idempotente.
        assert_eq!(manager.cancel(&started.id).unwrap().state, "cancelled");
        assert_eq!(
            history.get_row(&started.id).unwrap().unwrap().status,
            DownloadState::Cancelled
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn pause_without_partial_can_resume_from_scratch() {
        let dir = temp_dir("pause-empty");
        let (manager, _) = manager(&dir);
        let started = manager
            .start(None, payload("https://1.1.1.1/a.mp4"))
            .unwrap();
        let paused = manager.pause(&started.id).unwrap();
        assert_eq!(paused.state, "paused");
        // Sem parcial ainda é possível retomar: o yt-dlp recomeça do zero.
        assert_eq!(paused.resume_supported, Some(true));
        let resumed = manager.resume(&started.id).unwrap();
        assert_eq!(resumed.state, "resuming");
        let restarted = manager.restart(&started.id).unwrap();
        assert_eq!(restarted.state, "queued");
        assert_eq!(restarted.attempt, 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn resume_allowed_when_partial_file_exists() {
        let dir = temp_dir("resume-part");
        let (manager, history) = manager(&dir);
        let started = manager
            .start(None, payload("https://1.1.1.1/a.mp4"))
            .unwrap();
        let partial = dir.join("downloads").join("video.mp4.part");
        std::fs::create_dir_all(partial.parent().unwrap()).unwrap();
        std::fs::write(&partial, b"parcial").unwrap();
        history
            .apply_update(
                &started.id,
                None,
                &RecoveryUpdate {
                    destination_path: Some(Some(
                        dir.join("downloads")
                            .join("video.mp4")
                            .to_string_lossy()
                            .to_string(),
                    )),
                    temp_path: Some(Some(partial.to_string_lossy().to_string())),
                    ..RecoveryUpdate::default()
                },
            )
            .unwrap();
        let paused = manager.pause(&started.id).unwrap();
        assert_eq!(paused.resume_supported, Some(true));
        let resumed = manager.resume(&started.id).unwrap();
        assert_eq!(resumed.state, "resuming");
        assert!(partial.exists(), "arquivo parcial deve ser preservado");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn restart_removes_temporary_files() {
        let dir = temp_dir("restart");
        let (manager, history) = manager(&dir);
        let started = manager
            .start(None, payload("https://1.1.1.1/a.mp4"))
            .unwrap();
        let partial = dir.join("downloads").join("video.mp4.part");
        std::fs::create_dir_all(partial.parent().unwrap()).unwrap();
        std::fs::write(&partial, b"x").unwrap();
        history
            .apply_update(
                &started.id,
                None,
                &RecoveryUpdate {
                    destination_path: Some(Some(
                        dir.join("downloads")
                            .join("video.mp4")
                            .to_string_lossy()
                            .to_string(),
                    )),
                    temp_path: Some(Some(partial.to_string_lossy().to_string())),
                    ..RecoveryUpdate::default()
                },
            )
            .unwrap();
        manager.cancel(&started.id).unwrap();
        let restarted = manager.restart(&started.id).unwrap();
        assert_eq!(restarted.state, "queued");
        assert!(
            !partial.exists(),
            "reiniciar deve remover arquivos temporários"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn remove_only_allows_inactive_downloads() {
        let dir = temp_dir("remove");
        let (manager, _) = manager(&dir);
        let started = manager
            .start(None, payload("https://1.1.1.1/a.mp4"))
            .unwrap();
        manager.remove(&started.id, false).unwrap();
        assert!(manager.get(&started.id).is_none());
        let error = manager.remove(&started.id, false).unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn recovery_auto_resumes_interrupted_download_with_partial() {
        let dir = temp_dir("recover-part");
        let (manager, history) = manager(&dir);
        let started = manager
            .start(None, payload("https://1.1.1.1/a.mp4"))
            .unwrap();
        seed_running(
            &history,
            &started.id,
            DownloadState::Downloading,
            99_999_999,
        );
        let partial = dir.join("downloads").join("video.mp4.part");
        std::fs::create_dir_all(partial.parent().unwrap()).unwrap();
        std::fs::write(&partial, b"parcial").unwrap();
        history
            .write_progress(
                &started.id,
                &ProgressWrite {
                    state: DownloadState::Downloading,
                    progress: 10.0,
                    downloaded_bytes: Some(7),
                    total_bytes: Some(70),
                    speed_bps: Some(1.0),
                    eta_seconds: Some(5),
                    filename: Some("video.mp4"),
                    destination_path: Some(
                        dir.join("downloads")
                            .join("video.mp4")
                            .to_string_lossy()
                            .as_ref(),
                    ),
                    temp_path: Some(partial.to_string_lossy().as_ref()),
                },
            )
            .unwrap();
        manager.recover_startup();
        let status = manager.get(&started.id).unwrap();
        assert_eq!(status.state, "resuming");
        assert_eq!(status.resume_supported, Some(true));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn recovery_requeues_crashed_download_without_partial() {
        let dir = temp_dir("recover-empty");
        let (manager, history) = manager(&dir);
        let started = manager
            .start(None, payload("https://1.1.1.1/a.mp4"))
            .unwrap();
        seed_running(
            &history,
            &started.id,
            DownloadState::Downloading,
            99_999_999,
        );
        manager.recover_startup();
        let status = manager.get(&started.id).unwrap();
        assert_eq!(status.state, "queued");
        assert_eq!(status.attempt, 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn recovery_marks_completed_when_final_file_exists() {
        let dir = temp_dir("recover-done");
        let (manager, history) = manager(&dir);
        let started = manager
            .start(None, payload("https://1.1.1.1/a.mp4"))
            .unwrap();
        seed_running(&history, &started.id, DownloadState::Processing, 99_999_999);
        let output = dir.join("downloads").join("video.mp4");
        std::fs::create_dir_all(output.parent().unwrap()).unwrap();
        std::fs::write(&output, b"arquivo final").unwrap();
        history
            .apply_update(
                &started.id,
                None,
                &RecoveryUpdate {
                    destination_path: Some(Some(output.to_string_lossy().to_string())),
                    ..RecoveryUpdate::default()
                },
            )
            .unwrap();
        manager.recover_startup();
        let status = manager.get(&started.id).unwrap();
        assert_eq!(status.state, "completed");
        assert_eq!(
            status.file_path.as_deref(),
            Some(output.to_string_lossy().as_ref())
        );
        assert_eq!(status.file_size, Some(13));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn open_location_rejects_unknown_download() {
        let dir = temp_dir("open");
        let (manager, _) = manager(&dir);
        let error = manager.open_location(Some("nope"), None).unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
        let _ = std::fs::remove_dir_all(dir);
    }
}
