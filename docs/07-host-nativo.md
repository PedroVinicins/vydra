# 07 — Host nativo

O host é o executável `video-downloader-host`, escrito em Rust (edition 2021) e registrado no Chrome como Native Messaging host com o nome `com.pedro.videodownloader`.

## Inicialização

1. Resolve o diretório de configuração (`VD_CONFIG_DIR` ou `~/Library/Application Support/VideoDownloader` no macOS).
2. Carrega `config.json`; se estiver corrompido, preserva o original e recria os padrões.
3. Abre `history.sqlite3`; se falhar, usa um banco em memória e registra aviso no stderr.
4. Marca downloads ativos remanescentes como interrompidos.
5. Inicia uma thread de escrita de eventos.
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
| `paths.rs` | Diretórios, `~`, resolução de binários |
| `deps.rs` | Verificação de yt-dlp/FFmpeg |
| `url_policy.rs` | Validação de URL e SSRF |
| `formats.rs` | Parser do `-J`, qualidades, allowlists |
| `ytdlp.rs` | Args de extração/download, progresso, erros amigáveis |
| `process.rs` | Execução de processos com timeout e captura de saída |
| `manager.rs` | Fila, concorrência, cancelamento, progresso |
| `history.rs` | SQLite |

## Concorrência

- Uma thread por requisição recebida. O loop principal nunca bloqueia em operações longas.
- O `Manager` guarda tarefas em `Mutex<HashMap<...>>`; cada tarefa tem `status`, flag de cancelamento e processo filho.
- Vaga de download controlada por `Mutex<usize>` + `Condvar`, com limite de 1 a 6.
- Um canal `mpsc` envia eventos para uma thread escritora que serializa o acesso ao stdout com `Mutex`.
- Respostas e eventos compartilham o mesmo writer, portanto nunca se intercalam no nível de bytes.

## Cancelamento

`CANCEL_DOWNLOAD`:

1. marca a tarefa como cancelada;
2. se houver processo filho, chama `kill()`;
3. define estado `cancelled` com a mensagem “Cancelado pelo usuário.”;
4. emite `DOWNLOAD_STATE`;
5. o worker verifica a flag antes de iniciar, depois de criar o processo e a cada linha de stdout.

Estados terminais são protegidos: um evento tardio de progresso não reabre um download cancelado. Isso foi coberto por teste automatizado após um bug real de corrida na fila.

## Timeouts

| Operação | Timeout |
| --- | --- |
| Extração (`yt-dlp -J`) | 120 s |
| Verificação de binário | 10 s |
| Download | Sem timeout total; controlado pelo usuário via cancelamento |

Downloads podem ser longos; não há limite rígido de duração, mas o processo pode ser encerrado a qualquer momento pelo cancelamento ou pelo fim do host.

## CLI

```bash
video-downloader-host --version
video-downloader-host --check
video-downloader-host --extract https://example.com/video
video-downloader-host --print-manifest <ID_DA_EXTENSAO>
video-downloader-host --help
```

- `--check`: imprime o relatório de dependências em JSON.
- `--extract`: valida e executa a extração, imprimindo o JSON de `ExtractedInfo`.
- `--print-manifest`: gera o JSON do manifesto Native Messaging para o ID informado.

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

## Limitação: processo efêmero

O host existe enquanto a porta Native Messaging estiver aberta. Se o Chrome suspender o service worker:

- a porta fecha;
- o host recebe EOF e finaliza;
- downloads em andamento são interrompidos;
- na próxima conexão, a extensão marca tarefas desconhecidas como falhas.

Um daemon separado com fila persistente é considerado no [roadmap](17-roadmap.md), mas não faz parte da 0.2.0.
