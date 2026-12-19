# 16 — Solução de problemas

Para problemas específicos do host no Windows (registro HKCU, `Native host has exited`, MSVC/Defender, yt-dlp/FFmpeg), veja [windows-troubleshooting.md](windows-troubleshooting.md).

## Primeiro diagnóstico

Execute no terminal:

```bash
cd native
./target/release/video-downloader-host --check
```

Isso mostra, em JSON:

- yt-dlp: disponível, caminho, versão, erro;
- FFmpeg: idem;
- pasta de downloads e permissão de escrita;
- caminho da configuração e do banco.

Para testar uma URL sem abrir o Chrome:

```bash
./target/release/video-downloader-host --extract "https://exemplo.com/video"
```

## “Host nativo não encontrado” / selo Desconectado

Causas comuns:

1. o host não foi instalado;
2. o ID da extensão mudou depois de mover a pasta ou recarregar;
3. o Chrome não foi reiniciado após instalar o manifesto;
4. o caminho do binário no manifesto não existe mais.

Verifique:

```bash
cd native
./scripts/install-macos.sh --status
```

Se o ID estiver diferente do exibido em `chrome://extensions`, reinstale:

```bash
./scripts/install-macos.sh NOVO_ID
```

Feche **todas** as janelas do Chrome e reabra.

## “Native host has exited.” ou desconexão imediata

Essa mensagem significa que o Chrome conseguiu abrir o processo, mas ele
encerrou logo em seguida. Causas comuns:

1. **Binário antigo.** Versões anteriores do host não reconheciam o argumento
   de origem que o Chrome passa (`chrome-extension://<id>/`) e encerravam com o
   texto de uso. Recompile e reinstale o host:

   ```bash
   cd native
   cargo build --release
   ./scripts/install-macos.sh SEU_ID
   ```

   Depois clique em **Tentar novamente** no popup. Não é necessário reinstalar
   a extensão se o ID não mudou.

2. **Caminho do manifesto aponta para um binário removido.** Confirme com
   `./scripts/install-macos.sh --status`.
3. **Binário sem permissão de execução.** Rode `chmod +x` no caminho exibido
   pelo manifesto.
4. **ID da extensão diferente do `allowed_origins`.** Reinstale com o ID atual.

Para confirmar que o host responde como o Chrome o inicia:

```bash
cd native
python3 scripts/smoke-test.py --host target/release/video-downloader-host
```

O script inicia o binário com um argumento de origem, envia `PING` e faz um
download real.

## O host existe, mas o popup não conecta

- Recarregue a extensão em `chrome://extensions`.
- Confirme que o manifesto aponta para o binário release correto.
- Execute o binário manualmente no terminal para ver o stderr:

```bash
./native/target/release/video-downloader-host
```

O processo ficará aguardando mensagens; `Ctrl+C` encerra. Se houver erro de configuração ou banco, ele aparece no terminal.

- Verifique se outro aplicativo não removeu a permissão de execução do binário:

```bash
chmod +x native/target/release/video-downloader-host
```

## “yt-dlp não encontrado” / `DEPENDENCY_MISSING`

- Instale: `brew install yt-dlp ffmpeg`.
- Confirme: `which yt-dlp`.
- Se estiver em um caminho não padrão, informe o caminho absoluto em **Configurações → Binários**.
- Um caminho configurado inválido **não** usa fallback; corrija ou deixe em branco.

O Chrome pode iniciar o host com `PATH` reduzido. O host já procura `~/.local/bin`, Homebrew e `/usr/local/bin`, mas caminhos personalizados precisam ser configurados.

## `unsupported version of Python` no yt-dlp

Mensagem típica:

```text
ImportError: You are using an unsupported version of Python.
Only Python versions 3.11 and above are supported by yt-dlp
```

Causa: o `yt-dlp` é um script com `#!/usr/bin/env python3`, e o Chrome inicia o
host com `PATH` reduzido. Sem um Python novo nos diretórios usuais, o
interpretador resolvido é o `/usr/bin/python3` (3.9 no macOS).

A versão 0.2.0 do host já prioriza `~/.local/bin`, Homebrew, `/usr/local/bin` e
shims do pyenv no `PATH` dos processos filhos. Se o erro persistir:

1. Confirme que existe um Python 3.11+:

   ```bash
   /usr/local/bin/python3 --version
   /opt/homebrew/bin/python3 --version
   ```

2. Recompile e reinstale o host:

   ```bash
   cd native
   cargo build --release
   ./scripts/install-macos.sh SEU_ID
   ```

3. Alternativa: reinstale o yt-dlp como binário standalone ou via Homebrew,
   garantindo um shebang/interpretador compatível:

   ```bash
   brew install yt-dlp
   ```

4. Valide com o `PATH` mínimo que o Chrome usa:

   ```bash
   env -i HOME="$HOME" PATH=/usr/bin:/bin \
     ./target/release/video-downloader-host --check
   ```

Não use `--no-check-certificate` nem substitua o Python por uma versão antiga.

## Falha de certificado TLS

Mensagem típica:

```text
CERTIFICATE_VERIFY_FAILED
```

Causas:

- instalação do Python sem o bundle de certificados;
- yt-dlp antigo;
- certificados corporativos/proxy.

O host já define `SSL_CERT_FILE=/etc/ssl/cert.pem` quando a variável não existe e o arquivo está presente. Se o problema continuar:

```bash
python3 -m pip install --upgrade certifi
# ou reinstale o yt-dlp pelo Homebrew
brew upgrade yt-dlp
```

Não use `--no-check-certificate` nem desative TLS.

