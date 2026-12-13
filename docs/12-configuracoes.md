# 12 — Configurações

## Arquivo

O host mantém `config.json` em:

```text
~/Library/Application Support/VideoDownloader/config.json
```

`VD_CONFIG_DIR` sobrescreve o diretório. O arquivo é criado com valores padrão no primeiro uso.

## Esquema

```json
{
  "downloadDir": "~/Downloads/VideoDownloader",
  "ytDlpPath": null,
  "ffmpegPath": null,
  "maxConcurrentDownloads": 2,
  "defaultContainer": "mp4",
  "defaultQuality": "best"
}
```

| Campo | Tipo | Padrão | Regras |
| --- | --- | --- | --- |
| `downloadDir` | string | `~/Downloads/VideoDownloader` | Obrigatório; `~` expandido; pasta criada e testada |
| `ytDlpPath` | string \| null | `null` | Vazio vira `null`; caminho inválido gera erro |
| `ffmpegPath` | string \| null | `null` | Idem |
| `maxConcurrentDownloads` | número | `2` | Limitado a 1–6 |
| `defaultContainer` | string | `mp4` | `mp4`, `webm`, `mkv`, `original`; inválido vira `mp4` |
| `defaultQuality` | string | `best` | Até 40 caracteres alfanuméricos/`+ - _ .`; inválido gera erro |

## Validação

`normalize_config`:

1. remove espaços de `downloadDir` e rejeita vazio;
2. expande `~` e `$HOME` simples;
3. normaliza caminhos opcionais (string vazia → `null`);
4. limita concorrência a 1–6;
5. normaliza o contêiner para minúsculas e aplica fallback seguro;
6. valida a qualidade com allowlist de caracteres e tamanho.

Antes de salvar, `ensure_download_dir` cria a pasta e faz um teste de escrita com arquivo temporário. Falha de permissão retorna `CONFIG_ERROR` e a configuração anterior permanece.

## Gravação atômica

`paths::write_atomic` grava em arquivo temporário no mesmo diretório e renomeia, evitando JSON truncado em queda de energia/processo.

## Recuperação de arquivo corrompido

Se `config.json` não for JSON válido:

1. o arquivo é renomeado para `config.invalid-<timestamp>.json`;
2. os padrões são recriados;
3. o host registra um aviso no stderr;
4. a UI passa a mostrar os valores padrão.

## Uso pela interface

- Popup: `GET_CONFIG` ao conectar para aplicar contêiner/qualidade padrão.
- Configurações: `GET_CONFIG`, edição e `SET_CONFIG`.
- `SET_CONFIG` envia `{ "config": { ...todos os campos... } }`; a resposta é a configuração normalizada.

Na qualidade padrão, a UI tenta primeiro o ID exato (ex.: `1080p60`). Se o valor for `1080p`, também aceita uma opção de mesma altura (ex.: `1080p60`). Caso não exista, usa “Melhor qualidade”.

## Diagnóstico

A tela **Configurações → Diagnóstico** mostra:

- `ytDlp`: disponível, caminho, versão, erro;
- `ffmpeg`: idem;
- `downloadDir` e `downloadDirWritable`;
- `configPath`;
- `historyPath`.

Também disponível via CLI:

```bash
video-downloader-host --check
```

## Edição manual

O arquivo pode ser editado com a extensão desconectada. Na próxima leitura, os valores são normalizados. Se você configurar um caminho de binário inválido, o host **não** cai silenciosamente para outra instalação; ele retorna `DEPENDENCY_MISSING` com o caminho problemático.

## Variáveis de ambiente

| Variável | Efeito |
| --- | --- |
| `VD_CONFIG_DIR` | Diretório alternativo para `config.json` e `history.sqlite3` |
| `SSL_CERT_FILE` | Repassada ao yt-dlp se já existir; o host não sobrescreve |

Não há configuração de proxy, cookies, user-agent ou limite de velocidade nesta versão.
