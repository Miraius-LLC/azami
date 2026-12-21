"""Exercise real Worker launch modes inside an isolated Linux fixture."""

import asyncio
import hashlib
import http.client
import json
import os
from pathlib import Path
import secrets
import signal
import socket
import struct
import sys
import tempfile
import time

SESSION = "20000000-0000-4000-8000-000000000001"
BODY = {
    "hook_event_name": "UserPromptSubmit",
    "session_id": SESSION,
}


class Provider:
    def __init__(self):
        self.snapshots = 0
        self.subscriptions = set()
        self.snapshot_by_pid = {}
        self.pause_unless = None
        self.paused = asyncio.Event()
        self.release = asyncio.Event()

    async def handle(self, reader, writer):
        try:
            line = await reader.readline()
            if not line:
                return
            request = json.loads(line)
            method = request["method"]
            if method == "session.snapshot":
                peer = writer.get_extra_info("socket")
                pid = None
                if hasattr(socket, "SO_PEERCRED"):
                    pid, _, _ = struct.unpack("3i", peer.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))
                if self.pause_unless is not None and pid not in self.pause_unless and not self.paused.is_set():
                    self.paused.set()
                    await self.release.wait()
                self.snapshots += 1
                self.snapshot_by_pid[pid] = self.snapshot_by_pid.get(pid, 0) + 1
                result = {
                    "type": "session_snapshot",
                    "snapshot": {"panes": [{
                        "pane_id": "fixture:pane",
                        "terminal_id": "fixture-terminal",
                        "label": "Fixture",
                        "agent_status": "idle",
                        "agent_session": {
                            "kind": "id", "source": "herdr:codex", "agent": "codex",
                            "value": SESSION,
                        },
                    }]},
                }
            elif method == "events.subscribe":
                result = {"type": "subscription_started"}
            else:
                result = {"type": "unsupported"}
            writer.write(json.dumps({"id": request["id"], "result": result}).encode() + b"\n")
            await writer.drain()
            if method == "events.subscribe":
                self.subscriptions.add(writer)
                await reader.read()
        except (ConnectionError, BrokenPipeError):
            pass
        finally:
            self.subscriptions.discard(writer)
            writer.close()

    def disconnect(self):
        for writer in tuple(self.subscriptions):
            writer.close()


def request_http(port, method, route, token=None):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=0.5)
    try:
        headers = {} if token is None else {"Authorization": "Bearer " + token}
        connection.request(method, route, headers=headers)
        response = connection.getresponse()
        response.read()
        return response.status, response.getheader("azami-enrollment-credential")
    finally:
        connection.close()


def available_ports():
    with socket.socket() as api, socket.socket() as health:
        for entry in (api, health):
            entry.bind(("127.0.0.1", 0))
        return api.getsockname()[1], health.getsockname()[1]


async def until(label, check, seconds=10):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            value = await check()
            if value:
                return value
        except (ConnectionError, FileNotFoundError, OSError):
            pass
        await asyncio.sleep(0.025)
    raise RuntimeError(f"fixture deadline: {label}")


async def stop(process):
    if process is None or process.returncode is not None:
        return
    process.send_signal(signal.SIGTERM)
    try:
        await asyncio.wait_for(process.wait(), 10)
    except TimeoutError:
        process.kill()
        await process.wait()


def managed_definition(env, root, executable):
    home = Path(env["HOME"])
    state = home / ".local/state/azami/worker"
    state.mkdir(mode=0o700, parents=True)
    unit = home / ".config/systemd/user/azami-worker.service"
    unit.parent.mkdir(mode=0o700, parents=True)
    plan = {
        "executable": str(executable),
        "config": None,
        "environment": env,
        "working_directory": str(home),
        "provider_socket": str(root / "provider.sock"),
        "provider_source": "environment",
    }
    args = ["/usr/bin/env", "-i"]
    args.extend(f"{key}={value}" for key, value in sorted(env.items()))
    args.extend([f"AZAMI_WORKER_SERVICE_STATE={state}", str(executable), "worker", "start"])
    command = " ".join(f'"{part}"' for part in args)
    unit.write_text(
        "[Unit]\nDescription=Azami Worker\n\n[Service]\nType=exec\n"
        f"ExecStart={command}\nWorkingDirectory={home}\nUMask=0077\nRestart=no\n"
        "KillSignal=SIGTERM\nKillMode=control-group\nTimeoutStopSec=30\n"
        "SendSIGKILL=no\nStandardOutput=journal\nStandardError=journal\n\n"
        "[Install]\nWantedBy=default.target\n"
    )
    unit.chmod(0o600)
    manifest = state / "ownership.json"
    manifest.write_text(json.dumps({
        "schema": 1,
        "label": "azami-worker.service",
        "plist_sha256": hashlib.sha256(unit.read_bytes()).hexdigest(),
        "plan": plan,
    }))
    manifest.chmod(0o600)
    return env | {"AZAMI_WORKER_SERVICE_STATE": str(state)}


