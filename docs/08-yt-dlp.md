# 08 — yt-dlp

O yt-dlp é o componente que interpreta páginas e baixa a mídia. O host não reimplementa extratores; ele monta argumentos seguros e interpreta a saída.

## Resolução do executável

Ordem:

1. caminho configurado em `ytDlpPath` (se inválido, erro explícito — não há fallback silencioso);
2. pasta do executável do host;
3. `<config_dir>/bin` (`~/Library/Application Support/VideoDownloader/bin` no macOS, `%LOCALAPPDATA%\VideoDownloader\bin` no Windows);
4. diretórios do usuário (`~/.local/bin`, `~/.cargo/bin`, shims de pyenv/scoop);
5. gerenciadores de pacote (Homebrew em `/opt/homebrew/bin` e `/usr/local/bin`; WinGet Links e Chocolatey no Windows);
6. `PATH` herdado;
7. diretórios do sistema (`/usr/bin`, `/bin`, `/usr/sbin`, `/sbin`) no Unix.

O Chrome costuma iniciar o host com `PATH` reduzido (`/usr/bin:/bin`), por isso a lista explícita é importante. A implementação fica em `platform.rs` e não assume que yt-dlp/FFmpeg estão no `PATH` do Chrome.

## Python e o PATH do Chrome

O `yt-dlp` instalado como zipapp costuma começar com:

```python
#!/usr/bin/env python3
```

O Chrome inicia o host com um `PATH` reduzido (frequentemente apenas
`/usr/bin:/bin`). Nesse cenário, `env python3` encontra o Python antigo do
sistema (3.9 no macOS), e o yt-dlp encerra com:

```text
ImportError: You are using an unsupported version of Python.
Only Python versions 3.11 and above are supported by yt-dlp
```

Para evitar isso, o host define o `PATH` dos processos filhos com esta
prioridade:

1. `~/.local/bin`
2. `~/.cargo/bin`
3. `~/.pyenv/shims` e `$PYENV_ROOT/shims`
4. `/opt/homebrew/bin`
5. `/usr/local/bin`
6. o `PATH` herdado
7. `/usr/bin`, `/bin`, `/usr/sbin`, `/sbin`

Assim, um Python 3.11+ instalado em `/usr/local/bin` ou no Homebrew vence o
Python antigo de `/usr/bin`. No Windows, a lista equivalente inclui a pasta do
host, scoop, pyenv-win, WinGet e Chocolatey. Se nenhum interpretador compatível
existir, o erro é traduzido para uma mensagem acionável. A verificação pode ser feita com:

```bash
cd native
env -i HOME="$HOME" PATH=/usr/bin:/bin \
  ./target/debug/video-downloader-host --check
```

O campo `ytDlp.available` deve ser `true` mesmo com o `PATH` mínimo.

## Extração

```bash
yt-dlp --no-playlist --no-warnings -J -- <URL>
```

- `--no-playlist` evita baixar uma playlist inteira sem intenção.
- `-J` produz um JSON único com metadados e formatos.
- `--` separa opções da URL, impedindo que uma URL seja interpretada como flag.
- Timeout: 120 s.

O parser em `formats.rs`:

- descarta formatos sem vídeo/áudio utilizáveis;
- ordena por altura e score;
- limita a lista de formatos a 60 itens;
- detecta DRM;
- cria a opção “Melhor qualidade” com `bestvideo*+bestaudio/best` quando aplicável;
- cria uma opção por altura (ex.: `1080p`, `1080p60`);
- cria opção “original” para arquivos diretos sem resolução informada;
- cria opção de áudio quando só há faixa de áudio;
- calcula `needsMerging` quando vídeo e áudio estão separados e não há progressivo na altura máxima;
- retorna `notice` para listas vazias, DRM ou transmissão ao vivo.

## Download

```bash
yt-dlp \
  --no-playlist \
  --newline \
  --progress --progress-delta 1 \
  --no-warnings \
  --no-simulate \
  --windows-filenames \
  --continue --part \
  --progress-template 'download:@@PROGRESS@@%(progress)j' \
  --print 'before_dl:@@DEST@@%(filename)s' \
  --print 'after_move:@@FILE@@%(filepath)s' \
  --paths <pasta> \
  --output '%(title).150B [%(id)s].%(ext)s' \
  --format '<seletor>' \
  [--merge-output-format mp4 --remux-video mp4] \
  [--extract-audio --audio-format mp3 --audio-quality 0] \
  [--ffmpeg-location <caminho>] \
  -- <URL>
```

