import hashlib, json, os, pathlib, selectors, shutil, subprocess, sys, tempfile, time, uuid

CODEX = shutil.which("codex")
THREAD = "019b0000-0000-7000-8000-000000000101"
STAMP = "2025-12-01T00:00:00.000Z"
MARKER = "AZAMI_LEGACY_PICKUP_MARKER"
TURNS = 128
def line(kind, payload):
    return json.dumps({"timestamp": STAMP, "type": kind, "payload": payload}, separators=(",", ":")) + "\n"
with tempfile.TemporaryDirectory(prefix="azami-pages-") as base:
    root = pathlib.Path(base)
    home = root / "codex"
    directory = home / "sessions/2025/12/01"
    directory.mkdir(parents=True)
    stream = directory / f"rollout-2025-12-01T00-00-00-{THREAD}.jsonl"
    stream.write_text(line("session_meta", {
        "id": THREAD, "timestamp": STAMP, "cwd": "/tmp", "originator": "codex_cli_rs",
        "cli_version": "0.100.0", "source": "cli", "model_provider": "openai",
    }) + "".join(
        line("event_msg", {"type":"task_started", "turn_id": turn, "model_context_window": 128000})
        + line("event_msg", {"type":"user_message", "message": marker, "images": [], "local_images": [], "text_elements": []})
        + line("response_item", {"type":"message", "role":"user", "content":[{"type":"input_text","text":marker}]})
        + line("response_item", {"type":"message", "role":"assistant", "content":[{"type":"output_text", "text": "x" * int(sys.argv[1])}]})
        + line("event_msg", {"type":"task_complete", "turn_id":turn, "last_agent_message":None})
        for i in range(TURNS)
        for turn in [str(uuid.UUID(int=i+4096))]
        for marker in [MARKER if i == TURNS-1 else f"fixture request {i}"]))
    env = {"HOME": str(root), "CODEX_HOME": str(home), "PATH": os.environ["PATH"],
           "NO_COLOR": "1", "RUST_LOG": "error"}
    print(json.dumps({"version":subprocess.check_output([CODEX, "--version"], text=True).strip(),
          "rollout_bytes":stream.stat().st_size, "rollout_sha256": hashlib.sha256(stream.read_bytes()).hexdigest(),
          "turns":TURNS, "reply_limit":1048576,"load_start":os.getloadavg()}), flush=True)
    with (root / "stderr").open("w+") as stderr:
        proc = subprocess.Popen([CODEX, "app-server", "--stdio"], env=env, cwd=root, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=stderr)
        try:
            reader = selectors.DefaultSelector()
            reader.register(proc.stdout, selectors.EVENT_READ)
            buf = b""
            request_id = 0
            def rpc(method, params):
                global buf, request_id
                request_id += 1
                proc.stdin.write((json.dumps({"id":request_id,"method":method,"params":params})+"\n").encode())
                proc.stdin.flush()
                end = time.monotonic() + 35
                while True:
                    while b"\n" in buf:
                        raw,buf = buf.split(b"\n",1)
                        reply = json.loads(raw)
                        if reply.get("id") == request_id: return reply,len(raw)
                    if not reader.select(max(0, end-time.monotonic())): raise TimeoutError(method)
                    chunk = os.read(proc.stdout.fileno(), 65536)
                    if not chunk: raise RuntimeError("App Server closed")
                    buf += chunk
            response,_ = rpc("initialize", {"clientInfo":{"name":"azami","version":"1"},"capabilities":{"experimentalApi":True}})
            assert "result" in response, response
            proc.stdin.write(b'{"method":"initialized"}\n')
            proc.stdin.flush()
            def has_marker(page, marker):
                return any(marker in field.get("text", "")
                     for turn in page
                     for item in turn.get("items", [])
                     if item.get("type") == "userMessage"
                     for field in item.get("content", [])
                     if field.get("type") == "text")
            def sample(group, case, pair):
                start = time.monotonic_ns()
                cursor = None
                sizes, times, counts = [],[],[]
                found = False
                for _ in range(8):
                    begin = time.monotonic_ns()
                    result, size = rpc("thread/turns/list", {
                        "threadId":THREAD, "limit":16, "cursor":cursor, "sortDirection":"desc", "itemsView":"summary"})
                    sizes.append(size)
                    times.append(round((time.monotonic_ns()-begin)/1e6,3))
                    if "error" in result:
                        print(json.dumps({"group":group,"case":case,"pair":pair,"error":result["error"]["code"],"message":result["error"]["message"]}),flush=True)
                        return
                    page = result["result"]
                    counts.append(len(page["data"]))
                    if has_marker(page["data"], MARKER if case == "found" else "NO_SUCH_MARKER"):
                        found = True
                        break
                    cursor = page.get("nextCursor")
                    if not cursor: break
                print(json.dumps({"group":group,"case":case,"pair":pair,"found":found,
                    "calls":len(times),"ms":round((time.monotonic_ns()-start)/1e6,3),
                    "pages_ms":times, "pages_bytes":sizes,"page_turns":counts,
                    "cursor_remaining":bool(cursor)}),flush=True)
            for case in ["found","missing"]:
                sample("warmup",case,0)
            if "--probe" not in sys.argv:
                for i in range(3):
                    for _ in range(2): sample("same", "missing",i+1)
                for i in range(5):
                    for case in (["found","missing"] if i%2==0 else ["missing","found"]):
                        sample("different",case,i+1)
                start=time.monotonic_ns()
                result,size=rpc("thread/read", {"threadId":THREAD,"includeTurns":True})
                print(json.dumps({"group":"control","case":"full","calls":1,
                    "ms":round((time.monotonic_ns()-start)/1e6,3),
                    "reply_bytes":size,"result":"result" in result,"load_end":os.getloadavg()}), flush=True)
        finally:
            proc.stdin.close()
            try: proc.wait(timeout=5)
            except subprocess.TimeoutExpired: proc.terminate(); proc.wait(timeout=5)
