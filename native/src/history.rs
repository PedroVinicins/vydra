//! Persistência local dos downloads em SQLite.
//!
//! O host e os workers são os únicos proprietários do banco (WAL). A extensão
//! apenas consulta via protocolo; remover um registro nunca apaga o arquivo
//! físico.
//!
//! A tabela nasceu na versão 1 (0.2.0) apenas com o histórico. A versão 2
//! adiciona, sem recriar a tabela, os campos necessários para retomar
//! downloads: diretório e arquivos temporários, progresso registrado, estado
//! de retomada, PID do worker e chave de deduplicação.

use crate::protocol::{DownloadStatus, HistoryItem, HistoryListPayload};
use crate::state::{self, DownloadState};
use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use std::path::Path;
use std::sync::Mutex;

pub const SCHEMA_VERSION: i64 = 2;

const SELECT_COLUMNS: &str = "
    id, title, url, selector, container, audio_format, download_dir,
    destination_path, temp_path, file_path, file_size, progress,
    downloaded_bytes, total_bytes, speed_bps, eta_seconds, filename, status,
    error, resume_supported, resume_reason, ytdlp_args, worker_pid, attempt,
    dedupe_key, stop_requested, stop_state, created_at, updated_at
";

/// Linha completa persistida (histórico + estado de retomada).
#[derive(Debug, Clone)]
pub struct DownloadRow {
    pub id: String,
    pub title: String,
    pub url: String,
    pub selector: String,
    pub container: Option<String>,
    pub audio_format: Option<String>,
    pub download_dir: Option<String>,
    pub destination_path: Option<String>,
    pub temp_path: Option<String>,
    pub file_path: Option<String>,
    pub file_size: Option<u64>,
    pub progress: f64,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed_bps: Option<f64>,
    pub eta_seconds: Option<i64>,
    pub filename: Option<String>,
    pub status: DownloadState,
    pub error: Option<String>,
    pub resume_supported: Option<bool>,
    pub resume_reason: Option<String>,
    pub worker_pid: Option<u32>,
    pub attempt: u32,
    pub stop_requested: bool,
    pub stop_state: Option<DownloadState>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl DownloadRow {
    pub fn output_dir(&self) -> Option<std::path::PathBuf> {
        self.download_dir
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(crate::paths::expand_path)
    }

    pub fn to_status(&self) -> DownloadStatus {
        DownloadStatus {
            id: self.id.clone(),
            url: self.url.clone(),
            title: self.title.clone(),
            state: self.status.as_str().to_string(),
            progress: self.progress.clamp(0.0, 100.0),
            downloaded_bytes: self.downloaded_bytes,
            total_bytes: self.total_bytes,
            speed_bytes_per_second: self.speed_bps,
            eta_seconds: self.eta_seconds,
            filename: self.filename.clone(),
            file_path: self.file_path.clone(),
            file_size: self.file_size,
            selector: self.selector.clone(),
            container: self.container.clone(),
            audio_format: self.audio_format.clone(),
            download_dir: self.download_dir.clone(),
            temp_path: self.temp_path.clone(),
            resume_supported: self.resume_supported,
            resume_reason: self.resume_reason.clone(),
            attempt: self.attempt,
            error: self.error.clone(),
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }

    fn to_history_item(&self) -> HistoryItem {
        HistoryItem {
            id: self.id.clone(),
            title: self.title.clone(),
            url: self.url.clone(),
            selector: self.selector.clone(),
            container: self.container.clone(),
            audio_format: self.audio_format.clone(),
            file_path: self.file_path.clone(),
            file_size: self.file_size,
            status: self.status.as_str().to_string(),
            error: self.error.clone(),
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// Dados mínimos para criar um download.
#[derive(Debug, Clone)]
pub struct NewDownload {
    pub id: String,
    pub title: String,
    pub url: String,
    pub selector: String,
    pub container: Option<String>,
    pub audio_format: Option<String>,
    pub download_dir: String,
    pub ytdlp_args: String,
    pub dedupe_key: String,
    pub created_at: i64,
}

pub enum InsertOutcome {
    Created,
    Existing(DownloadRow),
}

/// Atualização periódica de progresso feita pelo worker.
#[derive(Debug, Clone)]
pub struct ProgressWrite<'a> {
    pub state: DownloadState,
    pub progress: f64,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed_bps: Option<f64>,
    pub eta_seconds: Option<i64>,
    pub filename: Option<&'a str>,
    pub destination_path: Option<&'a str>,
    pub temp_path: Option<&'a str>,
}

/// Atualização aplicada pela recuperação automática/monitor. Todos os campos
/// opcionais preservam o valor existente quando `None`.
#[derive(Debug, Clone, Default)]
pub struct RecoveryUpdate {
    pub state: Option<DownloadState>,
    pub error: Option<Option<String>>,
    pub resume_supported: Option<bool>,
    pub resume_reason: Option<Option<String>>,
    pub temp_path: Option<Option<String>>,
    pub destination_path: Option<Option<String>>,
    pub file_path: Option<Option<String>>,
    pub file_size: Option<Option<u64>>,
    pub progress: Option<f64>,
    pub downloaded_bytes: Option<Option<u64>>,
    pub total_bytes: Option<Option<u64>>,
}

pub struct History {
    connection: Mutex<Connection>,
}

impl History {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Não foi possível criar {}: {e}", parent.display()))?;
        }
        let connection = Connection::open(path)
            .map_err(|e| format!("Não foi possível abrir o banco de histórico: {e}"))?;
        Self::initialize(connection)
    }

    pub fn in_memory() -> Result<Self, String> {
        let connection =
            Connection::open_in_memory().map_err(|e| format!("Falha ao criar banco: {e}"))?;
        Self::initialize(connection)
    }

    fn initialize(connection: Connection) -> Result<Self, String> {
        connection
            .busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|e| e.to_string())?;
        // WAL permite que host e workers leiam/escrevam sem bloquear a UI.
        // Em bancos em memória o pragma é aceito mas sem efeito prático.
        let _ = connection.pragma_update(None, "journal_mode", "WAL");
        let _ = connection.pragma_update(None, "foreign_keys", "ON");

        connection
            .execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS downloads (
                    id               TEXT PRIMARY KEY,
                    title            TEXT NOT NULL,
                    url              TEXT NOT NULL,
                    selector         TEXT NOT NULL,
                    container        TEXT,
                    audio_format     TEXT,
                    download_dir     TEXT,
                    destination_path TEXT,
                    temp_path        TEXT,
                    file_path        TEXT,
                    file_size        INTEGER,
                    progress         REAL NOT NULL DEFAULT 0,
                    downloaded_bytes INTEGER,
                    total_bytes      INTEGER,
                    speed_bps        REAL,
                    eta_seconds      INTEGER,
                    filename         TEXT,
                    status           TEXT NOT NULL,
                    error            TEXT,
                    resume_supported INTEGER,
                    resume_reason    TEXT,
                    ytdlp_args       TEXT,
                    worker_pid       INTEGER,
                    attempt          INTEGER NOT NULL DEFAULT 1,
                    dedupe_key       TEXT,
                    stop_requested   INTEGER NOT NULL DEFAULT 0,
                    stop_state       TEXT,
                    created_at       INTEGER NOT NULL,
                    updated_at       INTEGER NOT NULL
                );
                "#,
            )
            .map_err(|e| format!("Não foi possível criar/migrar o banco: {e}"))?;

        // Bancos criados pela 0.2.0 já têm a tabela, mas não as novas colunas.
        // Adicionamos uma por uma para preservar todos os registros.
        let new_columns: &[(&str, &str)] = &[
            ("download_dir", "TEXT"),
            ("destination_path", "TEXT"),
            ("temp_path", "TEXT"),
            ("progress", "REAL NOT NULL DEFAULT 0"),
            ("downloaded_bytes", "INTEGER"),
            ("total_bytes", "INTEGER"),
            ("speed_bps", "REAL"),
            ("eta_seconds", "INTEGER"),
            ("filename", "TEXT"),
            ("resume_supported", "INTEGER"),
            ("resume_reason", "TEXT"),
            ("ytdlp_args", "TEXT"),
            ("worker_pid", "INTEGER"),
            ("attempt", "INTEGER NOT NULL DEFAULT 1"),
            ("dedupe_key", "TEXT"),
            ("stop_requested", "INTEGER NOT NULL DEFAULT 0"),
            ("stop_state", "TEXT"),
        ];
        for (name, kind) in new_columns {
            add_column_if_missing(&connection, name, kind)?;
        }

        connection
            .execute_batch(
                r#"
                CREATE INDEX IF NOT EXISTS idx_downloads_created
                    ON downloads(created_at DESC);
                CREATE INDEX IF NOT EXISTS idx_downloads_status
                    ON downloads(status);
                CREATE INDEX IF NOT EXISTS idx_downloads_dedupe
                    ON downloads(dedupe_key, status);
                "#,
            )
            .map_err(|e| format!("Não foi possível criar índices: {e}"))?;
        connection
            .pragma_update(None, "user_version", SCHEMA_VERSION)
            .map_err(|e| format!("Não foi possível versionar o banco: {e}"))?;

        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, String> {
        self.connection
            .lock()
            .map_err(|_| "Banco indisponível".to_string())
    }

    /// Insere um download, reutilizando uma linha "viva" idêntica. A transação
    /// `IMMEDIATE` evita que dois hosts/threads criem downloads duplicados para
    /// a mesma URL/configuração.
    pub fn insert_new(&self, new: &NewDownload) -> Result<InsertOutcome, String> {
        let mut connection = self.lock()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("Falha ao iniciar transação: {e}"))?;

        let live = state::state_list(state::LIVE_STATES);
        let placeholders = placeholders(live.len(), 1);
        let sql = format!(
            "SELECT {SELECT_COLUMNS} FROM downloads \
             WHERE dedupe_key = ?1 AND status IN ({placeholders}) \
             ORDER BY created_at DESC LIMIT 1"
        );
        let mut parameters: Vec<rusqlite::types::Value> = vec![new.dedupe_key.clone().into()];
        parameters.extend(
            live.iter()
                .map(|value| rusqlite::types::Value::Text((*value).to_string())),
        );

        let existing = transaction
            .query_row(&sql, rusqlite::params_from_iter(parameters), map_row)
            .optional()
            .map_err(|e| format!("Falha ao consultar download existente: {e}"))?;
        if let Some(row) = existing {
            return Ok(InsertOutcome::Existing(row));
        }

        transaction
            .execute(
                r#"
                INSERT INTO downloads
                    (id, title, url, selector, container, audio_format,
                     download_dir, progress, status, ytdlp_args, dedupe_key,
                     attempt, stop_requested, created_at, updated_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, 'queued', ?8, ?9,
                        1, 0, ?10, ?10)
                "#,
                params![
                    new.id,
                    new.title,
                    new.url,
                    new.selector,
                    new.container,
                    new.audio_format,
                    new.download_dir,
                    new.ytdlp_args,
                    new.dedupe_key,
                    new.created_at,
                ],
            )
            .map_err(|e| format!("Falha ao criar download: {e}"))?;
        transaction
            .commit()
            .map_err(|e| format!("Falha ao confirmar download: {e}"))?;
        Ok(InsertOutcome::Created)
    }

