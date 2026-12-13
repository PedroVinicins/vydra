# Changelog

Mudanças importantes do Vydra são registradas neste arquivo. O formato segue as diretrizes de [Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/), com versão em [Semantic Versioning](https://semver.org/lang/pt-BR/).

## [0.2.0] — 2026-12-13

### Adicionado

- Extensão Chrome Manifest V3 com popup, detector de mídia e gerenciador dedicado.
- Análise de URL e opções reais de formato/qualidade via yt-dlp.
- Fila, progresso, cancelamento e reconciliação de downloads.
- Histórico SQLite, configurações locais e diagnóstico de dependências.
- Host Native Messaging persistente em Rust.
- Validação HTTP(S), bloqueio de redes locais e validação de argumentos.
- Documentação pt-BR, testes automatizados e scripts de smoke test.

### Corrigido

- Host reconhece a origem `chrome-extension://<id>/` enviada pelo Chrome ao iniciar Native Messaging.
- Processos filhos priorizam Python 3.11+ em `PATH` reduzido do Chrome, evitando usar o Python 3.9 do sistema para iniciar yt-dlp.
- Cancelamentos da fila não podem ser revertidos por uma atualização tardia do worker.

[0.2.0]: https://github.com/PedroVinicins/vydra/releases/tag/v0.2.0
