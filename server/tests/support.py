"""The live-shape harness (docs/implementation/python-free-plan.md P3).

The contract suite drives the SHIPPING server: `digup-server` (the Rust product)
spawned as a child process with exactly the env names the compose ships — the
suite is a thin client of the binary, the same relationship every UI has to it.

ParentWatch keeps its measured meaning: the API's helpers are children of the
spawned server, whose parent is the test process — a killed server takes its
helper tree with it (the same chain the container runs: tini → server → helpers).

`stop()` sends SIGTERM — the stop contract gate 1 measured: a running job
records *interrupted* with its counters inside the grace and the process ends
143. `restart()` boots the same folders again, which is how the log-replay
contracts (interrupted recovery, resume) are read.
"""

from __future__ import annotations

import os
import signal
import socket
import stat
import subprocess
import tempfile
import time

import httpx
import pytest

from engine import EngineConfig

# The server binary: the image ships it on PATH (/opt/digup); DIGUP_SERVER_BIN names
# it for a host run. The engine binary stays DIGUP_BIN (conftest's own knob).
SERVER_BIN_ENV = "DIGUP_SERVER_BIN"

# The suite's client pools NO keep-alive connections: 0. The why is the CI-race comment in
# `LiveApp.start` — hyper's HTTP/1 idle close and httpx's `keepalive_expiry` are both 5 s, and a
# request written onto a pooled connection the server just finished is the suite's CI death with
# the server process ALIVE. The pin
# `test_integrations.test_the_suite_client_never_reuses_a_keep_alive_connection` reads this
# constant off the client's own pool, so a future "optimization" that re-enables pooling is loud.
NO_KEEP_ALIVE_REUSE = 0


def _free_port() -> int:
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = int(s.getsockname()[1])
    s.close()
    return port


class DeadServerError(RuntimeError):
    """The spawned server died — the log tail rides in the message (the CI lesson:
    a dead server with no words is an hour of guessing)."""


class _LiveClient(httpx.Client):
    """The plain client with the same lesson baked in for MID-RUN transport failures: the
    connection the server owns died, and on a runner that traceback names nothing. The server's
    own log tail AND its process verdict ride the exception, in the SAME exception type the
    suite's transports raise (a pin that expects a transport error keeps its type; every HTTP
    answer — 200/401/403/503 — rides untouched).

    The verdict is the point, because the family is TWO families and the witness separated them
    (rust-release 46409905630, tip `3cbfe0b`, suite `1 failed, 187 passed, 2 deselected in
    606.87 s`, dying in `test_read_token_covers_the_search_side_and_asks_401_first`):
    `DEAD pid=… SIGKILL/SIGSEGV/SIGABRT/exit 101` is the process death, and
    **`ALIVE pid=… poll=None rss=11544kB` is the connection dying on a live server** — which is
    what the release chain's runs answer. The live-server shape is the keep-alive race pinned in
    `LiveApp.start` below."""

    def __init__(self, *args, tail_fn=None, state_fn=None, **kwargs) -> None:
        super().__init__(*args, **kwargs)
        self._tail_fn = tail_fn
        self._state_fn = state_fn

    def send(self, request, **kwargs):
        try:
            return super().send(request, **kwargs)
        except (httpx.RemoteProtocolError, httpx.ConnectError) as exc:
            tail = self._tail_fn() if self._tail_fn is not None else "(no log)"
            state = (
                self._state_fn() if self._state_fn is not None else "(no process state)"
            )
            raise type(exc)(
                f"{exc}\nserver log tail:\n{tail}\nserver process: {state}"
            ) from exc


