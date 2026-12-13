# 09 — FFmpeg

O FFmpeg é opcional para downloads progressivos (um único arquivo com vídeo e áudio), mas **necessário** para:

- combinar faixas de vídeo e áudio separadas (`needsMerging`);
- remuxar para MP4/WebM/MKV;
- converter áudio para MP3/M4A/WAV.

## Detecção

Mesmo mecanismo do yt-dlp:

1. `ffmpegPath` configurado (caminho inválido = erro explícito);
2. `~/.local/bin`;
3. `~/.cargo/bin`;
4. `/opt/homebrew/bin`;
5. `/usr/local/bin`;
6. `/usr/bin`;
7. `/bin`;
8. `PATH`.

O host passa `--ffmpeg-location <diretório ou binário>` ao yt-dlp quando encontra o FFmpeg. Sem FFmpeg, o yt-dlp ainda pode baixar formatos progressivos, mas falhará ao mesclar/converter.

## Argumentos usados

### Contêiner de vídeo

```bash
--merge-output-format <mp4|webm|mkv>
--remux-video <mp4|webm|mkv>
```

- `--merge-output-format` define o contêiner do merge de faixas separadas.
- `--remux-video` tenta remuxar o resultado sem recodificação.
- `original` não adiciona nenhum dos dois.

### Áudio

```bash
--extract-audio
--audio-format <mp3|m4a|wav>
--audio-quality 0
```

`--audio-quality 0` pede a melhor qualidade disponível para o codec escolhido.

## Regra de exclusividade

O host recusa downloads com `container` **e** `audioFormat` simultâneos (`INVALID_ARGUMENTS`). A UI também apresenta apenas um dos seletores, conforme o tipo da qualidade escolhida.

## Diagnóstico

Na tela **Configurações**, o botão **Verificar dependências** mostra:

- disponibilidade;
- caminho resolvido;
- primeira linha da versão;
- erro, se houver;
- permissão de escrita na pasta de downloads.

Também é possível executar:

```bash
video-downloader-host --check
```

## Instalação no macOS

```bash
brew install ffmpeg
ffmpeg -version
```

Se o FFmpeg não estiver no `PATH` do Chrome, informe o caminho absoluto nas configurações. Exemplo típico:

```text
/opt/homebrew/bin/ffmpeg
```

## Limitações

- Não há download automático de binários.
- Uma falha do FFmpeg aparece como erro do yt-dlp; o host não tenta “consertar” o arquivo parcial.
- Arquivos temporários do yt-dlp podem permanecer na pasta após falha de merge; eles não são limpos automaticamente nesta versão.