## YouTube pede runtime JavaScript

O yt-dlp pode informar que precisa de um runtime JS (por exemplo, Deno) para resolver desafios. Instale o runtime indicado pelo próprio erro e tente novamente. O projeto não instala dependências automaticamente.

## “Sign in to confirm you're not a bot” / login

O site exige sessão autenticada. Esta versão **não** captura cookies do navegador. Alternativas:

- baixar conteúdo que não exige login;
- aguardar uma versão futura com importação explícita de cookies (roadmap).

Não tente contornar paywall ou autenticação.

## `BLOCKED_URL`

A URL aponta para:

- `localhost`, `127.0.0.1`, `::1`;
- faixa privada (`10.x`, `172.16–31.x`, `192.168.x`);
- link-local/metadados (`169.254.x`);
- host `.local`, `.internal`, `.lan` ou de rótulo único;
- domínio que resolve para um desses endereços.

Use um domínio público. Se você realmente precisa baixar de um servidor local, essa versão não permite — a proteção é intencional.

## `EXTRACTION_FAILED`

- Tente a URL da página em vez do link do player.
- O site pode usar MSE/blob; veja [05 — Detecção de mídia](05-deteccao-de-midia.md).
- O player pode exigir interação ou login.
- Verifique a mensagem amigável: certificado, DRM, URL não suportada, vídeo privado.
- Teste a mesma URL com o yt-dlp no terminal para isolar o problema.

## `INVALID_ARGUMENTS`

- Seletor de formato não permitido.
- Contêiner fora de `mp4|webm|mkv|original`.
- Áudio fora de `mp3|m4a|wav|original`.
- Contêiner e áudio enviados juntos.

Recarregue a análise e escolha as opções novamente.

## Download fica em “Processando”

O FFmpeg pode estar mesclando ou convertendo. Se demorar demais:

- verifique o uso de CPU;
- confirme que o FFmpeg está instalado;
- cancele e tente uma qualidade progressiva (sem merge);
- verifique espaço em disco.

## O arquivo não aparece no Finder/Explorer

- O botão **Mostrar** só aparece para downloads `completed` com `filePath`.
- O arquivo pode ter sido movido/apagado; o host retorna `NOT_FOUND`.
- Para o histórico, o botão fica desabilitado quando não há caminho.
- No Windows, o host usa `explorer /select,<caminho>`; se o Explorer estiver em outro processo/usuário, pode não abrir.

## Histórico sumiu após reiniciar

- Se o SQLite não abriu, o host usa banco em memória e registra aviso no stderr.
- Verifique permissões em `~/Library/Application Support/VideoDownloader/`.
- O arquivo pode ter sido removido manualmente.

## Download interrompido, pausado ou “precisa reiniciar”

Ao reiniciar, o host **não** marca tudo como falho. Ele reconcilia o SQLite com os processos reais:

- `interrupted` + arquivo parcial + `Range`: o download é retomado automaticamente (`resuming`);
- `restart_required`: o servidor recusou `Range` ou não há parcial utilizável; use **Reiniciar**;
- `paused`: permanece pausado até você clicar **Retomar**;
- `cancelled`: nunca é recuperado; use **Reiniciar** para baixar de novo.

Se o download ficar preso em `preparing`/`resuming`, confira se há worker vivo:

```bash
ps aux | grep video-downloader-host
```

Feche o Chrome, encerre workers órfãos e reabra. O lock em `locks/<id>.lock` é liberado pelo SO quando o processo morre. Detalhes em [download-resume.md](download-resume.md).

## Configuração inválida ou corrompida

O host preserva o arquivo como `config.invalid-<timestamp>.json` e recria os padrões. Ajuste novamente pela interface. Para inspecionar:

```bash
cat "$HOME/Library/Application Support/VideoDownloader/config.json"
```

## O popup não detecta nada

- A página é `chrome://`, `file://` ou uma loja protegida? Não há injeção nessas páginas.
- A aba foi aberta antes de instalar/recarregar a extensão? O popup tenta reinjetar; se falhar, use a URL manual.
- Player em iframe cross-origin: o conteúdo interno não é inspecionado.
- Tente o botão de atualizar na seção “Fontes na página”.
- Use “Analisar a página atual com o yt-dlp”.

## O popup fecha e o download para

Não deveria: o host pode encerrar quando a porta Native Messaging cai, mas o **worker** do download é um processo destacado e continua. Ao reabrir o popup/gerenciador, o estado é reconstruído do SQLite.

Se o download realmente parar:

- verifique se o worker foi encerrado junto com o Chrome (política corporativa/Job Object no Windows);
- confirme que o servidor aceita `Range`; sem isso, o progresso pode recomeçar;
- veja `interrupted`/`restart_required` e use **Retomar**/**Reiniciar**.

## Conflito de porta / host antigo

Se você recompilou o binário enquanto um host antigo estava em execução:

- feche e reabra o Chrome para encerrar o processo antigo;
- confirme com `ps aux | grep video-downloader-host` (sem deixar processos órfãos).

## Como coletar logs úteis

1. Execute o host manualmente no terminal.
2. Reproduza a ação no popup.
3. Copie o stderr.
4. Remova URLs e caminhos pessoais antes de compartilhar.

## Reinstalação limpa

```bash
# host
cd native
./scripts/install-macos.sh --uninstall
cargo build --release
./scripts/install-macos.sh SEU_ID

# extensão
cd ../extension
rm -rf dist node_modules
npm install
npm run build
```

Depois recarregue `extension/dist` em `chrome://extensions` e reinicie o Chrome.
