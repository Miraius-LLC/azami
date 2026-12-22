"""Run two stock Claude terminals against the enclosing disposable Azami fixture."""

import errno
import http.server
import json
import os
from pathlib import Path
import pty
import pwd
import select
import shlex
import signal
import socket
import socketserver
import stat
import sqlite3
import struct
import subprocess
import sys
import threading
import time


root = Path(sys.argv[1]).resolve()
azami = Path(sys.argv[2]).resolve()
claude = Path(os.environ["AZAMI_TEST_STOCK_CLAUDE_BINARY"]).resolve()
endpoint = Path(sys.argv[3])
project = root / "project"
project.mkdir()
config = root / "home/.claude"
config.mkdir()
journal = root / "prompts.jsonl"
journal.touch()
def ledger_rows(query):
    postgres = os.environ.get("AZAMI_TEST_POSTGRES_REPORT_PUSH_URL")
    if postgres:
        result = subprocess.run([
            os.environ["AZAMI_TEST_POSTGRES_PSQL"], "-XAtq", "-v", "ON_ERROR_STOP=1",
            "--dbname", postgres,
            "-c", "SELECT COALESCE(json_agg(row_to_json(report)), '[]') FROM (" + query + ") report",
        ], text=True, capture_output=True, check=False)
        if result.returncode:
            raise RuntimeError(f"disposable PostgreSQL probe exited {result.returncode}")
        return [tuple(row.values()) for row in json.loads(result.stdout)]
    with sqlite3.connect(root / "fixture.sqlite") as ledger:
        return ledger.execute(query).fetchall()


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        self.send_error(404)

    def do_POST(self):
        data = self.rfile.read(int(self.headers["Content-Length"]))
        if self.path.split("?")[0].endswith("/count_tokens"):
            content = b'{"input_tokens":1}'
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(content)))
            self.end_headers()
            self.wfile.write(content)
            return
        request = json.loads(data)
        # Keep the Progress turn in flight until the Worker has handed off the Result.
        newest = request["messages"][-1]["content"]
        if "fixture progress" in json.dumps(newest):
            (root / "progress-in-turn").touch()
            deadline = time.monotonic() + 12
            while time.monotonic() < deadline:
                handed_off = ledger_rows(
                    "SELECT 1 FROM azami_direct_deliveries "
                    "WHERE delivery_id = 'delivery:report:matrix-report' AND state = 'handed_off'"
                )
                if handed_off:
                    (root / "result-while-active").touch()
                    break
                time.sleep(0.02)
        events = [("message_start", {
            "message": {"id": "msg_fixture", "type": "message", "role": "assistant",
                        "content": [], "model": request["model"], "stop_reason": None,
                        "stop_sequence": None, "usage": {"input_tokens": 1, "output_tokens": 0}}
        })]
        events.extend([
            ("content_block_start", {"index": 0, "content_block": {"type": "text", "text": ""}}),
            ("content_block_delta", {"index": 0, "delta": {"type": "text_delta", "text": "Fixture complete."}}),
        ])
        events.extend([
            ("content_block_stop", {"index": 0}),
            ("message_delta", {"delta": {"stop_reason": "end_turn",
                                         "stop_sequence": None}, "usage": {"output_tokens": 10}}),
            ("message_stop", {}),
        ])
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for event, value in events:
            self.wfile.write(f"event: {event}\ndata: {json.dumps({'type': event, **value})}\n\n".encode())


model = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Model)
threading.Thread(target=model.serve_forever, daemon=True).start()
environment = os.environ | {
    "TERM": "xterm-256color",
    "USER": pwd.getpwuid(os.getuid()).pw_name,
    "PATH": "/usr/bin:/bin",
    "SHELL": "/bin/sh",
    "TMPDIR": str(root / "runtime") + "/",
    "CLAUDE_CODE_TMPDIR": str(root / "runtime"),
    "CLAUDE_CONFIG_DIR": str(config),
    "ANTHROPIC_AUTH_TOKEN": "synthetic-fixture",
    "ANTHROPIC_BASE_URL": f"http://127.0.0.1:{model.server_port}",
    "DISABLE_TELEMETRY": "1",
    "DISABLE_AUTOUPDATER": "1",
}
profile = root / "claude.sb"
profile.write_text(f'''(version 1)
(allow default)
(deny network*)
(allow network* (local unix-socket))
(allow network-outbound (remote ip "localhost:*"))
(deny file-read* (subpath "{pwd.getpwuid(os.getuid()).pw_dir}"))
(allow file-read* (literal "{azami}") (literal "{claude}"))
(deny file-write*)
(allow file-write* (subpath "{root}") (literal "/dev/null") (regex #"^/dev/ttys[0-9]+$"))
''')
(config / ".claude.json").write_text(json.dumps({
    "hasCompletedOnboarding": True,
    "projects": {str(project): {"hasTrustDialogAccepted": True}},
}))
hook = root / "hook.py"
hook.write_text('''
import json, os, pathlib, subprocess, sys
raw = sys.stdin.buffer.read()
event = json.loads(raw)
data = [os.environ["AZAMI_FIXTURE_ROLE"], event["hook_event_name"],
        event.get("source"), event["session_id"], event.get("prompt", "")]
with pathlib.Path(sys.argv[1]).open("a") as file:
    file.write(json.dumps(data) + "\\n")
subprocess.run([sys.argv[2], "hook-receipt"], input=raw, check=True)
''')
handler = {"type": "command", "command": shlex.join([
    "/usr/bin/python3", str(hook), str(journal), str(azami)
])}
(config / "settings.json").write_text(json.dumps({
    "permissions": {"defaultMode": "default"},
    "hooks": {"UserPromptSubmit": [{"hooks": [handler]}]},
}))
children = {}
screens = {}


