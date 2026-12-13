# 06 — Protocolo

A extensão e o host trocam mensagens JSON pelo protocolo **Native Messaging** do Chrome, usando stdio. Versão atual do protocolo: **1**.

## Enquadramento

Cada mensagem é precedida por 4 bytes em little-endian com o tamanho do JSON em UTF-8, seguida pelo corpo:

```text
[uint32 little-endian][JSON UTF-8]
```

O Chrome limita mensagens a 1 MiB. O host lê o stdin continuamente e responde no stdout; **logs vão exclusivamente para stderr**.

## Envelopes

### Requisição

```json
{
  "id": "ext-1797132698937-1",
  "type": "START_DOWNLOAD",
  "payload": {
    "url": "https://example.com/video",
    "selector": "best",
    "container": "mp4",
    "title": "Exemplo"
  }
}
```

- `id`: string única por requisição; o cliente correlaciona a resposta.
- `type`: nome do comando.
- `payload`: objeto específico do comando (pode ser `{}`).

### Resposta

```json
{
  "id": "ext-1797132698937-1",
  "type": "RESPONSE",
  "ok": true,
  "payload": { }
}
```

Erro:

```json
{
  "id": "ext-1797132698937-2",
  "type": "RESPONSE",
  "ok": false,
  "error": {
    "code": "BLOCKED_URL",
    "message": "O endereço IP informado é local, privado ou reservado."
  }
}
```

### Evento

```json
{
  "type": "EVENT",
  "event": "DOWNLOAD_PROGRESS",
  "payload": {
    "id": "dl-1797132698937-1",
    "state": "downloading",
    "progress": 42.5
  }
}
```

Eventos não têm `id` de requisição e podem chegar a qualquer momento. O cliente deve processá-los sem bloquear respostas pendentes.

## Comandos

| Comando | Payload | Resposta |
| --- | --- | --- |
| `PING` | `{}` | `{ pong, hostVersion, protocolVersion }` |
| `GET_VERSION` | `{}` | `{ hostVersion, protocolVersion, os, arch }` |
| `CHECK_DEPENDENCIES` | `{}` | `DependenciesReport` |
| `GET_CONFIG` | `{}` | `Config` |
| `SET_CONFIG` | `{ config: Config }` | `Config` normalizada |
| `EXTRACT_INFO` | `{ url }` | `ExtractedInfo` |
| `START_DOWNLOAD` | `StartDownloadPayload` | `{ download: DownloadStatus }` |
| `CANCEL_DOWNLOAD` | `{ downloadId }` | `{ download: DownloadStatus }` |
| `GET_DOWNLOAD_STATUS` | `{}` ou `{ downloadId }` | `{ downloads: DownloadStatus[] }` |
| `GET_HISTORY` | `{ limit?, offset? }` | `{ items, total }` |
| `DELETE_HISTORY` | `{ downloadId }` | `{ ok: true }` |
| `OPEN_LOCATION` | `{}`, `{ downloadId }` ou `{ path }` | `{ ok: true }` |

Comando desconhecido retorna `INVALID_REQUEST`.

### `EXTRACT_INFO`

Executa `yt-dlp --no-playlist --no-warnings -J -- <url>` com timeout de **120 s**. O host valida a URL (sintaxe + DNS) antes de iniciar o processo.

Resposta (`ExtractedInfo`):

```json
{
  "sourceUrl": "https://example.com/video",
  "webpageUrl": "https://example.com/watch?v=1",
  "title": "Título",
  "uploader": "Canal",
  "durationSeconds": 123.4,
  "thumbnail": "https://...",
  "isLive": false,
  "hasDrm": false,
  "qualities": [
    {
      "id": "1080p",
      "label": "1080p",
      "kind": "video",
      "height": 1080,
      "fps": 30,
      "ext": "mp4",
      "selector": "137+140",
      "needsMerging": true,
      "fileSize": 12345678,
      "hint": "Vídeo e áudio separados; o FFmpeg fará a combinação (mp4 + m4a)."
    }
  ],
  "formats": [ ],
  "notice": null
}
```

### `START_DOWNLOAD`

`StartDownloadPayload`:

| Campo | Tipo | Observação |
| --- | --- | --- |
| `url` | string | Obrigatória; validada novamente pelo host |
| `selector` | string? | Default `bestvideo*+bestaudio/best`; allowlist |
| `container` | string? | `mp4`, `webm`, `mkv` ou `original` |
| `audioFormat` | string? | `mp3`, `m4a`, `wav` ou `original` |
| `title` | string? | Sanitizado e truncado em 160 caracteres |

Regras:

