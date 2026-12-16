"""Real PostgreSQL offline candidate + native supervisor cutover acceptance.
Usage: python tool/testing/private_postgres_restore_container_smoke.py CLOUD_IMAGE PROXY_IMAGE
All database and service state is disposable. No host database is accessed.
"""
import argparse
import json
import secrets
import shutil
from private_postgres_backup_container_smoke import BackupFixture
from private_web_admin_smoke import api, b64, poll, require, passed
from playwright.sync_api import sync_playwright


class RestoreFixture(BackupFixture):
    def __init__(self,engine,cloud_image,proxy_image,fail_after_publish=False):
        super().__init__(engine,cloud_image,proxy_image)
        self.fail_after_publish=fail_after_publish
        self.base_env.update(ALERA_PRIVATE_MAINTENANCE_FENCE="1",
                             ALERA_WEB_ADMIN_RESTORE_POSTGRES_URL_FILE="/run/secrets/alera-db/restore-url",
                             ALERA_WEB_ADMIN_BIND="127.0.0.1:6770",
                             ALERA_WEB_ADMIN_ORIGIN=self.admin_origin,
                             ALERA_WEB_ADMIN_KEY_FILE="/run/secrets/alera-admin/operator-key",
                             ALERA_POSTGRES_BACKUP_KEEP="7")
        self.owner_password=secrets.token_urlsafe(24)
        self.owner_email="fixture@example.test"

    def cloud_mounts(self):
        return self.mounts([("db","/var/lib/alera-cloud",True),
                            ("state","/var/lib/alera-admin",False),
                            ("diag","/var/lib/alera-diagnostics",False),
                            ("backups","/var/lib/alera-backups",True),
                            ("pg-backups","/var/lib/alera-pg-backups",False),
                            ("relay-key","/run/secrets/alera",True),
                            ("operator","/run/secrets/alera-admin",True),
                            ("postgres-url","/run/secrets/alera-db",True)])

    def cli_one(self,*args,data=None,check=True,timeout=60):
        return self.cmd("run","--rm","--interactive","--pull","never","--user","65532:65532",
                        *self.network_args(),*self.cloud_mounts(),*self.env_args(self.base_env),
                        self.cloud_image,"private",*args,data=data,check=check,timeout=timeout)

    def cli(self,*args,check=True):
        return self.cmd("exec",self.names["cloud"],"alera-cloud","private",*args,check=check)

    def sql(self,db,statement):
        return self.cmd("exec",self.names["postgres"],"psql","-v","ON_ERROR_STOP=1","-U","postgres","-d",db,"-Atc",statement).stdout.decode().strip()

    def prepare_restore(self):
        self.prepare()
        self.cmd("exec",self.names["postgres"],"createdb","-U","postgres","-T","template0","alera_restore_qa")
        self.cmd("run","--rm","--pull","never",*self.mounts([("postgres-url","/urls",False)]),
                 "alpine:3.20","sh","-ec","umask 077; sed 's|/alera_admin_qa$|/alera_restore_qa|' /urls/postgres-url > /urls/restore-url; chown 65532:65532 /urls/restore-url; chmod 600 /urls/restore-url")
        self.cli_one("maintenance-init")
        self.cli_one("init")
        if self.fail_after_publish:
            self.empty_snapshot=json.loads(self.cli_one("backup-postgres").stdout)["id"]
        self.account=json.loads(self.cli_one("local-account-add",self.owner_email,
                          data=(self.owner_password+"\n").encode()).stdout)["accountId"]

    def start_supervisor(self):
        cloud=self.run("cloud",[*self.network_args(),*self.cloud_mounts(),*self.env_args(self.base_env),
                                "--publish",f"127.0.0.1:{self.public_port}:8080",
                                "--publish",f"127.0.0.1:{self.admin_port}:8444",
                                self.cloud_image,"private","supervise"])
        def running():
            r=self.cli("supervisor-status",check=False)
            return r.returncode==0 and json.loads(r.stdout).get("running") is True
        poll(running,"native container supervisor did not start",seconds=60)
        self.run("proxy",["--network","container:"+cloud,
             *self.mounts([("public-data","/data",False),("public-config","/config",False)]),
             "--entrypoint","caddy",self.proxy_image,"run","--config","/etc/caddy/Caddyfile","--adapter","caddyfile"])
        self.run("admin-proxy",["--network","container:"+cloud,
             *self.mounts([("tls","/run/secrets/alera-admin-tls",True),("admin-data","/data",False),("admin-config","/config",False)]),
             "--env","ALERA_WEB_ADMIN_DOMAIN=localhost","--entrypoint","caddy",self.proxy_image,
             "run","--config","/etc/caddy/Caddyfile.admin","--adapter","caddyfile"])
        def ready():
            try:return self.request(self.admin_origin,"/")[0]==200 and self.request(self.public_origin,"/health")[0]==200
            except OSError:return False
        poll(ready,"native supervisor HTTPS gateway not ready",seconds=30)

    def generation(self):
        return json.loads(self.cli("supervisor-status").stdout)["state"]["generation"]

    def login_runtime(self):
        code,_,body=self.request(self.public_origin,"/v1/auth/local/login",{"login":self.owner_email,
           "password":self.owner_password,"clientId":"restore-runtime","clientKind":"runtime","deviceName":"Restore fixture"})
        require(code==200,"real runtime login failed")
        return json.loads(body)


