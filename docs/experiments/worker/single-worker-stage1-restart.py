import concurrent.futures as futures
import contextlib
import ctypes
import json
import os
from pathlib import Path
import plistlib
import signal
import socket
import stat
import subprocess
import sys
import tempfile
import time
import uuid


def hold_socket(mode, endpoint):
    if mode == "retry":
        listener = socket.socket(socket.AF_UNIX)
        listener.bind(str(endpoint))
        endpoint.chmod(0o600)
        listener.listen()
    elif sys.platform == "darwin":
        descriptors = ctypes.POINTER(ctypes.c_int)()
        count = ctypes.c_size_t()
        api = ctypes.CDLL(None)
        code = api.launch_activate_socket(b"Receipt", ctypes.byref(descriptors), ctypes.byref(count))
        if code or count.value != 1:
            raise RuntimeError(f"launch_activate_socket failed: {code}, count={count.value}")
        listener = socket.socket(fileno=descriptors[0])
        api.free(descriptors)
    else:
        listener = socket.socket(fileno=0)
    assert listener.family == socket.AF_UNIX
    assert stat.S_ISSOCK(endpoint.stat().st_mode)
    return listener


def receive(mode, root):
    endpoint = root / "receipt.sock"
    listener = hold_socket(mode, endpoint)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    (root / "pid.next").write_text(str(os.getpid()))
    (root / "pid.next").replace(root / "pid")
    try:
        with listener, (root / "spool").open("ab", buffering=0) as spool:
            while True:
                peer, _ = listener.accept()
                with peer:
                    payload = peer.makefile("rb").read(128)
                    if payload:
                        spool.write(payload)
                        os.fsync(spool.fileno())
                        with contextlib.suppress(BrokenPipeError, ConnectionResetError):
                            peer.sendall(b"saved\n")
    finally:
        (root / "pid").unlink(missing_ok=True)
        if mode == "retry":
            endpoint.unlink(missing_ok=True)


def run(*args, tolerated=False):
    result = subprocess.run(args, capture_output=True, text=True, timeout=18)
    if result.returncode and not tolerated:
        raise RuntimeError(f"{args[:3]} exit={result.returncode}: {result.stderr.strip()}")
    return result


def wait_for(condition, seconds=17):
    end = time.monotonic() + seconds
    while not condition():
        if time.monotonic() >= end:
            raise RuntimeError("service state deadline expired")
        time.sleep(.01)


@contextlib.contextmanager
def manager(root, mode):
    arguments = [str(Path(sys.executable).resolve()), str(Path(__file__).resolve()), "receive", mode, str(root)]
    label = "org.azami.trial.receipt." + uuid.uuid4().hex[:10]
    endpoint = root / "receipt.sock"
    if sys.platform == "darwin":
        domain = f"gui/{os.getuid()}"
        target = f"{domain}/{label}"
        settings = {"Label":label, "ProgramArguments":arguments, "RunAtLoad":True, "KeepAlive":False,
                    "Umask":0o77, "StandardErrorPath":str(root/"receiver.log")}
        if mode == "manager":
            settings["Sockets"] = {"Receipt":{"SockPathName":str(endpoint), "SockPathMode":0o600}}
        definition = root / f"{label}.plist"
        definition.write_bytes(plistlib.dumps(settings))
        run("launchctl", "bootstrap", domain, str(definition))
        try:
            yield lambda: run("launchctl","kill","SIGTERM",target), lambda: run("launchctl","kickstart",target)
        finally:
            run("launchctl", "bootout", target, tolerated=True)
    else:
        service = f"{label}.service"
        sock = f"{label}.socket"
        unit = root / service
        settings = ["[Service]", "Type=exec", "ExecStart="+" ".join(arguments), "UMask=0077"]
        if mode == "manager":
            settings.append("StandardInput=socket")
        unit.write_text("\n".join(settings)+"\n")
        definitions = [str(unit)]
        if mode == "manager":
            path = root / sock
            path.write_text(f"[Socket]\nListenStream={endpoint}\nSocketMode=0600\nRemoveOnStop=yes\n")
            definitions.append(str(path))
        def action(*args, tolerated=False):
            return run("systemctl", "--user", *args, tolerated=tolerated)
        action("link", "--runtime", *definitions)
        try:
            if mode == "manager":
                action("start", sock)
            action("start", service)
            yield lambda: action("stop",service), lambda: action("start",service)
        finally:
            action("stop",service,tolerated=True)
            if mode == "manager":
                action("stop",sock,tolerated=True)
            action("disable", "--runtime", service, sock, tolerated=True)
            action("daemon-reload", tolerated=True)


def hook(root, tag, retry):
    started = time.monotonic()
    end = started + .9
    phase = "connect"
    try:
        with socket.socket(socket.AF_UNIX) as peer:
            while True:
                remaining = end-time.monotonic()
                if remaining <= 0:
                    return "connect-timeout", round(1000*(time.monotonic()-started), 2)
                try:
                    peer.settimeout(remaining)
                    peer.connect(str(root / "receipt.sock"))
                    break
                except (FileNotFoundError, ConnectionRefusedError):
                    if not retry:
                        raise
                    time.sleep(min(.025,remaining))
            phase = "ack"
            peer.settimeout(max(.001, end-time.monotonic()))
            peer.sendall((tag+"\n").encode())
            peer.shutdown(socket.SHUT_WR)
            ack = b""
            while len(ack) < 6:
                peer.settimeout(max(.001, end-time.monotonic()))
                part = peer.recv(6-len(ack))
                if not part:
                    break
                ack += part
            result = "saved" if ack == b"saved\n" else "no-ack"
    except OSError as exc:
        result = phase+"-"+type(exc).__name__
    return result, round(1000*(time.monotonic()-started),2)


def measure(mode, cycles):
    with tempfile.TemporaryDirectory(prefix="as1-", dir="/tmp") as name:
        root = Path(name)
        with manager(root, mode) as (stop, start), futures.ThreadPoolExecutor(6) as pool:
            ready = root / "pid"
            wait_for(ready.exists)
            for index in range(cycles):
                old = ready.read_text()
                # launchd's default spawn throttle applies to rapid restarts.
                # Wait for the process age, while the service is normally available.
                if sys.platform == "darwin":
                    age = run("ps","-p",old,"-o","etime=").stdout.strip()
                    parts = age.split(":")
                    if len(parts) == 2 and parts[0] == "00":
                        time.sleep(max(0, 11-int(parts[1])))
                else:
                    time.sleep(2.2)
                stop()
                wait_for(lambda: not ready.exists())
                absent = not (root / "receipt.sock").exists()
                tags = [f"cycle-{index}-{j}" for j in range(6)]
                pending = [pool.submit(hook, root, tag, mode=="retry") for tag in tags]
                if mode == "retry":
                    time.sleep(.05)
                    start()
                wait_for(lambda: ready.exists() and ready.read_text() != old)
                ack = [future.result() for future in pending]
                seen = (root / "spool").read_text().splitlines() if (root/"spool").exists() else []
                print(json.dumps({"mode":mode, "cycle":index+1, "socket_absent":absent,
                                  "saved":sum(seen.count(tag)==1 for tag in tags),
                                  "duplicates":sum(max(0,seen.count(tag)-1) for tag in tags),
                                  "acks":ack}), flush=True)


if sys.argv[1] == "receive":
    receive(sys.argv[2], Path(sys.argv[3]))
else:
    measure(sys.argv[1], int(sys.argv[2]))
