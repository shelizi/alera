"""Isolated binary + real Chromium RWD/PWA and Relay acceptance.

Usage: python tool/testing/private_web_admin_smoke.py <alera-cloud executable>
Requires Python playwright (Chromium installed) and websocket-client.
All credentials, databases, processes and ports belong to a disposable fixture.
"""
import argparse
import base64
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import subprocess
import tempfile
import time
import urllib.request

import websocket
from playwright.sync_api import expect, sync_playwright


def passed(label):
    print("PASS:", label, flush=True)


def require(condition, label):
    if not condition:
        raise RuntimeError(label)


def poll(check, label, seconds=20):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if check():
            return
        time.sleep(0.2)
    raise RuntimeError(label)


def port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def b64(data):
    return base64.urlsafe_b64encode(data).decode("ascii").rstrip("=")


def request(origin, path, body=None, access=None):
    headers = {"Content-Type": "application/json"}
    if access:
        headers["Authorization"] = "Bearer " + access
    req = urllib.request.Request(
        origin + path, data=None if body is None else json.dumps(body).encode(),
        headers=headers,
    )
    with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(req, timeout=5) as response:
        return json.load(response)


class Fixture:
    def __init__(self, binary, root):
        self.binary = binary
        self.root = root
        self.env = {k: v for k, v in os.environ.items() if not k.startswith(("ALERA_", "DATABASE_"))}
        self.relay = "http://127.0.0.1:" + str(port())
        self.admin = "http://127.0.0.1:" + str(port())
        require(self.relay != self.admin, "ports must differ")
        self.db = root / "relay.sqlite"
        self.state = root / "state"
        self.diagnostics = root / "diagnostics"
        self.backups = root / "backups"
        for directory in (self.state, self.diagnostics, self.backups):
            directory.mkdir(mode=0o700)
        self.key = secrets.token_hex(32)
        for name, contents in (("operator-key", self.key), ("signing-seed", b64(secrets.token_bytes(32)))):
            path = root / name
            fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(fd, "w") as out:
                out.write(contents)
        self.owner_email = "owner@example.test"
        self.owner_password = secrets.token_urlsafe(24)
        self.env.update({
            "ALERA_DEPLOYMENT_MODE": "private", "DATABASE_DRIVER": "sqlite",
            "ALERA_SQLITE_PATH": str(self.db),
            "ALERA_PUBLIC_BASE_URL": self.relay, "ALERA_BIND": self.relay.removeprefix("http://"),
            "ALERA_PRIVATE_PROXY_SOURCE": "direct", "ALERA_SIGNING_KEY_ID": "web-admin-fixture",
            "ALERA_SIGNING_SEED_B64URL_FILE": str(root / "signing-seed"),
            "ALERA_WEB_ADMIN_BIND": self.admin.removeprefix("http://"), "ALERA_WEB_ADMIN_ORIGIN": self.admin,
            "ALERA_WEB_ADMIN_KEY_FILE": str(root / "operator-key"),
            "ALERA_WEB_ADMIN_STATE_DIR": str(self.state),
            "ALERA_PRIVATE_DIAGNOSTICS_DIR": str(self.diagnostics),
            "ALERA_PRIVATE_HISTORY_SAMPLES": "4",
            "ALERA_SQLITE_BACKUP_DIR": str(self.backups),
            "ALERA_PRIVATE_TCP_LIMIT": "128", "ALERA_PRIVATE_SOCKET_LIMIT": "64",
        })
        self.children = {}

    def cli(self, *args, stdin=None, env=None):
        result = subprocess.run([str(self.binary), "private", *args], env=self.env if env is None else env, input=stdin,
                                text=True, encoding="utf-8", capture_output=True, timeout=30)
        require(result.returncode == 0, "private CLI failed: " + args[0])
        return result.stdout

    def init(self):
        self.cli("init")
        owner = json.loads(self.cli("local-account-add", self.owner_email, stdin=self.owner_password + "\n"))
        self.account = owner["accountId"]

    def start(self, name):
        with (self.root / (name + ".log")).open("ab") as log:
            child = subprocess.Popen([str(self.binary), "private", "serve" if name == "relay" else "web-admin"],
                                     env=self.env, stdin=subprocess.DEVNULL, stdout=log, stderr=log)
        self.children[name] = child
        origin, path = (self.relay, "/health") if name == "relay" else (self.admin, "/")
        def ready():
            require(child.poll() is None, name + " exited before ready")
            try:
                with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(origin + path, timeout=1) as response:
                    return response.status == 200
            except (OSError, urllib.error.URLError):
                return False
        poll(ready, name + " startup timeout")

    def stop(self, name):
        child = self.children.pop(name, None)
        if child and child.poll() is None:
            child.terminate()
            try:
                child.wait(timeout=10)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait(timeout=10)

    def close(self):
        for name in list(self.children):
            self.stop(name)

    def runtime_login(self):
        return request(self.relay, "/v1/auth/local/login", {
            "login": self.owner_email, "password": self.owner_password,
            "clientId": "browser-fixture-runtime", "clientKind": "runtime", "deviceName": "Fixture runtime",
        })

    def connect_runtime(self):
        session = self.runtime_login()
        access = session["accessToken"]
        request(self.relay, "/v1/relay/identity", {"publicKey": b64(bytes([2]) * 32), "keyVersion": 1}, access)
        self.cli("device-policy", self.account, "runtime", "browser-fixture-runtime", "relay")
        grant = request(self.relay, "/v1/relay/grants", {"runtimeId": "browser-fixture-runtime"}, access)
        return websocket.create_connection(grant["relayUrl"], header={"Authorization": "Bearer " + grant["grant"]},
                                           timeout=5, http_no_proxy=["127.0.0.1"])