def launch(role):
    pid, fd = pty.fork()
    if pid == 0:
        local_environment = environment | {"AZAMI_FIXTURE_ROLE": role, "HERDR_PANE_ID": role}
        # This Worker version locates stock Claude sockets by PID here.
        # Give only this disposable process's unused path to the sandbox.
        native_socket = Path("/private/tmp/cc-socks") / f"{os.getpid()}.sock"
        assert not os.path.lexists(native_socket)
        scoped_profile = root / f"{role}.sb"
        scoped_profile.write_text(profile.read_text() + f'(allow file-write* (literal "{native_socket}"))\n')
        os.chdir(project)
        os.execve("/usr/bin/sandbox-exec", [
            "sandbox-exec", "-f", str(scoped_profile), str(claude),
            "--messaging-socket-path", str(native_socket), "--setting-sources", "user", "--strict-mcp-config", "--mcp-config", '{"mcpServers":{}}',
        ], local_environment)
    children[role] = (pid, fd)
    screens[role] = bytearray()
    return pid


def wait_for(condition, seconds=10):
    deadline = time.monotonic() + seconds
    roles = {fd: role for role, (_, fd) in children.items()}
    while time.monotonic() < deadline:
        if condition():
            return
        for fd in select.select(list(roles), [], [], 0.1)[0]:
            try:
                screens[roles[fd]].extend(os.read(fd, 65536))
            except OSError as error:
                if error.errno != errno.EIO:
                    raise
                raise RuntimeError(f"{roles[fd]} terminal closed") from error
    raise TimeoutError("isolated Claude did not reach the expected state")


def records():
    return [json.loads(line) for line in journal.read_text().splitlines() if line]


def registration(pid):
    file = config / "sessions" / f"{pid}.json"
    if not file.exists():
        return {}
    try:
        return json.loads(file.read_text())
    except ValueError:
        return {}


class TerminalPlugin(socketserver.StreamRequestHandler):
    """Publish the same Claude processes through the terminal plugin wire."""

    def handle(self):
        try:
            self._serve()
        except (BrokenPipeError, ConnectionResetError):
            return

    def _serve(self):
        for line in self.rfile:
            request = json.loads(line)
            method = request["method"]
            if method == "events.subscribe":
                self.server.subscribers.add(self.request)
                result = {"type": "subscription_started"}
            elif method == "session.snapshot":
                result = {"type": "session_snapshot", "snapshot": {"panes": [
                    {"pane_id": role, "label": f"Claude Code ({pid})", "terminal_id": role,
                     "agent_session": {"source": "herdr:claude", "agent": "claude", "kind": "id",
                                       "value": registration(pid)["sessionId"]}}
                    for role, (pid, _) in children.items() if visible(role) and registration(pid)
                ]}}
            elif method == "pane.process_info":
                role = request["params"]["pane_id"]
                processes = []
                if role in children and visible(role):
                    pid, _ = children[role]
                    name = subprocess.run(["/bin/ps", "-p", str(pid), "-o", "ucomm="],
                                          text=True, stdout=subprocess.PIPE).stdout.strip()
                    if name:
                        processes.append({"pid": pid, "name": name})
                else:
                    (root / "unexpected-foreground").touch()
                result = {"type": "pane_process_info", "process_info": {
                    "pane_id": role, "foreground_processes": processes,
                }}
            else:
                raise AssertionError(f"unexpected plugin command {method}")
            self.wfile.write((json.dumps({"id": request["id"], "result": result}) + "\n").encode())



LEAD = "fixture-pane"
REVIEWER = "review-pane"
PROGRESS = "fixture progress\n" + "p" * 1100
RESULT = "fixture result\n" + "r" * 1100


def visible(role):
    return role != LEAD or not (root / "hide-coordinator").exists()


