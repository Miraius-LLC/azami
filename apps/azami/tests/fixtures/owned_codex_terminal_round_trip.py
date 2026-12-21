"""Run the CLI through two real, isolated macOS Codex launches without Herdr.

Usage: python3 owned_codex_terminal_round_trip.py AZAMI_BINARY CODEX_BINARY
The local Responses endpoint returns a deterministic tool call for each test step.
"""
import hashlib
import http.client
import http.server
import json
import os
from pathlib import Path
import pty
import re
import secrets
import shlex
import signal
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time

assert sys.platform == "darwin", "the fixture uses the macOS process sandbox"
azami_source, codex = (Path(arg).resolve() for arg in sys.argv[1:])
root = Path(tempfile.mkdtemp(prefix="az-ow-", dir="/tmp"))
print(f"Fixture: {root}", flush=True)
home, bin_dir, project = (root / name for name in ("h", "bin", "work"))
profile = home / "codex"
for directory in (bin_dir, project, profile, home / "runtime"):
    directory.mkdir(parents=True)
azami = bin_dir / "azami"
os.link(azami_source, azami)
(bin_dir / "codex").symlink_to(codex)

sandbox = root / "sandbox.sb"
sandbox.write_text(f"""
(version 1)
(allow default)
(deny network-outbound (remote ip))
(allow process-info*)
(allow network-outbound (remote ip "localhost:*"))
(deny process-exec (literal "/bin/launchctl"))
(deny file-read* (subpath {json.dumps(str(Path.home()))}))
(allow file-read* (literal {json.dumps(str(codex))}))
(deny file-write* (subpath {json.dumps(str(Path.home()))}))
(deny mach-lookup (global-name "com.apple.securityd") (global-name "com.apple.securityd.xpc") (global-name "com.apple.SecurityServer"))
""")
guard = ["/usr/bin/sandbox-exec", "-f", str(sandbox)]
env = {
    "PATH": f"{bin_dir}:/usr/bin:/bin", "HOME": str(home), "CODEX_HOME": str(profile),
    "XDG_CONFIG_HOME": str(home / "config"), "XDG_DATA_HOME": str(home / "data"),
    "XDG_RUNTIME_DIR": str(home / "runtime"), "TMPDIR": str(root),
    "TERM": "xterm-256color", "LANG": "en_US.UTF-8", "SHELL": "/bin/sh",
    "OPENAI_API_KEY": "local-fixture", "NO_PROXY": "*",
}
steps = {}
issued = set()
lock = threading.Lock()
first_task_summary = "Fresh terminal fixture: return the sum of 2 and 2"
first_task_command = "native-owned-fixture-task"
first_task_id = f"task:{first_task_command}"
first_task_prompt = f"Read your assigned Task {first_task_id} "
automatic_task_marker = "FIRST-TASK"
inbox_path = root / "first-task-inbox.json"
steps[automatic_task_marker] = (
    shlex.join([str(azami), "--json", "task", "list", "--team", "fixture"])
    + f" > {shlex.quote(str(inbox_path))}"
)


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        raw = b'{"data":[],"models":[]}'
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        inputs = body.get("input", [])
        markers = re.findall(r"FIXTURE-STEP-[A-Z-]+", json.dumps(inputs))
        if any(isinstance(item, dict) and item.get("role") == "user"
               and first_task_prompt in json.dumps(item) for item in inputs):
            markers.append(automatic_task_marker)
        with lock:
            marker = next((key for key in reversed(markers) if key in steps and key not in issued), None)
            if marker is not None:
                issued.add(marker)
        rid = f"resp_{time.monotonic_ns()}"
        response = {"id": rid, "object": "response", "model": "gpt-6-sol", "output": []}
        if marker is None:
            item = {"type": "message", "role": "assistant", "id": f"msg_{rid}",
                    "content": [{"type": "output_text", "text": "Fixture complete."}]}
        else:
            item = {"type": "function_call", "name": "exec_command", "call_id": f"call_{rid}",
                    "arguments": json.dumps({"cmd": steps[marker], "login": False, "yield_time_ms": 1000})}
        events = [
            {"type": "response.created", "response": response},
            {"type": "response.output_item.done", "item": item},
            {"type": "response.completed", "response": response | {
                "status": "completed", "usage": {"input_tokens": 1, "output_tokens": 1, "total_tokens": 2}}},
        ]
        raw = "".join(f"event: {e['type']}\ndata: {json.dumps(e)}\n\n" for e in events).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)


class LocalServer(http.server.ThreadingHTTPServer):
    def server_bind(self):
        http.server.HTTPServer.server_bind(self)


