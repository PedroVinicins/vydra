# Documentação — Video Downloader

Extensão para Chrome (macOS e Windows x64) que baixa vídeos e áudios com `yt-dlp` e FFmpeg executados localmente por um host nativo em Rust. Este diretório documenta o código da versão **0.2.0** (com as mudanças de retomada e Windows ainda não lançadas, descritas em [changelog.md](changelog.md)) e não descreve recursos que não existem.

> Uso pretendido: conteúdo próprio ou para o qual você tem autorização. O projeto não contorna DRM, paywall, autenticação ou controles de acesso.

## Comece por aqui

| Documento | Conteúdo |
| --- | --- |
| [Arquitetura](architecture.md) | Componentes, workers, fonte de verdade, fluxo e diretórios por SO |
| [Retomada de downloads](download-resume.md) | Como sobrevive a queda do Chrome, reboot, `.part` e falta de `Range` |
| [Estados de download](download-states.md) | Máquina de estados, ações da UI e regras de recuperação |
| [Instalação no Windows](windows-installation.md) | Requisitos, instalador PowerShell, registro HKCU e atualização |
| [Problemas no Windows](windows-troubleshooting.md) | Diagnóstico de host, yt-dlp, FFmpeg, workers e banco |
| [Build](build.md) | Build local, macOS universal, Windows MSVC, CI e release |
| [Testes](testing.md) | Suítes Rust/frontend, teste de fumaça e lacunas |
| [Changelog](changelog.md) | Mudanças da retomada, Windows e correções |

## Referência numerada

| Documento | Conteúdo |
| --- | --- |
| [01 — Visão geral](01-visao-geral.md) | Objetivo, recursos, não objetivos e estado atual |
| [02 — Arquitetura](02-arquitetura.md) | Componentes, fluxo de dados e ciclo de vida |
| [03 — Instalação](03-instalacao.md) | Requisitos, build, carregamento no Chrome e host nativo |
| [04 — Uso](04-uso.md) | Fluxo do popup, análise, download e gerenciador |
| [05 — Detecção de mídia](05-deteccao-de-midia.md) | Heurísticas do script de conteúdo e limites |
| [06 — Protocolo](06-protocolo.md) | Native Messaging, comandos, respostas, eventos e erros |
| [07 — Host nativo](07-host-nativo.md) | Módulos Rust, concorrência, enquadramento e CLI |
| [08 — yt-dlp](08-yt-dlp.md) | Resolução, argumentos, progresso e mensagens de erro |
| [09 — FFmpeg](09-ffmpeg.md) | Combinação de faixas, remux e conversão de áudio |
| [10 — Gerenciador de downloads](10-gerenciador-de-downloads.md) | Fila, concorrência, cancelamento e recuperação |
| [11 — Histórico](11-historico.md) | Banco SQLite, operações e semântica de exclusão |
| [12 — Configurações](12-configuracoes.md) | Arquivo JSON, validação e valores padrão |
| [13 — Segurança](13-seguranca.md) | Modelo de ameaças, SSRF, processos e permissões |
| [14 — Interface](14-interface.md) | Design system, popup, gerenciador e estados |
| [15 — Testes](15-testes.md) | Suítes automatizadas, teste de fumaça e lacunas |
| [16 — Solução de problemas](16-solucao-de-problemas.md) | Diagnóstico dos erros mais comuns |
| [17 — Roadmap](17-roadmap.md) | Próximos passos realistas e dívida técnica |

## Decisões arquiteturais (ADRs)

- [ADR 0001 — Porta Native Messaging persistente e host em Rust](adr/0001-native-messaging-com-porta-persistente.md)
- [ADR 0002 — SQLite para o histórico de downloads](adr/0002-sqlite-para-historico.md)
- [ADR 0003 — Validação de URLs e proteção contra SSRF](adr/0003-validacao-de-urls-e-ssrf.md)

## Convenções desta documentação

- **Implementado** descreve o que está no código atual.
- **Limitação** descreve um comportamento conhecido que não é resolvido nesta versão.
- **Não validado** indica implementação sem teste real em determinada plataforma (hoje: Windows sem validação manual).
- **Roadmap** descreve trabalho futuro, sem promessa de prazo.
- Caminhos de exemplo usam `~/` ou variáveis; nenhum caminho pessoal é embutido no código.
