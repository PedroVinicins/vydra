# Arquitetura

Este documento descreve a arquitetura **atual** do Vydra: extensão Chrome em Vue 3, host Native Messaging em Rust e workers de download destacados que sobrevivem ao fechamento do navegador. Para detalhes históricos por módulo, veja também [02 — Arquitetura](02-arquitetura.md) e [07 — Host nativo](07-host-nativo.md).

## Visão geral

```text
┌──────────────────────────── Google Chrome ────────────────────────────┐
│                                                                       │
│  Popup (index.html)                 Gerenciador (manager.html)        │
│  Vue 3 + Tailwind                   Vue 3 + Tailwind                  │
│        │                                     │                        │
│        └────────── chrome.runtime ───────────┘                        │
│                          │                                            │
│            Service worker (background.js)                             │
│            - porta Native Messaging persistente                       │
│            - cache de downloads em chrome.storage.local                │
│            - reconciliação com o host após reconexão                  │
│                          │  4 bytes little-endian + JSON               │
└──────────────────────────┼────────────────────────────────────────────┘
                           │ stdio
┌──────────────────────────▼────────────────────────────────────────────┐
│ Host Rust: video-downloader-host                                      │
│                                                                       │
│  host.rs      dispatch, loop stdio, escrita de eventos                │
│  manager.rs   fila, limite de concorrência, recuperação, monitor       │
│  history.rs   SQLite (fonte de verdade), migrações e transições        │
│  worker.rs    processo `--worker <id>`, lock, ciclo do yt-dlp          │
│  ytdlp.rs     argumentos, parsing de progresso e detecção de Range     │
│  platform.rs  diretórios, executáveis, spawn/kill, registro do host    │
│                          │                                            │
│              spawn de processo destacado (setsid / DETACHED_PROCESS)   │
│                          ▼                                            │
│  video-downloader-host --worker <id>  ──►  yt-dlp + FFmpeg             │
│  (um processo por download, sobrevive ao Chrome e ao host)             │
│                          │                                            │
│                          ▼                                            │
│  SQLite WAL: history.sqlite3  +  locks/<id>.lock                      │
└───────────────────────────────────────────────────────────────────────┘
```

## Componentes

### Extensão

| Área | Arquivos | Responsabilidade |
| --- | --- | --- |
| Contrato | `extension/src/shared/protocol.ts` | Comandos, estados, erros e helpers (`isRunningState`, `needsAttention`, `canResumeState`, `canRestartState`). Espelha o host. |
| Serviço | `extension/src/background/service-worker.ts` | Mantém a porta nativa, envia comandos, recebe eventos, reconcilia o cache e trata remoções. |
| Cache | `extension/src/background/storage.ts` | Normaliza o cache local, migrando entradas antigas para os novos campos. |
| Estado reativo | `extension/src/composables/useRuntime.ts` | Expõe `downloads`, `runningDownloads`, `attentionDownloads` e eventos de remoção. |
| UI | `extension/src/popup`, `manager`, `components` | Popup de captura e gerenciador com partições de execução, atenção e finalizados. |

### Host

O host é iniciado pelo Chrome com a origem da extensão como argumento. Ele:

1. resolve o diretório de configuração/estado;
2. carrega `config.json` (recriando padrões se corrompido);
3. abre `history.sqlite3` e aplica migrações idempotentes;
4. executa `recover_startup()` antes de aceitar comandos;
5. inicia o monitor periódico (700 ms);
6. lê requisições do stdin em threads e responde no stdout.

O host **não executa o yt-dlp**. Ele apenas agenda e observa workers.

### Workers

Cada download é executado por `video-downloader-host --worker <id>`:

- é destacado do host (`setsid` no Unix, `DETACHED_PROCESS`/`CREATE_BREAKAWAY_FROM_JOB` no Windows);
- adquire um lock exclusivo por download em `<config_dir>/locks/<id>.lock`;
- grava progresso, PID e estado direto no SQLite;
- executa `yt-dlp --continue --part` e, quando configurado, FFmpeg;
- observa a flag `stop_requested` do banco para encerrar o yt-dlp.

