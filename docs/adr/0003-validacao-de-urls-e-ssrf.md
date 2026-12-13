# ADR 0003 — Validação de URLs e proteção contra SSRF

- **Status:** aceito
- **Data:** 2026-12
- **Contexto da versão:** 0.2.0

## Contexto

A extensão envia URLs fornecidas pela página ou digitadas pelo usuário para o host, que executa o `yt-dlp`. Sem validação, uma página maliciosa poderia induzir o host a acessar:

- `http://127.0.0.1` ou `http://localhost` (serviços locais);
- faixas privadas da rede (`10/8`, `192.168/16`, `172.16/12`);
- endpoints de metadados de nuvem (`169.254.169.254`, `metadata.google.internal`);
- nomes internos (`*.local`, `*.internal`, `*.lan`) ou de rótulo único.

Isso é uma classe de **Server-Side Request Forgery (SSRF)**: o atacante não fala diretamente com o alvo, mas usa o host como intermediário.

O `yt-dlp` também aceita muitos argumentos. Um seletor de formato não validado poderia injetar flags adicionais.

## Decisão

Aplicar validação em **duas camadas**:

1. **Extensão** (`src/shared/url.ts`) — feedback rápido e bloqueio de erros óbvios.
2. **Host** (`src/url_policy.rs`) — fonte da verdade, executada antes de qualquer processo.

### Regras de URL

- apenas `http` e `https`;
- máximo de 2048 caracteres;
- host obrigatório;
- rejeição de credenciais embutidas (`usuario:senha@`);
- bloqueio de hosts locais conhecidos e sufixos internos;
- rejeição de hosts de rótulo único;
- bloqueio de IPv4/IPv6 privados, loopback, link-local, multicast, documentação, CGNAT, benchmark e metadados;
- resolução DNS do host e rejeição se **qualquer** endereço retornado for interno.

### Regras de argumentos

- seletor com allowlist de caracteres, sem espaços, sem `--`, sem começar com `-`, até 200 caracteres;
- contêiner restrito a `mp4|webm|mkv|original`;
- áudio restrito a `mp3|m4a|wav|original`;
- contêiner e áudio mutuamente exclusivos;
- URL sempre após `--` na linha de comando.

### Execução

- jamais usar shell (`sh -c`);
- usar `Command` com argumentos separados;
- limitar extração a 120 s e verificação de binário a 10 s;
- permitir cancelamento com `kill()` do processo filho.

## Alternativas consideradas

### Confiar apenas na validação da extensão

- **Contras:** a extensão roda em contexto que pode ser comprometido; qualquer bug ou mensagem forjada contorna a checagem. O host precisa se defender sozinho.
- **Rejeitada.**

### Bloquear todo acesso à rede local no firewall

- **Prós:** defesa em profundidade.
- **Contras:** não é responsabilidade do aplicativo configurar o firewall do usuário; não impede rebinding para IP público que depois resolve interno dentro do processo.
- **Não substitui a validação.**

### Executar o yt-dlp em sandbox de rede (container/VM)

- **Prós:** mitigaria rebinding e SSRF de forma robusta.
- **Contras:** complexidade alta, dependência de Docker/VM, impacto em desempenho e instalação.
- **Fora do escopo da 0.2.0; registrado no roadmap.**

## Consequências

### Positivas

- Bloqueio efetivo de alvos internos comuns.
- Defesa mesmo se a UI for contornada.
- Nenhuma flag injetável chega ao yt-dlp.
- Testes automatizados cobrem IPv4, IPv6, DNS e credenciais.

### Negativas / limitação conhecida

- **DNS rebinding / TOCTOU:** a validação resolve o DNS, mas o `yt-dlp` faz sua própria conexão depois. Um atacante que controle o DNS pode responder com um IP público na validação e um IP interno na conexão. Mitigar exigiria fixar o IP usado pelo cliente ou isolar a rede do processo — **não implementado**.
- Servidores locais legítimos (ex.: NAS doméstico) são bloqueados por design nesta versão.
- Não há lista de permissões configurável.
- A validação não inspeciona redirecionamentos HTTP feitos pelo yt-dlp.

Essas limitações estão registradas em [13 — Segurança](../13-seguranca.md) e no [roadmap](../17-roadmap.md).

## Testes relacionados

- `url_policy`: esquemas, credenciais, hosts locais, faixas IPv4/IPv6, DNS e rótulo único.
- `formats`: allowlist de seletor, contêiner e áudio.
- `host`: URL de metadados retorna `BLOCKED_URL` mesmo via protocolo.
