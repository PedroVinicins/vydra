# 04 — Uso

## Popup

O popup tem 420 × 600 px e concentra o fluxo rápido de download.

### Cabeçalho

- **Selo de conexão:** Conectado, Conectando, Desconectado ou Verificando. Clique para tentar reconectar.
- **Botão de gerenciador:** abre `manager.html` em uma nova aba.

### Página

Mostra o título e a URL da aba ativa. Somente páginas `http://` e `https://` são analisáveis; páginas `chrome://`, `file://` ou o próprio Chrome não expõem mídia.

### Fontes na página

A lista exibe candidatos detectados com rótulos:

| Rótulo | Significado |
| --- | --- |
| HTML5 | Elemento `<video>` ou `<source>` |
| Arquivo direto | URL com extensão de vídeo |
| Áudio | URL ou elemento de áudio |
| Stream | `.m3u8` ou `.mpd` |
| Player incorporado | `iframe` (o yt-dlp pode ou não suportar) |
| Página | A própria URL da página |

Ao clicar em um candidato, a análise com o yt-dlp começa imediatamente. O botão de atualizar no cabeçalho da seção refaz a varredura.

Se o script de conteúdo não responder (aba aberta antes da instalação/recarga), o popup injeta `content.js` na aba e tenta novamente. Se ainda assim falhar, a URL da página continua disponível para análise.

### URL manual

Cole uma URL HTTP/HTTPS e clique em **Analisar** (ou pressione Enter). A validação local rejeita:

- esquemas diferentes de HTTP/HTTPS;
- credenciais embutidas (`usuario:senha@`);
- `localhost`, hosts de rótulo único, `.local`, `.internal`, `.lan` e similares;
- IPs privados, loopback, link-local, multicast e metadados de nuvem.

O host repete todas as verificações, incluindo DNS, antes de executar qualquer processo.

### Análise e qualidade

Após a análise, o cartão mostra:

- título, uploader, duração, thumbnail, aviso de DRM e transmissão ao vivo;
- seletor de qualidade baseado nos formatos reais retornados pelo yt-dlp;
- contêiner de vídeo **ou** formato de áudio, dependendo da opção escolhida;
- dica quando a qualidade exige mesclar vídeo + áudio;
- botão **Baixar**.

Formatos de contêiner:

- `MP4`, `WebM`, `MKV` — aplica `--merge-output-format` e `--remux-video`;
- `Original` — mantém o contêiner retornado pelo yt-dlp.

Formatos de áudio:

- `MP3`, `M4A`, `WAV`, `Original` — usa `--extract-audio --audio-format`.

Não é permitido combinar contêiner de vídeo e conversão de áudio no mesmo download; a UI apresenta apenas um dos dois.

### Downloads recentes

Os quatro downloads mais recentes aparecem no popup com:

- estado real (Aguardando, Preparando, Baixando, Processando, Retomando, Pausado, Interrompido, Precisa reiniciar, Concluído, Cancelado, Falhou);
- barra de progresso e percentual apenas quando há progresso real;
- bytes baixados/total, velocidade e ETA em execução; bytes parciais e tentativa quando parado;
- motivo legível quando a retomada não é possível;
- o gerenciador oferece as ações completas (pausar, retomar, reiniciar, cancelar, remover, mostrar).

## Gerenciador

Abra pelo botão no popup, pelo menu de opções da extensão ou diretamente em `chrome-extension://<ID>/manager.html`.

### Downloads

- Contadores de ativos, concluídos, falhos e cancelados.
- Partição **Retomar ou reiniciar** para `paused`, `interrupted` e `restart_required`, com motivo e ações coerentes.
- Partição **Fila e downloads ativos** com progresso real, **Pausar** e **Cancelar**.
- Histórico da sessão com **Mostrar**, **Reiniciar** e **Remover**.
- Botão **Abrir pasta** para a pasta configurada.

### Histórico

- Consulta `GET_HISTORY` com limite de 200 registros na UI (o host aceita até 500).
- Filtro por título, URL ou caminho.
- **Mostrar no Finder/Explorer** para arquivos existentes.
- Exclusão em dois cliques: o primeiro arma a confirmação, o segundo remove a linha do SQLite. **O arquivo nunca é apagado.**

### Configurações

- Pasta de downloads (aceita caminho absoluto ou `~/`).
- Caminhos opcionais de yt-dlp e FFmpeg.
- Contêiner padrão, qualidade padrão e downloads simultâneos (1–6).
- Diagnóstico com versão/caminho de yt-dlp e FFmpeg, permissão de escrita, caminho da configuração e do banco.
- Salvar aplica a configuração imediatamente aos próximos downloads.

### Sobre

- Versão do host, protocolo, sistema e arquitetura.
- Dependências detectadas.
- Limites conhecidos (DRM, MSE/blob, retomada dependente de `Range`, runtime JavaScript, validação pendente no Windows).
- Lista de códigos de erro.

## Mensagens de erro comuns

| Código | O que fazer |
| --- | --- |
| `BLOCKED_URL` | A URL aponta para rede local/interna. Use um domínio público. |
| `INVALID_URL` | Verifique protocolo, host e credenciais embutidas. |
| `DEPENDENCY_MISSING` | Instale ou configure yt-dlp/FFmpeg nas configurações. |
| `EXTRACTION_FAILED` | Tente a URL da página; o site pode exigir login ou runtime JS. |
| `DOWNLOAD_FAILED` | Veja a mensagem do yt-dlp; espaço em disco e rede são causas comuns. |
| `HOST_UNAVAILABLE` | Reabra o popup, reconecte e, se necessário, reinstale o host. |
| `TIMEOUT` | A análise pode ter excedido 180 s; tente novamente. |

## Boas práticas

- Mantenha o popup aberto apenas durante a análise. Depois de iniciado, o download roda em um worker destacado e continua mesmo se o Chrome ou o host fecharem; ao reabrir, o estado é reconstruído do SQLite.
- Evite iniciar muitos downloads simultâneos em redes lentas; o padrão é 2.
- Use a URL da página quando o player usar MSE/blob.
- Não use o projeto para conteúdo protegido ou sem autorização.
