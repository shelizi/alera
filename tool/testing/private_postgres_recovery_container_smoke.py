"""Real Linux PostgreSQL pre-exposure rollback (isolated containers).
A disposable listener shares only the fixture network namespace. It takes
the Relay port after graceful shutdown, before the next generation starts.
"""
import argparse
import json
import secrets
import shutil
from private_postgres_restore_container_smoke import RestoreFixture, browser_login
from private_web_admin_smoke import api, poll, require, passed
from playwright.sync_api import sync_playwright


def remove_role(f,role):
    name=f.names[role]
    f.cmd("stop",name,check=False)
    f.cmd("rm",name,check=False)
    require(f.cmd("inspect",name,check=False).returncode!=0,"fixture role cleanup failed: "+role)
    if name in f.started:f.started.remove(name)


def smoke(f):
    f.prepare_restore()
    f.start_supervisor()
    with sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True,args=["--ignore-certificate-errors-spki-list="+f.pin])
        context=browser.new_context(viewport={"width":390,"height":844})
        page=context.new_page()
        page.set_default_timeout(30000)
        browser_login(page,f)
        poll(lambda:api(page,"backups")["scheduled"]["completedCount"]>=1,"initial backup unavailable",seconds=40)
        backup=api(page,"backups/action",{"action":"create","confirmation":"BACKUP"})["id"]
        api(page,"accounts",{"email":"after-snapshot@example.test","password":secrets.token_urlsafe(24)})
        job=api(page,"maintenance",{"request":{"kind":"restore","backupId":backup},"expectedJobId":None,"confirmation":"QUEUE OFFLINE"})
        first=f.generation()
        # No production ports are touched. The blocker lives in this isolated
        # fixture's namespace and competes only for its fixed loopback port.
        f.names["blocker"]=f.prefix+"-blocker"
        blocker=f.run("blocker",["--network","container:"+f.names["cloud"],
            "alpine:3.20","sh","-ec",
            "while :; do nc -l -p 6769 -s 127.0.0.1 >/dev/null 2>&1 || true; sleep 0.05; done"])
        require(f.cmd("exec",blocker,"true",check=False).returncode==0,"fault injector not running")
        f.cli("supervisor-switch",first,job["id"],"confirm-cutover-backed-up")
        poll(lambda:f.cmd("exec",f.names["cloud"],"true",check=False).returncode!=0,
            "supervisor did not stop after pre-exposure failure",seconds=100)
        state=json.loads(f.cli_one("supervisor-status").stdout)
        require(state["state"]["phase"]=="needsReview" and state["activeProfile"]["jobId"]==job["id"],"target profile not held")
        require(state["recovery"]["phase"]=="pending" and state["recovery"]["rollbackAllowed"],"pre-exposure proof missing")
        require(f.sql("alera_admin_qa","SELECT count(*) FROM alera_private.accounts")=="2","source inventory changed")
        require(f.sql("alera_restore_qa","SELECT count(*) FROM alera_private.accounts")=="1","candidate inventory mismatch")
        require(json.loads(f.cli_one("maintenance-status").stdout)["offlineAvailable"],"fence still held")
        generation=state["state"]["generation"]
        require(f.cli_one("supervisor-acknowledge",generation,"confirm-reviewed",check=False).returncode!=0,"ack bypassed unopened target")
        result=json.loads(f.cli_one("supervisor-rollback",generation,job["id"],"confirm-unopened-isolated").stdout)
        require(result["rolledBack"] and result["targetPreserved"] and result["servicesStopped"],"rollback did not preserve candidate")
        require(result["previousProfile"]["driver"]=="postgres","previous protected PostgreSQL profile missing")
        after=json.loads(f.cli_one("supervisor-status").stdout)
        require(after["state"]["phase"]=="stopped" and after["activeProfile"]["jobId"]==result["previousProfile"]["jobId"],"source locator not restored")
        for db,count in (("alera_admin_qa","2"),("alera_restore_qa","1")):
            require(f.sql(db,"SELECT count(*) FROM alera_private.accounts")==count,"rollback modified data")
        passed("actual PostgreSQL candidate prepared; loopback conflict prevents exposure; offline rollback preserves both databases")
        for role in ("blocker","admin-proxy","proxy","cloud"):
            remove_role(f,role)
        f.start_supervisor()
        browser_login(page,f)
        require(len(api(page,"accounts"))==2,"rollback failed to reopen previous PostgreSQL source")
        require(f.login_runtime()["expiresIn"]==900,"source login failed after rollback")
        require(api(page,"maintenance")["supervisor"]["activeProfile"]["jobId"]==result["previousProfile"]["jobId"],"restored baseline profile not retained")
        require(f.sql("alera_restore_qa","SELECT count(*) FROM alera_private.accounts")=="1","candidate changed after source restart")
        passed("new Linux supervisor and HTTPS gateway reopen previous PostgreSQL profile; login and candidate retention verified")
        context.close()
        browser.close()


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("cloud_image")
    parser.add_argument("proxy_image")
    args=parser.parse_args()
    engine=shutil.which("wslc") or shutil.which("docker")
    require(engine is not None,"WSLC or Docker required")
    f=RestoreFixture(engine,args.cloud_image,args.proxy_image)
    try:smoke(f)
    except Exception:
        if f.names["cloud"] in f.started:
            result=f.cmd("logs",f.names["cloud"],check=False)
            print("Fixture log:",(result.stdout+result.stderr).decode("utf-8",errors="replace").replace(f.key,"[redacted]").replace(f.owner_password,"[redacted]")[-3000:],flush=True)
        raise
    finally:f.close()
    print("PRIVATE_POSTGRES_RECOVERY_CONTAINER_SMOKE_OK",flush=True)


if __name__=="__main__":
    main()