def delivered():
    rows = ledger_rows("""
        SELECT d.state, r.body, d.started_ms IS NOT NULL AS started
        FROM azami_direct_deliveries d
        JOIN azami_report_content r ON r.event_sequence = d.event_sequence
        WHERE d.kind = 'report' ORDER BY d.event_sequence
    """)
    return rows == [("handed_off", PROGRESS, 1), ("handed_off", RESULT, 1)]


def submit_native_prompt(role, prompt):
    pid, _ = children[role]
    registration_data = registration(pid)
    path = Path(registration_data["messagingSocketPath"])
    assert path == Path("/private/tmp/cc-socks") / f"{pid}.sock", path
    with socket.socket(socket.AF_UNIX) as peer:
        peer.settimeout(3)
        peer.connect(str(path))
        assert struct.unpack("i", peer.getsockopt(0, 2, 4))[0] == pid
        peer.sendall((json.dumps({
            "type": "user", "session_id": registration_data["sessionId"],
            "message": {"role": "user", "content": prompt},
        }) + "\n").encode())
    wait_for(lambda: any(
        row[:2] == [role, "UserPromptSubmit"] and prompt in row[4]
        for row in records()
    ))


def check_prompts():
    prompts = [row[4].split("\n", 1)[1] for row in records()
               if row[0] == LEAD and row[4].startswith("<cross-session-message ")]
    progress = [text for text in prompts if PROGRESS in text]
    result = [text for text in prompts if RESULT in text]
    if not progress or not result:
        return False
    assert len(progress) == len(result) == 1, (len(progress), len(result))
    assert progress[0].startswith("Task task:matrix-task | reviewer | 途中経過"), progress[0]
    assert result[0].startswith(
        "Task task:matrix-task | reviewer | 結果 | "
        "azami task close 'task:matrix-task' --team='run:entry-compat'"
    ), result[0]
    return True


server = None
try:
    pids = [launch(role) for role in (LEAD, REVIEWER)]
    wait_for(lambda: all(registration(pid).get("messagingSocketPath") for pid in pids))
    for pid in pids:
        path = Path(registration(pid)["messagingSocketPath"])
        assert path == Path("/private/tmp/cc-socks") / f"{pid}.sock", path
    for role, (_, fd) in children.items():
        wait_for(lambda: b"Make auto mode your default permission mode?" in screens[role])
        # Escape declines the one confirmation. The native queue supplies the
        # whole bootstrap prompt and the hook confirms that Claude accepted it.
        os.write(fd, b"\x1b")
        submit_native_prompt(role, "fixture bootstrap")
    server = socketserver.ThreadingUnixStreamServer(str(endpoint), TerminalPlugin)
    server.daemon_threads = True
    server.subscribers = set()
    threading.Thread(target=server.serve_forever, daemon=True).start()

    def drive_updates():
        # Hide the same window from both the terminal plugin and ordinary Claude discovery.
        registration_file = config / "sessions" / f"{children[LEAD][0]}.json"
        hidden_registration = root / "hidden-coordinator-registration.json"
        last = True
        while True:
            current = visible(LEAD)
            if current != last:
                if current:
                    hidden_registration.replace(registration_file)
                else:
                    registration_file.replace(hidden_registration)
                last = current
                for connection in tuple(server.subscribers):
                    try:
                        connection.sendall(b'{"event":"pane_updated","data":{}}\n')
                    except OSError:
                        pass
            time.sleep(0.02)

    threading.Thread(target=drive_updates, daemon=True).start()
    (root / "terminal-fixture-ready").touch()
    wait_for(lambda: check_prompts() and delivered(), seconds=45)
    (root / "reports-received").touch()
    wait_for(lambda: (root / "worker-stopped").exists(), seconds=10)
    # Earlier inputs in the same native queue precede this prompt.
    submit_native_prompt(LEAD, "fixture report verification barrier")
    assert check_prompts()
    assert delivered()
    print("stock Claude received each whole Report once", flush=True)
except BaseException:
    for role, screen in screens.items():
        print(f"{role}: {screen[-1800:].decode(errors='replace')}", file=sys.stderr)
    raise
finally:
    if server is not None:
        server.shutdown()
        server.server_close()
    for pid, fd in children.values():
        native_socket = Path("/private/tmp/cc-socks") / f"{pid}.sock"
        try:
            if Path(registration(pid).get("messagingSocketPath", "")) == native_socket:
                info = native_socket.lstat()
                if info.st_uid == os.getuid() and stat.S_ISSOCK(info.st_mode):
                    native_socket.unlink()
        except FileNotFoundError:
            pass
        try:
            os.killpg(pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        os.close(fd)
        os.waitpid(pid, 0)
    model.shutdown()
