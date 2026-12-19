# Instalação no Windows (x64)

O Vydra suporta Windows x64 via host Native Messaging em Rust e registro em `HKCU` — **sem privilégios de administrador**. O fluxo abaixo instala a extensão e o host, preserva dados existentes e pode ser revertido com o desinstalador.

> Status de validação: a implementação Windows está coberta por testes unitários de plataforma e pelo workflow do CI (`windows-latest`, alvo `x86_64-pc-windows-msvc`), que **ainda não foi executado/verificado neste trabalho**. Os testes de retomada de ponta a ponta (`smoke-test-resume.py`) são propositalmente ignorados no Windows; a validação manual em uma máquina Windows deve ser feita antes de considerar o suporte "validado", conforme [testes.md](testing.md).

## Requisitos

- Windows 10 ou 11 **x64**.
- Google Chrome (ou Chromium/Edge compatível com Native Messaging) atualizado.
- [yt-dlp](https://github.com/yt-dlp/yt-dlp) — obrigatório.
- FFmpeg — necessário para combinar faixas separadas, remux e conversão de áudio.
- Para compilar: Rust estável com a toolchain **MSVC** (`rustup default stable-x86_64-pc-windows-msvc`) e **Build Tools para Visual Studio** com "Desktop development with C++" (o `rusqlite` usa `bundled`, que compila SQLite em C). Node.js 20+ para a extensão.

### Instalando dependências

Com **winget** (recomendado):

```powershell
winget install yt-dlp.yt-dlp
winget install Gyan.FFmpeg
```

Com **Chocolatey** (PowerShell como administrador apenas para instalar os programas):

```powershell
choco install yt-dlp ffmpeg
```

Confirme no PowerShell:

```powershell
yt-dlp --version
ffmpeg -version
```

Não é preciso adicionar yt-dlp/FFmpeg ao `PATH` do sistema. O host procura em:

1. pasta do próprio executável do host `%LOCALAPPDATA%\VideoDownloader\bin`;
2. `%LOCALAPPDATA%\VideoDownloader\bin` (pasta de instalação);
3. `%USERPROFILE%\.local\bin`, `%USERPROFILE%\.cargo\bin`;
4. shims do **scoop** (`%USERPROFILE%\scoop\shims`) e do **pyenv-win**;
5. `%LOCALAPPDATA%\Microsoft\WinGet\Links` (winget) e `%ProgramData%\chocolatey\bin` (Chocolatey);
6. entradas do `PATH` herdado do Chrome/Windows.

Também é possível fixar caminhos absolutos em `config.json` (`ytDlpPath`, `ffmpegPath`); um caminho configurado inválido gera erro explícito em vez de cair silenciosamente para outra instalação.

## 1. Compilar a extensão

```powershell
cd extension
npm install
npm run build
```

O build gera `extension\dist` com `index.html`, `manager.html`, `background.js` e `content.js`.

## 2. Carregar no Chrome e copiar o ID

1. Abra `chrome://extensions`.
2. Ative **Modo do desenvolvedor**.
3. Clique em **Carregar sem compactação** e selecione `extension\dist`.
4. Copie o **ID** da extensão (32 letras de `a` a `p`).

## 3. Instalar o host

No PowerShell, a partir da raiz do repositório:

```powershell
cd native\scripts
.\install-windows.ps1 <ID_DA_EXTENSAO>
```

Se a política de execução bloquear o script:

```powershell
powershell -ExecutionPolicy Bypass -File .\install-windows.ps1 <ID_DA_EXTENSAO>
```

O script:

1. compila o host em release (`cargo build --release --locked`) ou usa `-Binary <caminho>`;
2. copia `video-downloader-host.exe` para `%LOCALAPPDATA%\VideoDownloader\bin`;
3. executa `video-downloader-host.exe --install-host <ID>`, que grava o manifesto em `%LOCALAPPDATA%\VideoDownloader\manifests\com.pedro.videodownloader.json` e cria a chave:

```text
HKEY_CURRENT_USER\Software\Google\Chrome\NativeMessagingHosts\com.pedro.videodownloader
```

com o valor padrão apontando para o manifesto. O manifesto contém `"path"` absoluto do executável, `"type": "stdio"` e `"allowed_origins": ["chrome-extension://<ID>/"]`.

Opções úteis:

```powershell
.\install-windows.ps1 <ID> -Binary .\video-downloader-host.exe   # binário já compilado
.\install-windows.ps1 <ID> -NoBuild                               # exige target\release\video-downloader-host.exe
.\install-windows.ps1 -Status                                     # diagnóstico em JSON
```

## 4. Reiniciar o Chrome e verificar

1. Feche **todas** as janelas do Chrome.
2. Reabra o Chrome e a extensão.
3. Abra o popup. O status deve mostrar **Conectado**.
4. Em caso de falha, rode o diagnóstico:

```powershell
& "$env:LOCALAPPDATA\VideoDownloader\bin\video-downloader-host.exe" --check
.\install-windows.ps1 -Status
```

`--check` devolve JSON com versões, caminhos encontrados, diretório de downloads gravável e caminhos de configuração/histórico.

## 5. Atualizar

Repita o passo 3 com o mesmo ID. O instalador substitui o `.exe` e regrava manifesto/registro. `config.json`, `history.sqlite3`, logs, locks e downloads existentes são preservados.

## 6. Desinstalar

```powershell
cd native\scripts
.\uninstall-windows.ps1
```

O desinstalador remove:

- a chave `HKCU\Software\Google\Chrome\NativeMessagingHosts\com.pedro.videodownloader`;
- o manifesto;
- `video-downloader-host.exe`.

E **preserva**:

- `config.json`;
- `history.sqlite3` (incluindo downloads interrompidos);
- logs e locks;
- todos os arquivos baixados.

Para manter também o executável: `.\uninstall-windows.ps1 -KeepBinary`. Para apenas diagnosticar: `.\uninstall-windows.ps1 -Status`.

## Estrutura instalada

```text
%LOCALAPPDATA%\VideoDownloader\
├── bin\video-downloader-host.exe
├── manifests\com.pedro.videodownloader.json
├── config.json
├── history.sqlite3
├── locks\<id>.lock
└── (logs, se gerados)
```

Os downloads vão para `%USERPROFILE%\Downloads\VideoDownloader` por padrão; o diretório pode ser alterado nas configurações ou em `config.json`.

## Instalação silenciosa / pacote

O release do GitHub publica `vydra-native-windows-x64-vX.Y.Z.zip` contendo:

```text
video-downloader-host.exe
install-windows.ps1
uninstall-windows.ps1
```

Depois de extrair, execute o instalador com o ID da extensão. Nenhum arquivo precisa ser copiado manualmente.

## Problemas comuns

Veja [windows-troubleshooting.md](windows-troubleshooting.md).
