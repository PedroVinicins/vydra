# 10 — Gerenciador de downloads

Implementado em `native/src/manager.rs`, com o ciclo do processo em `native/src/worker.rs` e a máquina de estados em `native/src/state.rs`. O gerenciador **não executa o yt-dlp**: ele agenda workers destacados, observa o SQLite e emite eventos.

## Estrutura

```rust
pub struct Manager {
    config: RwLock<Config>,
    history: Arc<History>,
    sink: EventSink,
    counter: AtomicU64,
    children: Mutex<HashMap<String, Child>>,   // só filhos iniciados por este host
    spawning: Mutex<HashSet<String>>,          // spawns em andamento
    last_emitted: Mutex<HashMap<String, EmittedSnapshot>>,
    spawn_workers: bool,                       // false nos testes
    monitor_started: AtomicBool,
}
```

O estado durável **não** fica em memória: `downloads` no SQLite é a fonte de verdade. `children` serve apenas para `try_wait`/reaping dos processos que este host criou.

## Início de um download

`START_DOWNLOAD` executa:

1. valida a URL (sintaxe + DNS + bloqueio de destinos privados);
2. valida seletor, contêiner e formato de áudio;
3. recusa contêiner + áudio simultâneos;
4. carrega a configuração e garante a pasta de downloads;
5. calcula uma chave de deduplicação (URL + seletor + contêiner + áudio + diretório);
6. insere a linha `queued` (ou reutiliza uma linha viva idêntica);
7. emite o snapshot;
8. chama `pump()` para iniciar um worker se houver vaga.

A resposta é imediata. O download não é considerado concluído por ter sido iniciado; `completed` só é gravado depois que o arquivo final existe no disco.

## Fila e concorrência

- Limite: `maxConcurrentDownloads`, normalizado entre 1 e 6.
- `pump()` conta os estados em execução no SQLite (`count_running`) e inicia, em FIFO, linhas `queued`/`resuming` sem worker vivo.
- `spawning` evita que duas chamadas concorrentes iniciem o mesmo ID.
- Cada worker é `video-downloader-host --worker <id>`, iniciado com `std::process::Command` + `configure_detached`.
- No Windows, se o spawn com `CREATE_BREAKAWAY_FROM_JOB` falhar (Job Object restritivo), o host tenta novamente sem esse flag.
- O monitor roda a cada ~700 ms e executa: reaping, recuperação de órfãos, auto-retomada, `pump`, emissão e limpeza de paradas.

## Pausa, retomada, reinício e remoção

### `pause` / `cancel`

`stop_with_state`:

1. valida o estado atual;
2. grava `paused`/`cancelled` e `stop_requested` **antes** de matar o processo;
3. encerra a árvore (`kill_process_tree`);
4. limpa apenas `worker_pid` imediatamente, mantendo `stop_requested` até o monitor confirmar a morte;
5. emite o estado.

O worker também lê `stop_requested` e encerra o yt-dlp.

### `resume`

Permitido apenas em `paused`/`interrupted` com `resumeSupported != false`.

- Se ainda houver um PID vivo, o host tenta encerrá-lo e espera até 2 s; se não morrer, retorna `CONFLICT`.
- Transita para `resuming`, limpa `stop_requested`/PID e chama `pump()`.
- `restart_required` e estados finais são recusados (`CONFLICT`/`NOT_RESUMABLE`).

### `restart`

- Exige que não haja worker vivo.
- Incrementa `attempt`, limpa estado/PID/erro/parcial e remove **apenas** temporários conhecidos dentro do diretório de saída.
- Volta para `queued` e agenda.

### `remove`

- Exige que não haja worker vivo (`CONFLICT` caso contrário).
- Opcionalmente remove temporários (`deleteFiles`).
- Apaga a linha do banco; **nunca** apaga o arquivo final concluído.

## Recuperação

`recover_startup()` roda antes de aceitar comandos e é idempotente:

```text
reap_children → recover_stalled → auto_resume → pump
```

`recover_stalled` percorre estados vivos:

1. se o PID do banco ou do lock está vivo, apenas corrige `worker_pid` se necessário;
2. se não há PID e o estado é `queued`/`resuming` sem worker, deixa o scheduler agir;
3. caso contrário, `recover_crashed`:
   - `processing` + arquivo final no disco → `completed`;
   - parcial + `Range` → `interrupted` (`resumeSupported=true`) e auto-retomada;
   - parcial + `Range` recusado → `restart_required` (`resumeSupported=false`);
   - sem parcial e progresso 0 → `queued` (até 3 tentativas);
   - sem parcial e progresso > 0 → `interrupted` sem retomada.

`auto_resume` só converte `interrupted` com `resumeSupported=true` e sem PID vivo para `resuming`. `paused` e `cancelled` nunca são tocados.

## Eventos

O monitor compara o snapshot atual com `last_emitted`:

- mudança de estado ou primeira emissão → `DOWNLOAD_STATE`;
- mesma linha com progresso/erro diferente → `DOWNLOAD_PROGRESS`.

O payload é o `DownloadStatus` completo. A extensão também faz polling como fallback.

## Testes

`manager.rs` cobre, entre outros:

- limite de concorrência e ausência de worker duplicado;
- pausa sem parcial continua retomável (o worker recomeça do zero);
- pausa com parcial preserva o `.part` e permite retomar;
- retomada permitida com parcial;
- reinício remove temporários;
- recuperação de `processing` quando o arquivo final já existe;
- cancelado não é recuperado.

Os cenários de integração estão em [testing.md](testing.md).
