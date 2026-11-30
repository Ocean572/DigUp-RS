"""CI probe for the admin-key POST /index crash (the CI-only signature).

The contract suite answers, at the tips this probe runs on, `2 failed, 185 passed`:
`test_the_map_protects_the_real_api_end_to_end` and
`test_an_admin_only_deployment_leaves_search_open_to_the_shared_clients` both end with
`httpx.RemoteProtocolError: Server disconnected without sending a response.`, and the
server's own log tail stops at the PREVIOUS request — the process is gone before it
answers the one it is asked. Locally (20 cores, warm index) the same fixtures pass, so
this file exists to name the mechanism on the machine where it fires:

  * every request is followed by the server's VmRSS and its poll() — a negative poll is
    the signal that killed it (-9 SIGKILL, -11 SIGSEGV, -6 SIGABRT), which names the class
    of death (killed / faulted / aborted / exited) without a core dump;
  * each fixture's server.log, jobs.jsonl and the config folder are KEPT under
    PROBE_BASE/logs/<label>-<round>/ so the artifact carries the full log, not a tail;
  * shapes are the two fixtures' own request sequences, replayed in a loop.

Inside the contract container (`server/docker/Dockerfile`'s `server-test-rust`), the image's
env supplies DIGUP_SERVER_BIN / DIGUP_SERVER_CORPUS / DIGUP_SERVER_INDEX / DIGUP_SERVER_MODELS.

    /srv/server/.venv/bin/python /probe/crash-probe.py [rounds]
"""
from __future__ import annotations

import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time

import httpx

BINARY = os.environ.get("DIGUP_SERVER_BIN", "digup-server")
CORPUS = os.environ.get("DIGUP_SERVER_CORPUS", "/corpus")
SESSION_INDEX = os.environ.get("DIGUP_SERVER_INDEX", "/index")
MODELS = os.environ.get("DIGUP_SERVER_MODELS")
BASE = os.environ.get("PROBE_BASE", "/probe")
LOGS = os.path.join(BASE, "logs")


def note(msg: str) -> None:
    print(msg, flush=True)


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def vmrss(pid: int) -> str:
    try:
        with open(f"/proc/{pid}/status", encoding="utf-8") as fh:
            for line in fh:
                if line.startswith("VmRSS:"):
                    return line.split()[1] + "kB"
    except OSError:
        return "gone"
    return "?"


class Server:
    def __init__(self, label: str, index: str, roots: tuple[str, ...],
                 env_extra: dict[str, str]) -> None:
        self.dir = os.path.join(LOGS, f"{label}-logs")
        os.makedirs(self.dir, exist_ok=True)
        self.log_path = os.path.join(self.dir, "server.log")
        self.port = free_port()
        env = dict(os.environ)
        if MODELS:
            env["DIGUP_MODELS"] = MODELS
        env.update({
            "DIGUP_SERVER_HOST": "127.0.0.1",
            "DIGUP_SERVER_PORT": str(self.port),
            "DIGUP_SERVER_INDEX": index,
            "DIGUP_SERVER_ROOTS": ":".join(roots),
            "DIGUP_SERVER_CONFIG": self.dir,
        })
        env.update(env_extra)
        self.log = open(self.log_path, "ab")
        self.proc = subprocess.Popen([BINARY], env=env, stdout=self.log, stderr=subprocess.STDOUT)
        self.client = httpx.Client(base_url=f"http://127.0.0.1:{self.port}", timeout=15.0)
        deadline = time.monotonic() + 120.0
        while time.monotonic() < deadline:
            if self.proc.poll() is not None:
                raise RuntimeError(f"{label}: dead at boot rc={self.proc.returncode}\n{self.tail()}")
            try:
                self.client.get("/api/v1/health")
                return
            except httpx.HTTPError:
                time.sleep(0.2)
        raise RuntimeError(f"{label}: never answered /health\n{self.tail()}")

    def tail(self, chars: int = 1000) -> str:
        try:
            with open(self.log_path, "rb") as fh:
                return fh.read()[-chars:].decode("utf-8", "replace")
        except OSError:
            return "(no log)"

    def req(self, label: str, method: str, path: str, *,
            json=None, headers: dict[str, str] | None = None) -> bool:
        """One request; returns False when the server died on it."""
        try:
            reply = self.client.request(method, path, json=json, headers=headers or {})
            outcome = reply.status_code
        except httpx.HTTPError as exc:
            outcome = type(exc).__name__
        time.sleep(0.15)  # let a panic in the connection task reach the log
        dead = self.proc.poll()
        note(f"    {label:<32} {method:<4} {path:<32} -> {str(outcome):<22} "
             f"rss={vmrss(self.proc.pid):>10} poll={dead}")
        if dead is not None:
            name = signal.Signals(-dead).name if dead < 0 else f"exit {dead}"
            note(f"    !! server gone: {name}")
            note(f"    !! log tail:\n{self.tail()}")
            return False
        return True

    def stop(self) -> int:
        rc = self.proc.poll()
        if rc is None:
            self.proc.send_signal(signal.SIGTERM)
            try:
                rc = self.proc.wait(timeout=60)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                rc = self.proc.wait(timeout=10)
        self.client.close()
        self.log.close()
        note(f"  {label_of(self.dir)} stop rc={rc} ({self.tail(200)})")
        return rc


