//! Persistência local do histórico de downloads em SQLite.
//!
//! O host é o único proprietário do banco. A extensão apenas consulta via
//! protocolo; remover um registro nunca apaga o arquivo físico.

use crate::protocol::{DownloadStatus, HistoryItem, HistoryListPayload};
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::Path;
use std::sync::Mutex;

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
            .busy_timeout(std::time::Duration::from_secs(2))
            .map_err(|e| e.to_string())?;
        let _ = connection.pragma_update(None, "journal_mode", "WAL");
        connection
            .execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS downloads (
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
                CREATE INDEX IF NOT EXISTS idx_downloads_created
                    ON downloads(created_at DESC);
                CREATE INDEX IF NOT EXISTS idx_downloads_status
                    ON downloads(status);
                "#,
            )
            .map_err(|e| format!("Não foi possível migrar o banco: {e}"))?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    pub fn upsert(&self, status: &DownloadStatus) -> Result<(), String> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| "Banco indisponível".to_string())?;
        let selector = if status.selector.is_empty() {
            "best"
        } else {
            &status.selector
        };
        connection
            .execute(
                r#"
                INSERT INTO downloads
                    (id, title, url, selector, container, audio_format, file_path,
                     file_size, status, error, created_at, updated_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                ON CONFLICT(id) DO UPDATE SET
                    title = excluded.title,
                    selector = excluded.selector,
                    container = excluded.container,
                    audio_format = excluded.audio_format,
                    file_path = COALESCE(excluded.file_path, downloads.file_path),
                    file_size = COALESCE(excluded.file_size, downloads.file_size),
                    status = excluded.status,
                    error = excluded.error,
                    updated_at = excluded.updated_at
                "#,
                params![
                    status.id,
                    status.title,
                    status.url,
                    selector,
                    status.container,
                    status.audio_format,
                    status.file_path,
                    status.file_size.map(|v| v as i64),
                    status.state,
                    status.error,
                    status.created_at,
                    status.updated_at,
                ],
            )
            .map_err(|e| format!("Falha ao gravar histórico: {e}"))?;
        Ok(())
    }

    pub fn list(&self, limit: u32, offset: u32) -> Result<HistoryListPayload, String> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| "Banco indisponível".to_string())?;
        let total: i64 = connection
            .query_row("SELECT COUNT(*) FROM downloads", [], |row| row.get(0))
            .map_err(|e| e.to_string())?;

        let mut statement = connection
            .prepare(
                r#"
                SELECT id, title, url, selector, container, audio_format, file_path,
                       file_size, status, error, created_at, updated_at
                FROM downloads
                ORDER BY created_at DESC
                LIMIT ?1 OFFSET ?2
                "#,
            )
            .map_err(|e| e.to_string())?;

        let items = statement
            .query_map(params![limit as i64, offset as i64], map_history_row)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        Ok(HistoryListPayload {
            items,
            total: total as u64,
        })
    }

    pub fn get(&self, id: &str) -> Result<Option<HistoryItem>, String> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| "Banco indisponível".to_string())?;
        connection
            .query_row(
                r#"
                SELECT id, title, url, selector, container, audio_format, file_path,
                       file_size, status, error, created_at, updated_at
                FROM downloads WHERE id = ?1
                "#,
                params![id],
                map_history_row,
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn delete(&self, id: &str) -> Result<bool, String> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| "Banco indisponível".to_string())?;
        let changed = connection
            .execute("DELETE FROM downloads WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    /// Marca downloads que ficaram ativos após um encerramento inesperado
    /// como falhos, evitando estados fantasmas na interface.
    pub fn mark_stale_as_failed(&self, message: &str) -> Result<usize, String> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| "Banco indisponível".to_string())?;
        let now = now_millis();
        let changed = connection
            .execute(
                r#"
                UPDATE downloads
                SET status = 'failed', error = ?1, updated_at = ?2
                WHERE status IN ('queued', 'preparing', 'downloading', 'processing')
                "#,
                params![message, now],
            )
            .map_err(|e| e.to_string())?;
        Ok(changed)
    }
}

