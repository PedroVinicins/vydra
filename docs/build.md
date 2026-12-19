# Build

Como compilar, testar e empacotar o Vydra localmente e como o CI gera os artefatos de release.

## Pré-requisitos

| Ferramenta | Versão | Uso |
| --- | --- | --- |
| Rust estável | 1.80+ (CI usa `stable`) | Host nativo |
| Node.js | 20+ (CI usa 24) | Extensão |
| npm | incluído no Node | Dependências do frontend |
| Python 3 | 3.10+ | Testes de fumaça |
| yt-dlp | atual | Execução real |
| FFmpeg | atual | Merge/remux/áudio |

No macOS, `brew install rust node python yt-dlp ffmpeg`. No Windows, veja [windows-installation.md](windows-installation.md) (toolchain MSVC + Build Tools C++).

## Extensão

```bash
cd extension
npm install        # ou npm ci para builds reproduzíveis
npm run build      # typecheck + bundle + content script
npm test           # vitest
npm run typecheck  # apenas vue-tsc
npm run dev        # servidor Vite para desenvolvimento do popup
```

Saída: `extension/dist/` com `manifest.json`, `index.html`, `manager.html`, `background.js`, `content.js` e assets.

O build **falha** em erros de TypeScript. Carregue `extension/dist` no Chrome, nunca `extension/`.

## Host nativo

```bash
cd native
cargo build            # debug
cargo build --release  # release (LTO thin, strip)
cargo check
cargo test
cargo fmt
cargo clippy           # opcional; o CI não bloqueia por clippy
```

O binário fica em `native/target/debug/video-downloader-host` (ou `release/`). O SQLite é embutido via `rusqlite/bundled`; não há dependência de biblioteca do sistema.

### Perfis

`Cargo.toml` define para release: `lto = "thin"`, `strip = true`, `codegen-units = 1`. O binário resultante é autocontido (exceto runtime C do sistema; no Windows MSVC, o Visual C++ Redistributable).

## macOS universal

O release oficial usa dois alvos e `lipo`:

```bash
cd native
rustup target add x86_64-apple-darwin aarch64-apple-darwin
cargo build --release --locked --target x86_64-apple-darwin
cargo build --release --locked --target aarch64-apple-darwin
lipo -create \
  target/x86_64-apple-darwin/release/video-downloader-host \
  target/aarch64-apple-darwin/release/video-downloader-host \
  -output video-downloader-host
```

## Windows x64

Em uma máquina Windows com MSVC:

```powershell
rustup target add x86_64-pc-windows-msvc
cd native
cargo build --release --locked --target x86_64-pc-windows-msvc
```

Saída: `native\target\x86_64-pc-windows-msvc\release\video-downloader-host.exe`.

**Cross-compilação a partir de macOS/Linux não é suportada** para o alvo MSVC porque o `rusqlite/bundled` compila SQLite em C e precisa dos headers/SDK do Windows. O workflow do CI está configurado para compilar nativamente em `windows-latest`.

## Linux

```bash
cd native
cargo build --release --locked
```

O host é funcional em Linux (`$XDG_CONFIG_HOME/video-downloader`, manifesto em `~/.config/google-chrome/NativeMessagingHosts`), mas o projeto é validado principalmente em macOS e Windows. O workflow do CI está configurado para executar `cargo test` em `ubuntu-latest`.

## CI

`.github/workflows/ci.yml`:

- **frontend**: `npm ci`, `npm run build`, `npm test`;
- **native**: matriz `ubuntu-latest`, `macos-latest`, `windows-latest` com `cargo fmt --check`, `cargo check --locked` e `cargo test --locked`.

## Release

`.github/workflows/release.yml` dispara em tags `vX.Y.Z` (ou manualmente com a tag). O job macOS:

1. valida que `extension/package.json`, `extension/public/manifest.json` e `native/Cargo.toml` têm a mesma versão da tag;
2. roda build e testes de frontend e Rust;
3. compila os dois alvos macOS e cria o binário universal;
4. empacota:
   - `vydra-extension-vX.Y.Z.zip` (conteúdo de `extension/dist`);
   - `vydra-native-macos-universal-vX.Y.Z.zip` (binário + `install-macos.sh` + `Cargo.toml`/`Cargo.lock`);
   - `SHA256SUMS.txt`;
5. publica no GitHub Releases.

O job Windows (`needs: release`) repete build/testes e publica:

- `vydra-native-windows-x64-vX.Y.Z.zip` com `video-downloader-host.exe`, `install-windows.ps1` e `uninstall-windows.ps1`;
- `SHA256SUMS-windows.txt`.

### Checklist de release

1. Atualizar a versão nos três arquivos (`Cargo.toml`, `package.json`, `manifest.json`).
2. Rodar `cargo fmt`, `cargo test`, `npm run build`, `npm test` e o teste de fumaça.
3. Atualizar [changelog.md](changelog.md) e docs afetados.
4. Criar a tag e fazer push; acompanhar os dois jobs.
5. Verificar os artefatos e checksums publicados.

## Solução de problemas de build

| Sintoma | Causa provável | Ação |
| --- | --- | --- |
| `failed to run custom build command for libsqlite3-sys` | Sem compilador C/SDK | Instale Xcode CLT (macOS), `build-essential` (Linux) ou Build Tools C++ (Windows). |
| `linker 'link.exe' not found` no Windows | Toolchain não-MSVC ou Build Tools ausente | `rustup default stable-x86_64-pc-windows-msvc` e instale "Desktop development with C++". |
| `vue-tsc` falha | Erro de tipo | Corrija o tipo; o build não deve ser publicado com erro. |
| `npm ci` falha | `package-lock.json` desatualizado | Rode `npm install` e commite o lock. |
| `cargo test` falha em `deps::detects_real_yt_dlp_when_installed` | yt-dlp não instalado | O teste é tolerante quando o binário não existe; se falhar, verifique o PATH usado pelos testes. |