def label_of(path: str) -> str:
    return os.path.basename(path)


def shape_admin_only(round_no: int) -> bool:
    """test_an_admin_only_deployment_leaves_search_open_to_the_shared_clients."""
    work = tempfile.mkdtemp(prefix=f"probe-a{round_no}-")
    index, roots = os.path.join(work, "index"), os.path.join(work, "empty")
    os.makedirs(roots, exist_ok=True)
    srv = Server(f"A{round_no}", index, (roots,), {"DIGUP_SERVER_ADMIN_TOKEN": "adm1n"})
    alive = True
    try:
        alive &= srv.req("status", "GET", "/api/v1/status")
        alive &= srv.req("search (no key)", "POST", "/api/v1/search", json={"q": "dog", "limit": 1})
        alive &= srv.req("index (no key)", "POST", "/api/v1/index", json={})
        alive &= srv.req("index (Bearer adm1n)", "POST", "/api/v1/index", json={},
                         headers={"Authorization": "Bearer adm1n"})
        time.sleep(2.0)
        alive &= srv.req("jobs (Bearer adm1n)", "GET", "/api/v1/jobs",
                         headers={"Authorization": "Bearer adm1n"})
        alive &= srv.req("status (after job)", "GET", "/api/v1/status")
    finally:
        srv.stop()
        shutil.rmtree(work, ignore_errors=True)
    return alive


def shape_map(round_no: int) -> bool:
    """test_the_map_protects_the_real_api_end_to_end."""
    srv = Server(f"B{round_no}", SESSION_INDEX, (CORPUS,), {
        "DIGUP_SERVER_READ_TOKENS": "nc-a:tokA,nc-b:tokB",
        "DIGUP_SERVER_ADMIN_TOKEN": "adm",
    })
    alive = True
    try:
        alive &= srv.req("health", "GET", "/api/v1/health")
        alive &= srv.req("search (no key)", "POST", "/api/v1/search", json={"q": "wakeboarding"})
        for token in ("tokA", "tokB"):
            auth = {"Authorization": f"Bearer {token}"}
            alive &= srv.req(f"search ({token})", "POST", "/api/v1/search",
                             json={"q": "wakeboarding", "limit": 3}, headers=auth)
            alive &= srv.req(f"index ({token})", "POST", "/api/v1/index", json={}, headers=auth)
            alive &= srv.req(f"media preview ({token})", "GET", "/api/v1/media/deadbeefcafe/preview",
                             headers=auth)
        alive &= srv.req("estimate (Bearer adm)", "POST", "/api/v1/estimate", json={},
                         headers={"Authorization": "Bearer adm"})
        alive &= srv.req("estimate (no key)", "POST", "/api/v1/estimate", json={})
        alive &= srv.req("jobs (tokA)", "GET", "/api/v1/jobs", headers={"Authorization": "Bearer tokA"})
    finally:
        srv.stop()
    return alive


def main() -> None:
    rounds = int(sys.argv[1]) if len(sys.argv) > 1 and sys.argv[1].strip() else 10
    os.makedirs(LOGS, exist_ok=True)
    print(f"probe: binary={BINARY} corpus={CORPUS} index={SESSION_INDEX} "
          f"models={MODELS} rounds={rounds}", flush=True)
    print(f"probe: nproc={os.cpu_count()} cwd={os.getcwd()}", flush=True)
    deaths = 0
    for r in range(1, rounds + 1):
        note(f"== round {r} A ==")
        if not shape_admin_only(r):
            deaths += 1
        note(f"== round {r} B ==")
        if not shape_map(r):
            deaths += 1
    note(f"probe: {deaths} death(s) in {rounds * 2} shapes")
    raise SystemExit(1 if deaths else 0)


if __name__ == "__main__":
    main()