- `container` e `audioFormat` são mutuamente exclusivos.
- `original` é normalizado para “sem conversão”.
- A resposta é imediata com estado `queued`; o download roda em thread separada.
- O ID tem o formato `dl-<timestamp>-<contador>`.

### `GET_DOWNLOAD_STATUS`

Sem `downloadId`, retorna todas as tarefas conhecidas pelo host na sessão. Com `downloadId`, retorna somente aquela; se não existir, `NOT_FOUND`.

### `GET_HISTORY`

`limit` padrão 100, limitado a 1–500; `offset` padrão 0. A UI usa 200.

### `OPEN_LOCATION`

- `downloadId`: procura o caminho na sessão e, depois, no histórico.
- `path`: aceita somente caminhos dentro da pasta de downloads configurada.
- vazio: abre a pasta de downloads.

O arquivo precisa existir para `downloadId`; caso contrário, `NOT_FOUND`.

## Eventos

| Evento | Quando |
| --- | --- |
| `DOWNLOAD_STATE` | Mudança de estado (queued, preparing, downloading, processing, completed, cancelled, failed) |
| `DOWNLOAD_PROGRESS` | Linha de progresso do yt-dlp |

O payload é sempre um `DownloadStatus` completo. Estados terminais (`completed`, `cancelled`, `failed`) não podem ser sobrescritos por eventos tardios.

## Estados de download

```text
queued → preparing → downloading → processing → completed
   │          │            │            │
   └──────────┴────────────┴────────────┴→ cancelled
                                          → failed
```

- `processing` cobre pós-processamento/merge do FFmpeg.
- `queued` pode ir direto para `cancelled` sem iniciar processo.
- `failed` inclui erros de dependência, processo, rede ou validação tardia.

## Códigos de erro

| Código | Origem |
| --- | --- |
| `INVALID_REQUEST` | Comando desconhecido ou JSON inválido |
| `INVALID_URL` | URL vazia, longa demais, sem host ou não resolvível |
| `BLOCKED_URL` | Host/IP local, privado, reservado ou credenciais embutidas |
| `INVALID_ARGUMENTS` | Seletor/contêiner/áudio/config inválidos |
| `DEPENDENCY_MISSING` | yt-dlp ausente ou caminho configurado inválido |
| `EXTRACTION_FAILED` | yt-dlp não conseguiu analisar a URL |
| `DOWNLOAD_FAILED` | Falha ao iniciar/executar o download |
| `NOT_FOUND` | Download, histórico ou caminho inexistente |
| `CONFIG_ERROR` | Falha ao ler/gravar configuração ou criar pasta |
| `HISTORY_ERROR` | Falha no SQLite |
| `INTERNAL` | Erro inesperado/panic capturado |

A extensão adiciona códigos próprios:

| Código | Significado |
| --- | --- |
| `HOST_UNAVAILABLE` | Porta nativa indisponível ou encerrada |
| `TIMEOUT` | Sem resposta dentro do limite do cliente |
| `MALFORMED_RESPONSE` | Resposta que não segue o envelope esperado |

## Timeouts e reconexão (lado da extensão)

| Operação | Timeout |
| --- | --- |
| `PING` inicial | 8 s |
| `EXTRACT_INFO` | 180 s |
| `CHECK_DEPENDENCIES` | 45 s |
| `GET_HISTORY`, `SET_CONFIG` | 20 s |
| `OPEN_LOCATION` | 15 s |
| Demais comandos | 30 s |

O cliente mantém uma **porta persistente** (`chrome.runtime.connectNative`) e um heartbeat de `PING` a cada 20 s. Se a porta cair:

1. todas as requisições pendentes são rejeitadas com `HOST_UNAVAILABLE`;
2. a UI recebe uma notificação de conexão;
3. a próxima operação tenta reconectar;
4. após conectar, `GET_DOWNLOAD_STATUS` reconcilia o cache local.

O host não é um daemon: quando o Chrome encerra a porta, o processo recebe EOF no stdin e finaliza.

## Exemplo mínimo em Python

```python
import json, struct, subprocess

proc = subprocess.Popen(["./video-downloader-host"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)

def send(obj):
    body = json.dumps(obj).encode()
    proc.stdin.write(struct.pack("<I", len(body)) + body)
    proc.stdin.flush()

def recv():
    size = struct.unpack("<I", proc.stdout.read(4))[0]
    return json.loads(proc.stdout.read(size))

send({"id": "1", "type": "PING", "payload": {}})
print(recv())
```

Esse formato é o mesmo usado pelo teste de fumaça descrito em [15 — Testes](15-testes.md).
