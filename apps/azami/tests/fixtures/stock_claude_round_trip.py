"""Run two stock Claude terminals against the enclosing disposable Azami fixture."""

import errno
import http.server
import json
import os
from pathlib import Path
import pty
import pwd
import re
import select
import shlex
import signal
import socket
import socketserver
import sqlite3
import struct
import subprocess
import sys
import threading
import time


root = Path(sys.argv[1]).resolve()
azami = Path(sys.argv[2]).resolve()
claude = Path(os.environ["AZAMI_TEST_STOCK_CLAUDE_BINARY"]).resolve()
mode = sys.argv[3]
with_plugin = mode in ("herdr", "mixed", "alias-restart")
project = root / "project"
project.mkdir()
config = root / "home/.claude"
config.mkdir()
journal = root / "prompts.jsonl"
journal.touch()
marks = {
    "fixture-seed-one": ("reviewer", "fixture-message-one", "i" * 1100),
    "fixture-seed-two": ("reviewer", "fixture-message-two", "j" * 1100),
    "fixture-message-one": ("leader", "fixture-reply-one", "k" * 1100),
    "fixture-message-two": ("leader", "fixture-reply-two", "l" * 1100),
}
bodies = {mark: mark + "\n" + pad for _, mark, pad in marks.values()}


sender = root / "sender.py"
sender.write_text("""
import pathlib, subprocess, sys
commands = """ + repr({
    marker: (recipient, bodies[marker]) for recipient, marker, _ in marks.values()
}) + """
recipient, body = commands[sys.argv[1]]
with pathlib.Path(__file__).with_name('sent.log').open('a') as output:
    result = subprocess.run(
        """ + repr([str(azami), "--json", "message", "write", "member", "--team", "native-fixture"]) + """
        + ["--member", recipient],
        input=body, text=True, stdout=output, stderr=output,
    )
sys.exit(result.returncode)
""")
commands = {marker: shlex.join(["/usr/bin/python3", str(sender), marker]) for marker in bodies}