def browser_login(page,f):
    page.goto(f.admin_origin)
    page.locator("#login-panel").wait_for(state="visible")
    page.locator("#operator-key").fill(f.key)
    page.locator("#login-form button").click()
    page.locator("#app").wait_for(state="visible")


def request_status(page,path,body):
    return page.evaluate("""async ({path,body})=>{
       const r=await fetch('/api/'+path,{method:'POST',credentials:'same-origin',headers:{'Content-Type':'application/json','X-Alera-Admin':'1'},body:JSON.stringify(body)});
       return r.status;
    }""",{"path":path,"body":body})


def smoke(f):
    f.prepare_restore()
    f.start_supervisor()
    passed("real native supervisor and HTTPS gateway on isolated PostgreSQL")
    with sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True,args=["--ignore-certificate-errors-spki-list="+f.pin])
        context=browser.new_context(viewport={"width":390,"height":844})
        page=context.new_page()
        page.set_default_timeout(30000)
        browser_login(page,f)
        if f.fail_after_publish:
            backup=f.empty_snapshot
        else:
            session=f.login_runtime()
            code,_,_=f.request(f.public_origin,"/v1/relay/identity",{"publicKey":b64(bytes([2])*32),"keyVersion":1},
                               {"Authorization":"Bearer "+session["accessToken"]})
            require(code==200,"runtime identity registration failed")
            f.cli("device-policy",f.account,"runtime","restore-runtime","full")
            require(f.sql("alera_admin_qa","SELECT count(*) FROM alera_private.relay_devices WHERE relay_enabled")=="1","source approved device missing")
            require(int(f.sql("alera_admin_qa","SELECT count(*) FROM alera_private.refresh_token_families"))>0,"source session missing")
            # Wait for the scheduler's first operation before requesting a
            # manual archive; repository locking protects both operations.
            poll(lambda:api(page,"backups")["scheduled"]["completedCount"]>=1,"scheduled backup missing",seconds=40)
            backup=api(page,"backups/action",{"action":"create","confirmation":"BACKUP"})["id"]
            api(page,"accounts",{"email":"after-snapshot@example.test","password":secrets.token_urlsafe(24)})
            f.sql("alera_restore_qa","CREATE TABLE public.fixture_sentinel(value integer)")
            request={"request":{"kind":"restore","backupId":backup},"expectedJobId":None,"confirmation":"QUEUE OFFLINE"}
            require(request_status(page,"maintenance",request)==409,"occupied candidate accepted")
            require(f.sql("alera_restore_qa","SELECT to_regclass('public.fixture_sentinel')::text")=="fixture_sentinel","occupied candidate changed")
            f.sql("alera_restore_qa","DROP TABLE public.fixture_sentinel")
            cancelled=api(page,"maintenance",request)
            api(page,"maintenance/cancel",{"jobId":cancelled["id"],"confirmation":"CANCEL"})
            passed("occupied target blocked without mutation; cancelled job archived on replacement")
        current=api(page,"maintenance")["job"]
        page.locator('nav button[data-page="database"]').click()
        page.get_by_role("button",name="提出離線還原任務",exact=True).wait_for()
        require(page.evaluate("document.documentElement.scrollWidth<=document.documentElement.clientWidth+1"),"database UI overflow")
        job=api(page,"maintenance",{"request":{"kind":"restore","backupId":backup},
                                  "expectedJobId":current["id"] if current else None,"confirmation":"QUEUE OFFLINE"})
        require(job["targetDriver"]=="postgres","candidate driver mismatch")
        first=f.generation()
        f.cli("supervisor-switch",first,job["id"],"confirm-cutover-backed-up")
        if f.fail_after_publish:
            # WSLC does not implement Docker's wait command. Confirm that
            # the owned supervisor container has stopped, then independently
            # inspect the persisted phase and offline fence below.
            poll(lambda:f.cmd("exec",f.names["cloud"],"true",check=False).returncode!=0,
                 "failed supervisor did not stop",seconds=100)
            state=json.loads(f.cli_one("supervisor-status").stdout)
            report=json.loads(f.cli_one("maintenance-job-status").stdout)["job"]
            require(state["state"]["phase"]=="needsReview","post-publication failure did not hold")
            require(state["activeProfile"]["jobId"]==job["id"] and report["stage"]=="prepared","failed startup reverted activation profile")
            require(state["recovery"]["phase"]=="exposed" and not state["recovery"]["rollbackAllowed"],"failed child startup incorrectly permits rollback")
            generation=state["state"]["generation"]
            require(f.cli_one("supervisor-rollback",generation,job["id"],"confirm-unopened-isolated",check=False).returncode!=0,"post-exposure rollback accepted")
            require(f.cli_one("supervisor-recover-active",generation,job["id"],"confirm-reviewed-target",check=False).returncode!=0,"empty candidate incorrectly approved for recovery")
            require(report["sourceBackupCreated"],"independent source backup absent")
            require(f.sql("alera_admin_qa","SELECT count(*) FROM alera_private.accounts")=="1","failure changed source")
            require(f.sql("alera_restore_qa","SELECT count(*) FROM alera_private.accounts")=="0","empty candidate restored incorrectly")
            require(f.cli_one("accounts",check=False).returncode!=0,"stale source CLI accepted after activation")
            require(f.cli_one("supervise",check=False).returncode!=0,"failed deployment automatically reopened")
            require(json.loads(f.cli_one("maintenance-status").stdout)["offlineAvailable"],"failure left managed processes running")
            passed("actual failed startup after profile publication; rollback denied, target locator retained, both services held offline")
        else:
            def switched():
                r=f.cli("supervisor-status",check=False)
                if r.returncode!=0:return False
                s=json.loads(r.stdout)
                return s["running"] and s["state"]["generation"]!=first and (s["activeProfile"] or {}).get("jobId")==job["id"]
            poll(switched,"PostgreSQL restore automatic cutover failed",seconds=100)
            browser_login(page,f)
            state=api(page,"maintenance")
            require(state["supervisor"]["recovery"]["phase"]=="exposed" and not state["supervisor"]["recovery"]["rollbackAllowed"],"healthy cutover missing irreversible exposure marker")
            report=state["job"]["report"]
            require(state["job"]["sourceBackupCreated"] and report["postgresRestore"]["restoreExecutionVerified"],"restore report incomplete")
            require(len(api(page,"accounts"))==1 and api(page,"accounts")[0]["id"]==f.account,"restored account identity mismatch")
            require(f.sql("alera_admin_qa","SELECT count(*) FROM alera_private.accounts")=="2","source accounts changed")
            require(f.sql("alera_restore_qa","SELECT count(*) FROM alera_private.refresh_token_families")=="0","old sessions resurrected")
            require(f.sql("alera_restore_qa","SELECT count(*) FROM alera_private.relay_devices WHERE relay_enabled OR mcp_access <> 'off'")=="0","old device permission resurrected")
            require(f.sql("alera_restore_qa","SELECT count(*) FROM alera_private.relay_devices")=="1","restored device missing")
            require(f.login_runtime()["expiresIn"]==900,"restored login failed")
            require(f.cli("accounts",check=False).returncode!=0,"stale source writer accepted")
            require(any(x["id"]==cancelled["id"] for x in state["history"]["entries"]),"cancelled history missing")
            passed("automatic PostgreSQL restore, source preserved, old sessions and permissions cleared, actual login passed")
            second=f.generation()
            f.cli("supervisor-restart",second,"confirm-restart")
            def restarted():
                r=f.cli("supervisor-status",check=False)
                if r.returncode!=0:return False
                s=json.loads(r.stdout)
                return s["running"] and s["state"]["generation"]!=second
            poll(restarted,"restored service restart failed",seconds=65)
            browser_login(page,f)
            require(len(api(page,"accounts"))==1,"restart reopened source")
            require(any(x["id"]==cancelled["id"] for x in api(page,"maintenance")["history"]["entries"]),"history lost after restart")
            page.locator('nav button[data-page="database"]').click()
            page.get_by_role("heading",name="歷史維護任務",exact=True).wait_for()
            require(page.locator("#content").get_by_text("已取消",exact=False).count()>0,"history UI missing cancelled result")
            passed("persisted active profile and historical maintenance records survive actual service restart")
        context.close()
        browser.close()


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("cloud_image");parser.add_argument("proxy_image")
    parser.add_argument("--failure",action="store_true")
    args=parser.parse_args()
    engine=shutil.which("wslc") or shutil.which("docker")
    require(engine is not None,"WSLC or Docker required")
    f=RestoreFixture(engine,args.cloud_image,args.proxy_image,args.failure)
    try:smoke(f)
    except Exception:
        for role in ("cloud","admin-proxy"):
            if f.names[role] in f.started:
                result=f.cmd("logs",f.names[role],check=False)
                print("Fixture",role,"log:",(result.stdout+result.stderr).decode("utf-8",errors="replace").replace(f.key,"[redacted]").replace(f.owner_password,"[redacted]")[-2500:],flush=True)
        raise
    finally:f.close()
    print("PRIVATE_POSTGRES_RESTORE_CONTAINER_SMOKE_OK",flush=True)


if __name__=="__main__":
    main()
