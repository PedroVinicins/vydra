# Retomada de downloads

Este documento descreve como o Vydra sobrevive a perda de conexão com o Chrome, fechamento do navegador, reinício do host, reinício do computador e falhas de rede — sem baixar de novo o que já foi transferido, quando o servidor permite.

## Princípios

1. **SQLite é a fonte de verdade.** Estado, progresso, caminho temporário, PID e suporte a retomada são gravados antes/depois de cada etapa relevante.
2. **O download roda em processo separado.** Fechar o Chrome ou o host não mata o worker (`video-downloader-host --worker <id>`).
3. **Um worker por download.** Um lock exclusivo (`<config_dir>/locks/<id>.lock`) impede duplicação mesmo com dois hosts.
4. **Retomada é nativa do yt-dlp.** O host usa `--continue --part`; não implementamos um cliente HTTP próprio nem remontamos arquivos manualmente.
5. **Cancelado é cancelado.** Nenhum caminho de recuperação ressuscita `cancelled` ou `failed`; reiniciar exige ação explícita do usuário.

## O que o worker faz

O worker:

1. abre o lock exclusivo do download e grava o próprio PID no arquivo;
2. relê a linha do SQLite (a configuração do download fica congelada: diretório, seletor, contêiner, formato de áudio);
3. passa para `preparing` e resolve `yt-dlp`/FFmpeg (configurado ou descoberto);
4. executa `yt-dlp` com:

```text
--continue --part
--progress-template download:@@PROGRESS@@%(progress)j
--print before_dl:@@DEST@@%(filename)s
--print after_move:@@FILE@@%(filepath)s
--paths <diretório>
--output "%(title).150B [%(id)s].%(ext)s"
```

5. grava o progresso no SQLite (bytes, total, velocidade, ETA, `.part`);
6. ao terminar, valida o arquivo final no disco e grava `completed` com caminho e tamanho.

O marcador `before_dl` permite conhecer o destino **antes** da transferência começar. Assim, mesmo que o processo seja morto no meio, o host sabe onde procurar `.part`, fragmentos e o arquivo final.

## Ciclo de retomada

```text
DOWNLOADING / PROCESSING
        │ worker morre (queda, reboot, kill, fechamento do host)
        ▼
host lê o SQLite e verifica:
  - PID do banco vivo?  - PID do lock vivo?
        │ não
        ▼
existe arquivo parcial?          Range suportado?
  ├─ não ──────────────────────► sem parcial: reinicia do zero (até 3 tentativas)
  ├─ sim, sim ─────────────────► interrupted (resumeSupported=true) → resuming automático
  └─ sim, não ─────────────────► restart_required (resumeSupported=false)
```

Detalhes:

- **`interrupted` + parcial:** o worker seguinte roda `yt-dlp --continue`, que envia `Range` a partir do `.part`. Se o servidor responder `206`, a transferência continua; se recusar, o yt-dlp reinicia sozinho.
- **Sem parcial e progresso 0:** recomeçar é seguro e idempotente. O host volta para `queued` (respeitando `attempt < 3`) e o scheduler inicia outro worker.
- **Sem parcial e progresso > 0:** o host marca `interrupted` com `resumeSupported=false`; a UI oferece **Reiniciar**, não **Retomar**.
- **Range recusado:** quando o yt-dlp reporta `Unable to resume`, `HTTP 416` ou mensagem equivalente, o worker grava `restart_required` e `resumeSupported=false` **antes** de publicar o estado, para a UI nunca mostrar "Retomar" indevidamente.

## Os cenários reais

### 1. Perda da conexão com o Chrome (porta Native Messaging caiu)

O worker continua. Ao reabrir o popup/gerenciador, o service worker reconecta, chama `GET_DOWNLOAD_STATUS` e recebe o progresso real do banco. Nenhum download é reiniciado.

### 2. Chrome fechado e reaberto

Igual ao anterior: o worker é destacado (`setsid` no Unix, `DETACHED_PROCESS` + `CREATE_BREAKAWAY_FROM_JOB` no Windows). O host é encerrado pelo Chrome, mas o worker não.

