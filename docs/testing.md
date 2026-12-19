# Testes

Este documento descreve as suítes automatizadas e os testes de integração reais do Vydra, o que cada uma cobre e o que ainda depende de validação manual.

## Resumo

| Suíte | Comando | Cobertura |
| --- | --- | --- |
| Rust unitários/integração | `cd native && cargo test` | Estados, SQLite/migrações, fila, recuperação, pause/resume/restart, protocolo, framing, config, paths, yt-dlp (parsing/Range), plataforma. |
| Frontend | `cd extension && npm test` | Detecção de mídia, formatação, protocolo/helpers, URLs. |
| Typecheck/build | `cd extension && npm run build` | `vue-tsc --noEmit` + bundle. |
| Teste de fumaça de retomada | `python3 native/scripts/smoke-test-resume.py` | Cenários P0 de ponta a ponta com host real e yt-dlp falso controlável. |
| Teste de fumaça de download real | `python3 native/scripts/smoke-test.py` | Fluxo real com yt-dlp/FFmpeg (requer rede e binários). |
| Teste de cancelamento | `python3 native/scripts/smoke-test-cancel.py` | Cancelamento e limpeza. |

Resultados da última execução local (macOS): **105 testes Rust**, **35 testes de frontend**, **7 cenários de fumaça de retomada**. Execute novamente antes de publicar; os números podem mudar com novos testes.

## Testes Rust

```bash
cd native
cargo test
cargo fmt --check
```

Áreas cobertas:

- **state**: todos os estados, transições automáticas, estados finais, retomada e reinício por ação do usuário.
- **history**: criação, deduplicação, migração de banco 0.2.0 sem perder registros, transições condicionais, progresso, metadados de retomada, `reset_for_restart`, `stop_requested`.
- **manager**: deduplicação de linhas idênticas, cancelamento permanente de `queued`, pausa sem parcial ainda retomável (recomeça do zero), retomada com parcial, reinício remove temporários, remoção apenas de inativos, recuperação de `interrupted` com parcial, `queued` sem parcial e conclusão quando o arquivo final já existe.
- **worker/processos**: lock exclusivo, PID no lock, parada antes de matar, detecção de parcial e integridade do arquivo final são cobertos pelo teste de fumaça real, não por `cargo test`.
- **ytdlp**: argumentos seguros (`--continue --part`, sem shell), parsing de progresso/destino/arquivo final, detecção de `Unable to resume`/HTTP 416.
- **platform/paths**: diretórios por SO, `VD_CONFIG_DIR`, expansão de `~`/`%VAR%`, descoberta de executáveis, contenção de caminhos, manifesto, chave HKCU.
- **protocol/framing/config/url_policy**: envelopes, camelCase, códigos de erro, limites de mensagem, normalização de configuração, bloqueio de URLs privadas.

Testes dependentes de Unix (por exemplo `/bin/sh` e `setsid`) são marcados com `#[cfg(all(test, unix))]` e não rodam no Windows. A lógica Windows é exercitada por testes de plataforma e revisão; o workflow do CI está configurado para compilar/testar em `windows-latest`, mas essa execução não foi verificada neste trabalho.

## Testes de frontend

```bash
cd extension
npm test
```

Arquivos:

- `src/content/detect.test.ts`;
- `src/shared/format.test.ts`;
- `src/shared/protocol.test.ts`;
- `src/shared/url.test.ts`.

Cobrem detecção de mídia, rótulos/cores de estado, helpers de estado (`isRunningState`, `needsAttention`, `canResumeState`, `canRestartState`), normalização do cache e validação de URL.

Não há testes de componente DOM (`@vue/test-utils`) nesta versão; a UI é validada por typecheck/build e pelo teste de fumaça do host.

## Teste de fumaça de retomada (P0)

```bash
python3 native/scripts/smoke-test-resume.py
# opções:
#   --binary caminho/para/video-downloader-host
#   --no-build
#   VD_KEEP_SMOKE=1  # preserva o diretório temporário para inspeção
```

O script:

1. compila o host em debug (salvo `--no-build`);
2. cria um `yt-dlp` falso em Python que grava bytes determinísticos em `.part` e imprime os mesmos marcadores (`@@PROGRESS@@`, `@@DEST@@`, `@@FILE@@`);
3. conversa com o host usando o **enquadramento real** do Native Messaging (4 bytes + JSON);
4. manipula o banco/processos para simular quedas.

Cenários:

| # | Cenário | Validação |
| --- | --- | --- |
| 1 | Fechar o Chrome no meio e reabrir | Mesmo ID continua, progresso preservado e conclusão. |
| 2 | Pausar e retomar | `.part` preservado; retomada conclui. |
| 3 | Cancelar e reiniciar o host | `cancelled` permanece cancelado (não é recuperado). |
| 4 | Reboot (host e worker mortos) | `.part` recuperado e download concluído. |
| 5 | Servidor sem `Range` | Reinício do zero; arquivo final íntegro (comparação byte a byte). |
| 6 | Servidor recusa `Range` | `restart_required`, `resumeSupported=false`, `RESUME_DOWNLOAD` recusado, `RESTART_DOWNLOAD` aceito com `attempt=2`. |
| 7 | Dois cliques no mesmo download | Mesmo ID, um único worker, um único registro no SQLite. |

O teste é **ignorado no Windows** (`sys.platform == "win32"`), porque usa sinais POSIX para simular mortes. A retomada Windows é coberta por testes de plataforma; o workflow do CI está configurado para compilar/testar em `windows-latest`, mas falta validação manual em máquina Windows.

## Testes de fumaça legados

- `smoke-test.py`: download real com yt-dlp/FFmpeg. Requer rede, yt-dlp e FFmpeg instalados.
- `smoke-test-cancel.py`: cancelamento e ausência de processos órfãos.

No macOS deste projeto, `ffmpeg` pode não estar instalado e `yt-dlp` pode exigir `PATH=/usr/local/bin:$PATH` (Python 3.14). O teste de retomada não depende de nenhum dos dois.

## Testes manuais recomendados

Antes de um release:

1. instalar/atualizar o host e recarregar a extensão;
2. baixar um vídeo real com faixas separadas (confirma FFmpeg);
3. pausar, retomar, reiniciar e remover pela UI;
4. fechar o Chrome no meio e confirmar que o download continua;
5. reiniciar o computador e confirmar retomada/`restart_required`;
6. testar uma URL que não suporta `Range` (o `.part` recomeça);
7. no Windows, repetir os passos com o instalador PowerShell e conferir `--install-status`.
