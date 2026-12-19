# 07 — Host nativo

O host é o executável `video-downloader-host`, escrito em Rust (edition 2021) e registrado no Chrome como Native Messaging host com o nome `com.pedro.videodownloader`.

## Inicialização

1. Resolve o diretório de configuração (`VD_CONFIG_DIR` ou o padrão do SO; veja [architecture.md](architecture.md)).
2. Carrega `config.json`; se estiver corrompido, preserva o original e recria os padrões.
3. Abre `history.sqlite3`; se falhar, usa um banco em memória e registra aviso no stderr.
4. Executa `recover_startup()`: reconcilia workers vivos, recupera `.part` quando possível e inicia downloads pendentes.
5. Inicia a thread de escrita de eventos e o monitor periódico.
6. Lê envelopes do stdin em loop e processa cada um em uma thread própria.
7. Encerra ao receber EOF no stdin.

## Módulos

| Módulo | Papel |
| --- | --- |
| `main.rs` | Parse da CLI e ponto de entrada |
| `host.rs` | `Host`, dispatch, loop stdio, writer de eventos, CLI de diagnóstico |
| `protocol.rs` | Envelopes e payloads |
| `framing.rs` | Leitura/escrita dos 4 bytes de tamanho |
| `config.rs` | Configuração JSON, normalização, gravação atômica |
| `platform.rs` | Diretórios por SO, descoberta de binários, spawn/kill, registro do host |
| `paths.rs` | `~`/`%VAR%`, contenção de caminhos, gravação atômica |
| `deps.rs` | Verificação de yt-dlp/FFmpeg |
| `url_policy.rs` | Validação de URL e SSRF |
| `formats.rs` | Parser do `-J`, qualidades, allowlists |
| `ytdlp.rs` | Args de extração/download, progresso, erros amigáveis |
| `process.rs` | Execução de processos com timeout e captura de saída |
| `manager.rs` | Fila, concorrência, recuperação, pause/resume/restart/remove, monitor |
| `history.rs` | SQLite schema v2, migrações e transições |
| `worker.rs` | Processo destacado `--worker`, lock e ciclo do yt-dlp |
| `state.rs` | Máquina de estados |

## Concorrência

- Uma thread por requisição recebida. O loop principal nunca bloqueia em operações longas.
- O `Manager` mantém em memória apenas os `Child` que ele mesmo iniciou, um conjunto de spawns em andamento e o último snapshot emitido. O estado durável fica no SQLite.
- O agendador (`pump`) respeita `maxConcurrentDownloads` (1 a 6) e só inicia linhas `queued`/`resuming` sem worker vivo.
- O monitor roda a cada ~700 ms: reaping de filhos, detecção de workers órfãos, auto-retomada, agendamento, emissão de eventos e limpeza de paradas concluídas.
- Um canal `mpsc` envia eventos para uma thread escritora que serializa o acesso ao stdout com `Mutex`.
- Respostas e eventos compartilham o mesmo writer, portanto nunca se intercalam no nível de bytes.

## Cancelamento

`CANCEL_DOWNLOAD` (e `PAUSE_DOWNLOAD`):

1. grava `cancelled`/`paused` e `stop_requested` no SQLite **antes** de encerrar o processo;
2. encerra a árvore do worker (`SIGTERM` no grupo no Unix; `taskkill /T /F` no Windows);
3. mantém `stop_requested` até o monitor confirmar que o PID morreu; só então limpa PID/flag;
4. o worker também observa a flag e encerra o yt-dlp.

Estados terminais são protegidos: um evento tardio de progresso não reabre um download cancelado. Isso é coberto por testes automatizados e pelo teste de fumaça.

## Timeouts

| Operação | Timeout |
| --- | --- |
| Extração (`yt-dlp -J`) | 120 s |
| Verificação de binário | 10 s |
| Download | Sem timeout total; controlado pelo usuário via pausa/cancelamento |

Downloads podem ser longos; não há limite rígido de duração, mas o processo pode ser encerrado a qualquer momento pelo cancelamento ou pelo fim do host.

## CLI

```bash
video-downloader-host --version
video-downloader-host --check
video-downloader-host --extract https://example.com/video
video-downloader-host --print-manifest <ID_DA_EXTENSAO>
video-downloader-host --install-host <ID_DA_EXTENSAO>
video-downloader-host --uninstall-host
video-downloader-host --install-status
video-downloader-host --worker <ID_DOWNLOAD>
video-downloader-host --help
```

- `--check`: imprime o relatório de dependências em JSON.
- `--extract`: valida e executa a extração, imprimindo o JSON de `ExtractedInfo`.
- `--print-manifest`: gera o JSON do manifesto Native Messaging para o ID informado.
- `--install-host`: grava o manifesto no local da plataforma e, no Windows, cria a chave HKCU do Chrome.
- `--uninstall-host`: remove manifesto/registro, preservando configuração, banco e downloads.
- `--install-status`: diagnóstico em JSON (SO, manifesto, chave, binários).
- `--worker`: uso interno; executa um download específico em processo destacado.

A CLI é útil para diagnosticar sem abrir o Chrome.

### Argumento de origem do Chrome

Ao abrir uma porta Native Messaging, o Chrome inicia o host passando a origem
da extensão como primeiro argumento:

```text
video-downloader-host chrome-extension://<ID_DA_EXTENSAO>/
```

Esse argumento **não** é uma opção da CLI: o host o reconhece e entra no modo
Native Messaging normalmente. Qualquer outro argumento desconhecido continua
exibindo o uso e encerrando com código 2. Há testes unitários cobrindo esse
reconhecimento, e os testes de fumaça iniciam o host com a origem para evitar
regressões.

## Variáveis de ambiente

| Variável | Efeito |
| --- | --- |
| `VD_CONFIG_DIR` | Sobrescreve o diretório de configuração/estado (usado em testes e diagnóstico) |
| `SSL_CERT_FILE` | Se ausente e `/etc/ssl/cert.pem` existir, o host define essa variável **apenas para o yt-dlp** |

O host não altera o ambiente global nem desativa verificação TLS.

## Logs

- Tudo vai para **stderr**: inicialização, avisos, erros do yt-dlp e decisões relevantes.
- Nada é escrito no stdout além dos envelopes do protocolo.
- O Chrome descarta o stderr do host; para vê-lo, execute o binário manualmente no terminal.

## Processo efêmero, downloads persistentes

O host existe enquanto a porta Native Messaging estiver aberta. Se o Chrome suspender o service worker:

- a porta fecha e o host recebe EOF e finaliza;
- os **workers** de download continuam, pois são processos destacados;
- ao reconectar, a extensão chama `GET_DOWNLOAD_STATUS` e reconstrói o estado a partir do SQLite.

Os workers terminam sozinhos ao concluir, falhar, pausar ou cancelar. Não há daemon permanente; veja [download-resume.md](download-resume.md).
