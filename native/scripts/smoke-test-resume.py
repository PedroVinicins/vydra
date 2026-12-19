#!/usr/bin/env python3
"""Teste de fumaça P0: retomada, reinício do host/reboot, pause, cancelamento.

O teste usa um `yt-dlp` falso controlável (grava bytes determinísticos em
`.part` e imprime os mesmos marcadores do yt-dlp real) e conversa com o host
pelo enquadramento real do Native Messaging. Nenhuma rede externa é usada.

Uso:
    python3 native/scripts/smoke-test-resume.py [--binary CAMINHO] [--no-build]

Requisitos: Python 3.9+, binário compilado (o script compila com
`cargo build --release` por padrão) e ambiente Unix (macOS/Linux). No Windows
o teste é ignorado; a lógica de plataforma é coberta pelos testes Rust.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import signal
import sqlite3
import struct
import subprocess
import sys
import tempfile
import time
import traceback
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
NATIVE = ROOT / "native"

FAKE_YTDLP = r"""#!/usr/bin/env python3
import json
import os
import sys
import time
from pathlib import Path

args = sys.argv[1:]
paths = None
for index, arg in enumerate(args):
    if arg == "--paths" and index + 1 < len(args):
        paths = Path(args[index + 1])
if paths is None:
    print("ERROR: sem --paths", file=sys.stderr)
    sys.exit(2)
paths.mkdir(parents=True, exist_ok=True)

mode = os.environ.get("FAKE_MODE", "range")
total = int(os.environ.get("FAKE_TOTAL", "65536"))
chunk = int(os.environ.get("FAKE_CHUNK", "4096"))
delay = float(os.environ.get("FAKE_DELAY", "0.15"))
log = os.environ.get("FAKE_LOG")
dest = paths / "fake-video.mp4"
part = Path(str(dest) + ".part")
payload = bytes((i % 251 for i in range(total)))

def log_line(text):
    if log:
        with open(log, "a", encoding="utf-8") as handle:
            handle.write(f"{text} {os.getpid()} {dest} {time.time()}\n")

log_line("START")
print(f"@@DEST@@{dest}", flush=True)

if mode == "fail-range":
    part.write_bytes(payload[: min(chunk, total)])
    print("@@PROGRESS@@" + json.dumps({
        "status": "downloading",
        "downloaded_bytes": min(chunk, total),
        "total_bytes": total,
        "tmpfilename": str(part),
        "speed": 1000.0,
        "eta": 1,
        "_percent": 1.0,
    }), flush=True)
    print("ERROR: Unable to resume: server doesn't support Range requests", file=sys.stderr, flush=True)
    sys.exit(1)

offset = part.stat().st_size if part.exists() else 0
if mode == "no-range":
    offset = 0
if offset > total:
    offset = 0
with open(part, "wb") as handle:
    handle.write(payload[:offset])
    position = offset
    while position < total:
        end = min(position + chunk, total)
        handle.write(payload[position:end])
        handle.flush()
        position = end
        print("@@PROGRESS@@" + json.dumps({
            "status": "downloading",
            "downloaded_bytes": position,
            "total_bytes": total,
            "tmpfilename": str(part),
            "speed": 1000.0,
            "eta": max(0, int((total - position) / max(chunk, 1) * delay)),
            "_percent": position / total * 100.0,
        }), flush=True)
        if position < total:
            time.sleep(delay)

