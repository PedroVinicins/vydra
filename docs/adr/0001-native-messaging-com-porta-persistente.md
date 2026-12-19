# ADR 0001 — Porta Native Messaging persistente e host em Rust

- **Status:** aceito, estendido pela retomada P0
- **Data:** 2026-12
- **Contexto da versão:** 0.2.0

## Contexto

A primeira versão usava `chrome.runtime.sendNativeMessage` para cada download. Esse modelo:

- inicia o host para uma única mensagem e o encerra em seguida;
- não permite eventos de progresso;
- não permite cancelar um download em andamento;
- bloqueia a resposta até o yt-dlp terminar;
- não mantém fila nem estado entre operações.

O produto precisa de progresso incremental, cancelamento, fila, concorrência e recuperação após queda.

## Decisão

1. A extensão usa `chrome.runtime.connectNative` com uma **porta persistente**.
2. O host é um processo stdio de longa duração, com loop de leitura do stdin.
3. Cada requisição recebe um `id`; respostas usam `type: "RESPONSE"` e eventos usam `type: "EVENT"`.
4. O loop principal delega cada requisição a uma thread, permitindo que um `CANCEL_DOWNLOAD` seja processado enquanto outro download está ativo.
5. Um canal `mpsc` + thread escritora serializa stdout, evitando intercalação de bytes.
6. O cliente mantém heartbeat de `PING` a cada 20 s, timeouts por comando e reconexão.
7. Após reconectar, a extensão reconcilia o cache local com `GET_DOWNLOAD_STATUS`.
8. O host em Rust foi escolhido por controle de processos, segurança de tipos, binário único e bom suporte a threads.

## Alternativas consideradas

### `sendNativeMessage` por operação

- **Prós:** simples.
- **Contras:** sem eventos, sem cancelamento, sem fila; cada download paga o custo de inicialização.
- **Rejeitada.**

### WebSocket/localhost HTTP server

- **Prós:** desacoplado do ciclo do Chrome; permite daemon.
- **Contras:** abre superfície de rede local, exige autenticação e CORS/origem; maior risco de SSRF local.
- **Rejeitada nesta versão.** Pode ser reconsiderada junto com um daemon.

### Extensão fazendo o download diretamente

- **Contras:** não executa yt-dlp/FFmpeg, não combina faixas, não grava em pastas arbitrárias; limites do service worker.
- **Rejeitada.**

## Consequências

### Positivas

- Progresso em tempo real e cancelamento real.
- Fila e concorrência controladas.
- Protocolo testável fora do Chrome.
- Logs isolados no stderr.

### Negativas

- O host vive apenas enquanto a porta estiver aberta. Se o service worker for suspenso, o host encerra e downloads ativos são interrompidos.
- É necessário heartbeat, timeout, correlação de IDs e reconciliação.
- A reconexão pode marcar downloads como falhos mesmo que um arquivo parcial exista.
- Um daemon persistente exigiria outro modelo de segurança.

## Mitigações implementadas

- EOF no stdin encerra o host de forma limpa.
- Histórico marca downloads órfãos como `failed` na inicialização.
- Extensão marca downloads desconhecidos como falhos após reconexão.
- Testes cobrem cancelamento, fila e não ressurreição de estado terminal.
- O [roadmap](../17-roadmap.md) registra a evolução para daemon/fila persistente.

## Atualização — retomada de downloads (P0)

A decisão da porta persistente continua válida, mas o ciclo de vida mudou:

- cada download roda em um **worker destacado** (`--worker <id>`), fora do processo do host;
- o estado vive no SQLite (schema v2), não em memória;
- quando o Chrome fecha ou o host encerra, os workers continuam e o host seguinte reconcilia o banco;
- a inicialização **não** marca downloads órfãos como `failed`: aplica `interrupted`/`restart_required` e retoma automaticamente quando há parcial e `Range`.

Assim, as consequências negativas acima (“downloads ativos são interrompidos” e “reconexão pode marcar downloads como falhos”) descrevem apenas a versão 0.2.0 original. O modelo atual está em [download-resume.md](../download-resume.md) e [10-gerenciador-de-downloads.md](../10-gerenciador-de-downloads.md).