Assim, fechar o Chrome, fechar o host ou reiniciar o computador não perde o progresso persistido.

## Fonte de verdade e concorrência

- A linha em `downloads` é a **única** fonte de verdade. A UI não mantém estado autoritativo.
- O SQLite usa WAL e `busy_timeout` para permitir leitura/escrita de host e workers ao mesmo tempo.
- Um lock de arquivo por download impede dois workers para o mesmo ID mesmo com vários hosts/perfis.
- O PID do worker é gravado no banco e também no lock; se o banco estiver defasado, o host recupera o PID efetivo do lock.
- O gerenciador é o único agendador: estados pendentes (`queued`, `resuming`) sem worker vivo são iniciados respeitando `maxConcurrentDownloads`.

## Fluxo de um download

```text
START_DOWNLOAD
  → valida URL/seletor/contêiner/áudio
  → deduplica por URL + configuração (estados vivos)
  → INSERT status=queued
  → resposta imediata com DownloadStatus
  → pump() inicia worker se houver vaga
      → worker: preparing
      → yt-dlp: downloading (progresso no SQLite)
      → processing (merge/remux)
      → completed | failed
  → monitor emite DOWNLOAD_STATE para a extensão
```

A extensão também consulta `GET_DOWNLOAD_STATUS` ao conectar. O host devolve todos os downloads vivos e os finalizados recentes; entradas finais antigas que só existem no cache local são preservadas.

## Protocolo

O contrato completo está em [06 — Protocolo](06-protocolo.md). Comandos atuais:

`PING`, `GET_VERSION`, `CHECK_DEPENDENCIES`, `GET_CONFIG`, `SET_CONFIG`, `EXTRACT_INFO`, `START_DOWNLOAD`, `CANCEL_DOWNLOAD`, `PAUSE_DOWNLOAD`, `RESUME_DOWNLOAD`, `RESTART_DOWNLOAD`, `REMOVE_DOWNLOAD`, `GET_DOWNLOAD_STATUS`, `GET_HISTORY`, `DELETE_HISTORY`, `OPEN_LOCATION`.

Eventos do host: `DOWNLOAD_STATE` (mudança de estado/criação) e `DOWNLOAD_PROGRESS` (progresso sem mudança de estado). A extensão emite internamente `VD_DOWNLOAD_REMOVED` após remoções/reconciliação.

## Persistência

`history.sqlite3` guarda configuração do download, progresso, caminho final, caminho temporário, suporte a retomada, tentativa, PID, deduplicação e flags de parada. O esquema e as migrações estão em [11 — Histórico](11-historico.md) e [download-resume.md](download-resume.md).

## Diretórios por plataforma

| Plataforma | Configuração/estado | Download padrão |
| --- | --- | --- |
| macOS | `~/Library/Application Support/VideoDownloader` | `~/Downloads/VideoDownloader` |
| Windows | `%LOCALAPPDATA%\VideoDownloader` (fallback `%APPDATA%`) | `%USERPROFILE%\Downloads\VideoDownloader` |
| Linux | `$XDG_CONFIG_HOME/video-downloader` ou `~/.config/video-downloader` | `~/Downloads/VideoDownloader` |

`VD_CONFIG_DIR` sobrescreve o diretório de configuração em qualquer plataforma.

## Segurança

- Apenas a extensão registrada abre a porta nativa (manifesto com ID exato).
- URLs passam por validação de sintaxe, DNS e bloqueio de destinos privados/loopback/metadata.
- Nenhum comando é executado por shell; argumentos são passados separadamente.
- O host não expõe porta de rede e não requer privilégios administrativos.
- Detalhes em [13 — Segurança](13-seguranca.md).