Pontos importantes:

- Sem shell: cada argumento é passado separadamente.
- `--newline` garante uma linha por atualização.
- `--progress-delta 1` evita spam de progresso.
- `--no-simulate` força o download real; sem ele, `--print` poderia apenas simular.
- `--continue --part` reaproveita `.part`/fragmentos; em download novo são no-op.
- `@@PROGRESS@@`, `@@DEST@@` e `@@FILE@@` são marcadores internos; linhas sem marcador são ignoradas.
- `before_dl` revela o destino **antes** da transferência, permitindo localizar o `.part` mesmo se o processo for morto.
- Se o servidor recusar `Range`, o próprio yt-dlp reinicia a transferência do zero (não corrompe o arquivo).
- `--paths` e `--output` mantêm os arquivos na pasta configurada.
- `%(title).150B` limita o nome e `--windows-filenames` evita caracteres problemáticos.

## Progresso

Exemplo de linha real:

```text
@@PROGRESS@@{"status":"downloading","downloaded_bytes":1024,"total_bytes":10469273,"speed":512000.0,"eta":18,"filename":"video.mp4","_percent":0.00978}
```

O worker:

1. remove o marcador;
2. desserializa o JSON;
3. usa `total_bytes` ou `total_bytes_estimate`;
4. calcula o percentual por bytes baixados/total (mais confiável que `_percent` em alguns casos);
5. converte `eta` para inteiro de segundos;
6. grava progresso, `.part` e velocidade no SQLite.

O host/monitor lê o banco e emite `DOWNLOAD_PROGRESS`/`DOWNLOAD_STATE` para a extensão. Quando o status do yt-dlp é `finished`, o estado interno passa para `processing` até o merge/conversão terminar.

## Detecção de Range/retomada

`range_unsupported` reconhece mensagens como:

- `Unable to resume`;
- `server doesn't support Range requests`;
- `HTTP Error 416` (Range não satisfatório).

Nesses casos o worker grava `restart_required` e `resumeSupported=false` antes de publicar o estado; a UI oferece **Reiniciar**, não **Retomar**.

## Arquivo final

A linha:

```text
@@FILE@@/caminho/absoluto/video.mp4
```

marca o caminho final. Como fallback, o host também reconhece linhas antigas:

- `[download] Destination: ...`
- `[Merger] Merging formats into ...`
- `[ExtractAudio] Destination: ...`

O caminho e o tamanho são gravados no histórico em `completed`.

## Erros amigáveis

`friendly_yt_dlp_error` traduz padrões comuns:

| Trecho | Mensagem |
| --- | --- |
| `certificate_verify_failed` | Falha de certificado TLS; corrija o Python/yt-dlp |
| `sign in to confirm` / `login required` | O site exige autenticação |
| `drm` | Conteúdo protegido por DRM |
| `unsupported url` | URL não suportada; tente a página ou um arquivo direto |
| `private video` / `unavailable` | Vídeo privado ou indisponível |

Outros erros exibem a última linha relevante do stderr do yt-dlp.

## TLS no macOS

Algumas instalações do Python não encontram o bundle de certificados quando iniciadas pelo Chrome. O host define `SSL_CERT_FILE=/etc/ssl/cert.pem` **somente se**:

- a variável ainda não estiver definida; e
- o arquivo existir.

Isso mantém a verificação TLS ligada. Nunca use `--no-check-certificate` como solução.

## Runtime JavaScript

Alguns desafios do YouTube exigem um runtime JavaScript externo (por exemplo, Deno). O yt-dlp informa isso no erro. O projeto não instala runtimes automaticamente e não esconde a falha.

## Cookies e autenticação

Não há captura, exportação ou importação de cookies nesta versão. Conteúdo que exige sessão autenticada não é baixado. Isso é intencional por segurança e está no [roadmap](17-roadmap.md).