def pss(pid):
    rollup = Path(f"/proc/{pid}/smaps_rollup").read_text()
    return int(next(line.split()[1] for line in rollup.splitlines() if line.startswith("Pss:")))


def children(pid):
    return [
        int(child) for child in
        Path(f"/proc/{pid}/task/{pid}/children").read_text().split()
    ]


async def install(path, host_pid, digest="", inspect=False):
    reader, writer = await asyncio.open_unix_connection(path)
    request = json.dumps({"version": 1, "host_pid": host_pid, "target": digest, "inspect": inspect}).encode()
    try:
        writer.write(struct.pack(">I", len(request)) + request)
        await writer.drain()
        size, = struct.unpack(">I", await reader.readexactly(4))
        return json.loads(await reader.readexactly(size))
    finally:
        writer.close()
        await writer.wait_closed()


async def hook(binary, env, name):
    payload = BODY | {"prompt": f"fixture\n\n[azami-delivery:v1 {name} {'a' * 64}]"}
    start = time.monotonic()
    process = await asyncio.create_subprocess_exec(
        binary, "hook-receipt",
        env=env, stdin=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.PIPE,
    )
    _, error = await asyncio.wait_for(process.communicate(json.dumps(payload).encode()), 4)
    elapsed_ms = round((time.monotonic() - start) * 1000, 1)
    if process.returncode != 0:
        raise RuntimeError(f"fixture hook failed with exit {process.returncode}")
    return {"ms": elapsed_ms, "diagnostic": error.decode().strip()}


