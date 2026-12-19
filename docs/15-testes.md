# 15 — Testes

Este documento complementa [testing.md](testing.md), que é a referência canônica e mais detalhada. Aqui ficam o histórico das suítes e as lacunas conhecidas.

## Resumo da última execução local (macOS)

| Suíte | Comando | Resultado |
| --- | --- | --- |
| Rust unitários/integração | `cargo test` | **105 passaram, 0 falharam** |
| Frontend (módulos puros) | `npm test` (`vitest run`) | **35 passaram, 0 falharam** (4 arquivos) |
| Typecheck + build | `npm run build` | concluído |
| Retomada de ponta a ponta | `python3 native/scripts/smoke-test-resume.py` | **7 cenários aprovados** |
| Teste de fumaça real | `python3 native/scripts/smoke-test.py` | executado em versões anteriores; requer rede/yt-dlp/FFmpeg |
| Teste de cancelamento | `python3 native/scripts/smoke-test-cancel.py` | executado em versões anteriores |

Não há resultados de Windows/Linux nesta tabela porque o ambiente local é macOS. O workflow do CI está configurado para executar `cargo test` nos três SOs; essa execução não foi verificada neste trabalho.

## Testes Rust

```bash
cd native
cargo test
```

Áreas cobertas:

- **state:** todos os estados, transições automáticas, terminais, `can_user_resume`/`can_user_restart`.
- **protocolo/framing:** envelopes, camelCase, códigos, limites, mensagens vazias.
- **config:** normalização, concorrência, valores inválidos, recuperação de JSON corrompido, gravação atômica.
- **paths/platform:** expansão de `~`/`%VAR%`, contenção de caminhos, descoberta de executáveis, manifesto, chave HKCU, diretórios por SO.
- **url_policy:** HTTP/HTTPS, credenciais, hosts locais, IPv4/IPv6 privados, DNS.
- **formats:** parsing de `-J`, qualidades, merge, áudio, allowlist.
- **ytdlp:** argumentos seguros, `--continue --part`, marcadores `@@PROGRESS@@`/`@@DEST@@`/`@@FILE@@`, detecção de Range, erros amigáveis.
- **history:** criação, deduplicação, migração de schema v2, transições condicionais, progresso, metadados de retomada, `reset_for_restart`, `stop_requested`.
- **manager:** criação/deduplicação de linhas idênticas, cancelamento permanente de `queued`, pausa sem parcial ainda retomável (recomeça do zero), retomada com parcial, reinício remove temporários, remoção apenas de inativos, recuperação de `interrupted` com parcial, `queued` sem parcial, conclusão quando o arquivo final já existe e rejeição de local desconhecido.
- **worker/processos (integração real):** lock/PID, parada antes de matar, parcial e integridade do arquivo final são exercitados pelo `smoke-test-resume.py`; não há testes unitários do worker.
- **host:** dispatch, PING/GET_VERSION, comando desconhecido, SET_CONFIG, URL bloqueada, manifesto/instalação.
- **main:** origem `chrome-extension://<id>/` passada pelo Chrome.

Testes que usam `/bin/sh`/sinais são `#[cfg(all(test, unix))]`; não rodam no Windows.

## Testes do frontend

```bash
cd extension
npm test
```

Arquivos:

- `src/shared/format.test.ts` — bytes, velocidade, ETA, datas, percentual, rótulos.
- `src/shared/url.test.ts` — validação, SSRF, IPs, extensões/tipos.
- `src/shared/protocol.test.ts` — guardas, estados, helpers, comandos, ordenação/mescla.
- `src/content/detect.test.ts` — classificação de candidatos, URLs relativas, rejeição de blob/data.

Limitação: não há testes de renderização Vue nem do service worker com mock de `chrome.*`.

## Teste de fumaça de retomada (P0)

```bash
python3 native/scripts/smoke-test-resume.py
```

Usa um yt-dlp falso controlável, o enquadramento real de Native Messaging e manipulação de processos/banco. Cenários:

1. fechar o Chrome no meio e reabrir;
2. pausar e retomar;
3. cancelar e reiniciar o host (cancelado não é recuperado);
4. reboot com `.part`;
5. servidor sem `Range` (reinício íntegro);
6. `Range` recusado → `restart_required`, retomada recusada, reinício com `attempt=2`;
7. dois cliques no mesmo download → um worker/um registro.

Detalhes e critérios em [testing.md](testing.md). O teste é ignorado no Windows por usar sinais POSIX.

## Teste de fumaça real

```bash
cd native
cargo build
python3 scripts/smoke-test.py
```

Fluxo com yt-dlp/FFmpeg reais: configuração isolada, `PING`, `CHECK_DEPENDENCIES`, `EXTRACT_INFO`, download de MP4 público, acompanhamento até `completed`, `GET_DOWNLOAD_STATUS`, `GET_HISTORY`, bloqueio de metadata e exclusão do registro. Use `--keep` para preservar arquivos.

## Teste de fila e cancelamento

```bash
python3 native/scripts/smoke-test-cancel.py
```

Usa yt-dlp falso; valida cancelamento na fila/ativo, preservação do estado terminal e liberação da vaga.

## PATH mínimo do Chrome

```bash
cd native
env -i HOME="$HOME" PATH=/usr/bin:/bin \
  ./target/debug/video-downloader-host --check
```

O relatório deve mostrar `ytDlp.available: true`. Versões anteriores validaram um download real completo nesse ambiente; o teste de retomada não depende disso.

## O que ainda não foi testado

- Interface no Chrome real de ponta a ponta com o host instalado.
- Registro/descoberta do host pelo Chrome (`chrome.runtime.connectNative`) em máquina Windows.
- Combinação real de faixas separadas e conversões de áudio (dependem de FFmpeg).
- YouTube com/sem runtime JavaScript, login, cookies, DRM, MSE.
- Playlists, lives longas e arquivos muito grandes.
- Falhas reais de rede, disco cheio, permissões negadas e corrupção de arquivos.
- Concorrência com vários downloads reais simultâneos.
- Windows em máquina real (instalação, registro, workers, retomada).
- Linux com Chrome real.
- Acessibilidade e contraste com ferramentas dedicadas.

Essas lacunas também aparecem no [roadmap](17-roadmap.md).