model = LocalServer(("127.0.0.1", 0), Model)
threading.Thread(target=model.serve_forever, daemon=True).start()
(profile / "config.toml").write_text(f'''
model = "gpt-6-sol"
model_provider = "fixture"
cli_auth_credentials_store = "file"
approval_policy = "never"
sandbox_mode = "danger-full-access"
web_search = "disabled"
check_for_update_on_startup = false
[analytics]
enabled = false
[features]
daemon_updates = false
responses_websockets = false
[projects.{json.dumps(str(project))}]
trust_level = "trusted"
[model_providers.fixture]
name = "Local fixture"
base_url = "http://127.0.0.1:{model.server_port}/v1"
wire_api = "responses"
supports_websockets = false
''')
(profile / "auth.json").write_text('{"OPENAI_API_KEY":"local-fixture"}')
children, terminals = [], []
terminal_logs = {}


def until(test, label, seconds=12):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        result = test()
        if result:
            return result
        time.sleep(.02)
    raise TimeoutError(label)


def cli(*args, data=None, check=True):
    result = subprocess.run(guard + [str(azami), "--json", *args], cwd=project,
                            env=env, input=data, text=True, capture_output=True, timeout=12)
    if check and result.returncode:
        raise RuntimeError((args, result.returncode, result.stderr, result.stdout))
    return result


def spawn(name, *args):
    with (root / f"{name}.log").open("w") as log:
        proc = subprocess.Popen(guard + [str(azami), *args], cwd=project, env=env,
                                stdin=subprocess.DEVNULL, stdout=log, stderr=log)
    children.append(proc)
    return proc


def launch(name):
    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(project)
        argv = guard + [str(azami), "--lang", "en", "agent", "run", "codex"]
        os.execve(argv[0], argv, env)
    terminals.append((pid, fd))
    terminal_logs[fd] = root / f"{name}.log"

    def drain():
        with (root / f"{name}.log").open("wb") as log:
            try:
                while block := os.read(fd, 65536):
                    log.write(block)
                    log.flush()
            except OSError:
                pass

    threading.Thread(target=drain, daemon=True).start()
    return fd


def step(fd, key, *args, data=None):
    marker = f"FIXTURE-STEP-{key}"
    output, errors, done = (root / f"{key}.{suffix}" for suffix in ("json", "err", "done"))
    argv = shlex.join([str(azami), "--json", *args])
    if data is not None:
        argv = f"printf '%s' {shlex.quote(data)} | {argv}"
    command = f"{argv} > {shlex.quote(str(output))} 2> {shlex.quote(str(errors))}"
    steps[marker] = f"{command}; printf '%s' $? > {shlex.quote(str(done))}"
    trace = terminal_logs[fd]
    replies = trace.read_text(errors="replace").count("Ctrl+D")
    os.write(fd, f"{marker}\r".encode())
    until(lambda: done.exists() and done.stat().st_size, key, 20)
    if done.read_text() != "0":
        raise RuntimeError((key, done.read_text(), errors.read_text(), output.read_text()))
    until(lambda: trace.read_text(errors="replace").count("Ctrl+D") > replies,
          f"{key} turn finished", 10)
    print(key, flush=True)
    return json.loads(output.read_text())


def port_pair():
    with socket.socket() as api, socket.socket() as health:
        api.bind(("127.0.0.1", 0))
        health.bind(("127.0.0.1", 0))
        return api.getsockname()[1], health.getsockname()[1]


