# Changelog

Mudanças relevantes do Vydra. O changelog de releases publicadas também está em [`../CHANGELOG.md`](../CHANGELOG.md).

## [Não lançado] — trabalho sobre 0.2.0

### Adicionado — retomada confiável (P0)

- Estado de download persistido no SQLite com os novos estados `preparing`, `paused`, `interrupted`, `resuming` e `restart_required` (além de `queued`, `downloading`, `processing`, `completed`, `failed`, `cancelled`).
- Workers destacados (`video-downloader-host --worker <id>`) que continuam baixando após o fechamento do Chrome ou do host.
- Lock exclusivo por download em `<config_dir>/locks/<id>.lock`, com PID gravado no lock e no banco, impedindo workers duplicados.
- Recuperação automática e idempotente no startup do host: retoma `.part` quando há suporte a `Range`, reinicia com segurança quando não há parcial e marca `restart_required` quando a retomada não é possível.
- Uso de `yt-dlp --continue --part` e do marcador `before_dl` para descobrir o destino antes da transferência.
- Novos comandos `PAUSE_DOWNLOAD`, `RESUME_DOWNLOAD`, `RESTART_DOWNLOAD` e `REMOVE_DOWNLOAD`.
- Novos campos em `DownloadStatus`: `downloadDir`, `tempPath`, `resumeSupported`, `resumeReason`, `attempt`.
- Eventos `DOWNLOAD_STATE`/`DOWNLOAD_PROGRESS` e remoção sinalizada pela extensão (`VD_DOWNLOAD_REMOVED`); a UI mostra ações reais por estado (retomar, pausar, reiniciar, cancelar, remover, mostrar arquivo).
- Migração idempotente do banco 0.2.0 (novas colunas e índices) preservando registros existentes.
- Teste de fumaça de retomada com yt-dlp falso controlável e Native Messaging real (`native/scripts/smoke-test-resume.py`).

### Adicionado — Windows x64 (P2)

- Módulo `platform.rs` centralizando diretórios, descoberta de executáveis, `PATH` dos filhos, spawn destacado, encerramento de árvore de processos, abertura no Explorer e registro do host.
- Suporte ao protocolo Native Messaging no Windows com manifesto em `%LOCALAPPDATA%\VideoDownloader\manifests` e registro em `HKCU\Software\Google\Chrome\NativeMessagingHosts\com.pedro.videodownloader` (sem administrador).
- Descoberta de yt-dlp/FFmpeg no Windows sem depender do `PATH` do Chrome: pasta do host, `%LOCALAPPDATA%\VideoDownloader\bin`, scoop, pyenv-win, WinGet Links, Chocolatey e `PATH`.
- Instaladores `native/scripts/install-windows.ps1` e `uninstall-windows.ps1`, com `-Status`, `-Binary`, `-NoBuild` e `-KeepBinary`; a desinstalação preserva configuração, banco, locks e downloads.
- CLI do host: `--install-host`, `--uninstall-host`, `--install-status` e `--worker`.
- CI passa a testar `windows-latest`; release publica `vydra-native-windows-x64-vX.Y.Z.zip` com o executável e os scripts.
- Documentação: [windows-installation.md](windows-installation.md) e [windows-troubleshooting.md](windows-troubleshooting.md).

### Alterado

- O gerenciador (`manager.rs`) passou a ser um agendador/monitor baseado no SQLite: fila FIFO, limite `maxConcurrentDownloads`, reaping de processos e emissão de eventos; o yt-dlp não roda mais dentro do host.
- `history.rs` passou a schema v2 com `user_version`, WAL, migração por coluna e transições condicionais ao estado anterior.
- A reconciliação da extensão trata o SQLite como verdade: downloads ativos desconhecidos são removidos do cache local em vez de marcados como falhos; entradas finais antigas são preservadas.
- O cache local é normalizado para os novos campos, mantendo compatibilidade com dados da 0.2.0.
- `paths.rs` delega diretórios/executáveis para `platform.rs`; caminhos Windows com `%VAR%` são expandidos.

### Corrigido

- Fechar/reabrir o Chrome não interrompe mais downloads em andamento.
- Reiniciar o host ou o computador não perde o progresso quando o servidor aceita `Range`.
- Downloads cancelados não são ressuscitados pela recuperação.
- Retomada impossível não é oferecida como se fosse válida: `resumeSupported=false` e motivo legível chegam à UI antes do estado.
- Dois cliques no mesmo download não criam dois workers nem dois registros.

### Testes

- `cargo test`: 105 testes (0 falhas) na última execução local.
- `npm test`: 35 testes (4 arquivos) na última execução local.
- `npm run build` / `npm run typecheck`: limpos.
- `python3 native/scripts/smoke-test-resume.py`: 7 cenários aprovados no macOS.

### Limitações conhecidas

- Suporte Windows implementado e coberto por testes de plataforma; o workflow do CI está configurado para compilar/testar em `windows-latest`, mas ainda **não foi validado manualmente** em uma máquina Windows.
- `smoke-test-resume.py` é ignorado no Windows (usa sinais POSIX).
- Retomada depende do suporte a `Range` do servidor; sem ele o yt-dlp recomeça.
- Não há testes de componente da UI (`@vue/test-utils`).

## [0.2.0] — 2026-12-13

### Adicionado

- Extensão Chrome Manifest V3 com popup, detector de mídia e gerenciador dedicado.
- Análise de URL e opções reais de formato/qualidade via yt-dlp.
- Fila, progresso, cancelamento e reconciliação de downloads.
- Histórico SQLite, configurações locais e diagnóstico de dependências.
- Host Native Messaging persistente em Rust.
- Validação HTTP(S), bloqueio de redes locais e validação de argumentos.
- Documentação pt-BR, testes automatizados e scripts de smoke test.

### Corrigido

- Host reconhece a origem `chrome-extension://<id>/` enviada pelo Chrome ao iniciar Native Messaging.
- Processos filhos priorizam Python 3.11+ em `PATH` reduzido do Chrome.
- Cancelamentos da fila não podem ser revertidos por uma atualização tardia do worker.

[0.2.0]: https://github.com/PedroVinicins/vydra/releases/tag/v0.2.0
