<div align="center">

# Vydra

### Seus downloads de mídia. Locais, organizados e sob seu controle.

Extensão para Chrome + aplicativo nativo para macOS e Windows x64, com **yt-dlp**, **FFmpeg** e Rust.

[Instalação](#instalação) · [Como usar](#como-usar) · [Segurança](#segurança-e-uso-responsável) · [Documentação](docs/README.md) · [Reportar problema](https://github.com/PedroVinicins/vydra/issues)

![Chrome Manifest V3](https://img.shields.io/badge/Chrome-Manifest%20V3-4285F4?logo=googlechrome&logoColor=white)
![Vue 3](https://img.shields.io/badge/Vue-3-42b883?logo=vuedotjs&logoColor=white)
![Rust](https://img.shields.io/badge/Host-Rust-DEA584?logo=rust&logoColor=black)
![Plataforma](https://img.shields.io/badge/plataforma-macOS%20%7C%20Windows%20x64-111111?logo=apple&logoColor=white)
![Versão](https://img.shields.io/github/v/release/PedroVinicins/vydra?display_name=tag&label=vers%C3%A3o)

</div>

---

Vydra ajuda você a detectar mídia em uma página, analisar as opções reais de qualidade e organizar downloads em uma fila. A extensão conversa com um host nativo no seu computador; o processamento acontece localmente com o yt-dlp e, quando necessário, FFmpeg.

> **Uso responsável:** baixe apenas conteúdo próprio ou para o qual você tem autorização. O Vydra não contorna DRM, paywalls, autenticação ou outros controles de acesso.

## O que você pode fazer

- **Detectar mídia** em elementos HTML5, links, metadados e recursos carregados pela página.
- **Analisar uma URL** manualmente e consultar formatos e qualidades disponíveis no yt-dlp.
- **Escolher vídeo ou áudio:** MP4, WebM, MKV ou formato original; MP3, M4A, WAV ou original.
- **Acompanhar downloads** com progresso, velocidade e estimativa de conclusão; pausar, retomar, reiniciar, cancelar ou remover.
- **Sobreviver a interrupções:** fechar o Chrome, reiniciar o host ou o computador não perde o progresso quando o servidor aceita `Range`.
- **Organizar seu histórico** e abrir arquivos no Finder/Explorer. Excluir um registro do histórico **não** apaga o arquivo.
- **Configurar** pasta de destino, caminhos de dependências, formato padrão e downloads simultâneos.

A extensão inclui um popup para ações rápidas e uma página de gerenciador para downloads, histórico, configurações e diagnóstico.

## Instalação

> O Vydra ainda não está publicado na Chrome Web Store. Instale a versão da aba **Releases** ou compile o projeto. Há builds para macOS (universal) e Windows x64; o suporte Windows está implementado e compilado no CI, mas ainda não foi validado manualmente em uma máquina Windows.

### Requisitos

- macOS 12+ ou Windows 10/11 x64, com Google Chrome 110 ou superior.
- [yt-dlp](https://github.com/yt-dlp/yt-dlp) instalado.
- FFmpeg para combinar faixas separadas, remuxar ou converter áudio.
- Para compilar da fonte: Node.js 20+, npm e Rust estável.

Com Homebrew:

```bash
brew install yt-dlp ffmpeg
```

### 1. Obtenha a extensão

**Da release:** baixe `vydra-extension-vX.Y.Z.zip` na página [Releases](https://github.com/PedroVinicins/vydra/releases) e extraia o arquivo. A pasta `dist` extraída será carregada no Chrome.

**Da fonte:**

```bash
git clone https://github.com/PedroVinicins/vydra.git
cd vydra/extension
npm ci
npm run build
```

A pasta para carregar será `extension/dist`.

### 2. Carregue no Chrome

1. Abra `chrome://extensions` e ative **Modo do desenvolvedor**.
2. Clique em **Carregar sem compactação**.
3. Selecione a pasta `dist` (extraída do ZIP ou gerada pelo build).
4. Copie o ID da extensão exibido no cartão.

### 3. Instale o host nativo

**Compilando da fonte** — requer Rust:

```bash
cd vydra/native
./scripts/install-macos.sh SEU_ID_DA_EXTENSAO
```

O script compila o host e registra o Native Messaging no Chrome. Se você já baixou o binário universal da release, extraia o arquivo e passe o caminho com `--binary`:

```bash
./scripts/install-macos.sh SEU_ID_DA_EXTENSAO \
  --binary /caminho/extraido/universal/video-downloader-host
```

O binário da release é universal (Intel + Apple Silicon), mas ainda não é
assinado/notarizado. Se o macOS bloquear sua execução, compile o host da fonte
pelo primeiro método.

**No Windows x64** (PowerShell):

```powershell
cd vydra\native\scripts
.\install-windows.ps1 SEU_ID_DA_EXTENSAO
```

O instalador copia o host para `%LOCALAPPDATA%\VideoDownloader\bin`, grava o manifesto e registra a chave HKCU do Chrome, sem exigir administrador. Passo a passo, dependências e desinstalação em [Instalação no Windows](docs/windows-installation.md).

### 4. Reinicie o Chrome

Feche todas as janelas do Chrome e abra novamente. Recarregue a extensão em `chrome://extensions` e abra o popup. O indicador deve mostrar **Conectado**.

> O ID da extensão depende do local da pasta carregada. Se você mover a pasta e o ID mudar, registre o host novamente com o novo ID.

Para instruções detalhadas, opções de diagnóstico e remoção, consulte [Instalação](docs/03-instalacao.md), [Instalação no Windows](docs/windows-installation.md) e [Solução de problemas](docs/16-solucao-de-problemas.md).

## Como usar

1. Abra uma página com mídia e clique no ícone do Vydra.
2. Escolha uma fonte detectada ou cole uma URL HTTP/HTTPS.
3. Aguarde a análise e escolha uma qualidade e um formato.
4. Clique em **Baixar**; acompanhe o progresso no popup ou no gerenciador.
5. Abra o gerenciador para consultar o histórico, abrir a pasta ou ajustar configurações.

A detecção é uma heurística. Players que usam MSE/blob, iframes cross-origin ou exigem interação podem não expor uma URL direta; nesses casos, tente analisar a URL da página original.

## Privacidade e segurança

- Sem conta, telemetria ou backend do projeto: URL, histórico, configuração e arquivos ficam na sua máquina.
- O host aceita HTTP/HTTPS, bloqueia endereços locais/privados e valida novamente a URL antes de chamar o yt-dlp.
- Os processos são executados sem shell; seletores e formatos são validados.
- O host só aceita conexões da origem da extensão registrada no manifesto Native Messaging.
- O projeto não lê cookies nem tenta contornar autenticação ou DRM.

**Limitações importantes:** a proteção contra SSRF não elimina DNS rebinding entre a validação e a conexão do yt-dlp. Além disso, o host depende da porta Native Messaging; se o Chrome encerrar o service worker, downloads ativos podem ser interrompidos. Consulte [Segurança](docs/13-seguranca.md) e [Roadmap](docs/17-roadmap.md).

## Desenvolvimento

A branch `development` é a linha de trabalho. `main` contém versões publicadas; releases são criadas por tags `vX.Y.Z`.

```bash
# Frontend
cd extension
npm ci
npm run build
npm test

# Host nativo
cd ../native
cargo check
cargo test
cargo build --release
```

Testes manuais de integração (requerem yt-dlp e rede):

```bash
cd native
python3 scripts/smoke-test.py
python3 scripts/smoke-test-cancel.py
```

Veja [Contribuição](CONTRIBUTING.md) para o fluxo de branches e releases, e [Testes](docs/15-testes.md) para o escopo conhecido.

## Documentação

A documentação completa em português está em [`docs/README.md`](docs/README.md). Comece por:

- [Visão geral e arquitetura](docs/01-visao-geral.md) · [Instalação](docs/03-instalacao.md) · [Uso](docs/04-uso.md)
- [Protocolo](docs/06-protocolo.md) · [Segurança](docs/13-seguranca.md) · [Testes](docs/15-testes.md)
- [Solução de problemas](docs/16-solucao-de-problemas.md) · [Roadmap](docs/17-roadmap.md) · [ADRs](docs/README.md#decisões-arquiteturais-adrs)

## Licença

O pacote do host Rust declara licença MIT em `native/Cargo.toml`. A extensão e os demais materiais deste repositório não têm uma licença raiz separada definida nesta versão.
