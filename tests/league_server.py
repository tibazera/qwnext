"""A QWLeague of our own at 127.0.0.1, for tests: no account and nothing of the real site is used.
league_server.py PORT [STAGE]: signs in `tester` with `secret`, finds a match three seconds into the search and stays at STAGE
(search, ready, maps, play) if one is given. Prints what it was asked; a question without the session or its token is refused."""
import json, socket, sys, threading, time, urllib.parse, urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

port, stay = int(sys.argv[1]), sys.argv[2] if len(sys.argv) > 2 else ""
ME = {"username": "tester", "pref_continent": "sa", "ping_cap_ms": 60, "elo": 1536}
joined = 0
stage, changed, votes, challenge = "", 0, [], ""


def stun():  # answers the pings
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind(("127.0.0.1", port))
    while True:
        try:
            ask, who = s.recvfrom(600)
            s.sendto(b"\x01\x01\x00\x00" + ask[4:20], who)
        except OSError:
            pass


def match():
    global stage, changed
    if stage == "spawning" and time.time() - changed > 1:
        stage, changed = "active", time.time()
    pool = ["dm2", "dm4", "dm6", "aerowalk", "ztndm3", "bravado", "skull"]
    return {"id": 7, "status": stage, "mode": "2on2", "now": time.time(), "ready_deadline": changed + 30, "vote_deadline": changed + 20, "connect_deadline": changed + 300,
            "my_user_id": 1, "my_team": 1, "picks_per_player": 1, "bans_per_player": 1, "pool": pool,
            "vote_counts": {"dm4": {"picks": 2, "bans": 0}, "skull": {"picks": 0, "bans": 1}}, "my_votes": votes,
            "players": [{"user_id": i + 1, "username": n, "team": 1 + i // 2, "elo": 1500 - 40 * i, "ranked": i != 3, "ready": stage != "ready_check" or i == 2} for i, n in enumerate(["tester", "bra\u00e7o", "rival", "newcomer"])],
            "series_maps": [{"map_index": 0, "map": "dm4"}] if stage in ("spawning", "active") else [],
            "server_host": "127.0.0.1" if stage == "active" else None, "server_port": port + 1, "my_match_token": "tok-123" if stage == "active" else None}


class Site(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def answer(self, status, body, cookies=()):
        data = json.dumps(body).encode()
        self.send_response(status)
        for c in cookies:
            self.send_header("Set-Cookie", c + "; Path=/; HttpOnly")
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        self.ask("")

    def do_POST(self):
        self.ask(self.rfile.read(int(self.headers.get("Content-Length") or 0)).decode())

    def ask(self, body):
        global joined, stage, changed, challenge
        path, _, query = self.path.partition("?")
        new = ("qwl_session=sess.1", "qwl_csrf=csrf-1")
        shown = body if "secret" not in body and "verifier" not in body else "(hidden)"
        print(f"{time.time():.1f} {self.command} {self.path} {shown} [{self.headers.get('User-Agent')}]", flush=True)
        if path == "/api/login":
            good = json.loads(body) == {"identifier": "tester", "password": "secret"}
            return self.answer(200, ME, new) if good else self.answer(401, {"detail": "Wrong name or password"})
        if path == "/api/auth/google/login":  # the browser's part, done here at once: first somebody else's code, then ours
            q = dict(urllib.parse.parse_qsl(query))
            challenge = q["challenge"]
            for state, code in (("other", "evil"), (q["state"], "good")):
                try:
                    urllib.request.urlopen(f"http://127.0.0.1:{q['client']}/callback?state={state}&code={code}", timeout=5).read()
                except OSError as e:
                    print("door:", e, flush=True)
            return self.answer(200, {})
        if path == "/api/auth/client/exchange":
            import base64, hashlib
            b = json.loads(body)
            good = b["code"] == "good" and base64.urlsafe_b64encode(hashlib.sha256(b["verifier"].encode()).digest()).decode().rstrip("=") == challenge
            return self.answer(200, ME, new) if good else self.answer(401, {})
        if "qwl_session=sess.1" not in (self.headers.get("Cookie") or "") or self.headers.get("X-CSRF-Token") != "csrf-1":
            return self.answer(401, {"detail": "Not signed in"})
        if path == "/api/queue/join":
            joined, stage = time.time(), ""
        elif path == "/api/queue/leave":
            joined, stage = 0, ""
        elif path == "/api/queue/heartbeat":
            if joined and not stage and time.time() - joined > 3 and stay != "search":
                stage, changed = "ready_check", time.time()
            return self.answer(200, {"status": "matched" if stage else "waiting" if joined else "idle", "session_id": 7 if stage else None, "modes": ["1on1", "2on2"] if joined else [],
                                     "joined_at": joined or None, "now": time.time(), "quick_play": False})
        elif path == "/api/pings/targets":
            return self.answer(200, {"targets": [{"host": "127.0.0.1", "port": port, "region": "br"}], "proxies": []})
        elif path == "/api/session/7/ready" and stay != "ready":
            stage, changed = "banning", time.time()
        elif path == "/api/session/7/vote":
            votes.append(json.loads(body))
            if stay != "maps":
                stage, changed = "spawning", time.time()
        if path.startswith("/api/session/7"):
            return self.answer(200, match())
        self.answer(200, ME if path.startswith("/api/me") else {})


threading.Thread(target=stun, daemon=True).start()
ThreadingHTTPServer(("127.0.0.1", port), Site).serve_forever()
