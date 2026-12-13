# 01 — Visão geral

## O que é

O Video Downloader é uma extensão pessoal de Chrome para macOS que baixa vídeos, áudios e streams suportados pelo [`yt-dlp`](https://github.com/yt-dlp/yt-dlp). A extensão cuida da interface e da comunicação; o download em si acontece em um host nativo em Rust, que executa o `yt-dlp` e o FFmpeg instalados na máquina.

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
- Cancelamento de downloads na fila ou em execução, com encerramento do processo filho.
- Histórico persistente em SQLite com “mostrar no Finder” e exclusão do registro sem apagar o arquivo.
- Recuperação após queda do host: downloads interrompidos são marcados como falhos em vez de ficarem presos.
- Configuração com gravação atômica, validação e recuperação de arquivo corrompido.
- Bloqueio de URLs locais, privadas, de metadados e de esquemas diferentes de HTTP(S), incluindo verificação de DNS.
- Interface escura inspirada em macOS, Arc, Linear e Raycast.

## Não objetivos

- Contornar DRM, paywall, login ou controles de acesso.
- Capturar cookies de sessão do navegador (não implementado).
- Funcionar como serviço permanente em segundo plano fora do ciclo de vida do Chrome.
- Sincronizar histórico ou configurações entre máquinas.
- Ser publicado na Chrome Web Store nesta versão.
- Suporte oficial a Windows/Linux (o host compila em teoria, mas o instalador e a validação são macOS).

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

- Backend Rust: **83 testes** automatizados passando.
- Frontend: **33 testes** de módulos puros passando; componentes Vue não têm testes de renderização.
- Integração real validada com download de MP4 direto, progresso, histórico, bloqueio de URL e cancelamento.
- Interface não foi validada visualmente por teste automatizado; requer carregamento manual no Chrome.

Consulte [15 — Testes](15-testes.md) para o escopo exato e o que não foi executado.
