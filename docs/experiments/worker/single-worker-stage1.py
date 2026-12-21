"""Isolate managed startup, PSS and managed macOS footprint for stage one."""

import asyncio
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import platform
import re
import secrets
import subprocess
import sys
import tempfile
from xml.sax.saxutils import escape

fixture_path = Path(__file__).with_name("single-process-worker.py")
spec = importlib.util.spec_from_file_location("single_process_worker", fixture_path)
fixture = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fixture)


def mac_definition(env, image):
    home = Path(env["HOME"])
    label = "org.azami.stage1.fixture." + secrets.token_hex(4)
    state = home / "Library/Application Support/azami" / label
    state.mkdir(mode=0o700, parents=True)
    for log in ("startup.log", "stdout.log", "stdout.log.1", "stderr.log", "stderr.log.1"):
        (state / log).touch(mode=0o600, exist_ok=False)
    plist = home / "Library/LaunchAgents" / f"{label}.plist"
    plist.parent.mkdir(mode=0o700, parents=True)
    plan = {
        "executable": str(image),
        "config": None,
        "environment": env,
        "working_directory": str(home),
        "provider_socket": env["AZAMI_WORKER_PROVIDER_SOCKET"],
        "provider_source": "environment",
    }
    arguments = ["/usr/bin/env", "-i"]
    arguments.extend(f"{key}={value}" for key, value in sorted(env.items()))
    arguments.extend([f"AZAMI_WORKER_SERVICE_STATE={state}", str(image), "worker", "start"])
    encoded = "".join(f"<string>{escape(arg)}</string>" for arg in arguments)
    plist.write_text(f"""<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>{label}</string>
<key>ProgramArguments</key><array>{encoded}</array>
<key>WorkingDirectory</key><string>{escape(str(home))}</string>
<key>RunAtLoad</key><true/>
<key>KeepAlive</key><false/>
<key>ExitTimeOut</key><integer>30</integer>
<key>Umask</key><integer>63</integer>
<key>StandardOutPath</key><string>/dev/null</string>
<key>StandardErrorPath</key><string>{escape(str(state / "startup.log"))}</string>
</dict></plist>
""")
    plist.chmod(0o600)
    manifest = state / "ownership.json"
    manifest.write_text(json.dumps({
        "schema": 1, "label": label, "plan": plan,
        "plist_sha256": hashlib.sha256(plist.read_bytes()).hexdigest(),
        "worker_path": "/usr/bin:/bin:/usr/sbin",
    }))
    manifest.chmod(0o600)
    return state, plist, label


def mac_memory(pid):
    result = subprocess.run(
        ["/usr/bin/vmmap", "-summary", str(pid)], text=True, capture_output=True,
        timeout=5, check=True,
    )
    values = dict(re.findall(r"^(Physical footprint(?: \(peak\))?):\s+([0-9.]+[KMG])",
                             result.stdout, re.M))
    assert "Physical footprint" in values
    values["rss_kib"] = int(subprocess.check_output(
        ["/bin/ps", "-o", "rss=", "-p", str(pid)], text=True,
    ))
    return values


