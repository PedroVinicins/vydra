# Solução de problemas no Windows

Guia específico para o host Native Messaging no Windows x64. Para problemas gerais da extensão, veja também [16 — Solução de problemas](16-solucao-de-problemas.md).

## Diagnóstico rápido

```powershell
# Estado da instalação (manifesto + registro + caminhos)
& "$env:LOCALAPPDATA\VideoDownloader\bin\video-downloader-host.exe" --install-status

# Dependências, configuração e diretório de downloads
& "$env:LOCALAPPDATA\VideoDownloader\bin\video-downloader-host.exe" --check

# Chave do Chrome (deve existir e apontar para o manifesto)
reg query "HKCU\Software\Google\Chrome\NativeMessagingHosts\com.pedro.videodownloader" /ve

# Manifesto
Get-Content "$env:LOCALAPPDATA\VideoDownloader\manifests\com.pedro.videodownloader.json"
```

## "Specified native messaging host not found"

O Chrome não encontrou o host. Verifique, nesta ordem:

1. **A chave existe?** `reg query` acima deve retornar o caminho do manifesto.
2. **O valor aponta para o arquivo certo?** O valor padrão (`/ve`) deve ser o caminho **completo** do `.json`, não do `.exe`.
3. **O manifesto existe nesse caminho?** `Test-Path` no valor retornado.
4. **O JSON é válido?** `Get-Content ... | ConvertFrom-Json` não pode falhar.
5. **O `path` dentro do manifesto aponta para `video-downloader-host.exe` existente?**
6. **O Chrome foi reiniciado por completo?** Feche todas as janelas (inclusive em segundo plano) e reabra.

Se o registro estiver ausente, rode novamente:

```powershell
cd native\scripts
.\install-windows.ps1 <ID_DA_EXTENSAO>
```

## "Native host has exited" / a porta fecha sozinha

O processo iniciou e morreu. Causas comuns:

- **DLL do Visual C++ ausente.** Instale o [Microsoft Visual C++ Redistributable x64](https://aka.ms/vs/17/release/vc_redist.x64.exe). Builds MSVC dependem do runtime.
- **Executável de outra arquitetura** (ARM64/32 bits). Use o build `x86_64-pc-windows-msvc`.
- **Antivírus/Defender bloqueando** o processo destacado. Adicione uma exclusão para `%LOCALAPPDATA%\VideoDownloader\bin\video-downloader-host.exe` e para a pasta de downloads.
- **Banco corrompido ou sem permissão.** O host cai para um banco em memória e registra aviso; se `history.sqlite3` estiver bloqueado por outro processo, veja a seção de banco abaixo.

Para ver o erro real, execute o host manualmente em um `cmd`/PowerShell:

```powershell
& "$env:LOCALAPPDATA\VideoDownloader\bin\video-downloader-host.exe" --check
```

Erros vão para `stderr`. O host **não** deve ser executado sem argumentos fora do Chrome: nesse modo ele espera o enquadramento Native Messaging no stdin.

## A extensão conecta, mas yt-dlp não é encontrado

O host não assume que yt-dlp está no `PATH` do Chrome. Confirme com `--check` qual caminho foi detectado. Opções:

1. instalar via winget/Chocolatey (o host procura `WinGet\Links` e `chocolatey\bin`);
2. copiar `yt-dlp.exe` para `%LOCALAPPDATA%\VideoDownloader\bin`;
3. definir o caminho absoluto em `config.json`:

```json
{
  "ytDlpPath": "C:\\ferramentas\\yt-dlp.exe",
  "ffmpegPath": "C:\\ferramentas\\ffmpeg.exe"
}
```

Um caminho configurado que não seja um executável válido é rejeitado com erro explícito — corrija o caminho em vez de removê-lo silenciosamente.

Se yt-dlp foi instalado via `pip`, ele depende do Python. Prefira o executável autônomo (`yt-dlp.exe`) para evitar problemas de `PATH`/venv no processo iniciado pelo Chrome.

## FFmpeg não encontrado / falha ao combinar faixas

Vídeos com faixas separadas (vídeo + áudio) e conversões precisam de FFmpeg. O host passa `--ffmpeg-location` quando encontra o binário. Se o download falhar em `processing`:

- confirme `ffmpeg -version` no PowerShell;
- rode `--check` e veja o caminho detectado;
- instale via `winget install Gyan.FFmpeg` ou copie `ffmpeg.exe` para a pasta de binários.

## Download inicia e fica em `interrupted`/`restart_required`

- `interrupted` com **Retomar** disponível: o arquivo `.part` foi preservado e o servidor aceita `Range`.
- `restart_required`: o servidor recusou retomada ou não há parcial utilizável. Use **Reiniciar**.
- Se todos os downloads caem em `failed` imediatamente, veja o campo de erro na UI e rode `--check`. Erros comuns: URL privada/bloqueada, dependência ausente, diretório de downloads sem permissão.

## Downloads não continuam após fechar o Chrome

O worker é criado com `DETACHED_PROCESS`, `CREATE_NEW_PROCESS_GROUP`, `CREATE_NO_WINDOW` e `CREATE_BREAKAWAY_FROM_JOB`. Se o ambiente (política corporativa, antivírus, Job Object restritivo) impedir o breakaway, o host tenta novamente sem `CREATE_BREAKAWAY_FROM_JOB`. Nesse caso o worker ainda é destacado, mas pode ser encerrado junto com o Job do Chrome. Verifique políticas de grupo/EDR e os logs do host.

## Dois downloads iguais / worker duplicado

Não deveria ocorrer:

- `START_DOWNLOAD` deduplica por URL + configuração entre estados vivos;
- cada download tem lock exclusivo em `%LOCALAPPDATA%\VideoDownloader\locks\<id>.lock`;
- o monitor só inicia worker para linhas sem PID vivo.

Se acontecer, feche o Chrome, confirme que não há `video-downloader-host.exe --worker` órfão no Gerenciador de Tarefas e remova o lock correspondente com o host parado. Não apague `history.sqlite3`.

## Pausar/cancelar não encerra o yt-dlp

O host grava `stop_requested` e encerra a árvore com `taskkill /PID <pid> /T /F`. Se o processo continuar:

```powershell
taskkill /IM yt-dlp.exe /T /F
```

Verifique se o worker e o yt-dlp foram iniciados com o mesmo usuário. Em seguida, reabra o gerenciador: o monitor reconcilia o estado e limpa o pedido de parada quando o PID morre.

## O banco não abre / histórico vazio

- `history.sqlite3` fica em `%LOCALAPPDATA%\VideoDownloader`.
- Feche o Chrome antes de copiar/mover o arquivo.
- Não apague `-wal`/`-shm` isoladamente enquanto o host estiver rodando.
- Se o banco estiver corrompido, renomeie-o (não apague) e reabra o Chrome; o host recria o esquema. O histórico antigo pode ser recuperado com ferramentas SQLite.

## Caminhos com acentos, espaços ou OneDrive

O host usa caminhos absolutos e não depende de shell. Ainda assim:

- evite diretórios sincronizados pelo OneDrive para downloads grandes (bloqueios e locks);
- confirme que o diretório configurado existe e é gravável (`--check` retorna `downloadDirWritable`);
- caminhos com `%LOCALAPPDATA%`/`%USERPROFILE%` são expandidos; aspas em volta do caminho são removidas.

## O instalador não executa (`execution of scripts is disabled`)

```powershell
powershell -ExecutionPolicy Bypass -File .\install-windows.ps1 <ID>
```

Ou, na sessão atual:

```powershell
Set-ExecutionPolicy -Scope Process Bypass
```

## O ID da extensão mudou

Extensões carregadas sem compactação usam um ID derivado do caminho/chave. Se você mover a pasta ou recarregar de outro local, o ID pode mudar e o manifesto deixa de autorizar a origem. Copie o novo ID em `chrome://extensions` e rode o instalador novamente.

Para um ID estável, adicione uma chave pública ao `manifest.json` (veja [17 — Roadmap](17-roadmap.md)).

## Ainda com problema

Cole no relatório:

- saída de `--install-status`;
- saída de `--check`;
- versão do Chrome e do Windows (`winver`);
- conteúdo do manifesto (sem dados pessoais além dos caminhos);
- mensagem de erro exibida na UI;
- se possível, execute o host em um terminal e reproduza o comando que falhou.