try:
    api, health = port_pair()
    origin = f"http://127.0.0.1:{api}"
    token = secrets.token_hex(32)
    settings = root / "server.toml"
    settings.write_text(f"listen = '127.0.0.1:{api}'\nhealth_port = {health}\n"
                        f"database_url = 'sqlite://{root}/ledger.db?mode=rwc'\n"
                        f"client_token_sha256 = '{hashlib.sha256(token.encode()).hexdigest()}'\n")
    spawn("server", "server", "start", "--config", str(settings))
    until(lambda: cli("server", "check-ready", "--config", str(settings), check=False).returncode == 0, "Server ready")
    cli("setup", "--yes", "--agent", "codex")
    connection = http.client.HTTPConnection("127.0.0.1", api, timeout=3)
    connection.request("POST", "/worker/pairing", headers={"Authorization": f"Bearer {token}"})
    response = connection.getresponse()
    response.read()
    pairing = response.getheader("azami-enrollment-credential")
    assert response.status == 201 and pairing
    connection.close()
    del token
    cli("worker", "join", origin, data=f"{pairing}\n")
    spawn("worker", "--json", "worker", "start")
    def relay_ready():
        try:
            with socket.socket(socket.AF_UNIX) as peer:
                peer.settimeout(.2)
                peer.connect(str(home / "runtime/azami-hooks/owned.sock"))
                hello = b'{"kind":"probe"}'
                peer.sendall(len(hello).to_bytes(2, "big") + hello)
                return peer.recv(1) == b"\x01"
        except OSError:
            return False

    until(relay_ready, "Worker relay ready")
    lead, reviewer = launch("lead"), launch("reviewer")
    for name in ("lead", "reviewer"):
        until(lambda: "Codex conversation ready." in (root / f"{name}.log").read_text(errors="replace"), f"{name} launch")
    first = step(lead, "LEAD-TARGET", "target", "list")
    targets = first["result"]["targets"]
    [lead_target] = [row["target_id"] for row in targets if row["is_self"]]
    [reviewer_target] = [row["target_id"] for row in targets if not row["is_self"]]
    assert lead_target != reviewer_target
    formation = project / "formation.toml"
    formation.write_text("version=1\nid='fixture'\ncoordinator='lead'\n[[roles]]\nid='lead'\n[[roles]]\nid='reviewer'\n")
    create = ["team", "create", "fixture", "--formation", str(formation),
              "--seat", f"lead=lead@{lead_target}", "--seat", f"reviewer=reviewer@{reviewer_target}"]
    def ledger_counts():
        connection = sqlite3.connect(f"file:{root}/ledger.db?mode=ro", uri=True)
        try:
            return connection.execute(
                "SELECT (SELECT count(*) FROM azami_ledger_events),"
                "(SELECT count(*) FROM azami_ledger_command_results)"
            ).fetchone()
        finally:
            connection.close()

    before = ledger_counts()
    assert cli(*create, check=False).returncode != 0, "a caller outside Codex created a Team"
    assert ledger_counts() == before, "refused creation changed the Ledger"
    step(lead, "TEAM", *create)
    def check_seat(fd, role, target):
        seat = step(fd, f"{role.upper()}-SEAT", "member", "show", "--team", "fixture")
        [context] = seat["result"]["contexts"]
        assert context["actor"]["member_id"] == role
        member = next(row for row in context["result"]["member_overview"]["members"] if row["member_id"] == role)
        assert member["seat"]["pane_id"] == target
        assert member["observation"]["availability"] == "available", member
    check_seat(lead, "lead", lead_target)
    task = step(lead, "TASK", "task", "create", "--team", "fixture", "--member", "reviewer",
                "--summary", first_task_summary, "--acceptance", "Give the sum",
                "--command-id", first_task_command)
    task_id = task["result"]["task_id"]
    assert task_id == first_task_id
    assert task["result"]["delivery"]["status"] != "deferred", task["result"]["delivery"]
    def automatic_inbox():
        if not inbox_path.exists() or not inbox_path.stat().st_size:
            return None
        return json.loads(inbox_path.read_text())

    inbox = until(automatic_inbox, "first Task arrived without input in the recipient terminal", 20)
    assert task_id in json.dumps(inbox) and first_task_summary in json.dumps(inbox), inbox

    def task_receipts():
        connection = sqlite3.connect(f"file:{root}/ledger.db?mode=ro", uri=True)
        try:
            return connection.execute(
                "SELECT transition FROM azami_ledger_events WHERE event_type = 'delivery_receipt_recorded'"
            ).fetchall()
        finally:
            connection.close()

    [row] = until(task_receipts, "first Task Receipt", 12)
    receipt = json.loads(row[0])["delivery_receipt_recorded"]
    assert receipt["delivery_id"] == f"delivery:{first_task_command}", receipt
    assert receipt["stage"] == "turn_started" and receipt["source"] == "owned_provider", receipt
    until(lambda: "Ctrl+D" in (root / "reviewer.log").read_text(errors="replace"),
          "recipient finished its automatic turn", 10)
    print("FIRST-TASK-NATIVE", flush=True)
    check_seat(reviewer, "reviewer", reviewer_target)
    step(reviewer, "REPORT", "task", "write", "--team", "fixture", "--task", task_id,
         "--kind", "result", data="The sum is 4.")
    report = step(lead, "REPORT-READ", "task", "read", task_id, "--team", "fixture")
    assert "The sum is 4." in json.dumps(report)
    step(lead, "CLOSE", "task", "close", task_id, "--team", "fixture")
    step(reviewer, "MESSAGE", "message", "write", "member", "lead", "--team", "fixture",
         data="Native owned Codex checked the result.")
    messages = step(lead, "MESSAGE-READ", "message", "read", "--team", "fixture")
    assert task_receipts() == [row], "the first Task received a second Receipt"
    turns = []
    for rollout in (profile / "sessions").rglob("*.jsonl"):
        for line in rollout.read_text().splitlines():
            entry = json.loads(line)
            payload = entry.get("payload", {})
            if entry["type"] == "response_item" and payload.get("role") == "user":
                if any(first_task_prompt in part.get("text", "") for part in payload.get("content", [])):
                    turns.append(entry)
    assert len(turns) == 1, turns
    assert "Native owned Codex checked the result." in json.dumps(messages)
finally:
    for pid, fd in terminals:
        try:
            os.kill(pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
    for pid, fd in terminals:
        try:
            until(lambda: os.waitpid(pid, os.WNOHANG)[0] == pid, "terminal cleanup", 5)
        except TimeoutError:
            os.kill(pid, signal.SIGKILL)
            os.waitpid(pid, 0)
        os.close(fd)
    for proc in reversed(children):
        if proc.poll() is None:
            proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
    model.shutdown()