def login(page, fixture):
    page.goto(fixture.admin)
    page.locator("#login-panel").wait_for(state="visible")
    page.locator("#operator-key").fill(fixture.key)
    page.locator("#login-form button").click()
    page.locator("#app").wait_for(state="visible")
    page.locator("#content .panel").first.wait_for()


def api(page, path, data=None):
    result = page.evaluate("""async ({path,data})=>{
      const options={credentials:'same-origin',cache:'no-store',headers:{'X-Alera-Admin':'1'}};
      if(data!==null){options.method='POST';options.headers['Content-Type']='application/json';options.body=JSON.stringify(data);}
      const res=await fetch('/api/'+path,options);
      return {status:res.status,data:res.ok?await res.json():null};
    }""", {"path": path, "data": data})
    require(result["status"] == 200, "Web Admin API failed: " + path)
    return result["data"]


def navigate(page, name):
    page.locator('nav button[data-page="' + name + '"]').click()
    page.locator("#content .panel").first.wait_for()
    require(page.locator("#notice").get_attribute("data-error") != "true", name + " view failed")


def check_layout(page):
    dimensions = page.evaluate("({width:document.documentElement.clientWidth,scroll:document.documentElement.scrollWidth})")
    require(dimensions["scroll"] <= dimensions["width"] + 1, "horizontal overflow")


