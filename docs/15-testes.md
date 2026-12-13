# 15 — Testes

## Resumo da última execução

| Suíte | Comando | Resultado |
| --- | --- | --- |
| Rust unitários/integração | `cargo test` | **83 passaram, 0 falharam** |
| Frontend (módulos puros) | `npm test` (`vitest run`) | **33 passaram, 0 falharam** (4 arquivos) |
| Typecheck + build | `npm run build` | concluído |
| Build release Rust | `cargo build --release` | concluído (binário ~2,7 MB) |
| Teste de fumaça real | `python3 native/scripts/smoke-test.py` | concluído (download real) |
| Teste de cancelamento | `python3 native/scripts/smoke-test-cancel.py` | concluído |

## Testes Rust

Execute:

```bash
cd native
cargo test
```

Áreas cobertas:

- **protocolo:** envelopes, camelCase, códigos em SCREAMING_SNAKE_CASE, defaults.
- **framing:** leitura/escrita dos 4 bytes, mensagens vazias, limites.
- **config:** normalização, concorrência, contêiner inválido, qualidade maliciosa, recuperação de JSON corrompido, gravação atômica.
- **paths:** expansão de `~`, contenção de caminhos, resolução de executáveis, binário configurado inválido e ordem do `PATH` dos processos filhos (Homebrew/`/usr/local/bin` antes de `/usr/bin`).
- **url_policy:** HTTP/HTTPS, credenciais, hosts locais, IPv4/IPv6 privados, DNS, rótulo único.
- **formats:** parsing de `-J`, tolerância a avisos iniciais, qualidades, merge, áudio, arquivo direto sem resolução, allowlist de seletor/contêiner/áudio.
- **ytdlp:** argumentos de download, áudio vs contêiner, marcadores de progresso, arquivo final, erros amigáveis (incluindo Python antigo no `PATH` do Chrome).
- **history:** criação, upsert, listagem, paginação, exclusão, marcação de órfãos, banco em memória.
- **manager:** fila, concorrência, cancelamento na fila/ativo, não ressurreição, liberação de vaga, `OPEN_LOCATION`, validações.
- **host:** dispatch, PING, GET_VERSION, comando desconhecido, SET_CONFIG, URL bloqueada, manifesto.

Destaques de regressão:

- `cancelled_download_does_not_resurrect` cobre uma corrida real encontrada durante o desenvolvimento: o worker podia reativar um download cancelado depois de pegar a vaga.
- `cancel_queued_download_before_it_starts` garante que a fila respeita o cancelamento.
- `main::tests` cobre o argumento de origem que o Chrome passa ao host
  (`chrome-extension://<id>/`) e rejeita flags/URLs que não são origem. Esse
  teste existe porque a versão anterior tratava a origem como uma opção
  inválida da CLI, imprimia o uso e encerrava — o Chrome exibia
  “Native host has exited.”.

## Testes do frontend

Execute:

```bash
cd extension
npm test
```

Arquivos:

- `src/shared/format.test.ts` — bytes, velocidade, ETA, duração, datas, percentual, rótulos, truncamento.
- `src/shared/url.test.ts` — validação, SSRF, IPs, extensões e tipos de mídia.
- `src/shared/protocol.test.ts` — guardas de envelope/status, estados terminais, comandos, ordenação/mescla.
- `src/content/detect.test.ts` — classificação de candidatos, URLs relativas, rejeição de blob/data/protocolos.

Limitação: não há testes de renderização de componentes Vue, nem testes do service worker com um mock de `chrome.*`.

## Teste de fumaça real

```bash
cd native
cargo build
python3 scripts/smoke-test.py
```

O script:

1. cria um diretório temporário e uma configuração isolada (`VD_CONFIG_DIR`);
2. localiza `yt-dlp` e `ffmpeg` no `PATH`;
3. abre o host via stdio;
4. valida `PING`, `CHECK_DEPENDENCIES`, `EXTRACT_INFO`;
5. inicia um download real de um MP4 público de 10 MB;
6. acompanha eventos até `completed`;
7. confere `GET_DOWNLOAD_STATUS`, `GET_HISTORY`;
8. tenta analisar `http://169.254.169.254/...` e espera `BLOCKED_URL`;
9. exclui o registro e confirma que o histórico ficou vazio.

Use `--keep` para preservar os arquivos e `--url` para testar outra mídia.

## Teste de fila e cancelamento

```bash
cd native
cargo build
python3 scripts/smoke-test-cancel.py
```

Usa um yt-dlp falso que emite progresso e dorme. Não requer rede. Valida:

- cancelamento de download ainda na fila;
- cancelamento de download ativo;
- preservação do estado terminal após 0,8 s;
- liberação da vaga para um novo download.

## Teste com o PATH mínimo do Chrome

O Chrome inicia o host com um `PATH` reduzido. Para reproduzir:

```bash
cd native
env -i HOME="$HOME" PATH=/usr/bin:/bin \
  ./target/debug/video-downloader-host --check
```

O relatório deve mostrar `ytDlp.available: true`. Também foi validado um
download real completo nesse ambiente, com o host resolvendo `yt-dlp` em
`~/.local/bin` e o filho usando `/usr/local/bin/python3` (3.14) em vez do
Python 3.9 de `/usr/bin`.

## Build e diagnóstico

```bash
cd extension
npm install
npm run build

cd ../native
cargo check
cargo test
cargo build --release
./target/release/video-downloader-host --check
```

## O que não foi testado

- Interface no Chrome real (popup e gerenciador) de ponta a ponta com o host instalado.
- Registro e descoberta do host pelo Chrome (`chrome.runtime.connectNative`).
- Combinação real de faixas separadas com FFmpeg (o download validado foi um MP4 progressivo).
- Conversão real de áudio para MP3/M4A/WAV.
- Extração do YouTube e comportamento com/sem runtime JavaScript (Deno).
- Sites com login, cookies, DRM ou players MSE complexos.
- Playlists, legendas, lives longas e arquivos muito grandes.
- Falhas de rede, disco cheio, permissões negadas e arquivos corrompidos em cenários reais.
- Concorrência com vários downloads reais simultâneos.
- Windows e Linux.
- Acessibilidade e contraste com ferramentas dedicadas.

Essas lacunas estão registradas também no [roadmap](17-roadmap.md).