    pub fn get_row(&self, id: &str) -> Result<Option<DownloadRow>, String> {
        let connection = self.lock()?;
        connection
            .query_row(
                &format!("SELECT {SELECT_COLUMNS} FROM downloads WHERE id = ?1"),
                params![id],
                map_row,
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn list(&self, limit: u32, offset: u32) -> Result<HistoryListPayload, String> {
        let connection = self.lock()?;
        let total: i64 = connection
            .query_row("SELECT COUNT(*) FROM downloads", [], |row| row.get(0))
            .map_err(|e| e.to_string())?;
        let rows = rows_from_statement(
            &connection,
            &format!(
                "SELECT {SELECT_COLUMNS} FROM downloads \
                 ORDER BY created_at DESC LIMIT ?1 OFFSET ?2"
            ),
            params![limit as i64, offset as i64],
        )?;
        Ok(HistoryListPayload {
            items: rows.iter().map(DownloadRow::to_history_item).collect(),
            total: total as u64,
        })
    }

    /// Lista usada por `GET_DOWNLOAD_STATUS`. Inclui **todos** os downloads
    /// vivos e os finalizados mais recentes. Um download ativo antigo nunca
    /// pode desaparecer da UI por causa do limite de histórico.
    pub fn list_statuses(&self, limit: u32) -> Result<Vec<DownloadStatus>, String> {
        let live = self.list_rows_by_states(state::LIVE_STATES)?;
        let connection = self.lock()?;
        let recent = rows_from_statement(
            &connection,
            &format!(
                "SELECT {SELECT_COLUMNS} FROM downloads \
                 ORDER BY created_at DESC LIMIT ?1"
            ),
            params![limit as i64],
        )?;
        drop(connection);

        let mut merged: Vec<DownloadRow> = Vec::with_capacity(live.len() + recent.len());
        let mut seen = std::collections::HashSet::new();
        for row in live.into_iter().chain(recent) {
            if seen.insert(row.id.clone()) {
                merged.push(row);
            }
        }
        merged.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(merged.iter().map(DownloadRow::to_status).collect())
    }

    /// Downloads aguardando uma vaga (fila) ou uma retomada ainda não
    /// iniciada. A ordem é FIFO por criação.
    pub fn list_pending(&self) -> Result<Vec<DownloadRow>, String> {
        let connection = self.lock()?;
        rows_from_statement(
            &connection,
            &format!(
                "SELECT {SELECT_COLUMNS} FROM downloads \
                 WHERE (status = 'queued' AND worker_pid IS NULL) \
                    OR (status = 'resuming' AND worker_pid IS NULL) \
                 ORDER BY created_at ASC"
            ),
            [],
        )
    }

    /// Workers efetivamente em execução ou já reservados (contam `queued`
    /// com PID, para o limite não ser ultrapassado na janela de spawn).
    pub fn list_stop_requested(&self) -> Result<Vec<DownloadRow>, String> {
        let connection = self.lock()?;
        rows_from_statement(
            &connection,
            &format!(
                "SELECT {SELECT_COLUMNS} FROM downloads WHERE stop_requested = 1 \
                 ORDER BY created_at ASC"
            ),
            [],
        )
    }

    pub fn count_running(&self) -> Result<u32, String> {
        let connection = self.lock()?;
        let count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM downloads \
                 WHERE status IN ('preparing', 'downloading', 'processing') \
                    OR (status IN ('queued', 'resuming') AND worker_pid IS NOT NULL)",
                [],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        Ok(count as u32)
    }

    /// Reserva uma linha pendente para um worker recém-iniciado. Aceita tanto
    /// o worker que ainda não gravou o próprio PID (`queued`/`resuming`) quanto
    /// o worker que já avançou para `preparing` e gravou o mesmo PID — a janela
    /// entre o spawn e esta chamada não pode fazer o host encerrar um worker
    /// legítimo.
    pub fn mark_worker_started(&self, id: &str, pid: u32) -> Result<bool, String> {
        let connection = self.lock()?;
        let changed = connection
            .execute(
                "UPDATE downloads SET worker_pid = ?2, updated_at = ?3 \
                 WHERE id = ?1 \
                   AND (status = 'queued' \
                        OR (status IN ('resuming', 'preparing') \
                            AND (worker_pid IS NULL OR worker_pid = ?2)))",
                params![id, pid as i64, now_millis()],
            )
            .map_err(|e| format!("Falha ao reservar download: {e}"))?;
        Ok(changed > 0)
    }

    pub fn list_rows_by_states(
        &self,
        states: &[DownloadState],
    ) -> Result<Vec<DownloadRow>, String> {
        if states.is_empty() {
            return Ok(Vec::new());
        }
        let connection = self.lock()?;
        let names = state::state_list(states);
        let placeholders = placeholders(names.len(), 0);
        let sql = format!(
            "SELECT {SELECT_COLUMNS} FROM downloads \
             WHERE status IN ({placeholders}) ORDER BY created_at ASC"
        );
        let parameters = names
            .iter()
            .map(|value| rusqlite::types::Value::Text((*value).to_string()))
            .collect::<Vec<_>>();
        rows_from_statement(&connection, &sql, rusqlite::params_from_iter(parameters))
    }

    pub fn set_download_dir(&self, id: &str, download_dir: &str) -> Result<(), String> {
        let connection = self.lock()?;
        connection
            .execute(
                "UPDATE downloads SET download_dir = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, download_dir, now_millis()],
            )
            .map_err(|e| format!("Falha ao gravar a pasta do download: {e}"))?;
        Ok(())
    }

    pub fn set_worker_pid(&self, id: &str, pid: u32) -> Result<(), String> {
        let connection = self.lock()?;
        connection
            .execute(
                "UPDATE downloads SET worker_pid = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, pid as i64, now_millis()],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn clear_worker_pid(&self, id: &str) -> Result<(), String> {
        let connection = self.lock()?;
        connection
            .execute(
                "UPDATE downloads SET worker_pid = NULL, stop_requested = 0, stop_state = NULL \
                 WHERE id = ?1",
                params![id],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Libera apenas o PID, mantendo `stop_requested` para que um worker que
    /// ainda esteja terminando não volte a baixar (o watcher dele lê a flag).
    pub fn clear_worker_pid_only(&self, id: &str) -> Result<(), String> {
        let connection = self.lock()?;
        connection
            .execute(
                "UPDATE downloads SET worker_pid = NULL WHERE id = ?1",
                params![id],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Atualiza o progresso apenas se o download continuar em um estado de
    /// execução. Isso impede que um worker atrasado sobrescreva um
    /// cancelamento/pausa.
    pub fn write_progress(&self, id: &str, update: &ProgressWrite<'_>) -> Result<bool, String> {
        let connection = self.lock()?;
        let changed = connection
            .execute(
                r#"
                UPDATE downloads SET
                    status = ?2,
                    progress = ?3,
                    downloaded_bytes = COALESCE(?4, downloaded_bytes),
                    total_bytes = COALESCE(?5, total_bytes),
                    speed_bps = COALESCE(?6, speed_bps),
                    eta_seconds = COALESCE(?7, eta_seconds),
                    filename = COALESCE(?8, filename),
                    destination_path = COALESCE(?9, destination_path),
                    temp_path = COALESCE(?10, temp_path),
                    updated_at = ?11
                WHERE id = ?1
                  AND status IN ('preparing', 'downloading', 'processing', 'resuming')
                "#,
                params![
                    id,
                    update.state.as_str(),
                    update.progress.clamp(0.0, 100.0),
                    update.downloaded_bytes.map(|value| value as i64),
                    update.total_bytes.map(|value| value as i64),
                    update.speed_bps,
                    update.eta_seconds,
                    update.filename,
                    update.destination_path,
                    update.temp_path,
                    now_millis(),
                ],
            )
            .map_err(|e| format!("Falha ao gravar progresso: {e}"))?;
        Ok(changed > 0)
    }

    /// Marca que o worker deve parar. `target` é o estado final desejado:
    /// `paused`, `cancelled` ou `queued` (reinício).
    pub fn request_stop(&self, id: &str, target: DownloadState) -> Result<bool, String> {
        let connection = self.lock()?;
        let changed = connection
            .execute(
                r#"
                UPDATE downloads
                SET stop_requested = 1, stop_state = ?2, updated_at = ?3
                WHERE id = ?1
                  AND status IN ('queued', 'preparing', 'downloading', 'processing', 'resuming')
                "#,
                params![id, target.as_str(), now_millis()],
            )
            .map_err(|e| format!("Falha ao solicitar parada: {e}"))?;
        Ok(changed > 0)
    }

    pub fn clear_stop(&self, id: &str) -> Result<(), String> {
        let connection = self.lock()?;
        connection
            .execute(
                "UPDATE downloads SET stop_requested = 0, stop_state = NULL WHERE id = ?1",
                params![id],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn release_worker(&self, id: &str) -> Result<(), String> {
        let connection = self.lock()?;
        connection
            .execute(
                "UPDATE downloads SET worker_pid = NULL, stop_requested = 0, stop_state = NULL \
                 WHERE id = ?1 AND status IN ('completed', 'failed', 'cancelled', 'paused', \
                 'interrupted', 'restart_required')",
                params![id],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Transição explícita com validação da máquina de estados. O `UPDATE` é
    /// condicionado ao estado anterior para não sobrescrever outro processo.
    pub fn transition(
        &self,
        id: &str,
        to: DownloadState,
        allowed_from: &[DownloadState],
        error: Option<&str>,
    ) -> Result<DownloadRow, String> {
        for _ in 0..3 {
            let Some(current) = self.get_row(id)? else {
                return Err("Download não encontrado.".into());
            };
            if current.status == to {
                return Ok(current);
            }
            if !allowed_from.contains(&current.status) {
                return Err(format!(
                    "Transição inválida para {}: estado atual é {}.",
                    to, current.status
                ));
            }
            if !state::can_transition(current.status, to)
                && !(current.status.is_terminal() && to == DownloadState::Queued)
            {
                return Err(format!(
                    "Transição não permitida: {} -> {}.",
                    current.status, to
                ));
            }
            // Estados que não estão em execução liberam o PID na mesma
            // instrução: a UI nunca observa `completed`/`paused` com um
            // worker_pid residual. `stop_requested` é preservado para o
            // monitor confirmar a morte do processo.
            let release_pid = if to.is_running() {
                ""
            } else {
                ", worker_pid = NULL"
            };
            let updated = self
                .lock()?
                .execute(
                    &format!(
                        "UPDATE downloads SET status = ?2, error = ?3, updated_at = ?4, \
                         speed_bps = NULL, eta_seconds = NULL{release_pid} \
                         WHERE id = ?1 AND status = ?5"
                    ),
                    params![
                        id,
                        to.as_str(),
                        error,
                        now_millis(),
                        current.status.as_str()
                    ],
                )
                .map_err(|e| format!("Falha ao mudar estado: {e}"))?;
            if updated > 0 {
                return self
                    .get_row(id)?
                    .ok_or_else(|| "Download desapareceu após atualização.".to_string());
            }
        }
        Err("Não foi possível atualizar o estado (concorrência).".into())
    }

    pub fn apply_update(
        &self,
        id: &str,
        from: Option<DownloadState>,
        update: &RecoveryUpdate,
    ) -> Result<bool, String> {
        let connection = self.lock()?;
        let sql = r#"
            UPDATE downloads SET
                status = COALESCE(?2, status),
                error = CASE WHEN ?3 IS NULL THEN error ELSE ?4 END,
                resume_supported = CASE WHEN ?5 IS NULL THEN resume_supported ELSE ?5 END,
                resume_reason = CASE WHEN ?6 IS NULL THEN resume_reason ELSE ?7 END,
                temp_path = CASE WHEN ?8 IS NULL THEN temp_path ELSE ?9 END,
                destination_path = CASE WHEN ?10 IS NULL THEN destination_path ELSE ?11 END,
                file_path = CASE WHEN ?12 IS NULL THEN file_path ELSE ?13 END,
                file_size = CASE WHEN ?14 IS NULL THEN file_size ELSE ?15 END,
                progress = COALESCE(?16, progress),
                downloaded_bytes = CASE WHEN ?17 IS NULL THEN downloaded_bytes ELSE ?18 END,
                total_bytes = CASE WHEN ?19 IS NULL THEN total_bytes ELSE ?20 END,
                updated_at = ?21
            WHERE id = ?1
        "#;
        use rusqlite::types::Value;
        let opt_text = |value: &Option<Option<String>>| match value {
            Some(Some(text)) => Value::Text(text.clone()),
            _ => Value::Null,
        };
        let mut sql = sql.to_string();
        let mut parameters: Vec<Value> = vec![
            Value::Text(id.to_string()),
            update
                .state
                .map(|value| Value::Text(value.as_str().to_string()))
                .unwrap_or(Value::Null),
            Value::Integer(update.error.is_some() as i64),
            opt_text(&update.error),
            match update.resume_supported {
                Some(true) => Value::Integer(1),
                Some(false) => Value::Integer(0),
                None => Value::Null,
            },
            Value::Integer(update.resume_reason.is_some() as i64),
            opt_text(&update.resume_reason),
            Value::Integer(update.temp_path.is_some() as i64),
            opt_text(&update.temp_path),
            Value::Integer(update.destination_path.is_some() as i64),
            opt_text(&update.destination_path),
            Value::Integer(update.file_path.is_some() as i64),
            opt_text(&update.file_path),
            Value::Integer(update.file_size.is_some() as i64),
            update
                .file_size
                .flatten()
                .map(|value| Value::Integer(value as i64))
                .unwrap_or(Value::Null),
            update.progress.map(Value::Real).unwrap_or(Value::Null),
            Value::Integer(update.downloaded_bytes.is_some() as i64),
            update
                .downloaded_bytes
                .flatten()
                .map(|value| Value::Integer(value as i64))
                .unwrap_or(Value::Null),
            Value::Integer(update.total_bytes.is_some() as i64),
            update
                .total_bytes
                .flatten()
                .map(|value| Value::Integer(value as i64))
                .unwrap_or(Value::Null),
            Value::Integer(now_millis()),
        ];
        if let Some(from) = from {
            sql.push_str(" AND status = ?22");
            parameters.push(from.as_str().to_string().into());
        }
        let changed = connection
            .execute(&sql, rusqlite::params_from_iter(parameters))
            .map_err(|e| format!("Falha ao atualizar download: {e}"))?;
        Ok(changed > 0)
    }

    pub fn set_resume_metadata(
        &self,
        id: &str,
        supported: bool,
        reason: Option<&str>,
        partial_bytes: Option<u64>,
    ) -> Result<(), String> {
        let connection = self.lock()?;
        connection
            .execute(
                r#"
                UPDATE downloads SET
                    resume_supported = ?2,
                    resume_reason = ?3,
                    downloaded_bytes = COALESCE(?4, downloaded_bytes),
                    updated_at = ?5
                WHERE id = ?1
                "#,
                params![
                    id,
                    if supported { 1i64 } else { 0i64 },
                    reason,
                    partial_bytes.map(|value| value as i64),
                    now_millis()
                ],
            )
            .map_err(|e| format!("Falha ao gravar metadados de retomada: {e}"))?;
        Ok(())
    }

    pub fn reset_for_restart(
        &self,
        id: &str,
        download_dir: Option<&str>,
        error: Option<&str>,
    ) -> Result<(), String> {
        let connection = self.lock()?;
        connection
            .execute(
                r#"
                UPDATE downloads SET
                    status = 'queued',
                    download_dir = COALESCE(?2, download_dir),
                    progress = 0,
                    downloaded_bytes = NULL,
                    total_bytes = NULL,
                    speed_bps = NULL,
                    eta_seconds = NULL,
                    filename = NULL,
                    destination_path = NULL,
                    temp_path = NULL,
                    file_path = NULL,
                    file_size = NULL,
                    error = ?3,
                    resume_supported = NULL,
                    resume_reason = NULL,
                    attempt = attempt + 1,
                    stop_requested = 0,
                    stop_state = NULL,
                    worker_pid = NULL,
                    updated_at = ?4
                WHERE id = ?1
                "#,
                params![id, download_dir, error, now_millis()],
            )
            .map_err(|e| format!("Falha ao reiniciar download: {e}"))?;
        Ok(())
    }

    pub fn delete(&self, id: &str) -> Result<bool, String> {
        let connection = self.lock()?;
        let changed = connection
            .execute("DELETE FROM downloads WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }
}

fn add_column_if_missing(connection: &Connection, name: &str, kind: &str) -> Result<(), String> {
    let exists: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('downloads') WHERE name = ?1",
            params![name],
            |row| row.get(0),
        )
        .map_err(|e| format!("Falha ao inspecionar o banco: {e}"))?;
    if exists == 0 {
        connection
            .execute_batch(&format!("ALTER TABLE downloads ADD COLUMN {name} {kind};"))
            .map_err(|e| format!("Falha ao adicionar a coluna {name}: {e}"))?;
    }
    Ok(())
}

fn placeholders(count: usize, offset: usize) -> String {
    (0..count)
        .map(|index| format!("?{}", index + offset + 1))
        .collect::<Vec<_>>()
        .join(", ")
}

fn rows_from_statement<P: rusqlite::Params>(
    connection: &Connection,
    sql: &str,
    parameters: P,
) -> Result<Vec<DownloadRow>, String> {
    let mut statement = connection.prepare(sql).map_err(|e| e.to_string())?;
    let rows = statement
        .query_map(parameters, map_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

fn map_row(row: &Row<'_>) -> rusqlite::Result<DownloadRow> {
    let status_text: String = row.get(17)?;
    Ok(DownloadRow {
        id: row.get(0)?,
        title: row.get(1)?,
        url: row.get(2)?,
        selector: row.get(3)?,
        container: row.get(4)?,
        audio_format: row.get(5)?,
        download_dir: row.get(6)?,
        destination_path: row.get(7)?,
        temp_path: row.get(8)?,
        file_path: row.get(9)?,
        file_size: row.get::<_, Option<i64>>(10)?.map(|value| value as u64),
        progress: row.get(11)?,
        downloaded_bytes: row.get::<_, Option<i64>>(12)?.map(|value| value as u64),
        total_bytes: row.get::<_, Option<i64>>(13)?.map(|value| value as u64),
        speed_bps: row.get(14)?,
        eta_seconds: row.get(15)?,
        filename: row.get(16)?,
        status: state::parse_lenient(&status_text),
        error: row.get(18)?,
        resume_supported: row.get::<_, Option<i64>>(19)?.map(|value| value != 0),
        resume_reason: row.get(20)?,
        worker_pid: row.get::<_, Option<i64>>(22)?.map(|value| value as u32),
        attempt: row.get::<_, i64>(23)?.max(1) as u32,
        stop_requested: row.get::<_, i64>(25)? != 0,
        stop_state: row
            .get::<_, Option<String>>(26)?
            .as_deref()
            .and_then(DownloadState::parse),
        created_at: row.get(27)?,
        updated_at: row.get(28)?,
    })
}

pub fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vd-history-{}-{}-{}",
            name,
            std::process::id(),
            now_millis()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn new_download(id: &str) -> NewDownload {
        NewDownload {
            id: id.into(),
            title: "Vídeo".into(),
            url: "https://example.com/video".into(),
            selector: "best".into(),
            container: Some("mp4".into()),
            audio_format: None,
            download_dir: "/tmp/downloads".into(),
            ytdlp_args: "[]".into(),
            dedupe_key: format!("key-{id}"),
            created_at: now_millis(),
        }
    }

    fn insert(history: &History, id: &str) -> DownloadRow {
        assert!(matches!(
            history.insert_new(&new_download(id)).unwrap(),
            InsertOutcome::Created
        ));
        history.get_row(id).unwrap().unwrap()
    }

    #[test]
    fn creates_and_lists_history() {
        let history = History::in_memory().unwrap();
        let row = insert(&history, "dl-1");
        assert_eq!(row.status, DownloadState::Queued);
        assert_eq!(row.attempt, 1);

        let list = history.list(10, 0).unwrap();
        assert_eq!(list.total, 1);
        assert_eq!(list.items[0].id, "dl-1");

        let statuses = history.list_statuses(10).unwrap();
        assert_eq!(statuses.len(), 1);
        assert_eq!(statuses[0].state, "queued");
    }

    #[test]
    fn deduplicates_live_downloads() {
        let history = History::in_memory().unwrap();
        insert(&history, "dl-1");
        let mut same = new_download("dl-2");
        same.dedupe_key = "key-dl-1".into();
        match history.insert_new(&same).unwrap() {
            InsertOutcome::Existing(row) => assert_eq!(row.id, "dl-1"),
            InsertOutcome::Created => panic!("não deveria duplicar"),
        }
        assert_eq!(history.list(10, 0).unwrap().total, 1);
    }

    #[test]
    fn terminal_download_allows_new_row() {
        let history = History::in_memory().unwrap();
        insert(&history, "dl-1");
        history
            .transition(
                "dl-1",
                DownloadState::Cancelled,
                &[DownloadState::Queued],
                Some("cancelado"),
            )
            .unwrap();
        assert!(matches!(
            history.insert_new(&new_download("dl-2")).unwrap(),
            InsertOutcome::Created
        ));
    }

    #[test]
    fn writes_progress_only_while_running() {
        let history = History::in_memory().unwrap();
        insert(&history, "dl-1");
        history
            .transition(
                "dl-1",
                DownloadState::Preparing,
                &[DownloadState::Queued],
                None,
            )
            .unwrap();
        let changed = history
            .write_progress(
                "dl-1",
                &ProgressWrite {
                    state: DownloadState::Downloading,
                    progress: 42.5,
                    downloaded_bytes: Some(425),
                    total_bytes: Some(1000),
                    speed_bps: Some(1234.5),
                    eta_seconds: Some(9),
                    filename: Some("video.mp4"),
                    destination_path: Some("/tmp/downloads/video.mp4"),
                    temp_path: Some("/tmp/downloads/video.mp4.part"),
                },
            )
            .unwrap();
        assert!(changed);
        let row = history.get_row("dl-1").unwrap().unwrap();
        assert_eq!(row.status, DownloadState::Downloading);
        assert!((row.progress - 42.5).abs() < f64::EPSILON);
        assert_eq!(row.downloaded_bytes, Some(425));
        assert_eq!(
            row.temp_path.as_deref(),
            Some("/tmp/downloads/video.mp4.part")
        );

        history
            .transition(
                "dl-1",
                DownloadState::Cancelled,
                &[DownloadState::Downloading],
                Some("cancelado"),
            )
            .unwrap();
        let changed = history
            .write_progress(
                "dl-1",
                &ProgressWrite {
                    state: DownloadState::Downloading,
                    progress: 90.0,
                    downloaded_bytes: Some(900),
                    total_bytes: Some(1000),
                    speed_bps: None,
                    eta_seconds: None,
                    filename: None,
                    destination_path: None,
                    temp_path: None,
                },
            )
            .unwrap();
        assert!(!changed, "progresso tardio não pode sobrescrever cancelado");
        assert_eq!(history.get_row("dl-1").unwrap().unwrap().progress, 42.5);
    }

    #[test]
    fn preserves_file_path_on_partial_update() {
        let history = History::in_memory().unwrap();
        insert(&history, "dl-1");
        history
            .apply_update(
                "dl-1",
                Some(DownloadState::Queued),
                &RecoveryUpdate {
                    state: Some(DownloadState::Completed),
                    file_path: Some(Some("/tmp/a.mp4".into())),
                    file_size: Some(Some(1000)),
                    ..RecoveryUpdate::default()
                },
            )
            .unwrap();
        let row = history.get_row("dl-1").unwrap().unwrap();
        assert_eq!(row.file_path.as_deref(), Some("/tmp/a.mp4"));
        assert_eq!(row.file_size, Some(1000));
    }

    #[test]
    fn resumes_from_paused_and_interrupted() {
        let history = History::in_memory().unwrap();
        insert(&history, "dl-1");
        history
            .transition(
                "dl-1",
                DownloadState::Paused,
                &[DownloadState::Queued],
                None,
            )
            .unwrap();
        history
            .transition(
                "dl-1",
                DownloadState::Resuming,
                &[DownloadState::Paused],
                None,
            )
            .unwrap();
        assert_eq!(
            history.get_row("dl-1").unwrap().unwrap().status,
            DownloadState::Resuming
        );
        assert!(history
            .transition(
                "dl-1",
                DownloadState::Cancelled,
                &[DownloadState::Paused],
                None
            )
            .is_err());
    }

    #[test]
    fn paginates_results() {
        let history = History::in_memory().unwrap();
        for index in 0..5 {
            let mut download = new_download(&format!("dl-{index}"));
            download.created_at = index as i64;
            history.insert_new(&download).unwrap();
        }
        let page = history.list(2, 2).unwrap();
        assert_eq!(page.total, 5);
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].id, "dl-2");
    }

    #[test]
    fn migrates_v1_database_preserving_rows() {
        let dir = temp_dir("migrate");
        let path = dir.join("history.sqlite3");
        {
            let connection = Connection::open(&path).unwrap();
            connection
                .execute_batch(
                    r#"
                    CREATE TABLE downloads (
                        id           TEXT PRIMARY KEY,
                        title        TEXT NOT NULL,
                        url          TEXT NOT NULL,
                        selector     TEXT NOT NULL,
                        container    TEXT,
                        audio_format TEXT,
                        file_path    TEXT,
                        file_size    INTEGER,
                        status       TEXT NOT NULL,
                        error        TEXT,
                        created_at   INTEGER NOT NULL,
                        updated_at   INTEGER NOT NULL
                    );
                    INSERT INTO downloads
                        (id, title, url, selector, container, audio_format,
                         file_path, file_size, status, error, created_at, updated_at)
                    VALUES
                        ('legacy-1', 'Antigo', 'https://example.com/a', 'best',
                         'mp4', NULL, '/tmp/a.mp4', 1234, 'completed', NULL, 1, 2);
                    "#,
                )
                .unwrap();
        }
        let history = History::open(&path).unwrap();
        let row = history.get_row("legacy-1").unwrap().unwrap();
        assert_eq!(row.title, "Antigo");
        assert_eq!(row.file_path.as_deref(), Some("/tmp/a.mp4"));
        assert_eq!(row.file_size, Some(1234));
        assert_eq!(row.status, DownloadState::Completed);
        assert_eq!(row.attempt, 1);
        assert!(!row.stop_requested);

        // Executar a migração de novo não altera nada (idempotente).
        drop(history);
        let history = History::open(&path).unwrap();
        assert_eq!(history.list(10, 0).unwrap().total, 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stores_resume_metadata() {
        let history = History::in_memory().unwrap();
        insert(&history, "dl-1");
        history
            .set_resume_metadata("dl-1", true, Some("arquivo .part encontrado"), Some(512))
            .unwrap();
        let status = history.get_row("dl-1").unwrap().unwrap().to_status();
        assert_eq!(status.resume_supported, Some(true));
        assert_eq!(status.downloaded_bytes, Some(512));
        assert_eq!(
            status.resume_reason.as_deref(),
            Some("arquivo .part encontrado")
        );
    }
}
