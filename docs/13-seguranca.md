# 13 — Segurança

Este documento descreve as proteções implementadas e os limites conhecidos. Ele não é uma auditoria independente.

## Modelo de ameaças resumido

Ativos a proteger:

- a máquina do usuário e a rede local;
- arquivos e pastas fora da pasta de downloads;
- credenciais e sessões do navegador;
- integridade dos arquivos baixados;
- privacidade do histórico.

Ameaças consideradas:

- URL maliciosa tentando acessar `localhost`, roteador, metadados de nuvem ou rede interna (SSRF);
- parâmetros de formato usados para injetar opções no yt-dlp;
- injeção de comando via shell;
- escrita/abertura de caminhos arbitrários;
- extensão maliciosa tentando falar com o host nativo;
- conteúdo DRM/protegido;
- logs vazando dados no stdout do protocolo.

## Native Messaging

O manifesto instalado contém:

```json
"allowed_origins": ["chrome-extension://<ID_DA_EXTENSAO>/"]
```

Somente a extensão registrada pode abrir a porta. O nome do host é `com.pedro.videodownloader`.

O host não abre portas de rede, não escuta sockets e não aceita conexões externas.

## Sem shell

Nenhum processo é executado por `sh -c`, `bash -c` ou equivalente. O host usa `std::process::Command` com argumentos separados. URLs são passadas após `--` para não serem interpretadas como flags.

## Validação de URLs e SSRF

`url_policy.rs` aplica:

### Sintaxe

- somente `http` e `https`;
- comprimento máximo de 2048 caracteres;
- rejeição de usuário/senha embutidos;
- host obrigatório.

### Hosts

Bloqueados exatamente:

- `localhost`, `metadata`, `instance-data`, `metadata.google.internal`.

Bloqueados por sufixo:

- `.localhost`, `.local`, `.internal`, `.home.arpa`, `.localdomain`, `.lan`.

Hosts de rótulo único (`intranet`, `router`) são rejeitados.

### IPv4

Bloqueados: privados (`10/8`, `172.16/12`, `192.168/16`), loopback, link-local (`169.254/16`), não especificados, multicast, broadcast, documentação, `0.0.0.0/8`, CGNAT (`100.64/10`), `192.0.0.0/24`, benchmark (`198.18/15`) e `224/3`.

### IPv6

Bloqueados: loopback, não especificado, multicast, unique local (`fc00::/7`), link-local (`fe80::/10`), IPv4 mapeado (validado como IPv4), documentação (`2001:db8::/32`), 6to4, Teredo e NAT64.

### DNS

Para nomes de domínio, o host resolve o host na porta efetiva e rejeita se **qualquer** endereço retornado for interno. Isso impede um domínio público de apontar diretamente para `127.0.0.1`.

### Limitação: DNS rebinding / TOCTOU

A validação e a conexão feita pelo yt-dlp são momentos diferentes. Um atacante que controle o DNS pode responder com um IP público na validação e outro interno na conexão. Mitigar completamente exigiria resolver e fixar o IP usado pelo cliente ou executar o yt-dlp em sandbox de rede. Isso **não** está implementado e está registrado no [ADR 0003](adr/0003-validacao-de-urls-e-ssrf.md).

## Validação de argumentos

### Seletor de formato

- tamanho máximo de 200 caracteres;
- não pode começar com `-`;
- não pode conter `--`;
- não pode conter espaços;
- allowlist de caracteres: alfanuméricos, `_ . + - : / * [ ] ( ) = < > ? ,`.

Isso impede injeção de flags adicionais.

### Contêiner e áudio

- contêiner: `mp4`, `webm`, `mkv`, `original`;
- áudio: `mp3`, `m4a`, `wav`, `original`;
- mutuamente exclusivos.

## Caminhos

- A pasta de downloads é criada e testada antes do uso.
- `OPEN_LOCATION` com caminho explícito exige que o alvo esteja contido na pasta de downloads (comparação canônica com fallback lexical).
- A extensão não escolhe nomes de arquivo; o yt-dlp usa `--paths` e `--output`.
- Não há operação de exclusão de arquivo no protocolo.

## Processos filhos

- Pausa/cancelamento gravam o estado no SQLite antes de encerrar a árvore de processos (`SIGTERM` no grupo no Unix; `taskkill /T /F` no Windows).
- Timeout de 120 s na extração e 10 s na verificação de binário.
- stdout/stderr são lidos em threads separadas para evitar deadlock por buffer cheio.
- O host não executa comandos fornecidos pela página; apenas URLs e seletores validados.

## DRM e controles de acesso

- `hasDrm` é detectado a partir do yt-dlp e de `mediaKeys`.
- A UI avisa e desencoraja/recusa o download de conteúdo protegido.
- Não há implementação de contorno de DRM, paywall, autenticação ou captura de cookies.

## Logs

- Logs vão apenas para stderr.
- stdout é reservado ao protocolo.
- O histórico não é logado.
- Erros do yt-dlp podem conter URLs; evite compartilhar o terminal sem revisar.

## Extensão

Permissões declaradas:

| Permissão | Motivo |
| --- | --- |
| `activeTab` | Ler a aba ativa após ação do usuário |
| `nativeMessaging` | Abrir a porta com o host |
| `scripting` | Reinjetar `content.js` em abas abertas antes da instalação |
| `storage` | Cache local de downloads |
| `host_permissions` HTTP/HTTPS | Injetar o content script e consultar abas |

O content script roda em todas as páginas HTTP/HTTPS. Ele não lê campos de formulário, não envia dados de página e não faz requisições de rede.

O cache em `chrome.storage.local` contém metadados de downloads (título, URL, caminho, estado). Fica no perfil do Chrome.

## Dados e privacidade

- Sem telemetria, analytics ou backend.
- URLs são enviadas apenas ao yt-dlp, que faz a requisição ao site de origem.
- Histórico e configuração ficam em `~/Library/Application Support/VideoDownloader/`.
- O projeto não acessa cookies, senhas ou o cofre do Chrome.

## Recomendações ao usuário

- Baixe apenas conteúdo próprio ou autorizado.
- Mantenha yt-dlp e FFmpeg atualizados.
- Não execute o host com `sudo`.
- Revise caminhos configurados antes de abrir pastas.
- Se compartilhar logs, remova URLs e caminhos pessoais.
