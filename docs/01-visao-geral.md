# 01 — Visão geral

## O que é

O Video Downloader (Vydra) é uma extensão pessoal de Chrome para macOS e Windows x64 que baixa vídeos, áudios e streams suportados pelo [`yt-dlp`](https://github.com/yt-dlp/yt-dlp). A extensão cuida da interface e da comunicação; o download em si acontece em um host nativo em Rust (e em workers destacados), que executam o `yt-dlp` e o FFmpeg instalados na máquina.

Nenhum arquivo, URL ou registro de histórico é enviado a servidores do projeto. Não existe backend remoto.

## Problema que resolve

Baixar mídia de forma manual exige terminal, parâmetros corretos do `yt-dlp` e conhecimento de formatos. A extensão:

1. detecta páginas e fontes de mídia no navegador;
2. consulta as qualidades e formatos reais com o `yt-dlp`;
3. inicia, acompanha e cancela downloads;
4. mantém um histórico local com acesso à pasta de destino;
5. centraliza configurações de pasta, binários e padrões.

## Recursos implementados (0.2.0)

- Manifest V3 com service worker, popup e página de gerenciador.
- Detecção de `<video>`, `<audio>`, `<source>`, links diretos, metadados Open Graph/Twitter, JSON-LD, iframes e recursos carregados via Performance API.
- Análise manual de uma URL colada pelo usuário.
- Consulta real de qualidades via `yt-dlp -J`, com seleção de contêiner (`mp4`, `webm`, `mkv`, original) ou formato de áudio (`mp3`, `m4a`, `wav`, original).
- Fila com limite configurável de downloads simultâneos (1 a 6).
- Progresso por bytes, velocidade, ETA, arquivo final e estado.
- Pausa, retomada e reinício reais, com `yt-dlp --continue --part` e estado persistido no SQLite.
- Downloads executados em workers destacados que sobrevivem ao fechamento do Chrome/host.
- Recuperação automática após queda do host, fechamento do Chrome ou reboot (quando o servidor aceita `Range`); `restart_required` quando a retomada não é possível.
- Cancelamento de downloads na fila ou em execução, com encerramento da árvore de processos e sem ressuscitar cancelados.
- Histórico persistente em SQLite com “mostrar no Finder/Explorer” e exclusão do registro sem apagar o arquivo.
- Instalação no Windows x64 por PowerShell, com registro HKCU e preservação de dados na desinstalação.
- Configuração com gravação atômica, validação e recuperação de arquivo corrompido.
- Bloqueio de URLs locais, privadas, de metadados e de esquemas diferentes de HTTP(S), incluindo verificação de DNS.
- Interface escura inspirada em macOS, Arc, Linear e Raycast.

## Não objetivos

- Contornar DRM, paywall, login ou controles de acesso.
- Capturar cookies de sessão do navegador (não implementado).
- Funcionar como serviço permanente/daemon gerenciado pelo usuário; os workers vivem apenas enquanto um download está ativo.
- Sincronizar histórico ou configurações entre máquinas.
- Ser publicado na Chrome Web Store nesta versão.
- Suporte oficial a Linux (o workflow do CI está configurado para compilar/testar, mas não há instalador validado). Windows x64 está implementado; o workflow cobre `windows-latest`, mas ainda não foi validado manualmente.

## Stack

| Camada | Tecnologia |
| --- | --- |
| Extensão | Chrome Manifest V3, TypeScript, Vue 3, Vite 6, Tailwind CSS 4 |
| Host nativo | Rust 2021, `serde`, `serde_json`, `url`, `rusqlite` (SQLite embutido) |
| Mídia | `yt-dlp` externo e FFmpeg externo |
| Testes | `cargo test`, Vitest |

## Estrutura do repositório

```text
video-downloader/
├── extension/        # extensão Chrome (Vue + TS + Tailwind)
├── native/           # host Native Messaging em Rust
├── docs/             # esta documentação
└── README.md         # guia rápido
```

## Estado atual

- Backend Rust: **105 testes** automatizados passando na última execução local.
- Frontend: **35 testes** de módulos puros passando; componentes Vue não têm testes de renderização.
- Retomada validada de ponta a ponta com host real e yt-dlp controlável (7 cenários, incluindo reboot, `.part`, falta de `Range` e deduplicação).
- Windows x64: implementado, documentado e coberto por testes de plataforma; o workflow do CI está configurado para compilar/testar, mas falta validação manual em máquina Windows.
- Interface não foi validada visualmente por teste automatizado; requer carregamento manual no Chrome.

Consulte [testing.md](testing.md) e [15 — Testes](15-testes.md) para o escopo exato e o que não foi executado.
