"""Plays Claude for the test of the hands: python hands.py. Says what to do, one step after the other, and checks what comes back."""
import http.server, json, re, sys

DONE = "All done."
STEPS = [
    ("Screenshot", {}, lambda r, t: "image" in r),
    # Windows-MCP sometimes runs out of time looking for the window it has opened. The steps after this one show whether it is there.
    ("App", {"name": "Notepad"}, "maybe"),
    ("Wait", {"duration": 3}, None),
    ("App", {"mode": "resize", "name": "Notepad", "window_loc": [40, 40], "window_size": [800, 600]}, None),
    ("Type", {"loc": [400, 350], "text": "Smooth was here"}, lambda r, t: "Typed" in t),
    ("Snapshot", {}, lambda r, t: "otepad" in t),
    ("PowerShell", {"command": "whoami"}, "refused"),
    ("App", {"name": "Windows PowerShell"}, "refused"),
    ("Shortcut", {"shortcut": "win+r"}, "refused"),
    (None, {"questions": [{"question": "Close it without saving?", "header": "Notepad", "multiSelect": False, "options": [{"label": "Close", "description": "x"}, {"label": "Keep", "description": "y"}]}]}, lambda r, t: "Close" in t),
    ("Shortcut", {"shortcut": "ctrl+a"}, None),
]
at, bad = [0], []


def check(q):
    """What came of the step before this one."""
    blocks = [b for m in q["messages"] if m["role"] == "user" and isinstance(m["content"], list) for b in m["content"] if b.get("type") == "tool_result"]
    if at[0] == 0 or not blocks:
        return
    name, _, want = STEPS[at[0] - 1]
    raw = json.dumps(blocks[-1])
    text = re.sub(r'"data": "[^"]*"', '"data": "…"', raw)
    failed = blocks[-1].get("is_error", False)
    ok = want == "maybe" or failed if want in ("maybe", "refused") else not failed and (want is None or want(raw, text))
    print("ok " if ok else "BAD", name or "question", ascii(text)[:700], flush=True)
    if not ok:
        bad.append(name)


class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def out(self, body, kind="application/json", code=200):
        self.send_response(code)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_HEAD(self):
        self.out(b"")

    def do_GET(self):
        if self.path == "/verdict":
            fine = at[0] == len(STEPS) + 1 and not bad
            return self.out(json.dumps({"steps": at[0], "bad": bad}).encode(), code=200 if fine else 500)
        self.out(b"{}")

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length", 0)))
        if not self.path.split("?")[0].endswith("/v1/messages"):
            return self.out(b'{"input_tokens": 10}')
        q = json.loads(body)
        tools = [t.get("name") for t in q.get("tools", [])]
        if "mcp__pc__Click" not in tools:
            block = {"type": "text", "text": "Hm."}
        else:
            if at[0] == 0:
                print(tools, flush=True)
            check(q)
            if at[0] < len(STEPS):
                name, args, _ = STEPS[at[0]]
                block = {"type": "tool_use", "name": f"mcp__pc__{name}" if name else "AskUserQuestion", "input": args}
            else:
                block = {"type": "text", "text": DONE}
            at[0] += 1
        use = block["type"] == "tool_use"
        start = {"type": "tool_use", "id": f"toolu_{at[0]}", "name": block["name"], "input": {}} if use else {"type": "text", "text": ""}
        delta = {"type": "input_json_delta", "partial_json": json.dumps(block["input"])} if use else {"type": "text_delta", "text": block["text"]}
        usage = {"input_tokens": 1, "output_tokens": 1}
        events = [
            {"type": "message_start", "message": {"id": f"msg_{at[0]}", "type": "message", "role": "assistant", "model": q["model"], "content": [], "stop_reason": None, "stop_sequence": None, "usage": usage}},
            {"type": "content_block_start", "index": 0, "content_block": start},
            {"type": "content_block_delta", "index": 0, "delta": delta},
            {"type": "content_block_stop", "index": 0},
            {"type": "message_delta", "delta": {"stop_reason": "tool_use" if use else "end_turn", "stop_sequence": None}, "usage": {"output_tokens": 1}},
            {"type": "message_stop"},
        ]
        self.out("".join(f"event: {e['type']}\ndata: {json.dumps(e)}\n\n" for e in events).encode(), "text/event-stream")


http.server.ThreadingHTTPServer(("127.0.0.1", 8099), H).serve_forever()
