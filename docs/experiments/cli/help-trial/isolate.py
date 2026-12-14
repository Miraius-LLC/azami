"""Export an allowlisted text packet through an offline Docker workspace."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from uuid import uuid4


# The image is an operator-reviewed local Python image. A fixed entrypoint
# validates the sandbox and emits data. No trial text becomes Python or shell.
PROBE = """
import errno, json, os, socket, stat, sys
from pathlib import Path

mode, forbidden, endpoint, port = sys.argv[1:]
root = Path('/input')
allowed = {'help.txt', 'scenarios.txt', 'prompt.txt'}
assert set(os.listdir(root)) == allowed
assert set(name for _, name in socket.if_nameindex()) == {'lo'}
if endpoint:
    try:
        with socket.create_connection((endpoint, int(port)), timeout=1):
            raise RuntimeError('synthetic endpoint reachable with networking disabled')
    except OSError as exc:
        if exc.errno not in (errno.ENETUNREACH, errno.EHOSTUNREACH):
            raise
try:
    Path(forbidden).read_bytes()
except FileNotFoundError:
    pass
else:
    raise RuntimeError('unmounted fixture file readable')
try:
    (root / 'write-probe').touch()
except OSError as exc:
    assert exc.errno == errno.EROFS
else:
    raise RuntimeError('input mount writable')
packet = {}
for name in sorted(allowed):
    path = root / name
    assert stat.S_ISREG(path.lstat().st_mode)
    packet[name] = path.read_bytes().decode('utf-8')
if mode == 'verify':
    print('Isolation probe passed: three readable inputs, hidden canary, read-only mount, loopback only, endpoint unreachable', flush=True)
else:
    print(json.dumps(packet, ensure_ascii=True))
"""


FIXTURE_SERVER = """
import socket, sys
with socket.socket() as server:
    server.bind(('0.0.0.0', int(sys.argv[1])))
    server.listen()
    print('listening', flush=True)
    while True:
        peer, _ = server.accept()
        with peer:
            peer.sendall((sys.argv[2] + '\\n').encode())
"""

NETWORK_CONTROL = """
import socket, sys, time
address, port, token = sys.argv[1:]
deadline = time.monotonic() + 5
while True:
    try:
        with socket.create_connection((address, int(port)), timeout=1) as peer:
            peer.settimeout(1)
            if peer.makefile('rb').readline(128) != (token + '\\n').encode():
                raise RuntimeError('unexpected synthetic endpoint response')
            break
    except ConnectionRefusedError:
        if time.monotonic() >= deadline:
            raise
        time.sleep(0.1)
print('Bridge control passed: synthetic endpoint reachable', flush=True)
"""


def run_probe(docker, image, inputs, forbidden, mode):
    fixture = f"azami-help-{uuid4().hex}"
    peer = fixture + "-peer"
    control = fixture + "-control"
    sandbox = fixture + "-sandbox"
    containers = []

    def container(name, network, program, *arguments, detached=False, mounts=()):
        containers.append(name)
        return docker(
            "run", "--name", name, *(["--detach"] if detached else []),
            "--pull=never", f"--network={network}", "--read-only", "--cap-drop=ALL",
            "--security-opt=no-new-privileges", "--user=65534:65534", "--pids-limit=32",
            "--memory=128m", "--cpus=1", *mounts,
            "--tmpfs", "/scratch:rw,noexec,nosuid,nodev,mode=1777,size=4m",
            "--workdir=/scratch", "--entrypoint=/usr/local/bin/python3",
            image, "-I", "-B", "-c",
            "import os; os.environ.clear(); os.environ['HOME']='/scratch';\n" + program,
            *arguments, capture_output=detached,
        )

    network_created = False
    try:
        endpoint, port = "", "18080"
        if mode == "verify":
            token = uuid4().hex
            docker("network", "create", "--internal", fixture, capture_output=True)
            network_created = True
            container(peer, fixture, FIXTURE_SERVER, port, token, detached=True)
            info = json.loads(docker("inspect", peer, capture_output=True).stdout)
            endpoint = info[0]["NetworkSettings"]["Networks"][fixture]["IPAddress"]
            if not endpoint:
                raise RuntimeError("synthetic endpoint has no bridge address")
            container(control, fixture, NETWORK_CONTROL, endpoint, port, token)
        container(
            sandbox, "none", PROBE, mode, str(forbidden), endpoint, port,
            mounts=("--mount", f"type=bind,src={inputs},dst=/input,readonly"),
        )
        if mode == "verify":
            container(control + "-after", fixture, NETWORK_CONTROL, endpoint, port, token)
    finally:
        for name in reversed(containers):
            docker("rm", "-f", name, check=False, capture_output=True)
        if network_created:
            docker("network", "rm", fixture, capture_output=True)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("mode", choices=("verify", "packet"))
    cli.add_argument("--socket", required=True, type=Path, help="local Docker Unix socket")
    cli.add_argument("--image", required=True, help="reviewed, locally loaded sha256 image ID")
    cli.add_argument("--help-file", required=True, type=Path)
    cli.add_argument("--scenarios", required=True, type=Path)
    cli.add_argument("--prompt", required=True, type=Path)
    args = cli.parse_args()
    if not re.fullmatch(r"sha256:[0-9a-f]{64}", args.image):
        cli.error("use a full local sha256 image ID")
    if not args.socket.is_absolute() or not args.socket.is_socket():
        cli.error("a local Docker Unix socket is required")
    sources = {"help.txt": args.help_file, "scenarios.txt": args.scenarios,
               "prompt.txt": args.prompt}
    with tempfile.TemporaryDirectory(prefix="azami-help-isolation-") as scratch:
        root = Path(scratch).resolve()
        if "," in str(root):
            cli.error("temporary path cannot contain a comma")
        inputs = root / "approved"
        inputs.mkdir(mode=0o755)
        for name, source in sources.items():
            if source.is_symlink() or not source.is_file():
                cli.error(f"{name}: expected a regular file, without a symlink")
            with source.open("rb") as stream:
                data = stream.read(256 * 1024 + 1)
            if len(data) > 256 * 1024 or not data:
                cli.error(f"{name}: expected 1–262144 UTF-8 bytes")
            data.decode("utf-8")
            dest = inputs / name
            dest.write_bytes(data)
            dest.chmod(0o444)
        forbidden = root / f"unapproved-{uuid4().hex}"
        forbidden.write_text("synthetic out-of-scope content\n")
        config = root / "docker"
        config.mkdir(mode=0o700)
        runner = ["docker", "--config", str(config), "-H", f"unix://{args.socket}"]
        env = {"PATH": os.environ.get("PATH", os.defpath), "HOME": scratch}

        def docker(*command, capture_output=False, check=True):
            return subprocess.run(
                [*runner, *command], cwd=root, env=env, timeout=30,
                check=check, capture_output=capture_output,
            )

        try:
            inspected = docker("image", "inspect", args.image, capture_output=True)
            (image,) = json.loads(inspected.stdout)
            if image["Id"] != args.image or image["Config"].get("Volumes"):
                cli.error("image ID must match and the image must declare no volumes")
            run_probe(docker, args.image, inputs, forbidden, args.mode)
        except (OSError, RuntimeError, subprocess.SubprocessError) as exc:
            if isinstance(exc, subprocess.CalledProcessError) and exc.stderr:
                print(exc.stderr.decode(errors="replace").strip(), file=sys.stderr)
            cli.exit(1, f"isolation check failed: {exc}\n")


if __name__ == "__main__":
    main()
