#!/usr/bin/env python3
"""Test a running gateway: its rules, each API, and behaviour under load.

    tests/gateway_load.py --url https://host:25601 --key-file ~/.config/sarissio/api-key \
        --ca ~/.config/sarissio/tls/ca.pem

Run it from another address than the gateway's own loopback to include the per-address
limit. It sends real requests to the model, so run it when nobody else is using it.
"""

import argparse
import http.client
import json
import os
import socket
import ssl
import statistics
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from urllib.parse import urlparse

args = None
results = []


def check(name, ok, detail=""):
    results.append(ok)
    print(f"  {'ok  ' if ok else 'FAIL'}  {name}" + (f"  ({detail})" if detail else ""), flush=True)


def connect(timeout=300):
    url = urlparse(args.url)
    if url.scheme == "https":
        ctx = ssl.create_default_context(cafile=args.ca)
        return http.client.HTTPSConnection(url.hostname, url.port, timeout=timeout, context=ctx)
    return http.client.HTTPConnection(url.hostname, url.port, timeout=timeout)


def request(method, path, body=None, key=True, headers=None, timeout=300):
    """(status, headers, body), or (0, {}, error) when the connection fails."""
    h = dict(headers or {})
    if key is True:
        h["Authorization"] = "Bearer " + args.key
    elif key:
        h["Authorization"] = "Bearer " + key
    if isinstance(body, dict):
        body = json.dumps(body)
        h.setdefault("Content-Type", "application/json")
    conn = connect(timeout)
    try:
        conn.request(method, path, body=body, headers=h)
        r = conn.getresponse()
        return r.status, dict(r.getheaders()), r.read()
    except (OSError, http.client.HTTPException) as e:
        return 0, {}, str(e).encode()
    finally:
        conn.close()


def raw(data, wait=40):
    """Send bytes as they are; the first line that comes back, or '' when just closed."""
    url = urlparse(args.url)
    s = socket.create_connection((url.hostname, url.port), timeout=wait)
    try:
        if url.scheme == "https":
            s = ssl.create_default_context(cafile=args.ca).wrap_socket(s, server_hostname=url.hostname)
        s.sendall(data)
        got = b""
        while b"\r\n" not in got:
            more = s.recv(200)
            if not more:
                break
            got += more
        return got.split(b"\r\n")[0].decode(errors="replace")
    except TimeoutError:
        return "still open"
    except OSError:
        return ""
    finally:
        s.close()


def chat(text, tokens=64, stream=False, **more):
    body = {"model": "sarissio", "max_tokens": tokens, "stream": stream,
            "messages": [{"role": "user", "content": text}]}
    body.update(more)
    return body


def stream(body, path="/v1/chat/completions", leave_after=None, pause=0):
    """One streamed request: status, seconds to the first event, events, whether it ended."""
    conn = connect()
    start = time.time()
    first, events, ended = None, 0, False
    try:
        conn.request("POST", path, json.dumps(body),
                     {"Authorization": "Bearer " + args.key, "Content-Type": "application/json"})
        r = conn.getresponse()
        if r.status != 200:
            r.read()
            return r.status, None, 0, False
        for line in r:
            if not line.startswith(b"data:"):
                continue
            first = first if first is not None else time.time() - start
            events += 1
            if any(end in line for end in (b"[DONE]", b'"message_stop"', b'"response.completed"',
                                           b'"response.incomplete"')):
                ended = True
            if leave_after and events >= leave_after:
                return 200, first, events, False
            if pause:
                time.sleep(pause)
        return 200, first, events, ended
    except (OSError, http.client.HTTPException):
        return 0, first, events, False
    finally:
        conn.close()


def running():
    status, _, body = request("GET", "/metrics")
    if status != 200:
        return None
    return sum(float(l.split()[-1]) for l in body.decode().splitlines()
               if "num_requests_running" in l or l.startswith("sglang:num_running_reqs")
               if not l.startswith("#"))


def settles(seconds=60):
    end = time.time() + seconds
    while time.time() < end:
        if running() == 0:
            return True
        time.sleep(1)
    return False


