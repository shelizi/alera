"""Real Linux container + HTTPS Web Admin acceptance (WSLC or Docker).

Usage: python tool/testing/private_web_admin_container_smoke.py CLOUD_IMAGE PROXY_IMAGE [--postgres]
Requires locally built images, cached alpine:3.20, Python cryptography,
playwright with Chromium. Uses only uniquely named disposable containers and
volumes; no existing deployment or user certificate stores are changed.
"""
import argparse
import base64
import datetime as dt
import hashlib
import io
import ipaddress
import json
import secrets
import shutil
import socket
import ssl
import subprocess
import tarfile
import time
import urllib.error
import urllib.request

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import ExtendedKeyUsageOID, NameOID
from playwright.sync_api import sync_playwright

from private_web_admin_smoke import passed, poll, port, require


def pem_fixture():
    now = dt.datetime.now(dt.timezone.utc)
    ca_key = ec.generate_private_key(ec.SECP256R1())
    key = ec.generate_private_key(ec.SECP256R1())
    ca_name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "Alera QA ephemeral CA")])
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "Alera QA management")])
    ca = (x509.CertificateBuilder().subject_name(ca_name).issuer_name(ca_name)
          .public_key(ca_key.public_key()).serial_number(x509.random_serial_number())
          .not_valid_before(now - dt.timedelta(minutes=5)).not_valid_after(now + dt.timedelta(days=1))
          .add_extension(x509.BasicConstraints(ca=True, path_length=0), critical=True)
          .add_extension(x509.KeyUsage(digital_signature=False,content_commitment=False,key_encipherment=False,data_encipherment=False,key_agreement=False,key_cert_sign=True,crl_sign=True,encipher_only=None,decipher_only=None),critical=True)
          .add_extension(x509.SubjectKeyIdentifier.from_public_key(ca_key.public_key()),critical=False)
          .sign(ca_key, hashes.SHA256()))
    cert = (x509.CertificateBuilder().subject_name(name).issuer_name(ca_name)
            .public_key(key.public_key()).serial_number(x509.random_serial_number())
            .not_valid_before(now - dt.timedelta(minutes=5)).not_valid_after(now + dt.timedelta(days=1))
            .add_extension(x509.BasicConstraints(ca=False, path_length=None), critical=True)
            .add_extension(x509.SubjectAlternativeName([x509.DNSName("localhost"),x509.IPAddress(ipaddress.ip_address("127.0.0.1"))]), critical=False)
            .add_extension(x509.SubjectKeyIdentifier.from_public_key(key.public_key()),critical=False)
            .add_extension(x509.AuthorityKeyIdentifier.from_issuer_public_key(ca_key.public_key()),critical=False)
            .add_extension(x509.KeyUsage(digital_signature=True,content_commitment=False,key_encipherment=False,data_encipherment=False,key_agreement=False,key_cert_sign=False,crl_sign=False,encipher_only=None,decipher_only=None),critical=True)
            .add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.SERVER_AUTH]), critical=False)
            .sign(ca_key, hashes.SHA256()))
    cert_pem = cert.public_bytes(serialization.Encoding.PEM)
    key_pem = key.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption())
    spki = key.public_key().public_bytes(serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo)
    pin = base64.b64encode(hashlib.sha256(spki).digest()).decode("ascii")
    return ca.public_bytes(serialization.Encoding.PEM), cert_pem, key_pem, pin


