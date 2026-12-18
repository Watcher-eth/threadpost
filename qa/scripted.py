"""Loopback-only model double. Real provider CLIs still discover and execute MCP tools."""

import json
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class Script:
    def __init__(self, actions):
        self.actions = actions
        self.index = 0
        self.failed = False
        self.allow_deferred = False
        self.acknowledged = False

    def next(self, raw, tools):
        if self.index and self.actions[self.index - 1][2] not in raw:
            self.failed = True
            return None
        if self.index >= len(self.actions):
            self.acknowledged = True
            return None
        tool, args, _ = self.actions[self.index]
        deferred = not tools and (
            (self.allow_deferred and "collab" in raw)
            or (
                "mcp__collab:" in raw
                and all(
                    word in raw.split("mcp__collab:", 1)[1].split("\\n", 1)[0]
                    for word in ("query", "publish", "subscribe")
                )
            )
        )
        if not deferred and (
            tool not in json.dumps(tools) or "collab" not in json.dumps(tools)
        ):
            self.failed = True
            return None
        if callable(args):
            args = args()
        self.index += 1
        return tool, json.dumps(args)


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        raw = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        if self.server.canary in raw:
            self.server.leak = True
            self.send_error(403)
            return
        tools = json.loads(raw).get("tools", [])
        script = self.server.script
        if self.path.endswith("/responses"):
            action = script.next(raw.decode(), tools)
            events = []

            def emit(k, **kw):
                events.append(dict(type="response." + k, **kw))

            ident = "resp_" + str(script.index) + str(bool(action))
            emit(
                "created", response={"id": ident, "status": "in_progress", "output": []}
            )
            if action and not tools and b"mcp__collab:" in raw:
                # Test the actual deferred execution path, including helper startup.
                tool, args = action
                code = f"text(await tools.mcp__collab__{tool}({args}))"
                item = dict(
                    type="custom_tool_call",
                    namespace="functions",
                    name="exec",
                    id="ctc_" + ident,
                    call_id="call_" + ident,
                    input=code,
                )
                emit("output_item.added", output_index=0, item=dict(item, input=""))
                emit(
                    "custom_tool_call_input.delta",
                    output_index=0,
                    item_id=item["id"],
                    delta=code,
                )
            elif action:
                tool, args = action
                item = {
                    "type": "function_call",
                    "namespace": "mcp__collab",
                    "name": tool,
                    "id": "fc_" + ident,
                    "call_id": "call_" + ident,
                    "arguments": args,
                }
                emit("output_item.added", output_index=0, item=dict(item, arguments=""))
                emit(
                    "function_call_arguments.delta",
                    output_index=0,
                    item_id=item["id"],
                    delta=args,
                )
            else:
                item = {
                    "type": "message",
                    "id": "msg_" + ident,
                    "role": "assistant",
                    "content": [{"type": "output_text", "text": "FIXTURE_OK"}],
                }
                emit("output_item.added", output_index=0, item=dict(item, content=[]))
                emit(
                    "output_text.delta",
                    output_index=0,
                    content_index=0,
                    item_id=item["id"],
                    delta="FIXTURE_OK",
                )
            emit("output_item.done", output_index=0, item=item)
            emit(
                "completed",
                response={"id": ident, "status": "completed", "output": [item]},
            )
        elif "/messages" in self.path and "count_tokens" not in self.path:
            action = script.next(raw.decode(), tools) if tools else None
            events = [
                {
                    "type": "message_start",
                    "message": {
                        "id": "msg_" + str(script.index),
                        "type": "message",
                        "role": "assistant",
                        "model": "claude-sonnet-4-5",
                        "content": [],
                        "stop_reason": None,
                        "usage": {"input_tokens": 1, "output_tokens": 0},
                    },
                }
            ]
            if action:
                tool, args = action
                block = {
                    "type": "tool_use",
                    "id": "toolu_" + str(script.index),
                    "name": "mcp__collab__" + tool,
                    "input": {},
                }
                delta = {"type": "input_json_delta", "partial_json": args}
            else:
                block = {"type": "text", "text": ""}
                delta = {"type": "text_delta", "text": "FIXTURE_OK"}
            events.extend(
                [
                    {"type": "content_block_start", "index": 0, "content_block": block},
                    {"type": "content_block_delta", "index": 0, "delta": delta},
                    {"type": "content_block_stop", "index": 0},
                    {
                        "type": "message_delta",
                        "delta": {
                            "stop_reason": "tool_use" if action else "end_turn",
                            "stop_sequence": None,
                        },
                        "usage": {"output_tokens": 1},
                    },
                    {"type": "message_stop"},
                ]
            )
        else:
            self.send_error(404)
            return
        b = "".join(
            "event: " + e["type"] + "\ndata: " + json.dumps(e) + "\n\n" for e in events
        ).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(b)))
        self.end_headers()
        self.wfile.write(b)


def start_server(actions, canary):
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.canary = canary.encode()
    server.leak = False
    server.script = Script(actions)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server
