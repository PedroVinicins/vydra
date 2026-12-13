#!/usr/bin/env python3
"""Teste manual de fila/cancelamento usando um yt-dlp falso.

Não depende de rede. Valida que:
- um download na fila pode ser cancelado antes de iniciar;
- um download ativo é encerrado e permanece cancelado;
- a vaga é liberada para o próximo download.

Uso: python3 native/scripts/smoke-test-cancel.py
"""

from __future__ import annotations

import json
import os
import stat
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

FAKE_YTDLP = """#!/usr/bin/env python3
import json, sys, time
for _ in range(120):
    print("@@PROGRESS@@" + json.dumps({
        "status": "downloading",
        "downloaded_bytes": 50,
        "total_bytes": 100,
        "speed": 10.0,
        "eta": 5,
        "filename": "fake.mp4",
    }), flush=True)
    time.sleep(0.5)
print("@@FILE@@/tmp/fake.mp4", flush=True)
"""


def write_message(proc: subprocess.Popen[bytes], payload: dict) -> None:
    body = json.dumps(payload).encode("utf-8")
    assert proc.stdin is not None
    proc.stdin.write(struct.pack("<I", len(body)) + body)
    proc.stdin.flush()


def read_message(proc: subprocess.Popen[bytes]) -> dict:
    assert proc.stdout is not None
    header = proc.stdout.read(4)
    if len(header) != 4:
        raise RuntimeError("host encerrou a saída")
    size = struct.unpack("<I", header)[0]
    return json.loads(proc.stdout.read(size))


def request(proc: subprocess.Popen[bytes], request_id: str, command: str, payload: dict) -> dict:
    write_message(proc, {"id": request_id, "type": command, "payload": payload})
    while True:
        message = read_message(proc)
        if message.get("type") == "RESPONSE" and message.get("id") == request_id:
            return message


def status(proc: subprocess.Popen[bytes], request_id: str, download_id: str) -> dict:
    response = request(proc, request_id, "GET_DOWNLOAD_STATUS", {"downloadId": download_id})
    assert response["ok"], response
    return response["payload"]["downloads"][0]


def wait_state(proc: subprocess.Popen[bytes], download_id: str, wanted: str) -> dict:
    deadline = time.time() + 20
    while time.time() < deadline:
        current = status(proc, f"poll-{time.time()}", download_id)
        if current["state"] == wanted:
            return current
        time.sleep(0.1)
    raise TimeoutError(f"{download_id} não alcançou {wanted}")


def main() -> int:
    root = Path(__file__).resolve().parent.parent
    host = root / "target" / "debug" / "video-downloader-host"
    if not host.is_file():
        print(f"Host não encontrado: {host}. Execute cargo build antes.", file=sys.stderr)
        return 2

    workdir = Path(tempfile.mkdtemp(prefix="vd-cancel-"))
    config_dir = workdir / "config"
    config_dir.mkdir(parents=True)
    fake = workdir / "fake-ytdlp.py"
    fake.write_text(FAKE_YTDLP, encoding="utf-8")
    fake.chmod(fake.stat().st_mode | stat.S_IEXEC)

    (config_dir / "config.json").write_text(
        json.dumps(
            {
                "downloadDir": str(workdir / "downloads"),
                "ytDlpPath": str(fake),
                "ffmpegPath": None,
                "maxConcurrentDownloads": 1,
                "defaultContainer": "mp4",
                "defaultQuality": "best",
            }
        ),
        encoding="utf-8",
    )

    env = dict(os.environ)
    env["VD_CONFIG_DIR"] = str(config_dir)
    # O Chrome inicia o host com a origem da extensão como primeiro argumento.
    origin = "chrome-extension://" + "a" * 32 + "/"
    proc = subprocess.Popen(
        [str(host), origin],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=env,
    )

    try:
        first = request(
            proc, "1", "START_DOWNLOAD", {"url": "https://1.1.1.1/a.mp4", "selector": "best"}
        )
        assert first["ok"], first
        first_id = first["payload"]["download"]["id"]

        second = request(
            proc, "2", "START_DOWNLOAD", {"url": "https://1.1.1.1/b.mp4", "selector": "best"}
        )
        second_id = second["payload"]["download"]["id"]

        cancelled = request(proc, "3", "CANCEL_DOWNLOAD", {"downloadId": second_id})
        assert cancelled["payload"]["download"]["state"] == "cancelled", cancelled
        print("cancelamento na fila ok")

        cancelled = request(proc, "4", "CANCEL_DOWNLOAD", {"downloadId": first_id})
        assert cancelled["payload"]["download"]["state"] == "cancelled", cancelled
        final = wait_state(proc, first_id, "cancelled")
        assert final["error"] == "Cancelado pelo usuário.", final
        print("cancelamento ativo ok")

        time.sleep(0.8)
        assert status(proc, "5", first_id)["state"] == "cancelled", "estado ressuscitou"
        assert status(proc, "6", second_id)["state"] == "cancelled"
        print("estado terminal preservado ok")

        third = request(
            proc, "7", "START_DOWNLOAD", {"url": "https://1.1.1.1/c.mp4", "selector": "best"}
        )
        third_id = third["payload"]["download"]["id"]
        request(proc, "8", "CANCEL_DOWNLOAD", {"downloadId": third_id})
        wait_state(proc, third_id, "cancelled")
        print("vaga liberada ok")

        proc.stdin.close()  # type: ignore[union-attr]
        proc.wait(timeout=10)
        print("OK: fila e cancelamento")
        return 0
    finally:
        if proc.poll() is None:
            proc.kill()


if __name__ == "__main__":
    sys.exit(main())
