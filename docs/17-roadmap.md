# 17 — Roadmap

Itens abaixo são ideias de evolução, não compromissos. O que já foi entregue está em [changelog.md](changelog.md).

## Entregue nesta evolução

- **Retomada de downloads (P0):** estado persistido no SQLite, workers destacados, lock por download, recuperação automática no startup, `yt-dlp --continue --part`, detecção de `Range`, ações de pausa/retomada/reinício/remoção e UI por estado. Ver [download-resume.md](download-resume.md).
- **Windows x64 (P2):** camada `platform.rs`, Native Messaging com registro HKCU, descoberta de yt-dlp/FFmpeg, instalador/desinstalador PowerShell e build `x86_64-pc-windows-msvc` no CI/release. Ver [windows-installation.md](windows-installation.md).
- **Migrações SQLite versionadas:** schema v2 com `user_version` e `ALTER TABLE` idempotente.

## Prioridade alta

### Validação real no Windows

O código tem testes unitários de plataforma e o workflow do CI está configurado para compilar/testar, mas falta executar em uma máquina Windows:

- instalação/desinstalação e registro HKCU;
- Chrome abrindo a porta nativa;
- yt-dlp/FFmpeg via winget/scoop/Chocolatey;
- pausa, retomada e reboot com `.part`;
- `taskkill /T` encerrando a árvore do worker.

### Testes de interface

Adicionar `@vue/test-utils` + ambiente DOM para testar:

- estados do popup;
- seleção de qualidade/contêiner;
- pausa/retomada/reinício/remoção;
- formulários de configuração;
- mensagens de erro.

### ID estável da extensão

Adicionar uma chave pública `key` ao manifesto para que o ID não dependa do caminho da pasta. Isso simplifica a instalação e evita reinstalar o host ao mover o projeto. A chave precisa ser gerada e protegida.

### Teste de integração no Windows

Criar um equivalente ao `smoke-test-resume.py` para Windows, usando processos/job objects em vez de sinais POSIX, ou adaptar o teste para PowerShell.

## Prioridade média

### Importação explícita de cookies

Permitir escolher um arquivo `cookies.txt` exportado manualmente (nunca captura automática). Requer aviso claro de risco e armazenamento seguro.

### Legendas e playlists

- escolha de legendas e idioma;
- confirmação explícita antes de baixar playlist;
- limite de itens.

### Limpeza de temporários órfãos

Hoje `restart`/`remove` apagam apenas temporários conhecidos dentro do diretório de saída. Falta uma rotina para `.part`/`.ytdl`/fragmentos antigos de linhas já removidas, com confirmação do usuário.

### Retentativas

Política configurável para falhas transitórias de rede, com limite e backoff. Não repetir erros permanentes (DRM, URL não suportada).

### Limite de velocidade

Expor `--limit-rate` nas configurações.

### Limpar histórico completo

Botão com confirmação para apagar todos os registros (sem tocar nos arquivos).

### Diagnóstico na interface

Exibir avisos do host (SQLite em memória, worker órfão, dependência ausente) no gerenciador, não apenas no stderr.

## Prioridade baixa

### Empacotamento e assinatura

- assinatura/notarização macOS;
- instalador `.pkg`/MSI opcional;
- instruções para distribuição privada.

### Linux

O workflow do CI está configurado para Linux, mas não há instalador validado nem teste com Chrome real. Adicionar script de instalação e documentação equivalente.

### Internacionalização

Extrair textos para pt-BR/en-US. Hoje a interface é somente pt-BR.

### Tema claro

O design é deliberadamente escuro. Um tema claro exigiria revisão de tokens e contraste.

### Detecção de runtime JavaScript

Detectar Deno/Node e orientar o usuário antes de uma extração que sabidamente exige runtime.

### Perfis por site

Preferências de formato por domínio (ex.: sempre áudio no site X).

## Dívida técnica conhecida

- Sem testes visuais/acessibilidade.
- Sem cobertura do service worker com mocks de Chrome.
- Sem verificação de atualização do yt-dlp.
- Cache de downloads no `chrome.storage.local` pode acumular até 100 itens.
- O content script é injetado em todas as páginas HTTP/HTTPS, sem lista de sites permitidos.
- `all_frames: false` limita players em iframes.
- `smoke-test-resume.py` usa sinais POSIX e é ignorado no Windows.
- Workers usam `std::fs::File::try_lock`; em sistemas de arquivos de rede o lock pode se comportar de forma diferente.

## Segurança — não fazer

- Desativar verificação TLS.
- Executar comandos com shell.
- Capturar cookies automaticamente.
- Contornar DRM/paywall.
- Enviar URLs/histórico para serviços remotos sem ação explícita do usuário.
