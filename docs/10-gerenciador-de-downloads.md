# 10 — Gerenciador de downloads

Implementado em `native/src/manager.rs`. Mantém as tarefas em memória durante a sessão do host e espelha o estado no SQLite.

## Estrutura de uma tarefa

```rust
struct Task {
    status: Mutex<DownloadStatus>,
    cancel: AtomicBool,
    child: Mutex<Option<Child>>,
}
```

O `DownloadStatus` contém:

- `id`, `url`, `title`;
- `state`, `progress`;
- `downloadedBytes`, `totalBytes`, `speedBytesPerSecond`, `etaSeconds`;
- `filename`, `filePath`, `fileSize`;
- `selector`, `container`, `audioFormat`;
- `error`, `createdAt`, `updatedAt`.

## Início

`START_DOWNLOAD` executa, nesta ordem:

1. valida a URL (sintaxe + DNS);
2. valida o seletor contra a allowlist;
3. valida contêiner e formato de áudio;
4. recusa contêiner + áudio simultâneos;
5. carrega a configuração e garante a pasta de downloads;
6. cria ID `dl-<timestamp>-<contador>`;
7. sanitiza o título e cria o estado `queued`;
8. grava no histórico e emite `DOWNLOAD_STATE`;
9. inicia uma thread de worker;
10. responde imediatamente com o status `queued`.

## Fila e concorrência

- `maxConcurrentDownloads` define o número de vagas (1 a 6; padrão 2).
- O worker aguarda uma vaga em `Condvar` enquanto `active >= limite`.
- Ao terminar, a vaga é liberada e a próxima tarefa é notificada.
- Alterar a configuração em tempo de execução atualiza o limite e notifica todos os workers.

## Estados

| Estado | Significado |
| --- | --- |
| `queued` | Criado, aguardando vaga |
| `preparing` | Vaga obtida, resolvendo binários/pasta |
| `downloading` | Processo do yt-dlp em execução |
| `processing` | yt-dlp terminou a transferência; merge/conversão em curso |
| `completed` | Arquivo final identificado |
| `cancelled` | Cancelado pelo usuário |
| `failed` | Erro de dependência, processo ou validação |

## Progresso

O worker lê o stdout linha a linha e interpreta:

- `@@PROGRESS@@{...}` → atualiza bytes, total, velocidade, ETA, percentual e nome do arquivo;
- `@@FILE@@<caminho>` → define o arquivo final;
- outras linhas → ignoradas.

O stderr é lido em thread separada para evitar deadlock. Linhas `ERROR:` são logadas e as últimas 200 são mantidas para a mensagem final.

O progresso não é gravado no SQLite a cada atualização; o histórico é persistido em transições de estado e no término, reduzindo I/O.

## Cancelamento

Comportamento por estado:

- **queued:** marca cancelado e o worker nunca inicia o processo.
- **downloading/processing:** marca a flag e encerra o processo filho com `kill()`.
- **terminal:** devolve o estado atual sem alteração.

Estados terminais não são sobrescritos por eventos tardios. Há testes específicos para:

- cancelar antes de iniciar;
- cancelar durante o download;
- garantir que um download cancelado não “ressuscite”;
- liberar a vaga para o próximo download.

## Conclusão

Ao receber o arquivo final:

1. verifica se o caminho existe;
2. obtém o tamanho com `metadata`;
3. define `state = completed`, `progress = 100`;
4. limpa velocidade/ETA;
5. persiste no SQLite;
6. emite `DOWNLOAD_STATE`.

Se o processo terminar com código diferente de zero e não houver arquivo final válido, o estado vira `failed` com a última linha de erro útil.

## Recuperação

- Ao iniciar, o host chama `history.mark_stale_as_failed(...)`: linhas em `queued/preparing/downloading/processing` viram `failed` com mensagem de interrupção.
- A extensão mantém um cache em `chrome.storage.local`. Ao reconectar, consulta `GET_DOWNLOAD_STATUS`; downloads locais que o host não conhece são marcados como falhos em vez de ficarem presos em “Baixando”.
- O cache é gravado com debounce de 3 s durante progresso e imediatamente em transições/terminal.

## Abrir local

`OPEN_LOCATION`:

- com `downloadId`: procura o caminho na sessão e, se necessário, no histórico;
- com `path`: exige que o caminho esteja dentro da pasta de downloads;
- sem argumentos: abre a pasta de downloads.

No macOS, usa `open -R <arquivo>` para selecionar o arquivo ou `open <pasta>` para abrir a pasta.

## Limitações

- A fila vive apenas na memória do host. Reiniciar o host não retoma downloads.
- Não há pausa/retomada; apenas cancelar e iniciar novamente.
- O limite de concorrência é global por processo host, não por site.
- Nomes de arquivo vêm do yt-dlp; conflitos são resolvidos pelo próprio yt-dlp.