async def measure(image, baseline, trial):
    mac = platform.system() == "Darwin"
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="azs1-") as tmp, \
         tempfile.TemporaryDirectory(dir="/tmp" if mac else "/dev/shm", prefix="azs1-") as db:
        root = Path(tmp).resolve()
        home = root / "home"
        runtime = root / "runtime"
        data = root / "data"
        for path in (home, runtime, data):
            path.mkdir(mode=0o700)
        provider_path = root / "provider.sock"
        api, health = fixture.available_ports()
        origin = f"http://127.0.0.1:{api}"
        secret = secrets.token_hex(24)
        config = root / "server.toml"
        config.write_text(
            f'listen = "127.0.0.1:{api}"\nhealth_port = {health}\n'
            f'database_url = "sqlite://{db}/ledger?mode=rwc"\n'
            f'client_token_sha256 = "{hashlib.sha256(secret.encode()).hexdigest()}"\n'
        )
        env = {
            "HOME": str(home), "PATH": "/usr/bin:/bin", "LC_ALL": "C",
            "XDG_RUNTIME_DIR": str(runtime), "XDG_DATA_HOME": str(data),
            "AZAMI_SERVER_URL": origin, "AZAMI_WORKER_PROVIDER_SOCKET": str(provider_path),
        }
        if mac:
            state, plist, label = mac_definition(env, image)
            domain = f"gui/{os.getuid()}"
            job = f"{domain}/{label}"
        else:
            managed_env = fixture.managed_definition(env, root, image)
            state = Path(managed_env["AZAMI_WORKER_SERVICE_STATE"])
            saved = state / "ownership.json"
            manifest = json.loads(saved.read_bytes())
            manifest["worker_path"] = None if baseline else "/usr/bin:/bin:/usr/sbin"
            saved.write_text(json.dumps(manifest))

        peer = fixture.Provider()
        provider = await asyncio.start_unix_server(peer.handle, path=provider_path)
        with (root / "service.log").open("w+b") as log:
            server = worker = None
            registered = False

            async def ready_server():
                return (await asyncio.to_thread(fixture.request_http, health, "GET", "/readyz"))[0] == 200

            async def start_server():
                return await asyncio.create_subprocess_exec(
                    image, "server", "start", "--config", str(config), env=env,
                    stdout=log, stderr=log,
                )

            async def start_worker():
                nonlocal registered
                if mac:
                    action = await asyncio.create_subprocess_exec(
                        "/bin/launchctl", "bootstrap", domain, plist,
                        stdout=asyncio.subprocess.DEVNULL, stderr=log,
                    )
                    if await action.wait() != 0:
                        raise RuntimeError("isolated launchd bootstrap failed")
                    registered = True
                    return None
                return await asyncio.create_subprocess_exec(
                    image, "worker", "start", env=managed_env, cwd=home, stdout=log, stderr=log,
                )

            async def stop_worker():
                nonlocal registered
                if mac and registered:
                    action = await asyncio.create_subprocess_exec(
                        "/bin/launchctl", "bootout", job,
                        stdout=asyncio.subprocess.DEVNULL, stderr=log,
                    )
                    if await action.wait() != 0:
                        raise RuntimeError("isolated launchd bootout failed")
                    registered = False
                else:
                    await fixture.stop(worker)

            def spool_files():
                return [*data.rglob("*.receipt"), *data.rglob("*.late-receipt")]

            async def started():
                identity = state / "running-build.json"
                if not identity.exists() or peer.snapshots == 0:
                    return None
                pid = json.loads(identity.read_bytes())["pid"]
                if not mac and pid != worker.pid:
                    return None
                if not (runtime / "azami-hooks/receipt.sock").is_socket():
                    return None
                return pid

            try:
                server = await start_server()
                await fixture.until("Server ready", ready_server)
                status, token = await asyncio.to_thread(fixture.request_http, api, "POST", "/worker/pairing", secret)
                assert status == 201 and token
                join = await asyncio.create_subprocess_exec(
                    image, "worker", "join", origin, "--json", env=env,
                    stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.DEVNULL, stderr=log,
                )
                await join.communicate((token + "\n").encode())
                assert join.returncode == 0
                worker = await start_worker()
                pid = await fixture.until("Worker observed window", started, seconds=22)
                await asyncio.sleep(0.4)

                if mac:
                    descendants = subprocess.run(
                        ["/usr/bin/pgrep", "-P", str(pid)], capture_output=True, text=True,
                    ).stdout.split()
                    memory = mac_memory(pid)
                else:
                    descendants = fixture.children(pid)
                    memory = {"pss_kib": [fixture.pss(int(child)) for child in [pid, *descendants]]}
                assert len(descendants) == int(baseline), descendants

                if not baseline:
                    if mac:
                        args_and_env = subprocess.check_output(
                            ["/bin/ps", "eww", "-p", str(pid)], text=True,
                        )
                        assert " PATH=/usr/bin:/bin:/usr/sbin" in args_and_env
                    else:
                        own_env = Path(f"/proc/{pid}/environ").read_bytes().split(b"\0")
                        assert b"PATH=/usr/bin:/bin:/usr/sbin" in own_env

                nodes = list(data.rglob("node-id"))
                assert len(nodes) == 1
                enrollment = nodes[0].read_bytes()
                saved = 0
                if not baseline:
                    await fixture.stop(server)
                    sent = await fixture.hook(image, env, "fixture-persisted")
                    assert not sent["diagnostic"], sent
                    assert any(b"fixture-persisted" in path.read_bytes() for path in spool_files())
                    await stop_worker()
                    worker = await start_worker()
                    # It must be a fresh instance before inspecting the old evidence.
                    async def replacement():
                        current = await started()
                        return current if current != pid else None
                    await fixture.until("new Worker with Server offline", replacement, seconds=22)
                    assert nodes[0].read_bytes() == enrollment
                    saved = sum(b"fixture-persisted" in path.read_bytes() for path in spool_files())
                    assert saved == 1
                    server = await start_server()
                    await fixture.until("replacement Server ready", ready_server)
                print(json.dumps({"platform": platform.system(), "trial": trial,
                                  "baseline": baseline, "worker_processes": 1 + len(descendants),
                                  "spool_evidence_after_restart": saved, **memory}), flush=True)
            except Exception:
                log.seek(0)
                print(log.read().decode(errors="replace")[-2500:], file=sys.stderr)
                for name in ("startup.log", "stderr.log"):
                    file = state / name
                    if file.exists():
                        print(file.read_text(errors="replace")[-2000:], file=sys.stderr)
                raise
            finally:
                await stop_worker()
                await fixture.stop(server)
                peer.disconnect()
                provider.close()
                await provider.wait_closed()


async def main():
    os.umask(0o077)
    new = Path(sys.argv[1]).resolve(strict=True)
    if platform.system() == "Darwin":
        for trial in range(1, 3):
            await measure(new, False, trial)
        return
    old = Path(sys.argv[2]).resolve(strict=True)
    for trial, (image, baseline) in enumerate(((old, True), (new, False),
                                                (new, False), (old, True)), 1):
        await measure(image, baseline, trial)


if __name__ == "__main__":
    asyncio.run(main())
