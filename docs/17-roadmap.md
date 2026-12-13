# 17 — Roadmap

Itens abaixo são ideias de evolução, não compromissos. Nada aqui está implementado na 0.2.0.

## Prioridade alta

### Fila persistente / daemon

**Problema:** o host morre quando o Chrome encerra a porta Native Messaging; downloads ativos são interrompidos.

**Opções:**

- app de menu bar (Swift/Rust) com fila persistente e IPC;
- host que detecta EOF e continua em background, com reconexão posterior;
- agente `launchd` + fila SQLite.

Requer repensar segurança (quem pode se conectar ao daemon) e o protocolo de reconexão. Ver [ADR 0001](adr/0001-native-messaging-com-porta-persistente.md).

### Retomada de downloads

Integrar `--continue` do yt-dlp com estado persistido, validando arquivo parcial e URL. Hoje cancelar significa recomeçar.

### Testes de interface

Adicionar `@vue/test-utils` + ambiente DOM para testar:

- estados do popup;
- seleção de qualidade/contêiner;
- cancelamento;
- formulários de configuração;
- mensagens de erro.

### ID estável da extensão

Adicionar uma chave pública `key` ao manifesto para que o ID não dependa do caminho da pasta. Isso simplifica a instalação e evita reinstalar o host ao mover o projeto. A chave precisa ser gerada e protegida.

## Prioridade média

### Importação explícita de cookies

Para conteúdo que o usuário já acessa legitimamente, permitir escolher um arquivo `cookies.txt` exportado manualmente (nunca captura automática). Requer aviso claro de risco e armazenamento seguro.

### Legendas e playlists

- escolha de legendas e idioma;
- confirmação explícita antes de baixar playlist;
- limite de itens.

### Limpeza de arquivos temporários

Remover `.part`, `.ytdl` e fragmentos após falha de merge, com confirmação do usuário.

### Retentativas

Política configurável para falhas transitórias de rede, com limite e backoff. Não repetir erros permanentes (DRM, URL não suportada).

### Limite de velocidade

Expor `--limit-rate` nas configurações.

### Limpar histórico completo

Botão com confirmação para apagar todos os registros (sem tocar nos arquivos).

## Prioridade baixa

### Empacotamento e assinatura

- binário universal (Intel + Apple Silicon);
- assinatura/notarização;
- instalador `.pkg`;
- instruções para distribuição privada.

### Suporte a Windows/Linux

O host já tem paths e `open_path` condicionais, mas não há validação, instalador nem testes nessas plataformas.

### Internacionalização

Extrair textos para pt-BR/en-US. Hoje a interface é somente pt-BR.

### Tema claro

O design é deliberadamente escuro. Um tema claro exigiria revisão de tokens e contraste.

### Diagnóstico na interface

Exibir avisos do host (como fallback para SQLite em memória) no gerenciador em vez de apenas no stderr.

### Detecção de runtime JavaScript

Detectar Deno/Node e orientar o usuário antes de uma extração que sabidamente exige runtime.

### Perfis por site

Preferências de formato por domínio (ex.: sempre áudio no site X).

## Dívida técnica conhecida

- Sem migrações versionadas no SQLite.
- Sem testes visuais/acessibilidade.
- Sem cobertura do service worker com mocks de Chrome.
- Sem verificação de atualização do yt-dlp.
- Cache de downloads no `chrome.storage.local` pode acumular até 100 itens.
- O content script é injetado em todas as páginas HTTP/HTTPS, sem lista de sites permitidos.
- `all_frames: false` limita players em iframes.

## Segurança — não fazer

- Desativar verificação TLS.
- Executar comandos com shell.
- Capturar cookies automaticamente.
- Contornar DRM/paywall.
- Enviar URLs/histórico para serviços remotos sem ação explícita do usuário.