def rules():
    print("Rules")
    for name, key in (("no key", False), ("wrong key", "sr-" + "0" * 48)):
        status = request("GET", "/v1/models", key=key)[0]
        check(f"{name} is refused", status == 401, status)
        status = request("POST", "/v1/chat/completions", chat("hi"), key=key)[0]
        check(f"{name} cannot ask the model", status == 401, status)
    check("health needs no key", request("GET", "/health", key=False)[0] == 200)
    status = request("POST", "/v1/chat/completions", chat("hi"), headers={"Origin": "https://evil.example"})[0]
    check("another web page is refused", status == 403, status)
    status = request("GET", "/v1/nothing")[0]
    check("an unknown path is 404", status == 404, status)
    status = request("GET", "/v1/chat/completions")[0]
    check("the wrong method is 405", status == 405, status)
    for name, body in (("broken JSON", "{not json"), ("empty body", ""), ("no messages", '{"model":"sarissio"}')):
        status = request("POST", "/v1/chat/completions", body, headers={"Content-Type": "application/json"})[0]
        check(f"{name} is a client error", 400 <= status < 500, status)

    auth = f"Authorization: Bearer {args.key}\r\n".encode()
    start = b"POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\n" + auth
    for name, data in (
        ("a chunked request", start + b"Transfer-Encoding: chunked\r\n\r\n0\r\n\r\n"),
        ("two lengths", start + b"Content-Length: 1\r\nContent-Length: 2\r\n\r\nxx"),
        ("a 100 MB body", start + b"Content-Length: 104857600\r\n\r\n"),
        ("a spaced header name", start + b"Content-Length : 2\r\n\r\n{}"),
        ("80 kB of headers", start + b"X-Pad: " + b"a" * 81920 + b"\r\n\r\n"),
        ("not HTTP", b"\x00\x01\x02 garbage\r\n\r\n"),
    ):
        line = raw(data)
        check(f"{name} is turned away", line == "" or line[9:10] == "4", line or "closed")
    began = time.time()
    line = raw(b"POST /v1/chat/completions HTTP/1.1\r\n", wait=45)
    check("a request that stops halfway is dropped", line != "still open", f"{time.time() - began:.0f} s")
    check("still answering afterwards", request("GET", "/v1/models")[0] == 200)


def apis():
    print("APIs")
    ask = [{"role": "user", "content": "Say ok."}]
    cases = (
        ("chat", "/v1/chat/completions", {"messages": ask, "max_tokens": 64}),
        ("completions", "/v1/completions", {"prompt": "1 2 3", "max_tokens": 16}),
        ("messages", "/v1/messages", {"messages": ask, "max_tokens": 64}),
        ("responses", "/v1/responses", {"input": "Say ok.", "max_output_tokens": 64}),
    )
    for name, path, body in cases:
        body["model"] = "sarissio"
        status, _, answer = request("POST", path, body)
        check(f"{name} answers", status == 200, status if status != 200 else "")
        status, first, events, ended = stream({**body, "stream": True}, path)
        check(f"{name} streams to the end", status == 200 and ended, f"status {status}, {events} events")
    tool = {"type": "function", "function": {"name": "read_file", "description": "Read a file",
            "parameters": {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]}}}
    status, _, answer = request("POST", "/v1/chat/completions",
                                chat("Read the file README.md with the tool.", 512, tools=[tool]))
    calls = status == 200 and json.loads(answer)["choices"][0]["message"].get("tool_calls")
    check("a tool call comes back", bool(calls), status)
    big = "The quick brown fox jumps over the lazy dog. " * 8000
    began = time.time()
    status = request("POST", "/v1/chat/completions", chat(big + "Say ok.", 16))[0]
    check("an 80k token prompt answers", status == 200, f"status {status}, {time.time() - began:.1f} s")


