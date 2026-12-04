#!/usr/bin/env python3
"""Mock STT, OpenAI-style SSE chat and Anthropic Messages SSE (with a `screenshot` tool round). Every request is appended to $LOG as JSON lines."""
import array, base64, io, json, math, os, sys, threading, time, struct, wave
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

LOG = os.environ["LOG"]
lock = threading.Lock()
n = {"stt": 0, "chat": 0}


def log(rec):
    rec["t"] = time.time()
    with lock, open(LOG, "a") as f:
        f.write(json.dumps(rec) + "\n")


def wav_secs(body):
    i = body.find(b"RIFF")
    assert i >= 0, "no WAV in STT body"
    with wave.open(io.BytesIO(body[i:])) as w:
        assert w.getsampwidth() == 2 and w.getnchannels() == 1, "app sends mono s16"
        a = array.array("h", w.readframes(w.getnframes()))
        rms = math.sqrt(sum(x * x for x in a) / max(len(a), 1)) / 32768
        return w.getnframes() / w.getframerate(), w.getframerate(), rms


def png_dims(b64):
    head = base64.b64decode(b64[:44])
    assert head[:8] == b"\x89PNG\r\n\x1a\n", "image is not a PNG"
    return struct.unpack(">II", head[16:24])


def scrub(v):
    """Image data replaced by its PNG dimensions, so the log stays small."""
    if isinstance(v, list):
        return [scrub(x) for x in v]
    if isinstance(v, dict):
        if v.get("type") == "image":
            return {"type": "image", "dims": png_dims(v["source"]["data"])}
        return {k: scrub(x) for k, x in v.items()}
    return v


def user_text(msgs):
    c = msgs[-1]["content"]
    if isinstance(c, str):
        return c
    texts = [p["text"] for p in c if p.get("type") == "text"]
    return texts[-1] if texts else user_text(msgs[:-2])


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def body(self):
        return self.rfile.read(int(self.headers.get("Content-Length", 0)))

    def reply(self, code, ctype, data):
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_POST(self):
        b = self.body()
        if self.path.startswith("/stt"):
            with lock:
                n["stt"] += 1
                k = n["stt"]
            secs, sr, rms = wav_secs(b)
            text = f"question{k} lasting {secs:.1f} seconds"
            log({"kind": "stt", "n": k, "secs": round(secs, 2), "sr": sr, "rms": round(rms, 4), "text": text})
            return self.reply(200, "application/json", json.dumps({"text": text}).encode())
        if self.path.startswith("/v1/chat/completions"):
            req = json.loads(b)
            with lock:
                n["chat"] += 1
                k = n["chat"]
            last = req["messages"][-1]["content"]
            if isinstance(last, list):
                last = " ".join(p.get("text", "") for p in last if isinstance(p, dict))
            log({"kind": "chat", "n": k, "messages": req["messages"], "stream": req.get("stream")})
            words = f"ANSWER{k} to [{last[-80:]}]".split(" ")
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Transfer-Encoding", "chunked")
            self.end_headers()

            def chunk(s):
                d = s.encode()
                self.wfile.write(b"%x\r\n%s\r\n" % (len(d), d))
                self.wfile.flush()

            for i, w in enumerate(words):
                delta = {"choices": [{"delta": {"content": (" " if i else "") + w}}]}
                chunk(f"data: {json.dumps(delta)}\n\n")
                time.sleep(0.05)
            chunk("data: [DONE]\n\n")
            self.wfile.write(b"0\r\n\r\n")
            return
        if self.path.startswith("/v1/messages"):
            req = json.loads(b)
            with lock:
                n["chat"] += 1
                k = n["chat"]
            msgs = req["messages"]
            last = msgs[-1]
            tool_round = last["role"] == "user" and isinstance(last["content"], list) and any(p.get("type") == "tool_result" for p in last["content"])
            log({"kind": "messages", "n": k, "messages": scrub(msgs), "tools": [t["name"] for t in req.get("tools", [])], "stream": req.get("stream")})
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Transfer-Encoding", "chunked")
            self.end_headers()

            def ev(name, data):
                d = f"event: {name}\ndata: {json.dumps(data)}\n\n".encode()
                self.wfile.write(b"%x\r\n%s\r\n" % (len(d), d))
                self.wfile.flush()

            ev("message_start", {"type": "message_start", "message": {"id": f"msg_{k}", "type": "message", "role": "assistant", "content": [], "model": "mock", "stop_reason": None, "usage": {"input_tokens": 1, "output_tokens": 1}}})
            call = req.get("tools") and not tool_round
            text = "Looking." if call else f"ANSWER{k} to [{user_text(msgs)[-80:]}]"
            i0 = 0
            if call:  # like Opus with adaptive thinking: the block must come back unmodified
                ev("content_block_start", {"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": "", "signature": ""}})
                ev("content_block_delta", {"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "need to see"}})
                ev("content_block_delta", {"type": "content_block_delta", "index": 0, "delta": {"type": "signature_delta", "signature": f"sig{k}"}})
                ev("content_block_stop", {"type": "content_block_stop", "index": 0})
                i0 = 1
            ev("content_block_start", {"type": "content_block_start", "index": i0, "content_block": {"type": "text", "text": ""}})
            for i, w in enumerate(text.split(" ")):
                ev("content_block_delta", {"type": "content_block_delta", "index": i0, "delta": {"type": "text_delta", "text": (" " if i else "") + w}})
                time.sleep(0.05)
            ev("content_block_stop", {"type": "content_block_stop", "index": i0})
            if call:
                ev("content_block_start", {"type": "content_block_start", "index": i0 + 1, "content_block": {"type": "tool_use", "id": f"toolu_{k}", "name": "screenshot", "input": {}}})
                ev("content_block_delta", {"type": "content_block_delta", "index": i0 + 1, "delta": {"type": "input_json_delta", "partial_json": "{}"}})
                ev("content_block_stop", {"type": "content_block_stop", "index": i0 + 1})
            ev("message_delta", {"type": "message_delta", "delta": {"stop_reason": "tool_use" if call else "end_turn", "stop_sequence": None}, "usage": {"output_tokens": 5}})
            ev("message_stop", {"type": "message_stop"})
            self.wfile.write(b"0\r\n\r\n")
            return
        log({"kind": "unknown", "path": self.path})
        self.reply(404, "text/plain", b"no")


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()
