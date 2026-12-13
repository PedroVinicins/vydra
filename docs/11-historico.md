# 11 — Histórico

O histórico é gravado em SQLite pelo host nativo, no arquivo `history.sqlite3` dentro do diretório de configuração:

```text
~/Library/Application Support/VideoDownloader/history.sqlite3
```

Use `VD_CONFIG_DIR` para apontar para outro diretório em testes/diagnóstico.

## Por que SQLite

- consultas paginadas sem carregar tudo em memória;
- integridade transacional;
- ordenação por data e status;
- sem serviço externo;
- `rusqlite` com recurso `bundled` embute o SQLite no binário, evitando dependência do sistema.

Ver [ADR 0002](adr/0002-sqlite-para-historico.md).

## Esquema

```sql
CREATE TABLE IF NOT EXISTS downloads (
    id           TEXT PRIMARY KEY,
    title        TEXT NOT NULL,
    url          TEXT NOT NULL,
    selector     TEXT NOT NULL,
    container    TEXT,
    audio_format TEXT,
    file_path    TEXT,
    file_size    INTEGER,
    status       TEXT NOT NULL,
    error        TEXT,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL
);

CREATE INDEX idx_downloads_created ON downloads(created_at DESC);
CREATE INDEX idx_downloads_status  ON downloads(status);
```

Datas são milissegundos desde a época Unix.

## Operações

| Operação | Uso |
| --- | --- |
| `upsert` | Cria a linha em `queued` e atualiza em cada transição |
| `list(limit, offset)` | `GET_HISTORY`; retorna `items` + `total` |
| `get(id)` | Fallback para `OPEN_LOCATION` |
| `delete(id)` | `DELETE_HISTORY`; retorna se algo foi removido |
| `mark_stale_as_failed(msg)` | Na inicialização do host |

`GET_HISTORY` aceita `limit` de 1 a 500 (padrão 100) e `offset` a partir de 0. A UI do gerenciador solicita 200.

## Semântica de exclusão

`DELETE_HISTORY` remove **somente a linha do banco**. O arquivo no disco permanece. A UI exige dois cliques para evitar exclusão acidental e explica essa semântica.

Não existe operação de “apagar arquivo” no protocolo.

## Recuperação de downloads interrompidos

Ao iniciar, o host executa algo equivalente a:

```sql
UPDATE downloads
SET status = 'failed',
    error = 'Download interrompido por reinício do host. Verifique o arquivo na pasta de destino.',
    updated_at = ?
WHERE status IN ('queued', 'preparing', 'downloading', 'processing')
```

Isso evita que o histórico mostre para sempre um download que não existe mais na memória do host.

A extensão faz uma reconciliação adicional após reconectar, comparando o cache local com `GET_DOWNLOAD_STATUS`.

## Falha do SQLite

Se o banco não puder ser aberto (permissão, arquivo corrompido etc.):

1. o host registra um aviso no stderr;
2. usa um banco **em memória** para a sessão;
3. downloads continuam funcionando, mas o histórico não sobrevive ao reinício.

A UI não distingue explicitamente esse modo; o diagnóstico aparece no terminal do host.

## Privacidade

O banco contém títulos, URLs, caminhos e metadados de downloads. Fica apenas na máquina do usuário e não é sincronizado. Remova o arquivo manualmente se quiser apagar todo o histórico:

```bash
rm "$HOME/Library/Application Support/VideoDownloader/history.sqlite3"
```

O arquivo de downloads não é afetado.

## Limitações

- Sem migrações versionadas; o esquema atual é criado com `CREATE TABLE IF NOT EXISTS`.
- Sem busca textual no SQLite; o filtro do gerenciador é feito em memória sobre os 200 registros carregados.
- Sem retenção automática; o banco cresce com o uso (linhas são pequenas).
- Sem operação de “limpar todo o histórico” na UI.
