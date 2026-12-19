# 02 — Arquitetura

## Visão em camadas

```text
┌──────────────────────────────── Chrome ────────────────────────────────┐
│                                                                        │
│  Popup (index.html)          Gerenciador (manager.html)                 │
│  Vue 3 + Tailwind            Vue 3 + Tailwind                          │
│         │                            │                                 │
│         └──────── chrome.runtime ────┘                                 │
│                      │                                                 │
│         Service worker (background.js)                                 │
│         - cliente Native Messaging persistente                         │
│         - cache de downloads + chrome.storage.local                    │
│         - reconciliação após reconexão                                 │
│                      │  porta nativa (4 bytes + JSON)                  │
│  Content script      │                                                 │
│  (content.js, IIFE)  │                                                 │
└──────────────────────┼─────────────────────────────────────────────────┘
                       ▼
        Host nativo Rust (video-downloader-host)
        - protocolo/envelopes
        - configuração JSON + SQLite (fonte de verdade)
        - validação de URL/SSRF
        - fila, concorrência e recuperação
                       │ spawn de worker destacado
                       ▼
        video-downloader-host --worker <id>
        - lock exclusivo + PID
        - grava progresso no SQLite
                       │
          ┌────────────┴────────────┐
          ▼                         ▼
       yt-dlp                    FFmpeg
```

## Componentes

### Extensão

| Caminho | Responsabilidade |
| --- | --- |
| `extension/src/main.ts` | Entrada do popup; monta `popup/App.vue` |
| `extension/src/manager/main.ts` | Entrada do gerenciador; monta `manager/App.vue` |
| `extension/src/background/service-worker.ts` | Roteia pedidos da UI, mantém cache e eventos, reconecta |
| `extension/src/background/native-client.ts` | Porta `connectNative`, correlação de IDs, timeout, heartbeat |
| `extension/src/background/storage.ts` | Persistência local dos downloads em `chrome.storage.local` |
| `extension/src/content/index.ts` | Listener de mensagens do script de conteúdo |
| `extension/src/content/detect.ts` | Heurísticas de detecção de mídia |
| `extension/src/services/api.ts` | Fachada `chrome.runtime.sendMessage` para a UI |
| `extension/src/composables/useRuntime.ts` | Estado reativo de conexão/downloads e polling |
| `extension/src/shared/protocol.ts` | Contrato TypeScript espelhando o protocolo Rust |
| `extension/src/shared/url.ts` | Pré-validação de URL (o host é a fonte da verdade) |
| `extension/src/shared/format.ts` | Formatação de bytes, tempo, estados e rótulos |

### Host nativo

| Caminho | Responsabilidade |
| --- | --- |
| `native/src/main.rs` | CLI (`--version`, `--check`, `--extract`, `--print-manifest`, `--install-host`, `--uninstall-host`, `--install-status`, `--worker`) |
| `native/src/host.rs` | Loop Native Messaging, dispatch, writer de eventos |
| `native/src/manager.rs` | Agendador/monitor: fila, concorrência, recuperação, pause/resume/restart/remove e emissão de eventos |
| `native/src/ytdlp.rs` | Extração, argumentos de download, parser de progresso |
| `native/src/formats.rs` | Parser do JSON do yt-dlp, opções de qualidade, allowlist |
| `native/src/history.rs` | SQLite (schema v2), migrações, transições, progresso e estado de retomada |
| `native/src/config.rs` | Configuração JSON, normalização, gravação atômica |
| `native/src/url_policy.rs` | Validação sintática, DNS e bloqueio de redes internas |
| `native/src/deps.rs` | Detecção/versão de yt-dlp e FFmpeg |
| `native/src/framing.rs` | Enquadramento de 4 bytes little-endian do Chrome |
| `native/src/process.rs` | Execução sem shell, captura de saída e timeout |
| `native/src/platform.rs` | Diretórios por SO, descoberta de executáveis, spawn/kill, registro do host |
| `native/src/paths.rs` | Expansão de `~`/`%VAR%`, contenção de caminhos, gravação atômica |
| `native/src/worker.rs` | Processo `--worker`, lock, ciclo do yt-dlp e persistência de progresso |
| `native/src/state.rs` | Máquina de estados e classificações |
| `native/src/protocol.rs` | Envelopes, payloads, códigos de erro |

## Fluxos

### Detecção na página

1. O usuário abre o popup.
2. O popup consulta a aba ativa com `chrome.tabs.query`.
3. Envia `VD_SCAN_PAGE` ao content script.
4. Se o content script não responder (aba aberta antes da instalação), o popup injeta `content.js` com `chrome.scripting.executeScript` e tenta novamente.
5. O content script executa `scanDocument` no DOM + Performance API e devolve candidatos.
6. Nenhuma fonte é declarada “baixável” antes da análise real pelo yt-dlp.

### Análise de uma URL

```text
Popup → service worker → host (EXTRACT_INFO) → yt-dlp -J
      ← qualidade/formatos ← parser formats.rs
```

O host valida a URL (sintaxe + DNS) antes de iniciar o processo. O resultado inclui título, uploader, duração, thumbnail, DRM, transmissão ao vivo, lista de formatos e opções de qualidade prontas para a UI.

### Download

```text
Popup → START_DOWNLOAD → manager.start()
  - valida URL/seletor/contêiner/áudio
  - deduplica por URL + configuração entre estados vivos
  - grava linha status=queued no SQLite
  - responde imediatamente com DownloadStatus
  - pump() inicia `--worker <id>` se houver vaga
      - worker adquire lock e grava PID
      - preparing → downloading → processing → completed
      - progresso é gravado no SQLite
  - monitor relê o banco e emite DOWNLOAD_STATE
```

O service worker escuta eventos e repassa `VD_EVENT` para popup/gerenciador. A UI também faz polling de estado a cada 2,5 s como fallback.

### Ciclo de vida

- O host é um processo **stdio** iniciado pelo Chrome ao abrir a porta nativa.
- A porta permanece aberta enquanto o service worker estiver ativo.
- Se o Chrome suspender o service worker, a porta cai e o host encerra.
- Ao reconectar, o service worker chama `GET_DOWNLOAD_STATUS`; a linha do SQLite é a verdade.
- Downloads ativos desconhecidos são removidos do cache local (o host foi a fonte que os criou); entradas finais antigas são preservadas.
- No startup, o host executa `recover_startup()`: encontra workers vivos pelo PID/lock, retoma `interrupted` com parcial e `Range`, e deixa `cancelled`/`paused` intactos.
- Workers sobrevivem ao fim do host e do Chrome; o detalhe está em [download-resume.md](download-resume.md).

Veja também [ADR 0001](adr/0001-native-messaging-com-porta-persistente.md).

## Decisões relevantes

- **Sem shell:** processos são criados com `Command` e argumentos separados.
- **Host como fonte da verdade:** a validação de URL e formato acontece novamente no Rust; a UI apenas antecipa mensagens amigáveis.
- **IDs de requisição:** cada pedido tem `id`; eventos são assíncronos e não bloqueiam respostas.
- **Threads por requisição:** o host lê o stdin continuamente e processa cada envelope em uma thread, permitindo cancelar downloads enquanto outra requisição está em andamento.
- **Build em duas passadas:** o content script é gerado como IIFE porque Manifest V3 não aceita scripts de conteúdo ESM.
