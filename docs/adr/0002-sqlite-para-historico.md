# ADR 0002 — SQLite para o histórico de downloads

- **Status:** aceito
- **Data:** 2026-12
- **Contexto da versão:** 0.2.0

## Contexto

O histórico precisa guardar, por download:

- ID, título, URL e seletor;
- contêiner ou formato de áudio;
- caminho e tamanho do arquivo;
- estado final e mensagem de erro;
- datas de criação e atualização.

Consultas são paginadas e ordenadas por data. O volume é de dezenas a milhares de linhas ao longo do uso. O host é um processo local sem servidor.

A versão inicial era um MVP sem persistência; ao evoluir para uma primeira versão funcional, era necessário escolher um armazenamento que não introduzisse um serviço externo nem fragilizasse a gravação.

## Decisão

Usar **SQLite** por meio do crate `rusqlite` com a feature `bundled`, em um único arquivo:

```text
~/Library/Application Support/VideoDownloader/history.sqlite3
```

características:

- SQLite embutido no binário (sem depender do SQLite do sistema);
- uma conexão protegida por `Mutex` dentro de `History`;
- `busy_timeout` de 2 s e `journal_mode = WAL`;
- criação idempotente do esquema com `CREATE TABLE IF NOT EXISTS`;
- índices em `created_at DESC` e `status`;
- exclusão remove apenas a linha, nunca o arquivo.

## Alternativas consideradas

### JSON único

- **Prós:** simples, legível, sem dependência.
- **Contras:** reescrever o arquivo inteiro a cada progresso/transição; risco de corrupção; paginação e filtros manuais; crescimento degrada a escrita.
- **Rejeitada.**

### `chrome.storage.local` apenas

- **Prós:** já disponível na extensão.
- **Contras:** limites de cota, sem consultas SQL, dados presos ao perfil do Chrome, difícil de inspecionar e de recuperar fora do navegador.
- **Rejeitada como fonte da verdade.** O `chrome.storage.local` continua sendo usado apenas como cache da sessão para a UI.

### Banco embutido alternativo (sled, redb)

- **Prós:** foco em chave-valor, sem SQL.
- **Contras:** exigiria implementar índices e paginação manualmente; ferramentas de inspeção menos difundidas.
- **Rejeitada.**

## Consequências

### Positivas

- Consultas paginadas eficientes.
- Integridade transacional e recuperação após queda.
- Fácil diagnóstico com qualquer cliente SQLite.
- `bundled` elimina variação de versão do sistema.
- WAL reduz bloqueios entre leitura e escrita.

### Negativas

- Binário maior (SQLite embutido; o release ficou em ~2,7 MB com strip).
- Sem migrações versionadas: mudanças de esquema futuras precisarão de `ALTER TABLE` controlado.
- Uma conexão serializada por `Mutex` limita paralelismo de escrita, o que é aceitável no volume atual.
- Se o banco não abrir, o host cai para um banco em memória e o histórico não sobrevive ao reinício.

## Mitigações implementadas

- `mark_stale_as_failed` na inicialização evita estados ativos eternos.
- O histórico é atualizado em transições de estado, não a cada linha de progresso, reduzindo I/O.
- A extensão reconcilia o cache local com `GET_DOWNLOAD_STATUS` após reconectar.
- Falha de abertura do banco é registrada no stderr e não impede downloads.

## Atualização — schema v2 (retomada P0)

O SQLite deixou de ser apenas histórico e passou a ser a **fonte de verdade** do estado de retomada. O schema v2 acrescenta colunas de progresso, caminho parcial, PID do worker, lock lógico (`stop_requested`/`stop_state`), tentativa e metadados de `Range`, com migração idempotente via `ALTER TABLE` e `PRAGMA user_version = 2`.

`mark_stale_as_failed` foi substituído por `recover_stalled`/`recover_crashed`, que preservam `.part` e não marcam tudo como falho. Detalhes em [11-historico.md](../11-historico.md) e [download-states.md](../download-states.md).