class Fixture:
    def __init__(self, engine, cloud_image, proxy_image, postgres=False):
        self.driver = "postgres" if postgres else "sqlite"
        self.engine, self.cloud_image, self.proxy_image = engine, cloud_image, proxy_image
        self.prefix = "alera-web-admin-container-qa-" + secrets.token_hex(5)
        self.names = {k: f"{self.prefix}-{k}" for k in ("cloud", "proxy", "admin", "admin-proxy")}
        self.volumes = {k: f"{self.prefix}-{k}" for k in (
            "db", "state", "diag", "backups", "operator", "relay-key", "tls",
            "public-data", "public-config", "admin-data", "admin-config")}
        self.created_volumes = []
        self.started = []
        self.network = self.prefix + "-net" if postgres else None
        self.network_created = False
        self.key = secrets.token_hex(32)
        self.ca, cert, key, self.pin = pem_fixture()
        seed = base64.urlsafe_b64encode(secrets.token_bytes(32)).rstrip(b"=")
        files = {"operator/operator-key":self.key.encode(), "relay-key/signing-seed":seed,
                 "tls/cert.pem":cert, "tls/key.pem":key}
        if postgres:
            self.names["postgres"] = self.prefix + "-postgres"
            for name in ("postgres-data", "postgres-secret", "postgres-url"):
                self.volumes[name] = self.prefix + "-" + name
            password = secrets.token_hex(32)
            files["postgres-secret/password"] = password.encode()
            files["postgres-url/postgres-url"] = f"postgresql://postgres:{password}@qa-postgres:5432/alera_admin_qa".encode()
        stream = io.BytesIO()
        with tarfile.open(fileobj=stream, mode="w") as archive:
            for name, content in files.items():
                entry = tarfile.TarInfo(name)
                entry.mode = 0o600
                entry.size = len(content)
                archive.addfile(entry, io.BytesIO(content))
        self.secret_tar = stream.getvalue()
        self.public_port, self.admin_port = port(), port()
        require(self.public_port != self.admin_port, "fixture ports must differ")
        self.public_origin = f"http://127.0.0.1:{self.public_port}"
        self.admin_origin = f"https://localhost:{self.admin_port}"
        self.authority = f"localhost:{self.admin_port}"
        self.base_env = {
            "ALERA_DEPLOYMENT_MODE":"private", "DATABASE_DRIVER":"sqlite",
            "ALERA_SQLITE_PATH":"/var/lib/alera-cloud/private.sqlite",
            "ALERA_BIND":"127.0.0.1:6769", "ALERA_PRIVATE_PROXY_SOURCE":"local",
            "ALERA_PUBLIC_BASE_URL":"https://relay-fixture.invalid",
            "ALERA_SIGNING_KEY_ID":"container-fixture",
            "ALERA_SIGNING_SEED_B64URL_FILE":"/run/secrets/alera/signing-seed",
            "ALERA_WEB_ADMIN_STATE_DIR":"/var/lib/alera-admin",
            "ALERA_PRIVATE_DIAGNOSTICS_DIR":"/var/lib/alera-diagnostics",
            "ALERA_PRIVATE_HISTORY_SAMPLES":"4",
            "ALERA_SQLITE_BACKUP_DIR":"/var/lib/alera-backups",
            "TOKIO_WORKER_THREADS":"2",
        }

        if postgres:
            self.base_env.update(DATABASE_DRIVER="postgres", ALERA_SQLITE_PATH="", ALERA_SQLITE_BACKUP_DIR="",
                                 DATABASE_URL_FILE="/run/secrets/alera-db/postgres-url")

    def cmd(self, *args, data=None, check=True, timeout=60):
        result = subprocess.run([self.engine, *args], input=data, capture_output=True, timeout=timeout)
        if check and result.returncode != 0:
            # Never print full command arguments or output containing fixture keys.
            detail = result.stderr.decode("utf-8", errors="replace").replace(self.key, "[redacted]")[-1000:]
            raise RuntimeError(f"container {args[0]} failed: {detail}")
        return result

    def mounts(self, mapping):
        result = []
        for key, target, ro in mapping:
            result += ["--volume", self.volumes[key] + ":" + target + (":ro" if ro else "")]
        return result

    @staticmethod
    def env_args(env):
        return [item for k, v in env.items() for item in ("--env", k + "=" + v)]

    def prepare(self):
        for key, name in self.volumes.items():
            self.cmd("volume", "create", name)
            self.created_volumes.append(name)
        mounts = self.mounts([(k, "/fixture/" + k, False) for k in self.volumes])
        self.cmd("run", "--rm", "--interactive", "--pull", "never", *mounts,
                 "alpine:3.20", "sh", "-ec",
                 "umask 077; tar -xf - -C /fixture; chown -R 65532:65532 /fixture/*; chmod 700 /fixture/*; chmod 600 /fixture/operator/operator-key /fixture/relay-key/signing-seed /fixture/tls/*.pem",
                 data=self.secret_tar)
        self.secret_tar = None
        if self.driver == "postgres":
            self.prepare_postgres()

    def prepare_postgres(self):
        self.cmd("network", "create", self.network)
        self.network_created = True
        name = self.names["postgres"]
        self.started.append(name)
        self.cmd("run", "--detach", "--pull", "never", "--name", name, "--network", self.network,
                 "--network-alias", "qa-postgres", "--memory", "512m",
                 *self.mounts([("postgres-data", "/var/lib/postgresql/data", False),
                               ("postgres-secret", "/run/secrets/postgres", True)]),
                 "--env", "POSTGRES_DB=alera_admin_qa", "--env", "POSTGRES_PASSWORD_FILE=/run/secrets/postgres/password",
                 "postgres:17-alpine")
        poll(lambda: self.cmd("exec", name, "pg_isready", "-h", "127.0.0.1", "-U", "postgres", "-d", "alera_admin_qa", check=False).returncode == 0,
             "PostgreSQL TCP readiness failed", seconds=60)
        passed("dedicated PostgreSQL container ready without host publication")

    def network_args(self):
        return ["--network", self.network] if self.network else []

    def cloud_mounts(self):
        return self.mounts([("db","/var/lib/alera-cloud",self.driver == "postgres"),
                            ("state","/var/lib/alera-admin",True),
                            ("diag","/var/lib/alera-diagnostics",False),
                            ("backups","/var/lib/alera-backups",self.driver == "postgres"),
                            ("relay-key","/run/secrets/alera",True)] +
                           ([("postgres-url","/run/secrets/alera-db",True)] if self.driver == "postgres" else []))

    def admin_mounts(self):
        return self.mounts([("db","/var/lib/alera-cloud",self.driver == "postgres"),
                            ("state","/var/lib/alera-admin",False),
                            ("diag","/var/lib/alera-diagnostics",True),
                            ("backups","/var/lib/alera-backups",True),
                            ("operator","/run/secrets/alera-admin",True)] +
                           ([("postgres-url","/run/secrets/alera-db",True)] if self.driver == "postgres" else []))

    def run(self, key, args):
        name = self.names[key]
        self.started.append(name)
        self.cmd("run", "--detach", "--pull", "never", "--name", name,
                 "--user","65532:65532","--cap-drop","ALL","--memory","512m",*args)
        return name

    def start(self):
        if self.driver == "postgres":
            # Read-only SQLite may require WAL shared-memory sidecars. Use a
            # separate protected writable target, not the old read-only volume.
            sqlite_env = dict(self.base_env, DATABASE_DRIVER="sqlite", ALERA_SQLITE_PATH="/var/lib/alera-admin/empty-target.sqlite")
            sqlite_env.pop("DATABASE_URL_FILE", None)
            self.cmd("run","--rm","--pull","never","--user","65532:65532",
                     *self.mounts([("state","/var/lib/alera-admin",False)]),
                     *self.env_args(sqlite_env),self.cloud_image,"private","init")
        self.cmd("run","--rm","--pull","never","--user","65532:65532",
                 *self.network_args(),*self.cloud_mounts(), *self.env_args(self.base_env), self.cloud_image, "private","init")
        self.cmd("run","--rm","--interactive","--pull","never","--user","65532:65532",
                 *self.network_args(),*self.cloud_mounts(),*self.env_args(self.base_env),self.cloud_image,"private","local-account-add","fixture@example.test",
                 data=(secrets.token_urlsafe(24)+"\n").encode())
        cloud = self.run("cloud", [
            *self.network_args(),*self.cloud_mounts(), *self.env_args(self.base_env),
            "--publish", f"127.0.0.1:{self.public_port}:8080",
            "--publish", f"127.0.0.1:{self.admin_port}:8444",
            self.cloud_image,"private","serve"])
        poll(lambda: self.cmd("exec",cloud,"curl","-fsS","--max-time","2","http://127.0.0.1:6769/health",check=False).returncode == 0,
             "container Relay health failed", seconds=45)
        self.run("proxy", [
            "--network","container:"+cloud,
            *self.mounts([("public-data","/data",False),("public-config","/config",False)]),
            "--entrypoint","caddy",self.proxy_image,"run","--config","/etc/caddy/Caddyfile","--adapter","caddyfile"])
        env = dict(self.base_env)
        for key in ("ALERA_SIGNING_SEED_B64URL_FILE","ALERA_SIGNING_KEY_ID","ALERA_PUBLIC_BASE_URL"):
            env.pop(key,None)
        env.update(ALERA_WEB_ADMIN_BIND="127.0.0.1:6770",ALERA_WEB_ADMIN_ORIGIN=self.admin_origin,
                   ALERA_WEB_ADMIN_KEY_FILE="/run/secrets/alera-admin/operator-key")
        if self.driver == "postgres":
            env["ALERA_WEB_ADMIN_TARGET_SQLITE_PATH"] = "/var/lib/alera-admin/empty-target.sqlite"
        admin = self.run("admin",[
            "--network","container:"+cloud,*self.admin_mounts(),*self.env_args(env),self.cloud_image,"private","web-admin"])
        poll(lambda: self.cmd("exec",admin,"curl","-fsS","--max-time","2","-H","Host: "+self.authority,"http://127.0.0.1:6770/",check=False).returncode == 0,
             "container Web Admin health failed",seconds=45)
        proxy_mounts=self.mounts([("tls","/run/secrets/alera-admin-tls",True),("admin-data","/data",False),("admin-config","/config",False)])
        self.cmd("run","--rm","--pull","never","--user","65532:65532","--cap-drop","ALL",
                 *proxy_mounts,"--env","ALERA_WEB_ADMIN_DOMAIN=localhost","--entrypoint","caddy",
                 self.proxy_image,"validate","--config","/etc/caddy/Caddyfile.admin","--adapter","caddyfile")
        self.run("admin-proxy",[
            "--network","container:"+cloud,*proxy_mounts,"--env","ALERA_WEB_ADMIN_DOMAIN=localhost",
            "--entrypoint","caddy",self.proxy_image,"run","--config","/etc/caddy/Caddyfile.admin","--adapter","caddyfile"])
        failures = {}
        def ready(origin, path):
            try:
                code=self.request(origin,path)[0]
                failures[path]=f"HTTP {code}"
                return code == 200
            except (OSError, urllib.error.URLError) as e:
                failures[path]=str(e)
                return False
        try:
            poll(lambda: all((ready(self.public_origin,"/health"),ready(self.admin_origin,"/"))),
                 "public and TLS gateway readiness failed", seconds=25)
        except RuntimeError as e:
            raise RuntimeError(f"{e}: {failures}") from e

    def request(self, origin, path, body=None, headers=None):
        context=ssl.create_default_context(cadata=self.ca.decode("ascii"))
        opener=urllib.request.build_opener(urllib.request.ProxyHandler({}),urllib.request.HTTPSHandler(context=context))
        hdr=dict(headers or {})
        if body is not None: hdr["Content-Type"]="application/json"
        req=urllib.request.Request(origin+path, data=None if body is None else json.dumps(body).encode(),headers=hdr)
        try:
            with opener.open(req, timeout=10) as res:
                return res.status, res.headers, res.read()
        except urllib.error.HTTPError as e:
            return e.code,e.headers,e.read()

    def close(self):
        for name in reversed(self.started):
            self.cmd("stop",name,check=False)
            self.cmd("rm",name,check=False)
            require(self.cmd("inspect",name,check=False).returncode != 0,"fixture container cleanup failed")
        for name in reversed(self.created_volumes):
            self.cmd("volume","rm",name)
        if self.network_created:
            self.cmd("network","rm",self.network)
        passed("disposable containers and named volumes removed")