def smoke(fixture):
    fixture.env["ALERA_PRIVATE_MAINTENANCE_FENCE"] = "1"
    fixture.cli("maintenance-init")
    fixture.init()
    require(json.loads(fixture.cli("maintenance-status"))["offlineAvailable"],"maintenance lock not available before services start")
    fixture.start("relay")
    fixture.start("admin")
    require(not json.loads(fixture.cli("maintenance-status"))["offlineAvailable"],"maintenance lock missing while services run")
    passed("isolated SQLite Relay + Web Admin binary startup")
    with sync_playwright() as pw:
        browser = pw.chromium.launch(headless=True)
        context = browser.new_context(viewport={"width": 1280, "height": 800}, color_scheme="light")
        page = context.new_page()
        page.set_default_timeout(15000)
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        login(page, fixture)
        require(page.evaluate("window.isSecureContext"), "loopback PWA secure context unavailable")
        poll(lambda: page.evaluate("() => navigator.serviceWorker.controller !== null"), "service worker control timeout")
        manifest = page.evaluate("fetch('/manifest.webmanifest').then(r=>r.json())")
        require(manifest["display"] == "standalone", "manifest display incorrect")
        require({i["sizes"] for i in manifest["icons"]} >= {"192x192", "512x512"}, "PWA icons missing")
        require(page.evaluate("caches.keys().then(x=>x.length)") == 0, "unexpected offline caches")
        passed("real Chromium Service Worker, standalone manifest and no CacheStorage")
        sections = ["overview", "accounts", "history", "backups", "database", "settings", "security"]
        for width in (1280, 768, 390, 360):
            page.set_viewport_size({"width": width, "height": 800})
            for section in sections:
                navigate(page, section)
                check_layout(page)
            passed(f"all {len(sections)} pages at {width}px without horizontal overflow")
        page.set_viewport_size({"width": 390, "height": 844})
        # Perform real mobile-width UI mutations rather than only calling API.
        navigate(page, "accounts")
        create = page.locator("#content .panel").filter(has=page.get_by_role("heading", name="新增本機帳號", exact=True))
        new_email = "mobile-created@example.test"
        new_password = secrets.token_urlsafe(24)
        create.get_by_label("登入 Email", exact=True).fill(new_email)
        create.get_by_label("初始密碼（至少 12 字元）", exact=True).fill(new_password)
        create.get_by_label("確認密碼", exact=True).fill(new_password)
        create.get_by_role("button", name="建立帳號", exact=True).click()
        expect(page.locator("#notice")).to_contain_text("帳號已建立", timeout=15000)
        require(any(row["email"] == new_email for row in api(page, "accounts")), "mobile UI account missing")
        passed("mobile-width account creation through UI")
        navigate(page, "settings")
        page.get_by_label("Relay WebSocket 上限", exact=True).fill("80")
        page.get_by_label("Access Token 有效期限（秒）", exact=True).fill("300")
        page.get_by_label("確認文字：SAVE", exact=True).fill("SAVE")
        page.get_by_role("button", name="儲存設定", exact=True).click()
        expect(page.locator("#notice")).to_contain_text("設定已保存", timeout=15000)
        report = api(page, "settings")
        require(report["pendingRestart"] and report["values"]["ALERA_PRIVATE_SOCKET_LIMIT"] == 80, "settings not staged")
        passed("mobile-width settings saved with restart pending")
        navigate(page, "backups")
        page.get_by_label("確認文字：BACKUP", exact=True).fill("BACKUP")
        page.get_by_role("button", name="立即備份", exact=True).click()
        expect(page.locator("#notice")).to_contain_text("已建立驗證通過", timeout=15000)
        manual = api(page, "backups")["manual"]
        require(len(manual) == 1, "manual snapshot missing")
        verified = api(page, "backups/action", {"action":"verify","id":manual[0]["id"],"confirmation":"VERIFY"})
        require("report" in verified, "verification report missing")
        restore = api(page, "backups/action", {"action":"restore","id":manual[0]["id"],"confirmation":"RESTORE NEW"})
        require(restore["activeDatabaseUnchanged"] is True, "restore modified live database")
        passed("mobile-width backup plus actual verify/restore candidate")
        navigate(page,"database")
        page.get_by_role("heading",name="離線維護任務",exact=True).wait_for()
        page.get_by_label("確認文字：QUEUE OFFLINE",exact=True).fill("QUEUE OFFLINE")
        page.get_by_role("button",name="提出離線還原任務",exact=True).click()
        expect(page.locator("#notice")).to_contain_text("已建立等待離線還原的任務")
        first=api(page,"maintenance")["job"]
        require(first["stage"]=="queued","job was not persisted")
        page.get_by_label("確認文字：CANCEL",exact=True).fill("CANCEL")
        page.get_by_role("button",name="取消等待中的任務",exact=True).click()
        expect(page.locator("#notice")).to_contain_text("已取消維護任務")
        require(api(page,"maintenance")["job"]["stage"]=="cancelled","cancel not persisted")
        job=api(page,"maintenance",{"request":{"kind":"restore","backupId":manual[0]["id"]},"expectedJobId":first["id"],"confirmation":"QUEUE OFFLINE"})
        require(job["stage"]=="queued" and job["id"]!=first["id"],"new queued job missing")
        def blocked_job():
            result=subprocess.run([str(fixture.binary),"private","maintenance-run",job["id"],"confirm-offline-backed-up"],env=fixture.env,capture_output=True,timeout=20)
            require(result.returncode!=0 and b"offline maintenance blocked" in result.stderr,"queued job executed while a service was running")
            require(json.loads(fixture.cli("maintenance-job-status"))["job"]["stage"]=="queued","blocked execution changed job state")
        blocked_job()
        passed("mobile UI maintenance enqueue/cancel and durable live execution guard")
        snapshot = fixture.state / "manual-backups" / ("backup-" + manual[0]["id"].split(":",1)[1] + ".sqlite")
        offline_target = fixture.root / "offline-restored.sqlite"
        restore_env = dict(fixture.env, ALERA_SQLITE_PATH=str(offline_target))
        def blocked_restore():
            result=subprocess.run([str(fixture.binary),"private","restore-sqlite",str(snapshot),"confirm-offline"],
                                  env=restore_env,capture_output=True,timeout=20)
            require(result.returncode!=0 and b"offline maintenance blocked" in result.stderr and not offline_target.exists(),
                    "live restore did not fail closed before creating the destination")
        blocked_restore()
        passed("actual offline restore blocked by live shared maintenance locks")
        # Restart both fixture processes and check the real Relay startup values.
        fixture.stop("admin")
        blocked_restore()
        blocked_job()
        require(not json.loads(fixture.cli("maintenance-status"))["offlineAvailable"],"Relay alone did not keep the fence")
        fixture.stop("relay")
        require(json.loads(fixture.cli("maintenance-status"))["offlineAvailable"],"maintenance fence did not release")
        fixture.cli("restore-sqlite",str(snapshot),"confirm-offline",env=restore_env)
        require(offline_target.is_file(),"offline restore did not create verified target")
        passed("offline restore allowed only after both services stop")
        completed=json.loads(fixture.cli("maintenance-run",job["id"],"confirm-offline-backed-up"))
        require(completed["stage"]=="prepared" and completed["sourceBackupCreated"] and completed["report"]["activeDatabaseUnchanged"],"offline maintenance did not prepare verified restore")
        output=fixture.state/"maintenance-output"
        require((output/f"source-{job['id']}.sqlite").is_file() and (output/f"restore-{job['id']}.sqlite").is_file(),"maintenance output missing")
        retry=subprocess.run([str(fixture.binary),"private","maintenance-run",job["id"],"confirm-offline-backed-up"],env=fixture.env,capture_output=True,timeout=20)
        require(retry.returncode!=0,"prepared job replay was allowed")
        passed("offline job created source backup and verified restore candidate, replay refused")
        fixture.start("relay")
        fixture.start("admin")
        login(page, fixture)
        persisted=api(page,"maintenance")["job"]
        require(persisted["id"]==job["id"] and persisted["stage"]=="prepared","job state lost on restart")
        navigate(page,"database")
        expect(page.get_by_text("資料已備妥，尚未切換",exact=True)).to_be_visible()
        passed("maintenance report persisted across service restart")
        report = api(page, "settings")
        require(not report["pendingRestart"] and report["activeValues"]["ALERA_PRIVATE_SOCKET_LIMIT"] == 80,
                "staged configuration not loaded after restart")
        poll(lambda: api(page, "status")["liveRelay"].get("socketLimit") == 80, "Relay did not load socket capacity")
        session = fixture.runtime_login()
        require(session["expiresIn"] == 300, "actual access token lifetime did not change")
        passed("actual service restart applied socket limit and token lifetime")
        # Use an actual authenticated Relay WebSocket and check protected presence.
        sock = fixture.connect_runtime()
        try:
            def device():
                return next(row for row in api(page, f"accounts/{fixture.account}/devices")
                            if row["id"] == "browser-fixture-runtime")
            poll(lambda: device().get("online") is True, "online device presence not published")
            require(api(page, "status")["liveWebSocketCount"] >= 1, "socket count did not rise")
            passed("actual authenticated Relay socket shown online")
        finally:
            sock.close()
        poll(lambda: device().get("online") is False, "offline device presence not published")
        passed("closed Relay socket shown offline")
        events = api(page, "audit")
        require(events["persistent"] and any(e["action"] == "settings_save" and e["status"] == 200
                                             for e in events["entries"]), "audit lost across restart")
        passed("persistent audit survived actual Web Admin restart")
        navigate(page, "security")
        context.set_offline(True)
        page.locator("#login-panel").wait_for(state="visible")
        require(page.locator("#content").count() and page.locator("#content").inner_text() == "",
                "offline retained sensitive management content")
        page.reload(wait_until="domcontentloaded")
        require("目前離線" in page.locator("body").inner_text(), "offline fallback missing")
        require(page.evaluate("caches.keys().then(x=>x.length)") == 0, "offline caches populated")
        passed("PWA offline fallback and management data cleared")
        context.set_offline(False)
        page.goto(fixture.admin)
        page.locator("#app").wait_for(state="visible")
        page.locator("#logout").click()
        page.locator("#login-panel").wait_for(state="visible")
        require(not errors, "browser page script error")
        passed("reconnect, logout, no uncaught browser errors")
        # A malformed fixture backup is deliberately selected to exercise an
        # actual failed offline restoration, not a synthetic successful report.
        login(page,fixture)
        bad_id=secrets.token_hex(16)
        import uuid
        bad_id=str(uuid.UUID(bad_id))
        bad=fixture.state/"manual-backups"/f"backup-{bad_id}.sqlite"
        fd=os.open(bad,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
        with os.fdopen(fd,"wb") as out: out.write(b"invalid disposable SQLite fixture")
        failed=api(page,"maintenance",{"request":{"kind":"restore","backupId":"manual:"+bad_id},"expectedJobId":job["id"],"confirmation":"QUEUE OFFLINE"})
        context.close()
        browser.close()
    fixture.stop("admin")
    fixture.stop("relay")
    for _ in range(2):
        result=subprocess.run([str(fixture.binary),"private","maintenance-run",failed["id"],"confirm-offline-backed-up"],env=fixture.env,capture_output=True,timeout=30)
        require(result.returncode!=0,"invalid or interrupted job unexpectedly completed")
        status=json.loads(fixture.cli("maintenance-job-status"))["job"]
        require(status["stage"]=="needsReview" and status["needsReview"],"failed job not retained for review")
    require(not (fixture.state/"maintenance-output"/f"restore-{failed['id']}.sqlite").exists(),"failed restore left published candidate")
    reviewed=json.loads(fixture.cli("maintenance-review",failed["id"],"confirm-reviewed"))
    require(reviewed["stage"]=="reviewed","manual review not persisted")
    passed("invalid backup failure retained, retry blocked, explicit offline review required")


def smoke_postgres(fixture):
    """Use a dedicated empty database supplied by the isolated cluster runner."""
    fixture.init()
    fixture.start("relay")
    fixture.start("admin")
    target=fixture.env["ALERA_WEB_ADMIN_TARGET_SQLITE_PATH"]
    sqlite_env=dict(fixture.env,DATABASE_DRIVER="sqlite",ALERA_SQLITE_PATH=target,
                    ALERA_MIGRATION_SOURCE_POSTGRES_URL_FILE=fixture.env["DATABASE_URL_FILE"])
    sqlite_env.pop("DATABASE_URL_FILE",None)
    for env,args in [(fixture.env,["migrate-from-sqlite",target,"dry-run"]),
                     (sqlite_env,["migrate-from-postgres","dry-run"])]:
        result=subprocess.run([str(fixture.binary),"private",*args],env=env,capture_output=True,timeout=20)
        require(result.returncode!=0 and b"offline maintenance blocked" in result.stderr,
                "live cross-driver migration was not blocked by fence")
    passed("both migration directions blocked by live shared maintenance locks")
    with sync_playwright() as pw:
        browser = pw.chromium.launch(headless=True)
        context = browser.new_context(viewport={"width": 390, "height": 844})
        page = context.new_page()
        page.set_default_timeout(15000)
        login(page, fixture)
        require(api(page, "status")["storage"] == "postgres", "PostgreSQL storage not selected")
        require(api(page, "database")["currentDriver"] == "postgres", "wrong current driver")
        report = api(page, "database/preflight", {"targetDriver": "sqlite"})
        require(report["preflightPassed"] and report["sourceInventory"]["rows"]["accounts"] == 1,
                "PostgreSQL to SQLite preflight failed")
        passed("PostgreSQL Web Admin and read-only SQLite destination preflight")
        row = api(page, "accounts")[0]
        require(row["localLogin"], "PostgreSQL local credential missing")
        password = secrets.token_urlsafe(24)
        result = api(page, f"accounts/{row['id']}/password", {"password":password,"confirmation":"RESET"})
        require(result["requiresSignIn"], "PostgreSQL password reset failed")
        fixture.owner_password = password
        sock = fixture.connect_runtime()
        try:
            def device():
                return next(row for row in api(page, f"accounts/{fixture.account}/devices")
                            if row["id"] == "browser-fixture-runtime")
            poll(lambda: device().get("online") is True, "PostgreSQL socket presence not published")
            passed("PostgreSQL password reset, real runtime login and live socket presence")
            api(page, f"accounts/{fixture.account}/device-revoke", {"kind":"runtime","deviceId":"browser-fixture-runtime","confirmation":"REVOKE DEVICE"})
            poll(lambda: device().get("online") is False, "revoked PostgreSQL socket still online")
            require(device()["revokedAt"] is not None, "PostgreSQL device revoke not persisted")
            passed("PostgreSQL live device revocation")
        finally:
            sock.close()
        require(not api(page, "backups")["manualEnabled"], "SQLite backup exposed for PostgreSQL")
        api(page, f"accounts/{fixture.account}/revoke", {"confirmation":"REVOKE ACCOUNT"})
        require(api(page, "accounts")[0]["revokedAt"] is not None, "PostgreSQL account revoke missing")
        passed("PostgreSQL account revocation and backup capability guard")
        navigate(page,"database")
        page.get_by_label("確認文字：QUEUE OFFLINE",exact=True).fill("QUEUE OFFLINE")
        page.get_by_role("button",name="提出離線遷移任務",exact=True).click()
        expect(page.locator("#notice")).to_contain_text("已建立等待離線執行的任務")
        job=api(page,"maintenance")["job"]
        require(job["stage"]=="queued" and job["targetDriver"]=="sqlite","migration job missing")
        context.close()
        browser.close()
    fixture.stop("admin")
    fixture.stop("relay")
    result=json.loads(fixture.cli("maintenance-run",job["id"],"confirm-offline-backed-up"))
    require(result["stage"]=="prepared" and result["report"]["dryRun"]["dryRun"] and not result["report"]["migration"]["dryRun"],"queued migration did not complete")
    require(result["report"]["migration"]["rows"]["accounts"]==1,"queued migration account count mismatch")
    require(json.loads(fixture.cli("maintenance-job-status"))["job"]["id"]==job["id"],"migration job report missing")
    passed("PostgreSQL to SQLite queued migration dry-run, commit and persisted report")


def postgres_container(fixture, engine):
    """Start only a disposable, loopback-bound PostgreSQL 17 container."""
    fixture.env["ALERA_PRIVATE_MAINTENANCE_FENCE"]="1"
    fixture.cli("maintenance-init")
    name = "alera-admin-pg-qa-" + secrets.token_hex(6)
    pg_port = port()
    credential = secrets.token_hex(32)
    env_file = fixture.root / "postgres-env"
    fd = os.open(env_file, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "w") as out:
        out.write("POSTGRES_PASSWORD=" + credential + "\nPOSTGRES_DB=alera_admin_qa\n")

    def command(*args, timeout=45, checked=True):
        result = subprocess.run([engine, *args], capture_output=True, timeout=timeout)
        if checked and result.returncode != 0:
            detail = result.stderr.decode("utf-8", errors="replace").replace(credential, "[fixture credential redacted]")[-1000:]
            raise RuntimeError("container command failed: " + args[0] + ": " + detail)
        return result.returncode == 0

    try:
        command("run", "--rm", "--detach", "--pull", "never", "--name", name,
                "--publish", f"127.0.0.1:{pg_port}:5432", "--memory", "512m",
                "--env-file", str(env_file), "postgres:17-alpine", timeout=90)
        def available():
            try:
                with socket.create_connection(("127.0.0.1", pg_port), timeout=1):
                    return command("exec", name, "pg_isready", "-h", "127.0.0.1", "-U", "postgres", "-d", "alera_admin_qa", checked=False, timeout=10)
            except OSError:
                return False
        poll(available, "disposable PostgreSQL readiness timeout", seconds=60)
        command("exec", name, "psql", "-U", "postgres", "-d", "postgres", "-v", "ON_ERROR_STOP=1", "-c", "CREATE DATABASE alera_admin_migrate_qa")
        passed("isolated PostgreSQL 17 container ready")
        def url_file(database):
            path = fixture.root / (database + "-url")
            fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(fd, "w") as out:
                out.write(f"postgresql://postgres:{credential}@127.0.0.1:{pg_port}/{database}")
            return path
        primary = url_file("alera_admin_qa")
        migration_target = url_file("alera_admin_migrate_qa")
        sqlite = fixture.root / "empty-target.sqlite"
        sqlite_env = dict(fixture.env)
        sqlite_env["ALERA_SQLITE_PATH"] = str(sqlite)
        fixture.cli("init", env=sqlite_env)
        fixture.env.pop("ALERA_SQLITE_PATH", None)
        fixture.env.pop("ALERA_SQLITE_BACKUP_DIR", None)
        fixture.env.update({"DATABASE_DRIVER":"postgres", "DATABASE_URL_FILE":str(primary),
                            "ALERA_WEB_ADMIN_TARGET_SQLITE_PATH":str(sqlite)})
        smoke_postgres(fixture)
        fixture.close()
        # Actual cross-driver migration uses separate source/target databases.
        source = fixture.root / "migration-source.sqlite"
        restored = fixture.root / "migration-restored.sqlite"
        src_env = dict(sqlite_env, ALERA_SQLITE_PATH=str(source))
        dst_env = dict(sqlite_env, ALERA_SQLITE_PATH=str(restored), ALERA_MIGRATION_SOURCE_POSTGRES_URL_FILE=str(migration_target))
        pg_env = dict(fixture.env, DATABASE_URL_FILE=str(migration_target))
        fixture.cli("init", env=src_env)
        fixture.cli("account-add", "migration@example.test", "google", "migration-fixture", env=src_env)
        original = json.loads(fixture.cli("accounts", env=src_env))
        fixture.cli("init", env=pg_env)
        preview = json.loads(fixture.cli("migrate-from-sqlite", str(source), "dry-run", env=pg_env))
        require(preview["dryRun"] and preview["rows"]["accounts"] == 1, "SQLite to PostgreSQL dry-run failed")
        require(json.loads(fixture.cli("accounts", env=pg_env)) == [], "dry-run modified PostgreSQL target")
        # Queue the reverse direction from an actual SQLite Web Admin. The
        # previous job is terminal and its ID is explicitly acknowledged.
        fixture.env = dict(src_env, ALERA_WEB_ADMIN_TARGET_POSTGRES_URL_FILE=str(migration_target))
        fixture.start("admin")
        with sync_playwright() as pw:
            browser=pw.chromium.launch(headless=True)
            context=browser.new_context(viewport={"width":390,"height":844})
            page=context.new_page()
            page.set_default_timeout(15000)
            login(page,fixture)
            old=api(page,"maintenance")["job"]
            require(old["stage"]=="prepared","previous queued migration missing")
            job=api(page,"maintenance",{"request":{"kind":"migrate"},"expectedJobId":old["id"],"confirmation":"QUEUE OFFLINE"})
            require(job["stage"]=="queued" and job["targetDriver"]=="postgres","reverse job missing")
            context.close()
            browser.close()
        fixture.stop("admin")
        result=json.loads(fixture.cli("maintenance-run",job["id"],"confirm-offline-backed-up"))
        require(result["stage"]=="prepared" and result["sourceBackupCreated"] and result["report"]["dryRun"]["dryRun"],"reverse queued migration failed")
        passed("SQLite to PostgreSQL queued migration with source snapshot, dry-run and commit")
        require(json.loads(fixture.cli("accounts", env=pg_env)) == original, "SQLite to PostgreSQL data mismatch")
        fixture.cli("init", env=dst_env)
        preview = json.loads(fixture.cli("migrate-from-postgres", "dry-run", env=dst_env))
        require(preview["dryRun"] and preview["rows"]["accounts"] == 1, "PostgreSQL to SQLite dry-run failed")
        require(json.loads(fixture.cli("accounts", env=dst_env)) == [], "dry-run modified SQLite target")
        fixture.cli("migrate-from-postgres", "confirm-offline", env=dst_env)
        require(json.loads(fixture.cli("accounts", env=dst_env)) == original, "round-trip data mismatch")
        passed("actual SQLite -> PostgreSQL -> SQLite migration with both dry-runs")
    finally:
        fixture.close()
        command("stop", name, checked=False, timeout=45)
        command("rm", name, checked=False, timeout=45)
        require(not command("inspect", name, checked=False), "disposable PostgreSQL container cleanup failed")
        passed("disposable PostgreSQL container removed")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--postgres-container", action="store_true", help="use a locally cached postgres:17-alpine image in WSLC or Docker")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="alera-web-admin-smoke-") as directory:
        fixture = Fixture(binary, Path(directory))
        try:
            if args.postgres_container:
                engine = shutil.which("wslc") or shutil.which("docker")
                require(engine is not None, "WSLC or Docker required")
                postgres_container(fixture, engine)
            else:
                smoke(fixture)
        finally:
            fixture.close()
    print("PRIVATE_WEB_ADMIN_SMOKE_OK", flush=True)


if __name__ == "__main__":
    main()
