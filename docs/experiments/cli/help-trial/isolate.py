"""Export an allowlisted text packet through an offline Docker workspace."""

import argparse
import json
import os
import socket
from pathlib import Path
import re
import stat
import subprocess
import tempfile
from uuid import uuid4


# The image is an operator-reviewed local Python image. A fixed entrypoint
# validates the sandbox and emits data. No trial text becomes Python or shell.
PROBE = """
import errno, json, os, socket, stat, sys
from pathlib import Path

mode, forbidden, ip, port = sys.argv[1:]
root = Path('/input')
allowed = {'help.txt', 'scenarios.txt', 'prompt.txt'}
assert set(os.listdir(root)) == allowed
assert set(name for _, name in socket.if_nameindex()) == {'lo'}
try:
    socket.create_connection((ip, int(port)), timeout=1)
except OSError:
    pass
else:
    raise RuntimeError('host fixture endpoint reachable')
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
    print('Isolation probe passed: allowlist, hidden file, read-only mount, network')
else:
    print(json.dumps(packet, ensure_ascii=True))
"""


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
        # A synthetic host listener gives the network test a live endpoint.
        # The network namespace check also covers Docker Desktop where the
        # host address is virtualized.
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            listener.listen()
            runner = ["docker", "--config", str(config), "-H", f"unix://{args.socket}"]
            name = f"azami-help-{uuid4().hex}"
            command = [
                *runner, "run", "--name", name, "--rm", "--pull=never", "--network=none",
                "--read-only", "--cap-drop=ALL", "--security-opt=no-new-privileges",
                "--user=65534:65534", "--pids-limit=32", "--memory=128m", "--cpus=1",
                "--mount", f"type=bind,src={inputs},dst=/input,readonly",
                "--tmpfs", "/scratch:rw,noexec,nosuid,nodev,mode=1777,size=4m",
                "--workdir=/scratch", "--entrypoint=/usr/local/bin/python3",
                args.image, "-I", "-B", "-c",
                "import os; os.environ.clear(); os.environ['HOME']='/scratch';\n" + PROBE,
                args.mode, str(forbidden), "127.0.0.1", str(listener.getsockname()[1]),
            ]
            env = {"PATH": os.environ.get("PATH", os.defpath), "HOME": scratch}
            inspected = subprocess.run(
                [*runner, "image", "inspect", args.image], cwd=root, env=env,
                timeout=10, check=True, capture_output=True,
            )
            (image,) = json.loads(inspected.stdout)
            if image["Id"] != args.image or image["Config"].get("Volumes"):
                cli.error("image ID must match and the image must declare no volumes")
            try:
                subprocess.run(command, cwd=root, env=env, timeout=30, check=True)
            except subprocess.TimeoutExpired:
                subprocess.run(
                    [*runner, "rm", "-f", name], cwd=root, env=env, timeout=10, check=False
                )
                raise SystemExit("isolation probe timed out")


if __name__ == "__main__":
    main()