### 3. Host reiniciado (novo processo, mesmo computador)

No startup o host executa `recover_startup()`, que:

1. relê todos os estados vivos;
2. encontra o worker pelo PID do banco ou pelo PID do lock;
3. para workers órfãos de verdade, aplica a política de recuperação acima;
4. retoma automaticamente `interrupted` com `resumeSupported=true`;
5. inicia a fila respeitando `maxConcurrentDownloads`.

### 4. Reinício do computador

Banco e `.part` sobrevivem. O host roda a mesma recuperação de startup. O lock obsoleto é inofensivo: o sistema operacional libera o lock quando o processo morre, e o arquivo permanece apenas como pista do último PID.

### 5. Servidor sem suporte a `Range`

O yt-dlp recomeça do zero. O Vydra valida o arquivo final depois do download (`after_move` + existência/tamanho no disco). O teste de fumaça cobre esse caso com um yt-dlp falso controlável (`FAKE_MODE=no-range`) que reinicia a transferência sem `Range`; o arquivo final é comparado byte a byte.

### 6. Download cancelado

`CANCEL_DOWNLOAD` grava `cancelled` **antes** de encerrar a árvore de processos e mantém `stop_requested` até o monitor confirmar que o PID morreu. Nenhuma rotina de recuperação considera `cancelled`. Para baixar de novo, o usuário precisa usar **Reiniciar**.

### 7. Dois cliques no mesmo download

`START_DOWNLOAD` deduplica por URL + seletor + contêiner + áudio + diretório entre estados vivos. No nível de processo, o lock exclusivo garante que, se dois workers forem iniciados, apenas um executa o yt-dlp; o outro sai sem tocar nos arquivos. O monitor também evita iniciar um segundo worker para uma linha que já tem PID vivo.

## Pausar, retomar, reiniciar e remover

| Ação | Efeito |
| --- | --- |
| **Pausar** | Grava `paused` e `stop_requested`, encerra a árvore do worker; o `.part` é preservado. Sem parcial, **Retomar** ainda funciona e recomeça do zero. |
| **Retomar** | Só em `paused`/`interrupted` com `resumeSupported !== false`; transita para `resuming` e agenda um worker com `--continue`. |
| **Reiniciar** | Incrementa `attempt`, limpa estado/PID/erro e remove **apenas** temporários conhecidos dentro do diretório de saída; inicia do zero. |
| **Remover** | Exige que não haja worker vivo; apaga a linha do banco e, opcionalmente, temporários. **Nunca** apaga o arquivo final concluído. |

## Integridade

- O arquivo final só é marcado `completed` depois de existir no disco; `file_size` vem do sistema de arquivos.
- Se o worker morrer durante `processing` e o arquivo final já estiver no disco, o host marca `completed` em vez de reiniciar.
- `restart` e `remove` só apagam arquivos cujo caminho conhecido esteja **dentro** do diretório de saída do download (`is_within`), evitando remoções fora da pasta.
- O teste de fumaça compara o arquivo baixado byte a byte com o conteúdo esperado no cenário sem `Range`.

## Limitações conhecidas

- **Retomada depende do servidor.** Sem `Range`, o yt-dlp recomeça; o Vydra não tenta download parcial próprio.
- **Fragmentos HLS/DASH** são retomados pelo yt-dlp quando possível; nem todo site mantém fragmentos parciais reutilizáveis.
- **Arquivos `.part` de outra URL/configuração** não são reaproveitados: o nome inclui título e ID do vídeo, e a linha do banco guarda o diretório/configuração originais.
- **Worker morto durante `processing`:** se o merge deixou apenas temporários e nenhum arquivo final, o download pode exigir `restart_required`; o host não tenta refazer o merge manualmente.
- **Windows** usa o mesmo fluxo, mas ainda não foi validado manualmente em uma máquina Windows (veja [windows-installation.md](windows-installation.md)).
