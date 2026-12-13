#!/usr/bin/env python3
"""Teste de fumaça manual do protocolo Native Messaging.

Faz um download real de um MP4 público, valida progresso, histórico, bloqueio
de URL privada e exclusão de registro. Requer yt-dlp e FFmpeg instalados e
acesso à rede. Não faz parte de `cargo test` nem do build.

Uso:
    python3 native/scripts/smoke-test.py
    python3 native/scripts/smoke-test.py --host target/debug/video-downloader-host
    python3 native/scripts/smoke-test.py --url https://exemplo.com/video.mp4
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

DEFAULT_URL = (
    "https://test-videos.co.uk/vids/bigbuckbunny/mp4/h264/360/"
    "Big_Buck_Bunny_360_10s_10MB.mp4"
)


def write_message(proc: subprocess.Popen[bytes], payload: dict) -> None:
    body = json.dumps(payload).encode("utf-8")
    assert proc.stdin is not None
    proc.stdin.write(struct.pack("<I", len(body)) + body)
    proc.stdin.flush()


def read_message(proc: subprocess.Popen[bytes]) -> dict:
    assert proc.stdout is not None
    header = proc.stdout.read(4)
    if len(header) != 4:
        raise RuntimeError("o host encerrou a saída antes de uma resposta")
    size = struct.unpack("<I", header)[0]
    body = proc.stdout.read(size)
    return json.loads(body)


def request(
    proc: subprocess.Popen[bytes], request_id: str, command: str, payload: dict
) -> dict:
    write_message(proc, {"id": request_id, "type": command, "payload": payload})
    while True:
        message = read_message(proc)
        if message.get("type") == "RESPONSE" and message.get("id") == request_id:
            return message


def wait_for_state(proc, download_id: str, wanted: set[str], timeout: float = 180.0) -> dict:
    deadline = time.time() + timeout
    while time.time() < deadline:
        message = read_message(proc)
        if message.get("type") != "EVENT":
            continue
        payload = message.get("payload") or {}
        if payload.get("id") != download_id:
            continue
        state = payload.get("state")
        print(f"  evento {message.get('event')}: {state} ({payload.get('progress', 0):.1f}%)")
        if state in wanted:
            return payload
    raise TimeoutError(f"estado {wanted} não alcançado")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--host", default=None, help="binário do host")
    parser.add_argument("--url", default=DEFAULT_URL)
    parser.add_argument("--keep", action="store_true", help="mantém arquivos temporários")
    args = parser.parse_args()

    root = Path(__file__).resolve().parent.parent
    host = Path(args.host) if args.host else root / "target" / "debug" / "video-downloader-host"
    if not host.is_file():
        print(f"Host não encontrado: {host}. Execute cargo build antes.", file=sys.stderr)
        return 2

    yt_dlp = shutil.which("yt-dlp")
    ffmpeg = shutil.which("ffmpeg")
    if not yt_dlp:
        print("yt-dlp não encontrado no PATH.", file=sys.stderr)
        return 2

    workdir = Path(tempfile.mkdtemp(prefix="vd-smoke-"))
    config_dir = workdir / "config"
    download_dir = workdir / "downloads"
    config_dir.mkdir(parents=True)
    (config_dir / "config.json").write_text(
        json.dumps(
            {
                "downloadDir": str(download_dir),
                "ytDlpPath": yt_dlp,
                "ffmpegPath": ffmpeg,
                "maxConcurrentDownloads": 2,
                "defaultContainer": "mp4",
                "defaultQuality": "best",
            }
        ),
        encoding="utf-8",
    )

    env = dict(os.environ)
    env["VD_CONFIG_DIR"] = str(config_dir)
    # O Chrome inicia o host com a origem da extensão como primeiro argumento.
    # O teste replica isso para pegar regressões de parsing de argumentos.
    origin = "chrome-extension://" + "a" * 32 + "/"
    proc = subprocess.Popen(
        [str(host), origin],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=env,
    )

    try:
        pong = request(proc, "1", "PING", {})
        assert pong["ok"] and pong["payload"]["protocolVersion"] == 1, pong
        print("PING ok:", pong["payload"]["hostVersion"])

        deps = request(proc, "2", "CHECK_DEPENDENCIES", {})
        assert deps["ok"], deps
        assert deps["payload"]["ytDlp"]["available"], deps["payload"]["ytDlp"]
        print("Dependências ok")

        extracted = request(proc, "3", "EXTRACT_INFO", {"url": args.url})
        assert extracted["ok"], extracted
        info = extracted["payload"]
        qualities = info["qualities"]
        assert qualities, "nenhuma qualidade retornada"
        selector = qualities[0]["selector"]
        print(f"Extração ok: {info['title']} ({len(qualities)} opções)")

        started = request(
            proc,
            "4",
            "START_DOWNLOAD",
            {"url": args.url, "selector": selector, "title": info["title"]},
        )
        assert started["ok"], started
        download_id = started["payload"]["download"]["id"]
        final = wait_for_state(proc, download_id, {"completed", "failed", "cancelled"})
        assert final["state"] == "completed", final
        assert final["filePath"] and Path(final["filePath"]).is_file(), final
        print("Download concluído:", final["filePath"])

        status = request(proc, "5", "GET_DOWNLOAD_STATUS", {"downloadId": download_id})
        assert status["ok"] and status["payload"]["downloads"][0]["state"] == "completed"

        history = request(proc, "6", "GET_HISTORY", {})
        assert history["ok"] and history["payload"]["total"] >= 1
        print("Histórico ok:", history["payload"]["total"], "registro(s)")

        blocked = request(
            proc, "7", "EXTRACT_INFO", {"url": "http://169.254.169.254/latest/meta-data"}
        )
        assert not blocked["ok"] and blocked["error"]["code"] == "BLOCKED_URL", blocked
        print("Bloqueio de metadados ok")

        deleted = request(proc, "8", "DELETE_HISTORY", {"downloadId": download_id})
        assert deleted["ok"], deleted
        after = request(proc, "9", "GET_HISTORY", {})
        assert after["payload"]["total"] == 0, after
        print("Exclusão de registro ok")

        proc.stdin.close()  # type: ignore[union-attr]
        proc.wait(timeout=10)
        print("OK: teste de fumaça concluído")
        return 0
    finally:
        if proc.poll() is None:
            proc.kill()
        if not args.keep:
            shutil.rmtree(workdir, ignore_errors=True)
        else:
            print("Arquivos preservados em", workdir)


if __name__ == "__main__":
    sys.exit(main())
