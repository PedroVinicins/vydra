# Estados de download

Os estados são persistidos como texto em `downloads.status` e compartilhados entre host, worker e extensão. A fonte de verdade das transições é `native/src/state.rs`; o espelho TypeScript fica em `extension/src/shared/protocol.ts`.

## Tabela de estados

| Estado | Significado | Worker vivo? | Ações na UI |
| --- | --- | --- | --- |
| `queued` | Criado; aguardando vaga de concorrência. | Não (até o scheduler iniciar) | Pausar, Cancelar |
| `preparing` | Worker iniciou; resolve binários/pastas/temporários. | Sim | Pausar, Cancelar |
| `downloading` | Transferência em andamento. | Sim | Pausar, Cancelar |
| `processing` | Transferência concluída; merge/remux/conversão em curso. | Sim | Pausar, Cancelar |
| `resuming` | Worker iniciado para continuar um download parado. | Sim (ou prestes a) | Pausar, Cancelar |
| `paused` | Pausado pelo usuário; temporários preservados. | Não | Retomar (quando suportado), Reiniciar, Remover |
| `interrupted` | Interrompido inesperadamente; temporários podem ser retomáveis. | Não | Retomar (quando suportado), Reiniciar, Remover |
| `restart_required` | Não há retomada possível/segura; é preciso recomeçar. | Não | Reiniciar, Remover |
| `completed` | Arquivo final verificado no disco. | Não | Mostrar, Reiniciar, Remover |
| `failed` | Falha definitiva; não é retomado automaticamente. | Não | Reiniciar, Remover |
| `cancelled` | Cancelado pelo usuário; nunca é recuperado automaticamente. | Não | Reiniciar, Remover |

Classificações usadas pela extensão:

- **em execução** (`isRunningState`): `queued`, `preparing`, `downloading`, `processing`, `resuming`;
- **exige atenção** (`needsAttention`): `paused`, `interrupted`, `restart_required`;
- **final** (`isTerminalState`): `completed`, `failed`, `cancelled`;
- **retomável** (`canResumeState`): `paused`/`interrupted` e `resumeSupported !== false`;
- **reiniciável** (`canRestartState`): qualquer estado que não esteja em execução.

## Transições automáticas permitidas

```text
queued ─┬─► preparing ─► downloading ─► processing ─► completed
        │        │            │              │
        ├────────┴────────────┴──────────────┴─► paused
        │        └────────────┴──────────────┴─► interrupted
        ├─────────────────────┴──────────────┴─► cancelled
        └─────────────────────┴──────────────┴─► restart_required

paused      ─► resuming | cancelled | interrupted | restart_required
interrupted ─► resuming | paused | cancelled | restart_required
resuming    ─► preparing | downloading | processing | completed
             | paused | interrupted | cancelled | failed | restart_required
restart_required ─► cancelled
completed | failed | cancelled ─► (nenhuma transição automática)
```

Reiniciar um download `completed`, `failed`, `cancelled`, `paused`, `interrupted` ou `restart_required` é uma ação **explícita** (`RESTART_DOWNLOAD`): incrementa `attempt`, limpa estado/PID/erro e inicia de novo. A recuperação automática nunca usa essa via, o que garante que downloads cancelados não sejam ressuscitados.

## Regras de recuperação

| Situação encontrada no startup/monitor | Decisão |
| --- | --- |
| Worker vivo (PID do banco ou do lock) | Nada a fazer; opcionalmente corrige `worker_pid`. |
| `processing` e o arquivo final já existe no disco | Marca `completed` sem rebaixar. |
| Worker morto + arquivo parcial + Range suportado | `interrupted` com `resumeSupported=true`; auto-retomada. |
| Worker morto + arquivo parcial + Range recusado | `restart_required` com `resumeSupported=false`. |
| Worker morto sem parcial e progresso 0 | Recomeça do zero (`queued`, até 3 tentativas). |
| `paused` | Nunca é retomado automaticamente. |
| `cancelled` | Nunca é recuperado. |
| Dois hosts/workers para o mesmo ID | O lock exclusivo faz o segundo worker sair sem tocar no arquivo. |

## Campos persistidos relevantes

| Campo | Uso |
| --- | --- |
| `status` | Estado atual. |
| `progress`, `downloaded_bytes`, `total_bytes` | Progresso para UI e decisão de retomada. |
| `speed_bps`, `eta_seconds` | Métricas da transferência. |
| `destination_path` | Destino informado cedo pelo yt-dlp; base para localizar temporários e arquivo final. |
| `temp_path` | `.part`/fragmento conhecido. |
| `file_path`, `file_size` | Resultado final. |
| `resume_supported`, `resume_reason` | Se retomar é possível e por quê. |
| `download_dir` | Diretório efetivo no momento da criação; imune a mudanças posteriores de configuração. |
| `worker_pid` | PID do worker; combinado ao lock para detectar processos vivos. |
| `attempt` | Tentativa atual (1 na criação; incrementa no reinício). |
| `stop_requested`, `stop_state` | Pedido de pausa/cancelamento em andamento. |

`resumeSupported` chega à UI como `Some(true)` (retomável), `Some(false)` (recomeçar) ou `null`/ausente (ainda não avaliado).
