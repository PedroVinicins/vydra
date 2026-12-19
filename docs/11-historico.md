# 11 — Histórico e banco SQLite

O banco fica em `history.sqlite3` dentro do diretório de configuração:

| Plataforma | Caminho |
| --- | --- |
| macOS | `~/Library/Application Support/VideoDownloader/history.sqlite3` |
| Windows | `%LOCALAPPDATA%\VideoDownloader\history.sqlite3` |
| Linux | `$XDG_CONFIG_HOME/video-downloader/history.sqlite3` ou `~/.config/video-downloader/history.sqlite3` |

`VD_CONFIG_DIR` sobrescreve o diretório em testes/diagnóstico.

## Por que SQLite

- o banco é a **fonte de verdade** do estado de retomada, compartilhado entre host e workers;
- consultas paginadas sem carregar tudo em memória;
- integridade transacional e transições condicionais ao estado anterior;
- WAL permite leitura/escrita concorrente de host + workers;
- `rusqlite` com recurso `bundled` embute o SQLite no binário, sem dependência do sistema.

Ver [ADR 0002](adr/0002-sqlite-para-historico.md).

## Esquema atual (schema v2)

```sql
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

CREATE INDEX IF NOT EXISTS idx_downloads_created ON downloads(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_downloads_status  ON downloads(status);
CREATE INDEX IF NOT EXISTS idx_downloads_dedupe  ON downloads(dedupe_key, status);
```

Datas são milissegundos desde a época Unix. `resume_supported` é `NULL` (não avaliado), `0` (não retomável) ou `1` (retomável).

## Migração sem perda de dados

Bancos criados pela 0.2.0 têm apenas as colunas antigas. Na abertura, `History::open`:

1. ativa WAL e `foreign_keys`;
2. executa `CREATE TABLE IF NOT EXISTS` (não altera tabelas existentes);
3. para cada coluna nova, consulta `pragma_table_info('downloads')` e executa `ALTER TABLE ... ADD COLUMN` **somente se faltar**;
4. cria os índices;
5. grava `PRAGMA user_version = 2`.

O processo é idempotente e preserva todas as linhas. Um banco já migrado não sofre alterações.

## Operações principais

| Operação | Uso |
| --- | --- |
| `insert_new` | Cria a linha `queued` em transação `IMMEDIATE`; reutiliza linha viva com a mesma `dedupe_key`. |
| `get_row` | Lê a linha completa (usada pelo manager/worker). |
| `list` | `GET_HISTORY` paginado (`items` + `total`). |
| `list_statuses` | `GET_DOWNLOAD_STATUS`: todos os vivos + finalizados recentes, sem duplicar. |
| `list_pending` | Linhas `queued`/`resuming` sem worker, em FIFO. |
| `count_running` | Contagem para o limite de concorrência. |
| `mark_worker_started` | Reserva a linha para um worker recém-iniciado (aceita a janela `resuming`/`preparing` com o mesmo PID). |
| `set_worker_pid` / `clear_worker_pid` / `clear_worker_pid_only` | Sincronização do PID; a variante `only` preserva `stop_requested`. |
| `write_progress` | Progresso, bytes, velocidade, ETA, `.part`, arquivo e mensagem de processamento. |
| `request_stop` / `clear_stop` | Pausa/cancelamento persistido antes de matar o processo. |
| `release_worker` | Limpa PID/flag ao terminar ou recuperar. |
| `transition` | Transição validada por `state::can_transition` e condicionada ao estado anterior. |
| `apply_update` | Atualização parcial (preserva campos não enviados). |
| `set_resume_metadata` | Grava `resume_supported`, `resume_reason` e bytes parciais. |
| `reset_for_restart` | Incrementa `attempt`, limpa estado/PID/erro e temporários conhecidos. |
| `delete` | `DELETE_HISTORY`/`REMOVE_DOWNLOAD`; não apaga arquivo final. |
| `list_stop_requested` | Monitor confirma que o worker morreu antes de limpar a flag. |

## Semântica de exclusão

`DELETE_HISTORY`/`REMOVE_DOWNLOAD` removem **somente a linha do banco** (e, opcionalmente, temporários conhecidos). O arquivo final no disco permanece. A UI exige confirmação e explica essa semântica. Não existe operação de “apagar arquivo final” no protocolo.

## Recuperação

A recuperação **não** marca tudo como `failed`. No startup:

1. o host lê os estados vivos;
2. verifica PID do banco e PID do lock;
3. para workers mortos, aplica [download-states.md](download-states.md);
4. `interrupted` com `resumeSupported=true` vira `resuming` automaticamente;
5. `paused`/`cancelled` permanecem como estão.

A extensão reconcilia o cache local com `GET_DOWNLOAD_STATUS`: entradas ativas desconhecidas são removidas do cache; entradas finais antigas são preservadas.

## Falha do SQLite

Se o banco não puder ser aberto (permissão, corrupção etc.):

1. o host registra aviso no stderr;
2. usa um banco **em memória** para a sessão;
3. downloads funcionam, mas retomada após reinício não é garantida.

O diagnóstico aparece no terminal do host (`--check` mostra o caminho).

## Privacidade

O banco contém títulos, URLs, caminhos e metadados. Fica apenas na máquina do usuário e não é sincronizado. Para apagar todo o histórico, feche o Chrome e remova `history.sqlite3` (e os arquivos `-wal`/`-shm`). Os arquivos baixados não são afetados.

## Limitações

- Sem busca textual no SQLite; o filtro do gerenciador é em memória sobre os registros carregados.
- Sem retenção automática; linhas são pequenas, mas o banco cresce com o uso.
- Sem operação de “limpar todo o histórico” na UI.
- `GET_HISTORY` pagina, mas `GET_DOWNLOAD_STATUS` devolve vivos + até 200 finalizados recentes.