def load():
    print("Load")
    print("  agents   ok  turned away  failed   first p50/p95 s   requests/s")
    for n in args.levels:
        total = max(n * 2, 16)

        def one(i):
            return stream(chat(f"Request {i}: count from 1 to 40.", 96, stream=True))

        began = time.time()
        with ThreadPoolExecutor(n) as pool:
            done = list(pool.map(one, range(total)))
        took = time.time() - began
        ok = [d for d in done if d[0] == 200 and d[3]]
        busy = sum(d[0] == 503 for d in done)
        failed = total - len(ok) - busy
        firsts = sorted(d[1] for d in ok) or [0]
        print(f"  {n:6} {len(ok):4} {busy:12} {failed:7}   {statistics.median(firsts):6.2f} / "
              f"{firsts[int(0.95 * (len(firsts) - 1))]:6.2f}   {len(ok) / took:10.1f}", flush=True)
        check(f"{n} at once: nothing fails", failed == 0, failed or "")

    before = running()
    with ThreadPoolExecutor(64) as pool:
        list(pool.map(lambda i: stream(chat(f"{i}: write a long story.", 2000, stream=True), leave_after=3),
                      range(128)))
    check("128 clients leaving mid-answer free the engine", before is not None and settles(), f"running {running()}")

    # Far over the limit: each one must get an answer or a clear refusal, never a hang.
    with ThreadPoolExecutor(args.flood) as pool:
        codes = list(pool.map(lambda i: request("POST", "/v1/chat/completions", chat(f"{i}: say ok", 8))[0],
                              range(args.flood)))
    counts = {c: codes.count(c) for c in set(codes)}
    check(f"{args.flood} at once: only 200 or 503", set(counts) <= {200, 503}, counts)

    slow = threading.Thread(target=stream, args=(chat("Count to 200.", 600, stream=True),),
                            kwargs={"pause": 0.05})
    slow.start()
    time.sleep(1)
    began = time.time()
    status = request("POST", "/v1/chat/completions", chat("Say ok", 8))[0]
    check("a slow reader holds nobody else up", status == 200 and time.time() - began < 10,
          f"{time.time() - began:.1f} s")
    slow.join()
    check("still healthy at the end", request("GET", "/health", key=False)[0] == 200 and settles())


def answered(path, body, headers=None):
    """Status of a POST; anything but a connection cut or a 5xx is a handled request."""
    h = {"Content-Type": "application/json", **(headers or {})}
    return request("POST", path, body, headers=h, timeout=120)[0]


def odd():
    print("Odd requests")
    paths = ("/v1/chat/completions", "/v1/messages", "/v1/responses", "/v1/completions")
    deep = 200_000
    shapes = {
        "deeply nested JSON": '{"model":"sarissio","messages":' + "[" * deep + "]" * deep + "}",
        "messages as a string": '{"model":"sarissio","messages":"hi","input":5,"prompt":{},"max_tokens":8}',
        "content as a number": '{"model":"sarissio","max_tokens":8,"messages":[{"role":"user","content":7}],"input":[7]}',
        "nulls everywhere": '{"model":null,"messages":[null],"input":[null],"tools":[null],"max_tokens":null}',
        "negative max_tokens": '{"model":"sarissio","max_tokens":-1,"max_output_tokens":-1,"messages":[{"role":"user","content":"hi"}],"input":"hi","prompt":"hi"}',
        "bytes that are not text": b'{"model":"sarissio","messages":[{"role":"user","content":"\xff\xfe"}],"max_tokens":8}',
        "half a surrogate pair": '{"model":"sarissio","max_tokens":8,"messages":[{"role":"user","content":"\\ud800"}],"input":"\\ud800","prompt":"\\ud800"}',
        "a huge number": '{"model":"sarissio","max_tokens":1e999,"messages":[{"role":"user","content":"hi"}]}',
        "cut off JSON": '{"model":"sarissio","messages":[{"role":"user","content":"hi',
        "an array, not an object": "[1,2,3]",
    }
    for name, body in shapes.items():
        codes = [answered(p, body) for p in paths]
        check(f"{name}: no cut or 5xx", all(200 <= c < 500 for c in codes), codes)

    many = [{"role": "user" if i % 2 == 0 else "assistant", "content": "ok"} for i in range(4001)]
    code = answered("/v1/chat/completions", {"model": "sarissio", "messages": many, "max_tokens": 8})
    check("4001 messages", code == 200, code)
    code = answered("/v1/chat/completions", chat("word " * 1_500_000, 8))
    check("a prompt far past the context is refused cleanly", 400 <= code < 500, code)

    text = "Copy this line and write nothing else: héllo 世界 مرحبا 🚀"
    body = chat(text, 200, chat_template_kwargs={"enable_thinking": False}, temperature=0)
    status, _, answer = request("POST", "/v1/chat/completions", body)
    said = status == 200 and json.loads(answer)["choices"][0]["message"]["content"] or ""
    check("non-Latin text comes back whole", "世界" in said and "مرحبا" in said, said[:60])

    for name, path in (("dot segments", "/v1/../metrics"), ("a double slash", "//v1/models"),
                       ("an escaped slash", "/v1%2Fmodels")):
        code = request("GET", path)[0]
        check(f"{name} is not a way round", code in (400, 404), code)

    # One request with a second hidden behind its body: only the first may be answered.
    url = urlparse(args.url)
    s = socket.create_connection((url.hostname, url.port), timeout=20)
    if url.scheme == "https":
        s = ssl.create_default_context(cafile=args.ca).wrap_socket(s, server_hostname=url.hostname)
    auth = f"Authorization: Bearer {args.key}\r\n"
    one = f"GET /v1/models HTTP/1.1\r\nHost: x\r\n{auth}\r\n"
    s.sendall((one + one).encode())
    got = b""
    try:
        while more := s.recv(65536):
            got += more
    except OSError:
        pass
    s.close()
    check("a second request sent behind the first is ignored", got.count(b"HTTP/1.1 ") == 1,
          got.count(b"HTTP/1.1 "))

    # curl waits a second for "100 Continue" before a large body.
    began = time.time()
    s = socket.create_connection((url.hostname, url.port), timeout=10)
    if url.scheme == "https":
        s = ssl.create_default_context(cafile=args.ca).wrap_socket(s, server_hostname=url.hostname)
    s.settimeout(3)
    s.sendall(f"POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\n{auth}"
              "Expect: 100-continue\r\nContent-Length: 2000000\r\n\r\n".encode())
    try:
        line = s.recv(100)
    except OSError:
        line = b""
    s.close()
    check("Expect: 100-continue is answered", b" 100 " in line, f"{time.time() - began:.1f} s")


