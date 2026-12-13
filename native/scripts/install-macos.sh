#!/usr/bin/env bash
# Instala o host Native Messaging do Vydra no Google Chrome (macOS).
set -euo pipefail

HOST_NAME="com.pedro.videodownloader"
MANIFEST_DIR="$HOME/Library/Application Support/Google/Chrome/NativeMessagingHosts"
MANIFEST_PATH="$MANIFEST_DIR/$HOST_NAME.json"
APP_SUPPORT_DIR="$HOME/Library/Application Support/VideoDownloader"
BINARY_DIR="$APP_SUPPORT_DIR/bin"

uso() {
  cat <<'TXT'
Uso:
  install-macos.sh <ID_DA_EXTENSAO> [--binary CAMINHO]
      Compila o host ou instala um binário existente e registra no Chrome.
  install-macos.sh --uninstall
      Remove o manifesto do host (não remove o binário nem os dados).
  install-macos.sh --status
      Mostra o manifesto instalado.

O ID tem 32 caracteres de "a" a "p" e aparece em chrome://extensions
com o Modo do desenvolvedor ativado.

Exemplos:
  ./install-macos.sh aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
  ./install-macos.sh aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa --binary ./video-downloader-host
TXT
}

if [[ $# -eq 1 && "$1" == "--uninstall" ]]; then
  rm -f "$MANIFEST_PATH"
  echo "Manifesto removido: $MANIFEST_PATH"
  echo "O binário e os dados locais foram mantidos."
  echo "Feche e abra o Chrome novamente."
  exit 0
fi

if [[ $# -eq 1 && "$1" == "--status" ]]; then
  if [[ -f "$MANIFEST_PATH" ]]; then
    echo "Manifesto instalado em $MANIFEST_PATH:"
    cat "$MANIFEST_PATH"
  else
    echo "Nenhum manifesto instalado em $MANIFEST_PATH."
  fi
  exit 0
fi

if [[ $# -lt 1 || $# -gt 3 ]]; then
  uso >&2
  exit 1
fi

EXTENSION_ID="$1"
if [[ ! "$EXTENSION_ID" =~ ^[a-p]{32}$ ]]; then
  echo "ID inválido: '$EXTENSION_ID'. Copie o ID de 32 caracteres em chrome://extensions." >&2
  exit 1
fi

BINARY_SOURCE=""
if [[ $# -eq 3 && "$2" == "--binary" ]]; then
  BINARY_SOURCE="$3"
elif [[ $# -ne 1 ]]; then
  uso >&2
  exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
NATIVE_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
PROJECT_DIR="$(cd "$NATIVE_DIR/.." && pwd)"

if [[ -n "$BINARY_SOURCE" ]]; then
  if [[ ! -f "$BINARY_SOURCE" ]]; then
    echo "Binário não encontrado: $BINARY_SOURCE" >&2
    exit 1
  fi
  mkdir -p "$BINARY_DIR"
  HOST="$BINARY_DIR/video-downloader-host"
  cp "$BINARY_SOURCE" "$HOST"
  chmod 755 "$HOST"
  echo "Binário precompilado instalado em: $HOST"
else
  if ! command -v cargo >/dev/null 2>&1; then
    echo "cargo não encontrado. Instale o Rust (https://rustup.rs) ou passe --binary com um host compatível." >&2
    exit 1
  fi
  echo "Compilando o host (release)…"
  cargo build --release --manifest-path "$NATIVE_DIR/Cargo.toml"
  HOST="$NATIVE_DIR/target/release/video-downloader-host"
  if [[ ! -x "$HOST" ]]; then
    echo "Binário não encontrado ou sem permissão de execução: $HOST" >&2
    exit 1
  fi
fi

mkdir -p "$MANIFEST_DIR"
python3 - "$MANIFEST_PATH" "$HOST_NAME" "$HOST" "$EXTENSION_ID" <<'PY'
import json
import os
import sys
import tempfile

manifest_path, host_name, host_path, extension_id = sys.argv[1:]
manifest = {
    "name": host_name,
    "description": "Vydra local native host",
    "path": os.path.abspath(host_path),
    "type": "stdio",
    "allowed_origins": [f"chrome-extension://{extension_id}/"],
}
folder = os.path.dirname(manifest_path)
fd, temporary_path = tempfile.mkstemp(prefix=".vydra-manifest-", dir=folder)
try:
    with os.fdopen(fd, "w", encoding="utf-8") as output:
        json.dump(manifest, output, ensure_ascii=False, indent=2)
        output.write("\n")
    os.chmod(temporary_path, 0o600)
    os.replace(temporary_path, manifest_path)
except Exception:
    try:
        os.unlink(temporary_path)
    except OSError:
        pass
    raise
PY

echo
echo "Host registrado: $MANIFEST_PATH"
echo "Binário:         $HOST"
echo "Extensão:        chrome-extension://$EXTENSION_ID/"
echo
if command -v yt-dlp >/dev/null 2>&1; then
  echo "yt-dlp: $(command -v yt-dlp) ($(yt-dlp --version 2>/dev/null || echo 'versão indisponível'))"
else
  echo "Aviso: yt-dlp não está no PATH deste terminal. Configure o caminho nas opções da extensão."
  echo "       Sugestão: brew install yt-dlp ffmpeg"
fi
if command -v ffmpeg >/dev/null 2>&1; then
  echo "FFmpeg: $(command -v ffmpeg)"
else
  echo "Aviso: FFmpeg não está no PATH deste terminal. Downloads com faixas separadas podem falhar."
fi

echo
echo "Próximos passos:"
echo "  1. Recarregue a extensão em chrome://extensions (botão Atualizar)."
echo "  2. Feche e reabra o Chrome para o Native Messaging valer."
echo "  3. Abra o popup e confirme o status 'Conectado'."
echo
echo "Diagnóstico direto do host:"
"$HOST" --check || true
echo
echo "Projeto: $PROJECT_DIR"
