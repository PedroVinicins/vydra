# 03 — Instalação

## Requisitos

- macOS 12+ (validado) ou Windows 10/11 x64 (implementado; veja [windows-installation.md](windows-installation.md)) com Google Chrome 110 ou superior.
- Linux compila e passa nos testes, mas não tem instalador validado.
- Node.js 20+ e npm.
- Rust estável (`rustup`) para compilar o host.
- `yt-dlp` instalado.
- FFmpeg instalado (necessário para combinar faixas separadas, remux e conversão de áudio).

Exemplo com Homebrew:

```bash
brew install yt-dlp ffmpeg
```

Confirme:

```bash
yt-dlp --version
ffmpeg -version
```

O host também procura binários em `~/.local/bin`, `~/.cargo/bin`, `/opt/homebrew/bin`, `/usr/local/bin`, `/usr/bin`, `/bin` e no `PATH` herdado do Chrome. No Windows, a descoberta cobre a pasta do host, `%LOCALAPPDATA%\VideoDownloader\bin`, scoop, pyenv-win, WinGet Links, Chocolatey e `PATH` — veja [windows-installation.md](windows-installation.md).

## 1. Compilar a extensão

```bash
cd extension
npm install
npm run build
```

O build executa `vue-tsc --noEmit`, gera o bundle principal (`index.html`, `manager.html`, `background.js`) e depois compila `src/content/index.ts` como IIFE em `dist/content.js`.

## 2. Carregar no Chrome

1. Abra `chrome://extensions`.
2. Ative **Modo do desenvolvedor**.
3. Clique em **Carregar sem compactação**.
4. Selecione a pasta `extension/dist` (não `extension/`).
5. Copie o **ID** exibido no cartão da extensão.

O ID é derivado do caminho da pasta sem uma chave fixa no manifesto, então pode mudar se a pasta for movida ou se a extensão for recarregada em outro caminho. Se mudar, registre o host novamente.

## 3. Instalar o host nativo

```bash
cd native
chmod +x scripts/install-macos.sh
./scripts/install-macos.sh SEU_ID_DE_32_CARACTERES
```

O script:

1. valida o ID (`^[a-p]{32}$`);
2. compila o host em modo release (ou instala um binário existente com `--binary`);
3. grava `~/Library/Application Support/Google/Chrome/NativeMessagingHosts/com.pedro.videodownloader.json`;
4. aponta `path` para o binário instalado;
5. executa `--check` e mostra o relatório de dependências.

### Instalar a partir de uma release

A release publica `vydra-native-macos-universal-vX.Y.Z.zip`, compatível com
Intel e Apple Silicon. Extraia o ZIP e execute o instalador incluído, passando
o caminho do binário dentro da pasta `universal`:

```bash
./universal/install-macos.sh SEU_ID_DA_EXTENSAO \
  --binary ./universal/video-downloader-host
```

O script copia o host para
`~/Library/Application Support/VideoDownloader/bin/`, para que ele não dependa
do local temporário onde o ZIP foi extraído. O binário precompilado não é
assinado/notarizado nesta versão; se o macOS impedir a execução, compile da
fonte conforme a seção anterior.

Opções auxiliares:

```bash
./scripts/install-macos.sh --status
./scripts/install-macos.sh --uninstall
```

### Windows

Em PowerShell, use `native/scripts/install-windows.ps1 <ID>`; ele compila/copia o host, grava o manifesto em `%LOCALAPPDATA%\VideoDownloader\manifests` e cria a chave HKCU do Chrome. Passo a passo completo em [windows-installation.md](windows-installation.md).

## 4. Reiniciar o Chrome

Feche **todas** as janelas do Chrome e abra novamente. Manifestos de Native Messaging são lidos na inicialização do navegador.

Depois:

1. recarregue a extensão em `chrome://extensions` (botão **Atualizar**);
2. abra o popup;
3. o selo no topo deve mostrar **Conectado**.

Se aparecer **Desconectado**, consulte [16 — Solução de problemas](16-solucao-de-problemas.md).

## 5. Atualizar o host após mudanças

```bash
cd native
cargo build --release
./scripts/install-macos.sh SEU_ID
```

Não é necessário reinstalar a extensão, mas reinicie o Chrome para encerrar processos antigos do host.

## Desenvolvimento da extensão

Para iterar na interface:

```bash
cd extension
npm run dev
```

O servidor Vite abre o popup no navegador comum, mas `chrome.runtime.connectNative`, `chrome.tabs` e `chrome.scripting` só existem no contexto da extensão carregada no Chrome. Para testar o fluxo real, use `npm run build` e recarregue `dist`.

## Testes

```bash
cd extension && npm test
cd ../native && cargo test
```

## Desinstalação

1. Remova a extensão em `chrome://extensions`.
2. Remova o host:

```bash
cd native
./scripts/install-macos.sh --uninstall
```

No Windows:

```powershell
cd native\scripts
.\uninstall-windows.ps1
```

3. Opcionalmente remova os dados locais:
   - macOS: `~/Library/Application Support/VideoDownloader/`
   - Windows: `%LOCALAPPDATA%\VideoDownloader\`
   - downloads: a pasta configurada (padrão `~/Downloads/VideoDownloader/` ou `%USERPROFILE%\Downloads\VideoDownloader`)

A remoção do host não apaga configuração, banco nem arquivos baixados. No Windows, os workers ativos devem terminar ou ser encerrados antes da remoção do executável.