def pressure():
    print("Pressure")
    url = urlparse(args.url)
    idle = []
    for _ in range(600):
        try:
            idle.append(socket.create_connection((url.hostname, url.port), timeout=5))
        except OSError:
            break
    began = time.time()
    code = request("GET", "/v1/models", timeout=60)[0]
    check(f"answers while {len(idle)} connections sit silent", code == 200 and time.time() - began < 10,
          f"{code} after {time.time() - began:.1f} s")
    for s in idle:
        s.close()
    time.sleep(2)

    big = chat("x " * 4_000_000, 8)  # 8 MB each
    with ThreadPoolExecutor(32) as pool:
        codes = list(pool.map(lambda _: answered("/v1/chat/completions", big), range(32)))
    check("32 bodies of 8 MB at once are refused cleanly", all(400 <= c < 500 or c == 503 for c in codes),
          {c: codes.count(c) for c in set(codes)})

    long = "The quick brown fox jumps over the lazy dog. " * 6000
    with ThreadPoolExecutor(32) as pool:
        codes = list(pool.map(lambda i: answered("/v1/chat/completions", chat(f"{i} {long} Say ok.", 8)), range(32)))
    check("32 prompts of 60k tokens at once", codes.count(200) == 32, {c: codes.count(c) for c in set(codes)})

    end = time.time() + 45
    def churn(i):
        bad = 0
        while time.time() < end:
            if i % 2:
                stream(chat("write a story", 300, stream=True), leave_after=1 + i % 5)
            else:
                bad += stream(chat(f"{i}: count to 20", 48, stream=True))[0] != 200
        return bad
    with ThreadPoolExecutor(48) as pool:
        bad = sum(pool.map(churn, range(48)))
    check("45 s of clients arriving and leaving: no failures", bad == 0, bad or "")
    check("the engine is free afterwards", settles(), f"running {running()}")


def main():
    global args
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--url", default="http://127.0.0.1:25601")
    p.add_argument("--key-file", required=True)
    p.add_argument("--ca", help="certificate authority of a self-signed server")
    p.add_argument("--levels", type=int, nargs="+", default=[1, 8, 32, 64, 96])
    p.add_argument("--flood", type=int, default=600)
    p.add_argument("--only", choices=["rules", "apis", "load", "odd", "pressure"])
    args = p.parse_args()
    with open(os.path.expanduser(args.key_file)) as f:
        args.key = f.read().strip()
    args.ca = args.ca and os.path.expanduser(args.ca)
    for name, part in (("rules", rules), ("apis", apis), ("load", load), ("odd", odd), ("pressure", pressure)):
        if args.only in (None, name):
            part()
    print(f"\n{sum(results)} passed, {len(results) - sum(results)} failed")
    sys.exit(0 if all(results) else 1)


if __name__ == "__main__":
    main()
