# 05 — Detecção de mídia

## Onde roda

`extension/src/content/index.ts` é compilado como IIFE (`dist/content.js`) e injetado em todas as páginas HTTP/HTTPS em `document_idle`. Ele escuta duas mensagens:

| Mensagem | Resposta |
| --- | --- |
| `VD_SCAN_PAGE` | Objeto `PageScan` com candidatos e avisos |
| `VD_PING_CONTENT` | `{ ok: true, url }` |

Uma flag em `window` evita registrar listeners duplicados quando o popup injeta o script novamente via `chrome.scripting.executeScript`.

## Heurísticas

`scanDocument` coleta, na ordem:

1. **Elementos HTML5** — `video` e `audio`, incluindo `currentSrc`, `src`, `data-src` e `<source>`. Limita a 12 elementos.
2. **Metadados públicos** — `og:video`, `og:video:url`, `og:video:secure_url`, `og:audio`, `twitter:player:stream`.
3. **JSON-LD** — objetos `VideoObject`, usando `contentUrl` e `embedUrl`.
4. **Links diretos** — `<a href>` cuja extensão é de vídeo, áudio ou stream.
5. **Players incorporados** — até 4 `iframe` HTTP(S).
6. **Performance API** — recursos carregados com `initiatorType` `video`/`audio` ou extensão de mídia (até 300 entradas analisadas).
7. **A própria página** — sempre adicionada como candidata do tipo `page`.

O resultado é limitado a 30 candidatos e deduplicado por URL absoluta. URLs `blob:` e `data:` são ignoradas.

## Classificação

`classifyMediaUrl` resolve URLs relativas contra a página e classifica pela extensão:

- vídeo: `mp4`, `webm`, `mkv`, `mov`, `m4v`, `avi`, `flv`, `wmv`, `ogv`, `ts`;
- áudio: `mp3`, `m4a`, `aac`, `wav`, `flac`, `ogg`, `opus`, `weba`;
- stream: `m3u8`, `mpd`.

Retorna `null` para protocolos diferentes de HTTP/HTTPS e para URLs sem extensão reconhecida.

## Avisos

O scanner adiciona avisos quando:

- um player usa `blob:`/MSE — o arquivo pode não estar disponível diretamente;
- um elemento expõe `mediaKeys` (DRM) — o candidato é marcado como protegido e não é analisado automaticamente;
- a página não pôde ser inspecionada.

## Por que a detecção é apenas heurística

Muitos sites montam a mídia em tempo real com Media Source Extensions. Nesses casos:

- não existe URL de arquivo no DOM;
- `blob:` aponta para um buffer interno do player;
- a extração correta depende do yt-dlp interpretar a página, não do scanner.

Por isso o scanner **não promete** que um candidato é baixável. Ele apenas envia a URL ao host, que consulta o yt-dlp e devolve as qualidades reais ou um erro explicativo.

## DRM

O scanner verifica `mediaKeys` em elementos de vídeo e exibe um aviso. O host também marca `hasDrm` quando o yt-dlp indica formatos protegidos. O projeto não implementa contorno de DRM; quando identificado, o download é desencorajado ou recusado.

## Limitações conhecidas

- **Iframes cross-origin:** o content script roda apenas no frame principal (`all_frames: false`). O iframe é enviado como candidato, mas seu conteúdo interno não é inspecionado.
- **Shadow DOM fechado:** não é acessível por `querySelectorAll`.
- **Players que exigem interação:** a mídia pode só existir após cliques ou eventos; a varredura não simula interação.
- **Performance API:** o buffer pode ter sido limpo ou o recurso carregado antes da injeção.
- **Páginas SPA:** a lista é um retrato do momento; use o botão de atualizar após navegar.
- **DNS/SSRF:** candidatos locais são bloqueados na análise, mesmo que apareçam na lista.

## Privacidade

O scanner roda localmente no DOM e devolve apenas URLs e rótulos ao popup. Nada é enviado à rede nessa etapa. A primeira requisição externa acontece quando o usuário escolhe analisar uma URL e o host executa o yt-dlp.