class LiveApp:
    def __init__(
        self,
        cfg: EngineConfig,
        *,
        config_dir: str | None = None,
        env_extra: dict[str, str | None] | None = None,
        ready_timeout: float = 120.0,
        log_target: str | None = None,
    ):
        self.cfg = cfg
        self.own_config = config_dir is None
        self.config_dir = (
            config_dir
            if not self.own_config
            else tempfile.mkdtemp(prefix="digup-suite-config-")
        )
        # The server writes its job log / server.log here: create the folder, the way
        # the compose deployment creates `<config>` before the first boot (the tests
        # hand in tmp dirs that do not exist yet — measured: opening server.log in a
        # missing folder is a FileNotFoundError, not a server failure).
        os.makedirs(self.config_dir, exist_ok=True)
        self.env_extra = dict(env_extra or {})
        self.ready_timeout = ready_timeout
        self.port = _free_port()
        # `log_target` is the file stdout+stderr go to: `<config>/server.log` is the
        # suite's own default, and `/dev/full` is the resilience shape — a stream whose
        # every write answers ENOSPC, the runner's full disk without the runner's disk.
        self.log_target = log_target or os.path.join(self.config_dir, "server.log")
        self.log_path = self.log_target
        self.proc: subprocess.Popen | None = None
        self.client: httpx.Client | None = None

    # ── the env the container ships ────────────────────────────────────────────
    def _env(self) -> dict[str, str]:
        env = dict(self.cfg.env())  # inherits os.environ, DIGUP_MODELS
        env.update(
            {
                "DIGUP_SERVER_HOST": "127.0.0.1",
                "DIGUP_SERVER_PORT": str(self.port),
                "DIGUP_SERVER_INDEX": str(self.cfg.index),
                "DIGUP_SERVER_ROOTS": ":".join(self.cfg.roots),
                "DIGUP_SERVER_CONFIG": str(self.config_dir),
            }
        )
        for name, value in self.env_extra.items():
            if value is None:
                env.pop(name, None)
            else:
                env[name] = str(value)
        return env

    def start(self) -> "LiveApp":
        binary = os.environ.get(SERVER_BIN_ENV, "digup-server")
        log = open(self.log_target, "ab")
        self.proc = subprocess.Popen(
            [binary], env=self._env(), stdout=log, stderr=subprocess.STDOUT
        )
        self.log = log
        # `NO_KEEP_ALIVE_REUSE` is the CI-race fix, measured on the release chain. hyper closes an
        # idle HTTP/1 keep-alive connection on a hardcoded 5 s interval, and httpx's pool keeps a
        # pooled connection for `keepalive_expiry = 5.0 s` — the SAME number at both ends, so which
        # side wins is a coin flip that lands roughly once a suite run: the server's FIN arrives
        # while the client has already chosen that pooled connection for its next request, the
        # request is written into a socket the peer has finished, and the answer is
        # `Server disconnected without sending a response` with the server **ALIVE** — the release
        # chain's failure of 2026-11-30 (run 46409905630, tip `3cbfe0b`,
        # `1 failed, 187 passed, 2 deselected in 606.87 s`, dying on a burst of four
        # `POST /api/v1/search` in `test_read_token_covers_the_search_side_and_asks_401_first`,
        # witness `server process: ALIVE pid=1704 poll=None rss=11544kB`, disk 47 %/78 G free, no
        # kernel OOM/segfault line). With reuse disabled a request can only be written on a
        # connection it opened, so the window does not exist: the loopback connect is a fraction of
        # a millisecond and every HTTP answer the suite reads is untouched.
        self.client = _LiveClient(
            base_url=f"http://127.0.0.1:{self.port}",
            timeout=10.0,
            limits=httpx.Limits(max_keepalive_connections=NO_KEEP_ALIVE_REUSE),
            tail_fn=self.tail,
            state_fn=self.state,
        )
        deadline = time.monotonic() + self.ready_timeout
        while time.monotonic() < deadline:
            if self.proc.poll() is not None:
                raise DeadServerError(
                    f"{binary} exited rc={self.proc.returncode} during boot:\n{self.tail()}"
                )
            try:
                # ANY HTTP answer means the server is up and speaking: 200 healthy,
                # 503 engine warming (the honest "not right now"), 400/401/403 the
                # opt-in guards refusing THIS probe's plain Host/key — the guarded
                # fixtures spawn servers whose guard rejects a default-Host request,
                # and readiness must not mistake the guard for a dead server.
                self.client.get("/api/v1/health")
                return self
            except httpx.HTTPError:
                pass  # connection refused: not yet
            time.sleep(0.2)
        raise DeadServerError(f"{binary} never answered /health:\n{self.tail()}")

    def stop(self, *, sig: int = signal.SIGTERM, timeout: float = 60.0) -> int:
        """SIGTERM: the measured graceful stop (interrupted + 143). SIGKILL: the kill
        path (137, log replay recovers *interrupted* at the next boot)."""
        if self.proc is None:
            return -1
        proc, self.proc = self.proc, None
        if self.client is not None:
            self.client.close()
            self.client = None
        proc.send_signal(sig)
        try:
            rc = proc.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            proc.kill()
            rc = proc.wait(timeout=10)
        self.log.close()
        return rc

    def restart(self) -> "LiveApp":
        self.start()
        return self

    def state(self) -> str:
        """The process's own verdict, for the exception text: `poll()` names the signal that
        ended it (-9 SIGKILL = an OOM kill, -11 SIGSEGV, -6 SIGABRT = the abort inside a print,
        101 = a Rust panic that got as far as printing), and a live process reports its RSS.
        The CI lesson is that a death whose signal is never reported costs a week to name."""
        if self.proc is None:
            return "no process (the fixture stopped it)"
        rc = self.proc.poll()
        if rc is None:
            rss = ""
            try:
                with open(f"/proc/{self.proc.pid}/status", encoding="utf-8") as fh:
                    for line in fh:
                        if line.startswith("VmRSS:"):
                            rss = f" rss={line.split()[1]}kB"
                            break
            except OSError:
                pass
            return f"ALIVE pid={self.proc.pid} poll=None{rss}"
        return (
            f"DEAD pid={self.proc.pid} "
            f"{signal.Signals(-rc).name if rc < 0 else f'exit {rc}'}"
        )

    def tail(self, chars: int = 1200) -> str:
        # Only a regular file is readable as a log: `/dev/full` answers an endless run of
        # zero bytes, and a log target that is a device/FIFO/pipe is not a log to read.
        try:
            # S_IFMT is a function in some Pythons and a mask in others; the mask literal
            # is what every version agrees on.
            if (os.stat(self.log_path).st_mode & 0o170000) != stat.S_IFREG:
                return f"(log target {self.log_path} is not a regular file)"
            with open(self.log_path, "rb") as fh:
                return fh.read()[-chars:].decode("utf-8", "replace")
        except OSError:
            return "(no log)"

    def token_file(self) -> dict:
        import json

        with open(os.path.join(self.config_dir, "tokens.json"), encoding="utf-8") as fh:
            return json.load(fh)

    def bearer(self, token: str | None) -> dict[str, str]:
        return {} if token is None else {"Authorization": f"Bearer {token}"}

    # context-manager shape: the plain client fixtures
    def __enter__(self) -> httpx.Client:
        return self.start().client

    def __exit__(self, *exc) -> None:
        self.stop()


def live_server(cfg: EngineConfig, **kw):
    """`with live_server(cfg) as client:` — the fixture shape of the plain modules."""
    return LiveApp(cfg, **kw)


def audit_lines(app: LiveApp) -> list[str]:
    return [line for line in app.tail(200_000).splitlines() if "principal=" in line]


def wait_final(client, job_id, *, headers=None, params=None, timeout=900.0) -> dict:
    """Poll the job record to its final state; return the job as the server last answered it.

    `params` MUST carry the `target` the job was queued on: job ids live in the TARGET's
    runner, and a `GET /jobs/{id}` with no `target` answers the caller's own — an admin
    watching an application's crawl must name it. The final-state set ("done",
    "interrupted", "busy") is the protocol's own fact — this is its one home."""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        job = client.get(
            f"/api/v1/jobs/{job_id}", params=params, headers=headers
        ).json()["job"]
        if job["state"] in ("done", "interrupted", "busy"):
            return job
        time.sleep(0.5)
    pytest.fail(f"job {job_id} never reached a final state within {timeout:g} s")