fn map_history_row(row: &Row<'_>) -> rusqlite::Result<HistoryItem> {
    Ok(HistoryItem {
        id: row.get(0)?,
        title: row.get(1)?,
        url: row.get(2)?,
        selector: row.get(3)?,
        container: row.get(4)?,
        audio_format: row.get(5)?,
        file_path: row.get(6)?,
        file_size: row.get::<_, Option<i64>>(7)?.map(|v| v as u64),
        status: row.get(8)?,
        error: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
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

    fn sample(id: &str, state: &str) -> DownloadStatus {
        DownloadStatus {
            id: id.into(),
            url: "https://example.com/video".into(),
            title: "Vídeo".into(),
            state: state.into(),
            progress: 0.0,
            downloaded_bytes: None,
            total_bytes: None,
            speed_bytes_per_second: None,
            eta_seconds: None,
            filename: None,
            file_path: None,
            file_size: None,
            selector: "best".into(),
            container: Some("mp4".into()),
            audio_format: None,
            error: None,
            created_at: now_millis(),
            updated_at: now_millis(),
        }
    }

    #[test]
    fn saves_and_lists_history() {
        let history = History::in_memory().unwrap();
        let mut status = sample("dl-1", "completed");
        status.file_path = Some("/tmp/video.mp4".into());
        status.file_size = Some(1000);
        history.upsert(&status).unwrap();

        let list = history.list(10, 0).unwrap();
        assert_eq!(list.total, 1);
        assert_eq!(list.items[0].id, "dl-1");
        assert_eq!(list.items[0].file_path.as_deref(), Some("/tmp/video.mp4"));
        assert_eq!(list.items[0].file_size, Some(1000));
    }

    #[test]
    fn upsert_updates_existing_record() {
        let history = History::in_memory().unwrap();
        history.upsert(&sample("dl-1", "downloading")).unwrap();
        history.upsert(&sample("dl-1", "completed")).unwrap();
        let list = history.list(10, 0).unwrap();
        assert_eq!(list.total, 1);
        assert_eq!(list.items[0].status, "completed");
    }

    #[test]
    fn keeps_existing_file_path_on_partial_update() {
        let history = History::in_memory().unwrap();
        let mut status = sample("dl-1", "completed");
        status.file_path = Some("/tmp/a.mp4".into());
        history.upsert(&status).unwrap();
        let mut update = sample("dl-1", "completed");
        update.file_path = None;
        history.upsert(&update).unwrap();
        assert_eq!(
            history.get("dl-1").unwrap().unwrap().file_path.as_deref(),
            Some("/tmp/a.mp4")
        );
    }

    #[test]
    fn delete_removes_only_record() {
        let history = History::in_memory().unwrap();
        history.upsert(&sample("dl-1", "completed")).unwrap();
        assert!(history.delete("dl-1").unwrap());
        assert!(!history.delete("dl-1").unwrap());
        assert_eq!(history.list(10, 0).unwrap().total, 0);
    }

    #[test]
    fn marks_stale_downloads_as_failed() {
        let history = History::in_memory().unwrap();
        history.upsert(&sample("dl-1", "downloading")).unwrap();
        history.upsert(&sample("dl-2", "completed")).unwrap();
        let changed = history.mark_stale_as_failed("Interrompido").unwrap();
        assert_eq!(changed, 1);
        assert_eq!(history.get("dl-1").unwrap().unwrap().status, "failed");
        assert_eq!(history.get("dl-2").unwrap().unwrap().status, "completed");
    }

    #[test]
    fn paginates_results() {
        let history = History::in_memory().unwrap();
        for index in 0..5 {
            let mut status = sample(&format!("dl-{index}"), "completed");
            status.created_at = index;
            history.upsert(&status).unwrap();
        }
        let page = history.list(2, 2).unwrap();
        assert_eq!(page.total, 5);
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].id, "dl-2");
    }
}