def smoke(f):
    f.prepare()
    passed("temporary volumes and ephemeral TLS fixtures initialized")
    f.start()
    passed("four nonroot Linux services and both gateway health checks")
    for role,name in f.names.items():
        if role == "postgres":
            continue
        require(f.cmd("exec",name,"id","-u").stdout.strip()==b"65532","unexpected service UID")
    checks=[
        ("cloud","test","-r","/run/secrets/alera/signing-seed"),
        ("cloud","test","!","-e","/run/secrets/alera-admin/operator-key"),
        ("admin","test","-r","/run/secrets/alera-admin/operator-key"),
        ("admin","test","!","-e","/run/secrets/alera/signing-seed"),
        ("admin","test","!","-w","/var/lib/alera-diagnostics"),
        ("admin","test","!","-w","/var/lib/alera-backups"),
        ("cloud","test","!","-w","/var/lib/alera-admin"),
        ("proxy","test","!","-e","/run/secrets/alera-admin/operator-key"),
        ("proxy","test","!","-e","/run/secrets/alera-admin-tls/key.pem"),
        ("admin-proxy","test","-r","/run/secrets/alera-admin-tls/key.pem"),
        ("admin-proxy","test","!","-e","/run/secrets/alera-admin/operator-key"),
        ("admin-proxy","test","!","-e","/run/secrets/alera/signing-seed"),
        ("admin-proxy","test","!","-e","/var/lib/alera-cloud/private.sqlite"),
    ]
    for name,*cmd in checks:
        f.cmd("exec",f.names[name],*cmd)
    if f.driver == "postgres":
        for name in ("cloud","admin"):
            f.cmd("exec",f.names[name],"test","-r","/run/secrets/alera-db/postgres-url")
            f.cmd("exec",f.names[name],"test","!","-w","/var/lib/alera-cloud")
        for name in ("proxy","admin-proxy"):
            f.cmd("exec",f.names[name],"test","!","-e","/run/secrets/alera-db/postgres-url")
    passed("UID, separate secret mounts and read-only diagnostic/state boundaries")
    for path in ("/","/api/status","/api/login","/manifest.webmanifest","/sw.js"):
        require(f.request(f.public_origin,path)[0]==404,"management exposed through public Relay proxy")
    for path in ("/health","/.well-known/jwks.json","/v1/account","/v1/relay/grants"):
        require(f.request(f.admin_origin,path)[0]==404,"Relay route exposed through admin proxy")
    require(f.request(f.admin_origin,"/api/status",headers={"X-Alera-Admin":"1"})[0]==401,"unauthenticated API not denied")
    require(f.request(f.admin_origin,"/api/status")[0]==403,"custom API header not enforced")
    require(f.request(f.admin_origin,"/",headers={"Host":"wrong.invalid"})[0] in (403,404,421),"wrong Host accepted")
    require(f.request(f.admin_origin,"/api/login",{"key":f.key},{"X-Alera-Admin":"1","Origin":"https://wrong.invalid"})[0]==403,"cross-origin login accepted")
    status, headers, _ = f.request(f.admin_origin,"/api/login",{"key":f.key},{"X-Alera-Admin":"1","Origin":f.admin_origin})
    require(status==200,"TLS login failed")
    cookie=headers.get("Set-Cookie","")
    require(cookie.startswith("__Host-alera_admin=") and all(x in cookie for x in ("Secure","HttpOnly","SameSite=Strict")),"secure cookie attributes missing")
    require(headers.get("Cache-Control")=="no-store","admin response cacheable")
    require(headers.get("Strict-Transport-Security") is not None,"HSTS missing")
    cookie=cookie.split(";",1)[0]
    status,_,body=f.request(f.admin_origin,"/api/status",headers={"X-Alera-Admin":"1","Cookie":cookie})
    require(status==200 and json.loads(body)["storage"]==f.driver,"authenticated TLS API failed")
    passed("verified TLS chain, strict Host/Origin, secure session, isolated API routes")
    with sync_playwright() as pw:
        # Pin ONLY the ephemeral fixture leaf SPKI in Chromium. The Python
        # client above performs full CA and IP SAN verification. No OS trust
        # changes, no global ignore-certificate-errors or CSP bypass.
        browser=pw.chromium.launch(headless=True,args=["--ignore-certificate-errors-spki-list="+f.pin])
        context=browser.new_context(viewport={"width":390,"height":844})
        page=context.new_page()
        page.set_default_timeout(15000)
        page.goto(f.admin_origin)
        page.locator("#login-panel").wait_for(state="visible")
        page.locator("#operator-key").fill(f.key)
        page.locator("#login-form button").click()
        page.locator("#app").wait_for(state="visible")
        require(page.evaluate("window.isSecureContext"),"HTTPS is not secure context")
        poll(lambda:page.evaluate("() => navigator.serviceWorker.controller !== null"),"HTTPS Service Worker not controlling page")
        cookies=context.cookies(f.admin_origin)
        require(any(x["name"]=="__Host-alera_admin" and x["secure"] and x["httpOnly"] for x in cookies),"browser did not store secure cookie")
        require(page.evaluate("caches.keys().then(x=>x.length)")==0,"unexpected admin cache")
        for section in ("overview","accounts","history","backups","database","settings","security"):
            page.locator('nav button[data-page="'+section+'"]').click()
            page.locator("#content .panel").first.wait_for()
            require(page.locator("#notice").get_attribute("data-error")!="true",section+" failed through HTTPS")
            require(page.evaluate("document.documentElement.scrollWidth<=document.documentElement.clientWidth+1"),section+" mobile overflow")
        passed("seven real mobile-width pages and HTTPS PWA Service Worker through Caddy")
        if f.driver == "postgres":
            from private_web_admin_smoke import api
            require(api(page,"database")["currentDriver"] == "postgres", "wrong database driver")
            require(not api(page,"backups")["manualEnabled"], "SQLite backup exposed in PostgreSQL mode")
            report=api(page,"database/preflight",{"targetDriver":"sqlite"})
            require(report["preflightPassed"] and report["sourceInventory"]["rows"]["accounts"] == 1,
                    "PostgreSQL to SQLite preflight failed: " + str((report["sourceState"], report["targetState"])))
            accounts=api(page,"accounts")
            require(len(accounts)==1 and accounts[0]["localLogin"],"local account missing")
            new=api(page,"accounts",{"email":"qa-added@example.test","password":secrets.token_urlsafe(24)})["accountId"]
            require(api(page,f"accounts/{new}/password",{"password":secrets.token_urlsafe(24),"confirmation":"RESET"})["requiresSignIn"],"password reset failed")
            api(page,f"accounts/{new}/revoke",{"confirmation":"REVOKE ACCOUNT"})
            require(any(row["id"]==new and row["revokedAt"] is not None for row in api(page,"accounts")),"account revocation missing")
            passed("PostgreSQL HTTPS account lifecycle, SQLite backup guard and actual alternate-driver preflight")
        context.set_offline(True)
        page.locator("#login-panel").wait_for(state="visible")
        page.reload(wait_until="domcontentloaded")
        require("目前離線" in page.locator("body").inner_text(),"HTTPS PWA offline page missing")
        require(page.evaluate("caches.keys().then(x=>x.length)")==0,"offline cache populated")
        passed("HTTPS PWA offline fallback, no management cache")
        context.close()
        browser.close()


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("cloud_image")
    parser.add_argument("proxy_image")
    parser.add_argument("--postgres", action="store_true",help="use isolated PostgreSQL 17 and read-only old SQLite volume")
    args=parser.parse_args()
    engine=shutil.which("wslc") or shutil.which("docker")
    require(engine is not None,"WSLC or Docker required")
    fixture=Fixture(engine,args.cloud_image,args.proxy_image,args.postgres)
    try:
        smoke(fixture)
    except Exception:
        for name in fixture.started:
            result=fixture.cmd("logs",name,check=False)
            detail=(result.stdout+result.stderr).decode("utf-8",errors="replace").replace(fixture.key,"[redacted]")[-2500:]
            print("Fixture log",name.rsplit("-",1)[-1],detail,flush=True)
        raise
    finally:
        fixture.close()
    print("PRIVATE_WEB_ADMIN_CONTAINER_SMOKE_OK",flush=True)


if __name__=="__main__":
    main()