class Model(http.server.BaseHTTPRequestHandler):
    issued = set()
    lock = threading.Lock()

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
        parts = []
        for message in reversed(request["messages"]):
            if message["role"] == "assistant":
                break
            content = message["content"]
            if isinstance(content, str):
                parts.append(content)
            else:
                parts.extend(item["text"] for item in content if item["type"] == "text")
        text = " ".join(parts)
        with self.lock:
            mark = next((marker for marker in marks if marker in text and marker not in self.issued), None)
            if mark:
                self.issued.add(mark)
        events = [("message_start", {
            "message": {"id": "msg_fixture", "type": "message", "role": "assistant",
                        "content": [], "model": request["model"], "stop_reason": None,
                        "stop_sequence": None, "usage": {"input_tokens": 1, "output_tokens": 0}}
        })]
        if mark:
            if mode == "alias-restart" and mark == "fixture-message-two":
                (root / "alias-provider-restored").touch()
            _, marker, _ = marks[mark]
            command = commands[marker]
            events.extend([
                ("content_block_start", {"index": 0, "content_block": {
                    "type": "tool_use", "id": "toolu_" + marker.replace("-", "_"),
                    "name": "Bash", "input": {}}}),
                ("content_block_delta", {"index": 0, "delta": {
                    "type": "input_json_delta", "partial_json": json.dumps({
                        "command": command, "description": "Send synthetic fixture Message"
                    })}}),
            ])
        else:
            events.append(("content_block_start", {"index": 0, "content_block": {
                "type": "text", "text": "Fixture complete."}}))
        events.extend([
            ("content_block_stop", {"index": 0}),
            ("message_delta", {"delta": {"stop_reason": "tool_use" if mark else "end_turn",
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
if event["hook_event_name"] != "Stop":
    subprocess.run([sys.argv[2], "hook-receipt"], input=raw, check=True)
if event["hook_event_name"] == "SessionStart" and event.get("source") == "clear":
    pathlib.Path(sys.argv[1]).with_name("reviewer-cleared").write_text(event["session_id"])
''')
handler = {"type": "command", "command": shlex.join([
    "/usr/bin/python3", str(hook), str(journal), str(azami)
])}
(config / "settings.json").write_text(json.dumps({
    "permissions": {"defaultMode": "default",
                    "allow": [f"Bash({command})" for command in commands.values()]},
    "hooks": {event: [{"hooks": [handler]}]
              for event in ("SessionStart", "UserPromptSubmit", "SessionEnd", "Stop")},
}))
children = {}
screens = {}


def in_plugin(role):
    if mode == "alias-restart":
        if (root / "alias-provider-restored").exists():
            return True
        return role == ("leader" if (root / "restart-worker").exists() else "reviewer")
    return mode == "herdr" or (mode == "mixed" and role == "reviewer")


def launch(role):
    pid, fd = pty.fork()
    if pid == 0:
        local_environment = environment | {"AZAMI_FIXTURE_ROLE": role}
        if mode == "restart" and role == "reviewer":
            local_environment["CLAUDE_CONFIG_DIR"] = str(root / "alternate-claude")
        if in_plugin(role):
            local_environment["HERDR_PANE_ID"] = role
        os.chdir(project)
        os.execve("/usr/bin/sandbox-exec", [
            "sandbox-exec", "-f", str(profile), str(claude),
            "--setting-sources", "user", "--strict-mcp-config", "--mcp-config", '{"mcpServers":{}}',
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
    review_pid = children.get("reviewer", (None, None))[0]
    home = root / "alternate-claude" if mode == "restart" and pid == review_pid else config
    file = home / "sessions" / f"{pid}.json"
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
                    for role, (pid, _) in children.items() if in_plugin(role)
                ]}}
            elif method == "pane.process_info":
                role = request["params"]["pane_id"]
                processes = []
                if in_plugin(role) and role in children:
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
            if method == "session.snapshot":
                self.server.snapshot_taken.set()


def native_seed(role, marker):
    pid, _ = children[role]
    record = registration(pid)
    path = Path(record["messagingSocketPath"]).resolve()
    assert path.is_relative_to(root), path
    with socket.socket(socket.AF_UNIX) as peer:
        peer.settimeout(3)
        peer.connect(str(path))
        assert struct.unpack("i", peer.getsockopt(0, 2, 4))[0] == pid
        peer.sendall((json.dumps({
            "type": "user", "session_id": record["sessionId"],
            "message": {"role": "user", "content": marker}
        }) + "\n").encode())


def matches(role, marker, session):
    return [row for row in records()
            if row[:2] == [role, "UserPromptSubmit"] and row[3] == session and marker in row[4]]


def handed_off(markers):
    with sqlite3.connect(root / "fixture.sqlite") as ledger:
        rows = ledger.execute("""
            SELECT d.delivery_id, d.state
            FROM azami_direct_deliveries d JOIN azami_message_bodies m ON m.sequence = d.message_sequence
            WHERE d.kind = 'message' AND m.body IN (?, ?)
        """, [bodies[marker].encode() for marker in markers]).fetchall()
    return len(rows) == len(markers) and all(state == "handed_off" for _, state in rows)


def start_plugin(named=False):
    endpoint = root / ("config/herdr/sessions/main/herdr.sock" if named else "config/herdr/herdr.sock")
    endpoint.parent.mkdir(parents=True, exist_ok=True)
    server = socketserver.ThreadingUnixStreamServer(str(endpoint), TerminalPlugin)
    server.daemon_threads = True
    server.subscribers = set()
    server.snapshot_taken = threading.Event()
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def stop_plugin(server):
    server.shutdown()
    for connection in tuple(server.subscribers):
        try:
            connection.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
    server.server_close()
    Path(server.server_address).unlink()



plugin = None
if mode == "restart":
    alternate = root / "alternate-claude"
    alternate.mkdir()
    for name in (".claude.json", "settings.json"):
        (alternate / name).write_bytes((config / name).read_bytes())
try:
    leader = launch("leader")
    reviewer = launch("reviewer")
    wait_for(lambda: all(registration(pid).get("messagingSocketPath") for pid in (leader, reviewer)))
    print(f"fixture terminals ready: {leader}, {reviewer}", flush=True)
    for role, (_, fd) in children.items():
        wait_for(lambda: b"Make auto mode your default permission mode?" in screens[role])
        os.write(fd, b"\x1b")
    if with_plugin:
        plugin = start_plugin()
    (root / "ready-windows").write_text(f"{leader}\n{reviewer}\n")
    wait_for(lambda: (root / "seated").exists(), seconds=25)
    original = registration(reviewer)["sessionId"]
    lead = registration(leader)["sessionId"]
    for turn in (("one",) if mode in ("herdr", "mixed") else ("one", "two")):
        if turn == "two" and mode in ("restart", "alias-restart"):
            (root / "restart-worker").touch()
            wait_for(lambda: (root / "worker-restarted").exists(), seconds=18)
            if mode == "alias-restart":
                wait_for(lambda: matches("leader", "fixture-alias-recovered", lead))
                assert len(matches("leader", "fixture-alias-recovered", lead)) == 1
        if turn == "two" and mode not in ("restart", "alias-restart"):
            wait_for(lambda: any(row[:2] == ["reviewer", "Stop"] and row[3] == original
                                 for row in records()))
            fd = children["reviewer"][1]
            offset = len(screens["reviewer"])
            os.write(fd, b"/clear")
            wait_for(lambda: b"/clear" in re.sub(
                rb"\x1b\[[0-?]*[ -/]*[@-~]", b"", screens["reviewer"][offset:]))
            os.write(fd, b"\r")
            cleared = root / "reviewer-cleared"
            wait_for(lambda: cleared.exists()
                     and (session := registration(reviewer).get("sessionId")) not in (None, original)
                     and session == cleared.read_text())
        current = registration(reviewer)["sessionId"]
        native_seed("leader", f"fixture-seed-{turn}")
        incoming = f"fixture-message-{turn}"
        reply = f"fixture-reply-{turn}"
        wait_for(lambda: matches("leader", reply, lead) and handed_off((incoming, reply)), seconds=13)
        for role, marker, session in [("reviewer", incoming, current), ("leader", reply, lead)]:
            entries = matches(role, marker, session)
            assert len(entries) == 1 and bodies[marker] in entries[0][4], (role, marker, len(entries))
        if turn == "two" and mode not in ("restart", "alias-restart"):
            assert not matches("reviewer", incoming, original)
        if turn == "two" and mode in ("restart", "alias-restart"):
            assert current == original
            print("restart: same Claude conversation recovered before another hook", flush=True)
        print(f"{turn}: full input 1, turn hook 1, full reply 1, ledger handoffs 2", flush=True)
    if mode == "mixed":
        stop_plugin(plugin)
        plugin = None
        (root / "plugin-stopped").touch()
        wait_for(lambda: matches("leader", "fixture-plugin-stopped", lead), seconds=13)
        plugin = start_plugin(named=True)
        wait_for(plugin.snapshot_taken.is_set, seconds=8)
        (root / "plugin-restarted").touch()
        wait_for(lambda: matches("leader", "fixture-plugin-restarted", lead), seconds=13)
        for marker in ("fixture-plugin-stopped", "fixture-plugin-restarted"):
            assert len(matches("leader", marker, lead)) == 1
        print("mixed: plain terminal received one input before, during and after the plugin outage",
              flush=True)
    assert not (root / "unexpected-foreground").exists()
except BaseException:
    for role, screen in screens.items():
        print(f"{role}: {screen[-2500:].decode(errors='replace')}", file=sys.stderr)
    print(f"Prompt events: {[(row[:4], row[4][:90]) for row in records()]}", file=sys.stderr)
    print(f"Message commands: {(root / 'sent.log').read_text() if (root / 'sent.log').exists() else 'none'}",
          file=sys.stderr)
    raise
finally:
    for role, (pid, fd) in children.items():
        (root / f"{role}.log").write_bytes(screens[role])
        try:
            os.killpg(pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        os.close(fd)
        try:
            os.waitpid(pid, 0)
        except ChildProcessError:
            pass
    model.shutdown()
    if plugin is not None:
        stop_plugin(plugin)
