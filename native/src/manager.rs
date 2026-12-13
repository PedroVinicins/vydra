//! Gerenciador de downloads: fila, concorrência, cancelamento, progresso e
//! persistência do estado.

use crate::config::ensure_download_dir;
use crate::formats::{validate_audio_format, validate_container, validate_selector};
use crate::history::{now_millis, History};
use crate::paths;
use crate::protocol::{
    ApiError, Config, DownloadStatus, ErrorCode, EventEnvelope, StartDownloadPayload,
};
use crate::url_policy::sanitize_label;
use crate::ytdlp::{
    build_download_args, parse_destination_line, parse_output_line, resolve_ffmpeg, resolve_yt_dlp,
    DownloadSpec, OutputLine,
};
use serde_json::json;
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, RwLock};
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

struct Task {
    status: Mutex<DownloadStatus>,
    cancel: AtomicBool,
    child: Mutex<Option<Child>>,
}

pub struct Manager {
    tasks: Mutex<HashMap<String, Arc<Task>>>,
    config: RwLock<Config>,
    history: Arc<History>,
    sink: EventSink,
    active: Mutex<usize>,
    slot_available: Condvar,
    counter: AtomicU64,
}

impl Manager {
    pub fn new(config: Config, history: Arc<History>, sink: EventSink) -> Self {
        Self {
            tasks: Mutex::new(HashMap::new()),
            config: RwLock::new(config),
            history,
            sink,
            active: Mutex::new(0),
            slot_available: Condvar::new(),
            counter: AtomicU64::new(1),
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
        self.slot_available.notify_all();
    }

    pub fn start(
        self: &Arc<Self>,
        request_id: Option<String>,
        payload: StartDownloadPayload,
    ) -> Result<DownloadStatus, ApiError> {
        // Validação completa (sintaxe + DNS) antes de qualquer processo.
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
        ensure_download_dir(&config)
            .map_err(|error| ApiError::new(ErrorCode::ConfigError, error))?;

        let now = now_millis();
        let id = format!("dl-{now}-{}", self.counter.fetch_add(1, Ordering::Relaxed));
        let status = DownloadStatus {
            id: id.clone(),
            url: url.to_string(),
            title: sanitize_label(payload.title.as_deref().unwrap_or("Download"), 160),
            state: "queued".into(),
            progress: 0.0,
            downloaded_bytes: None,
            total_bytes: None,
            speed_bytes_per_second: None,
            eta_seconds: None,
            filename: None,
            file_path: None,
            file_size: None,
            selector: selector.to_string(),
            container: container.clone(),
            audio_format: audio_format.clone(),
            error: None,
            created_at: now,
            updated_at: now,
        };

        let task = Arc::new(Task {
            status: Mutex::new(status.clone()),
            cancel: AtomicBool::new(false),
            child: Mutex::new(None),
        });

        if let Ok(mut tasks) = self.tasks.lock() {
            tasks.insert(id.clone(), task.clone());
        }
        self.persist(&status);
        self.sink.emit("DOWNLOAD_STATE", json!(status));

        let manager = Arc::clone(self);
        std::thread::spawn(move || {
            manager.run_task(task, request_id, container, audio_format);
        });

        Ok(status)
    }

    pub fn cancel(&self, id: &str) -> Result<DownloadStatus, ApiError> {
        let task = self
            .tasks
            .lock()
            .ok()
            .and_then(|tasks| tasks.get(id).cloned())
            .ok_or_else(|| {
                ApiError::new(ErrorCode::NotFound, "Download não encontrado nesta sessão.")
            })?;

        let current = self.status_snapshot(&task);
        if is_terminal(&current.state) {
            return Ok(current);
        }

        task.cancel.store(true, Ordering::SeqCst);
        if let Ok(mut child) = task.child.lock() {
            if let Some(child) = child.as_mut() {
                let _ = child.kill();
            }
        }

        let mut status = current;
        status.state = "cancelled".into();
        status.error = Some("Cancelado pelo usuário.".into());
        status.updated_at = now_millis();
        let status = self.update_task(&task, status, "DOWNLOAD_STATE");
        Ok(status)
    }

    pub fn get(&self, id: &str) -> Option<DownloadStatus> {
        self.tasks
            .lock()
            .ok()
            .and_then(|tasks| tasks.get(id).map(|task| Arc::clone(task)))
            .map(|task| self.status_snapshot(&task))
    }

    pub fn list(&self) -> Vec<DownloadStatus> {
        let mut all: Vec<DownloadStatus> = self
            .tasks
            .lock()
            .map(|tasks| {
                tasks
                    .values()
                    .map(|task| self.status_snapshot(task))
                    .collect()
            })
            .unwrap_or_default();
        all.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        all
    }

    /// Abre o arquivo no Finder/Explorer ou a pasta de destino.
    pub fn open_location(
        &self,
        download_id: Option<&str>,
        explicit_path: Option<&str>,
    ) -> Result<(), ApiError> {
        let config = self.config();
        let output_dir = paths::expand_path(&config.download_dir);

        let target: PathBuf = if let Some(id) = download_id {
            let path = self
                .get(id)
                .and_then(|status| status.file_path)
                .or_else(|| {
                    self.history
                        .get(id)
                        .ok()
                        .flatten()
                        .and_then(|item| item.file_path)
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

        open_path(&target)
    }

    // -----------------------------------------------------------------
    // Internos
    // -----------------------------------------------------------------

    fn run_task(
        self: Arc<Self>,
        task: Arc<Task>,
        request_id: Option<String>,
        container: Option<String>,
        audio_format: Option<String>,
    ) {
        let _ = request_id;
        if !self.acquire_slot(&task) {
            self.finalize_cancelled(&task);
            return;
        }

        let result = self.execute_task(&task, container.as_deref(), audio_format.as_deref());

        if let Ok(mut active) = self.active.lock() {
            *active = active.saturating_sub(1);
        }
        self.slot_available.notify_one();

        if task.cancel.load(Ordering::SeqCst) {
            self.finalize_cancelled(&task);
            return;
        }

        match result {
            Ok(()) => {}
            Err(error) => {
                let mut status = self.status_snapshot(&task);
                if is_terminal(&status.state) {
                    return;
                }
                status.state = "failed".into();
                status.error = Some(error.message);
                status.updated_at = now_millis();
                self.update_task(&task, status, "DOWNLOAD_STATE");
            }
        }
    }

    fn execute_task(
        &self,
        task: &Arc<Task>,
        container: Option<&str>,
        audio_format: Option<&str>,
    ) -> Result<(), ApiError> {
        if task.cancel.load(Ordering::SeqCst) {
            return Ok(());
        }
        let config = self.config();
        let yt_dlp = resolve_yt_dlp(&config)?;
        let output_dir = ensure_download_dir(&config)
            .map_err(|error| ApiError::new(ErrorCode::ConfigError, error))?;
        let ffmpeg = resolve_ffmpeg(&config);

        self.set_state(task, "preparing");
        if task.cancel.load(Ordering::SeqCst) {
            return Ok(());
        }

        let status = self.status_snapshot(task);
        let spec = DownloadSpec {
            url: &status.url,
            selector: &status.selector,
            container,
            audio_format,
            output_dir: &output_dir,
            ffmpeg: ffmpeg.as_deref(),
        };
        let args = build_download_args(&spec);

        eprintln!(
            "[host] iniciando download {} com yt-dlp={} ffmpeg={}",
            status.id,
            yt_dlp.display(),
            ffmpeg
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "não encontrado".into())
        );

        let mut command = Command::new(&yt_dlp);
        crate::paths::apply_child_path(&mut command);
        crate::ytdlp::apply_tls_environment(&mut command);
        command
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = command.spawn().map_err(|error| {
            ApiError::new(
                ErrorCode::DownloadFailed,
                format!("Não foi possível iniciar o yt-dlp: {error}"),
            )
        })?;

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        if let Ok(mut slot) = task.child.lock() {
            *slot = Some(child);
        }

        if task.cancel.load(Ordering::SeqCst) {
            if let Ok(mut slot) = task.child.lock() {
                if let Some(child) = slot.as_mut() {
                    let _ = child.kill();
                }
            }
            return Ok(());
        }

        let stderr_lines: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let stderr_sink = Arc::clone(&stderr_lines);
        let stderr_thread = stderr.map(|stream| {
            std::thread::spawn(move || {
                let reader = BufReader::new(stream);
                for line in reader.lines().map_while(Result::ok) {
                    if line.starts_with("ERROR:") {
                        eprintln!("[yt-dlp] {line}");
                    }
                    if let Ok(mut lines) = stderr_sink.lock() {
                        if lines.len() < 200 {
                            lines.push(line);
                        }
                    }
                }
            })
        });

        let mut final_path: Option<PathBuf> = None;
        let mut last_destination: Option<PathBuf> = None;

        if let Some(stream) = stdout {
            let reader = BufReader::new(stream);
            for line in reader.lines().map_while(Result::ok) {
                if task.cancel.load(Ordering::SeqCst) {
                    if let Ok(mut slot) = task.child.lock() {
                        if let Some(child) = slot.as_mut() {
                            let _ = child.kill();
                        }
                    }
                    break;
                }
                match parse_output_line(&line) {
                    OutputLine::Progress(progress) => {
                        let mut status = self.status_snapshot(task);
                        if status.state == "preparing" {
                            status.state = "downloading".into();
                        }
                        if progress.status == "finished" {
                            status.state = "processing".into();
                        }
                        status.progress = progress.percent;
                        status.downloaded_bytes = progress.downloaded_bytes;
                        status.total_bytes = progress.total_bytes;
                        status.speed_bytes_per_second = progress.speed;
                        status.eta_seconds = progress.eta_seconds;
                        if let Some(filename) = progress.filename {
                            status.filename = Some(filename);
                        }
                        status.updated_at = now_millis();
                        let event = if status.state == "processing" {
                            "DOWNLOAD_STATE"
                        } else {
                            "DOWNLOAD_PROGRESS"
                        };
                        self.update_task(task, status, event);
                    }
                    OutputLine::FinalFile(path) => {
                        final_path = Some(PathBuf::from(path));
                    }
                    OutputLine::Ignored => {
                        if let Some(destination) = parse_destination_line(&line) {
                            last_destination = Some(PathBuf::from(destination));
                        }
                    }
                }
            }
        }

        let exit_status = loop {
            if task.cancel.load(Ordering::SeqCst) {
                if let Ok(mut slot) = task.child.lock() {
                    if let Some(child) = slot.as_mut() {
                        let _ = child.kill();
                    }
                }
            }
            let wait_result = {
                let mut slot = task.child.lock().map_err(|_| {
                    ApiError::new(ErrorCode::Internal, "Estado do processo indisponível.")
                })?;
                match slot.as_mut() {
                    Some(child) => child.try_wait(),
                    None => {
                        return Err(ApiError::new(
                            ErrorCode::DownloadFailed,
                            "O processo do yt-dlp foi encerrado inesperadamente.",
                        ))
                    }
                }
            };
            match wait_result {
                Ok(Some(status)) => break status,
                Ok(None) => std::thread::sleep(Duration::from_millis(150)),
                Err(error) => {
                    return Err(ApiError::new(
                        ErrorCode::DownloadFailed,
                        format!("Falha ao aguardar o yt-dlp: {error}"),
                    ))
                }
            }
        };

        if let Some(handle) = stderr_thread {
            let _ = handle.join();
        }
        if let Ok(mut slot) = task.child.lock() {
            let _ = slot.take();
        }

        if task.cancel.load(Ordering::SeqCst) {
            return Ok(());
        }

        if !exit_status.success() {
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
                .unwrap_or_else(|| "O yt-dlp terminou com erro.".to_string());
            return Err(ApiError::new(ErrorCode::DownloadFailed, detail));
        }

        let resolved = final_path
            .or(last_destination)
            .or_else(|| {
                self.status_snapshot(task)
                    .filename
                    .map(|name| output_dir.join(name))
            })
            .map(|path| {
                if path.is_absolute() {
                    path
                } else {
                    output_dir.join(path)
                }
            })
            .filter(|path| path.exists() && paths::is_within(path, &output_dir));

        let file_size = resolved
            .as_ref()
            .and_then(|path| std::fs::metadata(path).ok())
            .map(|meta| meta.len());

        let mut status = self.status_snapshot(task);
        status.state = "completed".into();
        status.progress = 100.0;
        status.speed_bytes_per_second = None;
        status.eta_seconds = Some(0);
        status.error = None;
        status.file_path = resolved.map(|path| path.to_string_lossy().to_string());
        status.file_size = file_size;
        status.updated_at = now_millis();
        self.update_task(task, status, "DOWNLOAD_STATE");
        Ok(())
    }

    fn acquire_slot(&self, task: &Task) -> bool {
        let mut active = match self.active.lock() {
            Ok(guard) => guard,
            Err(_) => return false,
        };
        loop {
            if task.cancel.load(Ordering::SeqCst) {
                return false;
            }
            let max = self.config().max_concurrent_downloads.max(1) as usize;
            if *active < max {
                *active += 1;
                return true;
            }
            match self
                .slot_available
                .wait_timeout(active, Duration::from_millis(250))
            {
                Ok((guard, _)) => active = guard,
                Err(_) => return false,
            }
        }
    }

    fn finalize_cancelled(&self, task: &Arc<Task>) {
        let mut status = self.status_snapshot(task);
        if status.state == "cancelled" {
            return;
        }
        status.state = "cancelled".into();
        status.error = Some("Cancelado pelo usuário.".into());
        status.speed_bytes_per_second = None;
        status.updated_at = now_millis();
        self.update_task(task, status, "DOWNLOAD_STATE");
    }

    fn set_state(&self, task: &Arc<Task>, state: &str) {
        let mut status = self.status_snapshot(task);
        status.state = state.to_string();
        status.updated_at = now_millis();
        self.update_task(task, status, "DOWNLOAD_STATE");
    }

    fn status_snapshot(&self, task: &Task) -> DownloadStatus {
        task.status
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_else(|_| DownloadStatus {
                id: "unknown".into(),
                url: String::new(),
                title: "Download".into(),
                state: "failed".into(),
                progress: 0.0,
                downloaded_bytes: None,
                total_bytes: None,
                speed_bytes_per_second: None,
                eta_seconds: None,
                filename: None,
                file_path: None,
                file_size: None,
                selector: "best".into(),
                container: None,
                audio_format: None,
                error: Some("Estado interno indisponível.".into()),
                created_at: 0,
                updated_at: 0,
            })
    }

    fn update_task(&self, task: &Task, status: DownloadStatus, event: &str) -> DownloadStatus {
        if let Ok(mut guard) = task.status.lock() {
            // Um estado terminal não pode ser sobrescrito por eventos tardios
            // do processo (por exemplo, progresso após cancelamento).
            if is_terminal(&guard.state) && guard.state != status.state {
                return guard.clone();
            }
            *guard = status.clone();
        }
        self.persist(&status);
        self.sink.emit(event, json!(status));
        status
    }

    fn persist(&self, status: &DownloadStatus) {
        if let Err(error) = self.history.upsert(status) {
            eprintln!("[host] aviso: não foi possível persistir o histórico: {error}");
        }
    }
}

fn is_terminal(state: &str) -> bool {
    matches!(state, "completed" | "cancelled" | "failed")
}

fn open_path(target: &Path) -> Result<(), ApiError> {
    let is_file = target.is_file();
    let (program, args): (&str, Vec<String>) = if cfg!(target_os = "macos") {
        if is_file {
            (
                "open",
                vec!["-R".into(), target.to_string_lossy().to_string()],
            )
        } else {
            ("open", vec![target.to_string_lossy().to_string()])
        }
    } else if cfg!(target_os = "windows") {
        if is_file {
            (
                "explorer",
                vec![format!("/select,{}", target.to_string_lossy())],
            )
        } else {
            ("explorer", vec![target.to_string_lossy().to_string()])
        }
    } else if is_file {
        let parent = target
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| target.to_string_lossy().to_string());
        ("xdg-open", vec![parent])
    } else {
        ("xdg-open", vec![target.to_string_lossy().to_string()])
    };

    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| {
            ApiError::new(
                ErrorCode::Internal,
                format!("Não foi possível abrir o local: {error}"),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manager() -> Arc<Manager> {
        let dir = std::env::temp_dir().join(format!(
            "vd-manager-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        let mut config = Config::default();
        config.download_dir = dir.to_string_lossy().to_string();
        let (sender, _receiver) = mpsc::channel();
        Arc::new(Manager::new(
            config,
            Arc::new(History::in_memory().unwrap()),
            EventSink::new(sender),
        ))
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

    #[test]
    fn start_rejects_blocked_urls_before_spawning() {
        let manager = manager();
        let error = manager
            .start(None, payload("http://127.0.0.1/video"))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::BlockedUrl);
        assert!(manager.list().is_empty());
    }

    #[test]
    fn start_rejects_invalid_selector() {
        let manager = manager();
        let mut request = payload("https://1.1.1.1/video");
        request.selector = Some("best; rm -rf /".into());
        let error = manager.start(None, request).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArguments);
    }

    #[test]
    fn cancel_unknown_download_returns_not_found() {
        let manager = manager();
        let error = manager.cancel("does-not-exist").unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
    }

    #[cfg(unix)]
    #[test]
    fn cancelled_download_does_not_resurrect() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!(
            "vd-manager-cancel-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("fake-ytdlp.sh");
        std::fs::write(
            &fake,
            "#!/bin/sh\necho '@@PROGRESS@@{\"status\":\"downloading\",\"downloaded_bytes\":5,\"total_bytes\":10}'\nexec sleep 5\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();

        let mut config = Config::default();
        config.download_dir = dir.join("downloads").to_string_lossy().to_string();
        config.yt_dlp_path = Some(fake.to_string_lossy().to_string());
        config.max_concurrent_downloads = 1;

        let (sender, _receiver) = mpsc::channel();
        let manager = Arc::new(Manager::new(
            config,
            Arc::new(History::in_memory().unwrap()),
            EventSink::new(sender),
        ));

        let started = manager
            .start(None, payload("https://1.1.1.1/a.mp4"))
            .expect("iniciar");
        let id = started.id;

        // Aguarda o processo falso iniciar.
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while std::time::Instant::now() < deadline {
            if manager
                .get(&id)
                .map(|status| status.state == "downloading")
                .unwrap_or(false)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }

        let cancelled = manager.cancel(&id).unwrap();
        assert_eq!(cancelled.state, "cancelled");
        std::thread::sleep(Duration::from_millis(700));
        let after = manager.get(&id).unwrap();
        assert_eq!(after.state, "cancelled", "estado não pode ser reativado");
        assert_eq!(after.error.as_deref(), Some("Cancelado pelo usuário."));

        // O slot deve ser liberado para um novo download.
        let next = manager
            .start(None, payload("https://1.1.1.1/b.mp4"))
            .expect("segundo download");
        manager.cancel(&next.id).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn cancels_queued_download_before_it_starts() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!(
            "vd-manager-queue-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("fake-ytdlp.sh");
        std::fs::write(&fake, "#!/bin/sh\nexec sleep 5\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();

        let mut config = Config::default();
        config.download_dir = dir.join("downloads").to_string_lossy().to_string();
        config.yt_dlp_path = Some(fake.to_string_lossy().to_string());
        config.max_concurrent_downloads = 1;

        let (sender, _receiver) = mpsc::channel();
        let manager = Arc::new(Manager::new(
            config,
            Arc::new(History::in_memory().unwrap()),
            EventSink::new(sender),
        ));

        let first = manager
            .start(None, payload("https://1.1.1.1/a.mp4"))
            .unwrap();
        let second = manager
            .start(None, payload("https://1.1.1.1/b.mp4"))
            .unwrap();
        let cancelled = manager.cancel(&second.id).unwrap();
        assert_eq!(cancelled.state, "cancelled");
        manager.cancel(&first.id).unwrap();

        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(manager.get(&second.id).unwrap().state, "cancelled");
        let _ = std::fs::remove_dir_all(dir);
    }
}
