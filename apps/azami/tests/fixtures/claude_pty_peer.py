"""Expose a local Claude socket from a real foreground PTY for delivery tests."""

import json
import os
from pathlib import Path
import pty
import signal
import socket
import subprocess
import sys

root = Path(sys.argv[1]).resolve()
azami = sys.argv[2] if len(sys.argv) > 2 else None
config = Path(os.environ["CLAUDE_CONFIG_DIR"])
sessions = config / "sessions"
sessions.mkdir(mode=0o700, parents=True)
desired = root / "claude-session"
capture = root / "claude-inputs"
child, master = pty.fork()

if child:
    stopping = False

    def stop(*_):
        global stopping
        stopping = True
        os.kill(child, signal.SIGTERM)

    signal.signal(signal.SIGTERM, stop)
    try:
        _, status = os.waitpid(child, 0)
        sys.exit(0 if stopping else os.waitstatus_to_exitcode(status))
    finally:
        os.close(master)

signal.signal(signal.SIGTTOU, signal.SIG_IGN)
os.tcsetpgrp(0, os.getpgrp())
pid = os.getpid()
endpoint = Path("/private/tmp/cc-socks") / f"{pid}.sock"
endpoint.parent.mkdir(mode=0o700, exist_ok=True)
registration = sessions / f"{pid}.json"
temporary = registration.with_suffix(".next")
with socket.socket(socket.AF_UNIX) as listener:
    listener.bind(str(endpoint))
    os.chmod(endpoint, 0o600)
    listener.listen()
    listener.settimeout(0.05)
    current = None
    while True:
        requested = desired.read_text().strip()
        if requested != current:
            current = requested
            temporary.write_text(json.dumps({
                "pid": pid, "sessionId": current, "messagingSocketPath": str(endpoint)
            }))
            temporary.replace(registration)
            (root / "claude-registered").write_text(str(pid))
        command = root / "claude-cli-request"
        if azami and command.exists():
            arguments = json.loads(command.read_text())
            command.unlink()
            result = subprocess.run(
                [azami, "--json", *arguments],
                env=os.environ | {"CLAUDE_CODE_SESSION_ID": current},
                capture_output=True,
                timeout=10,
            )
            response = root / "claude-cli-response"
            staged_response = response.with_suffix(".next")
            staged_response.write_text(json.dumps({
                "status": result.returncode,
                "stdout": result.stdout.decode(),
                "stderr": result.stderr.decode(),
            }))
            staged_response.replace(response)
        try:
            peer, _ = listener.accept()
        except socket.timeout:
            continue
        with peer, peer.makefile("rb") as connection:
            peer.settimeout(2)
            line = connection.readline()
        if not line:
            continue
        offer = json.loads(line)
        with capture.open("a") as journal:
            journal.write(json.dumps(offer) + "\n")
        if azami and offer["session_id"] == current:
            subprocess.run(
                [azami, "hook-receipt"],
                input=json.dumps({
                    "hook_event_name": "UserPromptSubmit",
                    "session_id": current,
                    "prompt": offer["message"]["content"],
                }).encode(),
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
            )