async def trial(binary, mode, index):
    with tempfile.TemporaryDirectory(prefix="azwp-", dir="/tmp") as directory, \
         tempfile.TemporaryDirectory(prefix="azwp-", dir="/dev/shm") as database:
        root = Path(directory)
        home = root / "home"
        run = root / "runtime"
        data = root / "data"
        for folder in (home, run, data):
            folder.mkdir(mode=0o700)
        fixture_image = root / "azami"
        fixture_image.symlink_to(binary)
        provider_path = root / "provider.sock"
        receipt = run / "azami-hooks/receipt.sock"
        api, health = available_ports()
        origin = f"http://127.0.0.1:{api}"
        secret = secrets.token_hex(24)
        config = root / "server.toml"
        config.write_text(
            f'listen = "127.0.0.1:{api}"\nhealth_port = {health}\n'
            f'database_url = "sqlite://{database}/ledger?mode=rwc"\n'
            f'client_token_sha256 = "{hashlib.sha256(secret.encode()).hexdigest()}"\n'
        )
        env = {
            "HOME": str(home), "PATH": "/usr/bin:/bin", "LC_ALL": "C.UTF-8",
            "XDG_RUNTIME_DIR": str(run), "XDG_DATA_HOME": str(data),
            "AZAMI_SERVER_URL": origin, "AZAMI_WORKER_PROVIDER_SOCKET": str(provider_path),
        }
        managed = mode == "managed"
        worker_env = managed_definition(env, root, fixture_image) if managed else env
        provider = Provider()
        endpoint = await asyncio.start_unix_server(provider.handle, path=provider_path)
        server = worker = None
        with (root / "server.log").open("w+b") as sl, (root / "worker.log").open("w+b") as wl:
            async def start_server():
                return await asyncio.create_subprocess_exec(
                    binary, "server", "start", "--config", str(config), env=env, stdout=sl, stderr=sl,
                )

            async def healthy():
                return (await asyncio.to_thread(request_http, health, "GET", "/readyz"))[0] == 200

            async def start_worker(path=fixture_image):
                return await asyncio.create_subprocess_exec(
                    path, "worker", "start", env=worker_env, cwd=home, stdout=wl, stderr=wl,
                )

            async def worker_ready(snapshot_count):
                if worker.returncode is not None:
                    wl.seek(0)
                    raise RuntimeError(f"Worker exit {worker.returncode}: {wl.read().decode()}")
                if not receipt.is_socket() or provider.snapshots <= snapshot_count:
                    return False
                if managed:
                    status = await install(receipt.with_name("install.sock"), worker.pid, inspect=True)
                    return status["delivery_ready"] and len(children(worker.pid)) == 1
                return worker.pid in provider.snapshot_by_pid

            try:
                server = await start_server()
                await until("Server ready", healthy)
                status, enrollment = await asyncio.to_thread(request_http, api, "POST", "/worker/pairing", secret)
                assert status == 201 and enrollment
                join = await asyncio.create_subprocess_exec(
                    binary, "worker", "join", origin, "--json", env=env,
                    stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.DEVNULL,
                )
                await join.communicate((enrollment + "\n").encode())
                assert join.returncode == 0
                worker = await start_worker()
                await until("initial Worker snapshot", lambda: worker_ready(0))
                await asyncio.sleep(0.4)
                snapshot_count = provider.snapshots
                selected = [worker.pid, *children(worker.pid)]
                memory = [pss(pid) for pid in selected]
                print(json.dumps({"sample": index, "mode": mode, "pss_kib_by_role": memory,
                                  "before_hook": await hook(binary, env, "fixture-before")}), flush=True)

                if managed:
                    original_inode = receipt.stat().st_ino
                    old_child, = children(worker.pid)
                    control = receipt.with_name("install.sock")
                    replacement = root / "replacement"
                    replacement.write_text("#!/bin/sh\nexit 42\n")
                    replacement.chmod(0o700)
                    replacement.replace(fixture_image)
                    rejected = await install(control, worker.pid, hashlib.sha256(fixture_image.read_bytes()).hexdigest())
                    assert rejected == "child_unavailable" and children(worker.pid) == [old_child]
                    failed_candidate_hook = await hook(binary, env, "fixture-old-still-serving")
                    assert not failed_candidate_hook["diagnostic"]

                    # A different image digest while keeping the exact same program.
                    replacement.write_bytes(binary.read_bytes() + b"isolated fixture\n")
                    replacement.chmod(0o700)
                    replacement.replace(fixture_image)
                    digest = hashlib.sha256(fixture_image.read_bytes()).hexdigest()
                    started = time.monotonic()
                    provider.pause_unless = {worker.pid, old_child}
                    update = asyncio.create_task(install(control, worker.pid, digest))
                    try:
                        await asyncio.wait_for(provider.paused.wait(), 8)
                        paused = time.monotonic()
                        assert old_child not in children(worker.pid)
                        status = await install(control, worker.pid, inspect=True)
                        assert not status["delivery_ready"]
                        replies = [
                            await hook(binary, env, f"fixture-replace-{attempt}")
                            for attempt in range(3)
                        ]
                        assert all(not reply["diagnostic"] for reply in replies)
                        durable = sum(
                            name in path.read_bytes()
                            for name in (b"fixture-replace-0", b"fixture-replace-1", b"fixture-replace-2")
                            for path in data.rglob("*.receipt")
                        )
                        assert durable == 3
                        await asyncio.sleep(max(0, 1.5 - (time.monotonic() - paused)))
                    finally:
                        provider.release.set()
                    outcome = await asyncio.wait_for(update, 15)
                    assert receipt.stat().st_ino == original_inode
                    child, = children(worker.pid)
                    assert child != old_child
                    print(json.dumps({"sample": index, "mode": mode, "activation": outcome,
                                      "activation_ms_including_hook_samples": round((time.monotonic() - started) * 1000, 1),
                                      "during_hooks": replies, "durable_in_gap": durable,
                                      "failed_candidate": rejected, "old_child_stayed": True}), flush=True)
                else:
                    await stop(worker)
                    assert not receipt.exists()
                    started = time.monotonic()
                    replies = [await hook(binary, env, f"fixture-gap-{i}") for i in range(3)]
                    assert all("socket not found" in result["diagnostic"] for result in replies)
                    durable = sum(b"fixture-gap-" in path.read_bytes() for path in data.rglob("*.receipt"))
                    assert durable == 0
                    candidate = root / "broken"
                    candidate.write_text("#!/bin/sh\nexit 42\n")
                    candidate.chmod(0o700)
                    bad = await start_worker(candidate)
                    assert await bad.wait() == 42
                    await asyncio.sleep(max(0, 1.5 - (time.monotonic() - started)))
                    worker = await start_worker()
                    await until("old image ready after failed candidate", lambda: worker_ready(snapshot_count))
                    print(json.dumps({"sample": index, "mode": mode, "during_hooks": replies, "durable_in_gap": durable,
                                      "fallback_snapshot_ms": round((time.monotonic() - started) * 1000, 1),
                                      "candidate_exit": 42}), flush=True)

                provider.disconnect()
                snapshots = provider.snapshots
                started = time.monotonic()
                await until("provider reconnect", lambda: worker_ready(snapshots))
                print(json.dumps({"sample": index, "mode": mode,
                                  "provider_resnapshot_ms": round((time.monotonic() - started) * 1000, 1),
                                  "after_hook": await hook(binary, env, "fixture-after")}), flush=True)
                await stop(server)
                snapshots = provider.snapshots
                server = await start_server()
                await until("replacement Server ready", healthy)
                started = time.monotonic()
                await until("Worker snapshot after Server restart", lambda: worker_ready(snapshots))
                print(json.dumps({"sample": index, "mode": mode,
                                  "snapshot_after_server_ready_ms": round((time.monotonic() - started) * 1000, 1)}),
                      flush=True)
            finally:
                provider.release.set()
                await stop(worker)
                await stop(server)
                provider.disconnect()
                endpoint.close()
                await endpoint.wait_closed()


async def main():
    os.umask(0o077)
    binary = Path(sys.argv[1]).resolve(strict=True)
    for index, mode in enumerate(("managed", "standalone", "standalone", "managed"), 1):
        await trial(binary, mode, index)


if __name__ == "__main__":
    asyncio.run(main())