print("@@PROGRESS@@" + json.dumps({
    "status": "finished",
    "downloaded_bytes": total,
    "total_bytes": total,
    "filename": str(dest),
}), flush=True)
os.replace(part, dest)
print(f"@@FILE@@{dest}", flush=True)
log_line("DONE")
"""


def log(message: str) -> None:
    print(f"[smoke] {message}", flush=True)


class SmokeFailure(RuntimeError):
    pass


def check(condition: bool, message: str) -> None:
    if not condition:
        raise SmokeFailure(message)


class Host:
    """Host Native Messaging real, com leitura de respostas e eventos."""

    def __init__(self, binary: Path, env: dict[str, str], label: str):
        self.label = label
        self.stderr_path = Path(env["VD_CONFIG_DIR"]) / f"host-{label}.log"
        self.stderr_file = open(self.stderr_path, "ab")
        self.proc = subprocess.Popen(
            [str(binary)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=self.stderr_file,
            env=env,
        )
        self.counter = 0
        self.events: list[dict] = []

    def _write(self, message: dict) -> None:
        data = json.dumps(message).encode("utf-8")
        assert self.proc.stdin is not None
        self.proc.stdin.write(struct.pack("=I", len(data)) + data)
        self.proc.stdin.flush()

    def _read(self) -> dict:
        assert self.proc.stdout is not None
        raw = self.proc.stdout.read(4)
        if len(raw) != 4:
            raise SmokeFailure(f"host {self.label} encerrou a saída")
        (size,) = struct.unpack("=I", raw)
        payload = self.proc.stdout.read(size)
        if len(payload) != size:
            raise SmokeFailure(f"host {self.label} enviou mensagem truncada")
        return json.loads(payload)

    def request(self, command: str, payload: dict | None = None, timeout: float = 30.0) -> dict:
        self.counter += 1
        request_id = f"{self.label}-{self.counter}"
        self._write({"id": request_id, "type": command, "payload": payload or {}})
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            message = self._read()
            if message.get("type") == "EVENT":
                self.events.append(message)
                continue
            if message.get("id") != request_id:
                continue
            if not message.get("ok"):
                raise SmokeFailure(
                    f"{command} falhou: {json.dumps(message.get('error'), ensure_ascii=False)}"
                )
            return message.get("payload") or {}
        raise SmokeFailure(f"timeout aguardando {command}")

    def close(self) -> None:
        try:
            if self.proc.poll() is None:
                self.proc.kill()
            self.proc.wait(timeout=5)
        finally:
            try:
                self.stderr_file.close()
            except Exception:
                pass

    def kill(self) -> None:
        """Simula o fechamento do Chrome: só o host morre."""
        self.close()


class Scenario:
    def __init__(self, binary: Path, workdir: Path):
        self.binary = binary
        self.workdir = workdir
        self.config_dir = workdir / "config"
        self.downloads = workdir / "downloads"
        self.log_file = workdir / "fake.log"
        self.config_dir.mkdir(parents=True, exist_ok=True)
        self.downloads.mkdir(parents=True, exist_ok=True)
        self.fake = workdir / "fake-ytdlp"
        self.fake.write_text(FAKE_YTDLP, encoding="utf-8")
        self.fake.chmod(0o755)
        self.log_file.write_text("", encoding="utf-8")
        self.hosts: list[Host] = []
        self.write_config()

    @property
    def env(self) -> dict[str, str]:
        env = dict(os.environ)
        env["VD_CONFIG_DIR"] = str(self.config_dir)
        return env

    def write_config(self) -> None:
        config = {
            "downloadDir": str(self.downloads),
            "ytDlpPath": str(self.fake),
            "ffmpegPath": None,
            "maxConcurrentDownloads": 1,
            "defaultContainer": "mp4",
            "defaultQuality": "best",
        }
        (self.config_dir / "config.json").write_text(
            json.dumps(config, ensure_ascii=False), encoding="utf-8"
        )

    def start_host(self, label: str, env_extra: dict[str, str] | None = None) -> Host:
        env = self.env
        if env_extra:
            env.update(env_extra)
        host = Host(self.binary, env, label)
        self.hosts.append(host)
        # PING garante que o host terminou a recuperação inicial.
        pong = host.request("PING")
        check(pong.get("pong") is True, "PING não respondeu")
        return host

    def db(self) -> sqlite3.Connection:
        connection = sqlite3.connect(str(self.config_dir / "history.sqlite3"), timeout=10)
        connection.row_factory = sqlite3.Row
        return connection

    def row(self, download_id: str) -> sqlite3.Row | None:
        with self.db() as connection:
            return connection.execute(
                "SELECT * FROM downloads WHERE id = ?", (download_id,)
            ).fetchone()

    def start_download(self, host: Host, url: str, title: str) -> str:
        payload = host.request(
            "START_DOWNLOAD",
            {
                "url": url,
                "selector": "best",
                "container": "mp4",
                "audioFormat": None,
                "title": title,
            },
        )
        download = payload["download"]
        return download["id"]

    def wait_state(self, host: Host, download_id: str, states: set[str], timeout: float = 30.0):
        deadline = time.monotonic() + timeout
        last = None
        while time.monotonic() < deadline:
            payload = host.request(
                "GET_DOWNLOAD_STATUS", {"downloadId": download_id}, timeout=10
            )
            last = payload["downloads"][0]
            if last["state"] in states:
                return last
            time.sleep(0.15)
        raise SmokeFailure(
            f"estado de {download_id} não chegou a {states}; último={last}"
        )

    def wait_partial(self, minimum: int, timeout: float = 15.0) -> int:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            for path in self.downloads.glob("*.part*"):
                size = path.stat().st_size
                if size >= minimum:
                    return size
            time.sleep(0.1)
        raise SmokeFailure("nenhum arquivo .part apareceu")

    def pid_alive(self, pid: int) -> bool:
        try:
            os.kill(pid, 0)
            return True
        except OSError:
            return False

    def kill_worker(self, download_id: str) -> None:
        row = self.row(download_id)
        check(row is not None, "registro do download desapareceu")
        pid = row["worker_pid"]
        if pid and self.pid_alive(int(pid)):
            os.kill(int(pid), signal.SIGKILL)
            time.sleep(0.2)

    def starts(self, dest_name: str = "fake-video.mp4") -> int:
        return sum(
            1
            for line in self.log_file.read_text(encoding="utf-8").splitlines()
            if line.startswith("START") and dest_name in line
        )

    def close(self) -> None:
        for host in self.hosts:
            host.close()


def expected_bytes(total: int) -> bytes:
    return bytes((i % 251 for i in range(total)))


def assert_completed(scenario: Scenario, host: Host, download_id: str, total: int) -> None:
    status = scenario.wait_state(host, download_id, {"completed"}, timeout=45)
    check(status["state"] == "completed", "estado final deveria ser completed")
    check(status["progress"] == 100, "progresso final deveria ser 100")
    check(status["fileSize"] == total, f"fileSize {status['fileSize']} != {total}")
    path = Path(status["filePath"])
    check(path.is_file(), "arquivo final não existe")
    data = path.read_bytes()
    check(len(data) == total, f"tamanho final {len(data)} != {total}")
    check(data == expected_bytes(total), "conteúdo do arquivo não corresponde ao esperado")

    row = scenario.row(download_id)
    check(row is not None, "registro ausente no SQLite")
    check(row["status"] == "completed", "SQLite deveria ter status completed")
    check(row["worker_pid"] is None, "worker_pid deveria ser NULL após concluir")
    check(row["temp_path"] is None, "temp_path deveria ser NULL após concluir")
    check(row["file_path"] is not None, "file_path deveria estar persistido")
    check(row["attempt"] >= 1, "attempt inválido")


def scenario_chrome_close(binary: Path, workdir: Path) -> None:
    log("cenário 1: fechar o Chrome no meio e reabrir")
    scenario = Scenario(binary, workdir)
    try:
        total = 96 * 1024
        env = {"FAKE_MODE": "range", "FAKE_TOTAL": str(total), "FAKE_DELAY": "0.12", "FAKE_CHUNK": "4096", "FAKE_LOG": str(scenario.log_file)}
        host_a = scenario.start_host("a", env)
        download_id = scenario.start_download(host_a, "https://1.1.1.1/close.mp4", "Fechar Chrome")
        scenario.wait_state(host_a, download_id, {"downloading"})
        scenario.wait_partial(8192)

        row = scenario.row(download_id)
        check(row is not None and row["worker_pid"], "worker_pid não foi persistido")
        worker_pid = int(row["worker_pid"])
        check(scenario.pid_alive(worker_pid), "worker deveria continuar vivo")

        host_a.kill()  # Chrome fechou
        time.sleep(0.6)
        check(scenario.pid_alive(worker_pid), "worker não deve morrer com o host")
        check(scenario.wait_partial(16384) >= 16384, ".part deveria continuar crescendo")

        host_b = scenario.start_host("b", env)
        assert_completed(scenario, host_b, download_id, total)
        check(scenario.starts() == 1, f"worker duplicado detectado: {scenario.starts()} STARTs")

        # O arquivo .part não pode sobrar.
        leftovers = list(scenario.downloads.glob("*.part*"))
        check(not leftovers, f"arquivos temporários sobraram: {leftovers}")
        log("OK: retomada após fechamento do Chrome")
    finally:
        scenario.close()


def scenario_pause_resume(binary: Path, workdir: Path) -> None:
    log("cenário 2: pausar e retomar")
    scenario = Scenario(binary, workdir)
    try:
        total = 80 * 1024
        env = {"FAKE_MODE": "range", "FAKE_TOTAL": str(total), "FAKE_DELAY": "0.1", "FAKE_CHUNK": "4096", "FAKE_LOG": str(scenario.log_file)}
        host = scenario.start_host("pause", env)
        download_id = scenario.start_download(host, "https://1.1.1.1/pause.mp4", "Pausar")
        scenario.wait_state(host, download_id, {"downloading"})
        scenario.wait_partial(8192)

        paused = host.request("PAUSE_DOWNLOAD", {"downloadId": download_id})["download"]
        check(paused["state"] == "paused", f"estado deveria ser paused: {paused}")
        check(paused["resumeSupported"] is True, "pausa com .part deve permitir retomar")
        time.sleep(0.5)
        row = scenario.row(download_id)
        check(row["status"] == "paused", "SQLite deveria registrar paused")
        check(row["worker_pid"] is None, "pausa deve liberar o worker_pid")

        resumed = host.request("RESUME_DOWNLOAD", {"downloadId": download_id})["download"]
        check(resumed["state"] in {"resuming", "preparing", "downloading"}, f"retomada inválida: {resumed}")
        assert_completed(scenario, host, download_id, total)
        check(scenario.starts() == 2, f"esperava 2 execuções (original + retomada): {scenario.starts()}")
        log("OK: pausa preservou .part e retomada concluiu")
    finally:
        scenario.close()


def scenario_cancel(binary: Path, workdir: Path) -> None:
    log("cenário 3: cancelado não é recuperado após reiniciar o host")
    scenario = Scenario(binary, workdir)
    try:
        total = 80 * 1024
        env = {"FAKE_MODE": "range", "FAKE_TOTAL": str(total), "FAKE_DELAY": "0.1", "FAKE_CHUNK": "4096", "FAKE_LOG": str(scenario.log_file)}
        host = scenario.start_host("cancel", env)
        download_id = scenario.start_download(host, "https://1.1.1.1/cancel.mp4", "Cancelar")
        scenario.wait_state(host, download_id, {"downloading"})
        scenario.wait_partial(4096)
        cancelled = host.request("CANCEL_DOWNLOAD", {"downloadId": download_id})["download"]
        check(cancelled["state"] == "cancelled", "cancelamento não aplicado")
        starts_before = scenario.starts()
        host.kill()
        time.sleep(0.4)

        host_b = scenario.start_host("cancel-b", env)
        time.sleep(1.5)
        payload = host_b.request("GET_DOWNLOAD_STATUS", {"downloadId": download_id})
        check(payload["downloads"][0]["state"] == "cancelled", "cancelado foi ressuscitado")
        check(scenario.starts() == starts_before, "um novo worker foi iniciado para cancelado")
        log("OK: cancelado permaneceu cancelado")
    finally:
        scenario.close()


def scenario_reboot(binary: Path, workdir: Path) -> None:
    log("cenário 4: reboot (host e worker mortos) recupera .part")
    scenario = Scenario(binary, workdir)
    try:
        total = 96 * 1024
        env = {"FAKE_MODE": "range", "FAKE_TOTAL": str(total), "FAKE_DELAY": "0.1", "FAKE_CHUNK": "4096", "FAKE_LOG": str(scenario.log_file)}
        host = scenario.start_host("reboot", env)
        download_id = scenario.start_download(host, "https://1.1.1.1/reboot.mp4", "Reboot")
        scenario.wait_state(host, download_id, {"downloading"})
        scenario.wait_partial(8192)

        # Mata o host primeiro para que o monitor não recupere o worker; só
        # então mata o worker, simulando um desligamento abrupto da máquina.
        host.kill()
        time.sleep(0.2)
        scenario.kill_worker(download_id)
        time.sleep(0.3)
        row = scenario.row(download_id)
        check(
            row["status"] not in {"completed", "failed", "cancelled", "paused", "restart_required"},
            f"estado pré-reboot inesperado: {row['status']}",
        )
        check(any(scenario.downloads.glob("*.part*")), "o .part deveria existir antes do reboot")

        host_b = scenario.start_host("reboot-b", env)
        # A recuperação roda antes do PING: o estado deve sair de "downloading".
        recovered = host_b.request("GET_DOWNLOAD_STATUS", {"downloadId": download_id})["downloads"][0]
        check(recovered["state"] in {"resuming", "interrupted", "preparing", "downloading"}, f"recuperação não agiu: {recovered['state']}")
        assert_completed(scenario, host_b, download_id, total)

        row = scenario.row(download_id)
        check(row["worker_pid"] is None, "worker_pid residual após recuperação")
        log("OK: reboot retomou o .part e concluiu")
    finally:
        scenario.close()


def scenario_no_range(binary: Path, workdir: Path) -> None:
    log("cenário 5: servidor sem Range reinicia do zero sem corromper")
    scenario = Scenario(binary, workdir)
    try:
        total = 72 * 1024
        env = {"FAKE_MODE": "no-range", "FAKE_TOTAL": str(total), "FAKE_DELAY": "0.08", "FAKE_CHUNK": "4096", "FAKE_LOG": str(scenario.log_file)}
        host = scenario.start_host("norange", env)
        download_id = scenario.start_download(host, "https://1.1.1.1/norange.mp4", "Sem Range")
        scenario.wait_state(host, download_id, {"downloading"})
        scenario.wait_partial(8192)

        scenario.kill_worker(download_id)
        host.kill()
        time.sleep(0.3)

        host_b = scenario.start_host("norange-b", env)
        assert_completed(scenario, host_b, download_id, total)
        log("OK: reinício sem Range produziu arquivo íntegro")
    finally:
        scenario.close()


def scenario_restart_required(binary: Path, workdir: Path) -> None:
    log("cenário 6: falha de Range vira restart_required (sem retomada falsa)")
    scenario = Scenario(binary, workdir)
    try:
        env = {"FAKE_MODE": "fail-range", "FAKE_TOTAL": "65536", "FAKE_DELAY": "0.05", "FAKE_CHUNK": "4096", "FAKE_LOG": str(scenario.log_file)}
        host = scenario.start_host("range", env)
        download_id = scenario.start_download(host, "https://1.1.1.1/range.mp4", "Sem suporte")
        status = scenario.wait_state(host, download_id, {"restart_required", "interrupted", "failed"}, timeout=20)
        check(status["state"] == "restart_required", f"esperava restart_required: {status}")
        check(status["resumeSupported"] is False, "resumeSupported deveria ser false")
        check("Range" in (status["resumeReason"] or ""), f"motivo deveria citar Range: {status['resumeReason']}")

        error = None
        try:
            host.request("RESUME_DOWNLOAD", {"downloadId": download_id})
        except SmokeFailure as failure:
            error = str(failure)
        check(
            error is not None and ("NOT_RESUMABLE" in error or "CONFLICT" in error),
            f"retomada deveria ser recusada: {error}",
        )

        restarted = host.request("RESTART_DOWNLOAD", {"downloadId": download_id})["download"]
        check(restarted["state"] in {"queued", "preparing"}, f"restart inválido: {restarted}")
        check(restarted["attempt"] == 2, f"attempt deveria ser 2: {restarted}")
        log("OK: restart_required detectado e reinício aceito")
    finally:
        scenario.close()


def scenario_dedupe(binary: Path, workdir: Path) -> None:
    log("cenário 7: dois cliques no mesmo download não duplicam worker")
    scenario = Scenario(binary, workdir)
    try:
        env = {"FAKE_MODE": "range", "FAKE_TOTAL": str(32 * 1024), "FAKE_DELAY": "0.1", "FAKE_CHUNK": "4096", "FAKE_LOG": str(scenario.log_file)}
        host = scenario.start_host("dedupe", env)
        first = scenario.start_download(host, "https://1.1.1.1/dup.mp4", "Duplicado")
        second = scenario.start_download(host, "https://1.1.1.1/dup.mp4", "Duplicado")
        check(first == second, "downloads idênticos deveriam retornar o mesmo id")
        assert_completed(scenario, host, first, 32 * 1024)
        check(scenario.starts() == 1, f"worker duplicado: {scenario.starts()} STARTs")
        with scenario.db() as connection:
            total = connection.execute("SELECT COUNT(*) FROM downloads").fetchone()[0]
        check(total == 1, f"banco deveria ter 1 registro, tem {total}")
        log("OK: deduplicação e lock impediram processos duplicados")
    finally:
        scenario.close()


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, default=None)
    parser.add_argument("--no-build", action="store_true")
    args = parser.parse_args()

    if sys.platform == "win32":
        log("Windows: cenário de integração ignorado (validado no CI com testes Rust).")
        return 0
    if shutil.which("cargo") is None:
        log("cargo não encontrado no PATH")
        return 2

    binary = args.binary or (NATIVE / "target" / "debug" / "video-downloader-host")
    if not args.no_build:
        log("compilando host (debug)...")
        result = subprocess.run(["cargo", "build"], cwd=NATIVE)
        if result.returncode != 0:
            return result.returncode
    if not binary.is_file():
        log(f"binário não encontrado: {binary}")
        return 2

    root = Path(tempfile.mkdtemp(prefix="vd-smoke-resume-"))
    log(f"diretório do teste: {root}")
    scenarios = [
        scenario_chrome_close,
        scenario_pause_resume,
        scenario_cancel,
        scenario_reboot,
        scenario_no_range,
        scenario_restart_required,
        scenario_dedupe,
    ]
    failures = 0
    try:
        for index, scenario in enumerate(scenarios, start=1):
            workdir = root / f"case-{index}"
            workdir.mkdir(parents=True, exist_ok=True)
            try:
                scenario(binary, workdir)
            except Exception as error:  # noqa: BLE001
                failures += 1
                log(f"FALHOU em {scenario.__name__}: {error}")
                traceback.print_exc()
    finally:
        # Encerra qualquer worker remanescente antes de apagar os diretórios.
        for database in root.glob("case-*/config/history.sqlite3"):
            try:
                with sqlite3.connect(str(database)) as connection:
                    for (pid,) in connection.execute(
                        "SELECT worker_pid FROM downloads WHERE worker_pid IS NOT NULL"
                    ):
                        try:
                            os.kill(int(pid), signal.SIGKILL)
                        except OSError:
                            pass
            except sqlite3.Error:
                pass
        if failures == 0 and os.environ.get("VD_KEEP_SMOKE") != "1":
            shutil.rmtree(root, ignore_errors=True)

    if failures:
        log(f"{failures} cenário(s) falharam; artefatos em {root}")
        return 1
    log("todos os cenários de retomada passaram")
    return 0


if __name__ == "__main__":
    sys.exit(main())
