"""Actual native pre-exposure rollback and reviewed retry using isolated SQLite.
The only fault injection is a fixture-owned loopback listener which prevents
the next supervised service generation from starting.
"""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import secrets
import socket
import sqlite3
import subprocess
import tempfile
import threading
import time
from private_web_admin_smoke import Fixture, api, login, poll, require, passed
from playwright.sync_api import sync_playwright


def smoke(f):
    f.env["ALERA_PRIVATE_MAINTENANCE_FENCE"]="1"
    f.cli("maintenance-init")
    f.init()
    def status():
        return json.loads(f.cli("supervisor-status"))
    def start():
        with (f.root/"supervisor.log").open("ab") as out:
            child=subprocess.Popen([str(f.binary),"private","supervise"],env=f.env,
                                   stdin=subprocess.DEVNULL,stdout=out,stderr=out)
        f.children["supervisor"]=child
        def ready():
            require(child.poll() is None,"supervisor exited before readiness")
            return status().get("running") is True
        poll(ready,"supervisor startup timeout",seconds=45)
        return child
    def rejected(*args,env=None):
        r=subprocess.run([str(f.binary),"private",*args],env=env or f.env,capture_output=True,timeout=15)
        require(r.returncode!=0,"unexpected accepted command: "+args[0])
        return r.stderr.decode("utf-8",errors="replace")
    def activate_with_blocker(child,job):
        generation=status()["state"]["generation"]
        taken=threading.Event()
        stop=threading.Event()
        address=("127.0.0.1",int(f.relay.rsplit(":",1)[1]))
        def occupy():
            while not stop.is_set():
                with socket.socket() as listener:
                    if os.name=="nt":
                        listener.setsockopt(socket.SOL_SOCKET,socket.SO_EXCLUSIVEADDRUSE,1)
                    else:
                        listener.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1)
                    try:
                        listener.bind(address)
                        listener.listen(1)
                    except OSError:
                        stop.wait(0.01)
                        continue
                    taken.set()
                    stop.wait(100)
                    return
        thread=threading.Thread(target=occupy,daemon=True)
        thread.start()
        try:
            f.cli("supervisor-switch",generation,job["id"],"confirm-cutover-backed-up")
            require(child.wait(timeout=90)!=0,"blocked activation unexpectedly started")
            require(taken.is_set(),"fixture did not occupy released Relay port")
            s=status()
            require(s["state"]["phase"]=="needsReview" and s["activeProfile"]["jobId"]==job["id"],"new target was not published")
            require(s["recovery"]["phase"]=="pending" and s["recovery"]["rollbackAllowed"],"expected proven pre-exposure boundary")
            require(json.loads(f.cli("maintenance-status"))["offlineAvailable"],"offline fence unavailable")
            return s
        finally:
            stop.set()
            thread.join(timeout=5)
    child=start()
    with sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True)
        context=browser.new_context(viewport={"width":390,"height":844})
        page=context.new_page()
        page.set_default_timeout(15000)
        login(page,f)
        api(page,"backups/action",{"action":"create","confirmation":"BACKUP"})
        backup=api(page,"backups")["manual"][0]["id"]
        api(page,"accounts",{"email":"later@example.test","password":secrets.token_urlsafe(24)})
        req={"request":{"kind":"restore","backupId":backup},"expectedJobId":None,"confirmation":"QUEUE OFFLINE"}
        job=api(page,"maintenance",req)
        s=activate_with_blocker(child,job)
        gen=s["state"]["generation"]
        previous=s["recovery"]["previousProfile"]["jobId"]
        candidate=f.state/"maintenance-output"/f"restore-{job['id']}.sqlite"
        candidate_env=dict(f.env,ALERA_SQLITE_PATH=str(candidate))
        require("not released" in rejected("accounts",env=candidate_env),"candidate CLI was not blocked by exposure guard")
        rejected("supervisor-acknowledge",gen,"confirm-reviewed")
        rejected("supervisor-rollback",gen,previous,"confirm-unopened-isolated")
        result=json.loads(f.cli("supervisor-rollback",gen,job["id"],"confirm-unopened-isolated"))
        require(result["rolledBack"] and result["previousProfile"]["jobId"]==previous,"rollback result mismatch")
        require(candidate.is_file(),"rollback deleted target")
        require(status()["activeProfile"]["jobId"]==previous,"previous locator not restored")
        require(status()["state"]["phase"]=="stopped","rollback restarted services")
        with closing(sqlite3.connect(candidate.as_uri()+"?mode=ro",uri=True)) as db:
            require(db.execute("SELECT COUNT(*) FROM accounts").fetchone()[0]==1,"rollback modified candidate")
        child=start()
        login(page,f)
        require(len(api(page,"accounts"))==2,"rollback did not reopen original database")
        require(f.runtime_login()["expiresIn"]==900,"source login failed")
        passed("real pre-exposure startup failure, candidate write guard, reviewed rollback, source reopened without deleting target")
        # Repeat with a new job, and use reviewed recovery rather than rollback.
        req["expectedJobId"]=job["id"]
        job2=api(page,"maintenance",req)
        s=activate_with_blocker(child,job2)
        gen=s["state"]["generation"]
        result=json.loads(f.cli("supervisor-recover-active",gen,job2["id"],"confirm-reviewed-target"))
        require(result["reviewedActive"] and result["startupHealthPending"],"reviewed recovery missing")
        require(status()["recovery"]["phase"]=="pending","review prematurely exposed target")
        child=start()
        login(page,f)
        require(len(api(page,"accounts"))==1,"reviewed retry did not activate candidate")
        require(status()["recovery"]["phase"]=="exposed" and not status()["recovery"]["rollbackAllowed"],"exposure not irreversible")
        require(f.runtime_login()["expiresIn"]==900,"candidate login failed")
        passed("reviewed retry reopens same candidate, authenticated health and irreversible exposure")
        # A real new target account is accepted. Once that has happened,
        # no rollback command may return to the source even after stop.
        api(page,"accounts",{"email":"target-only@example.test","password":secrets.token_urlsafe(24)})
        gen=status()["state"]["generation"]
        child.terminate()
        child.wait(timeout=15)
        poll(lambda:json.loads(f.cli("maintenance-status"))["offlineAvailable"],"child lease did not stop",seconds=50)
        require("rollback forbidden" in rejected("supervisor-rollback",gen,job2["id"],"confirm-unopened-isolated"),"post-exposure rollback was not explicitly rejected")
        result=json.loads(f.cli("supervisor-recover-active",gen,job2["id"],"confirm-reviewed-target"))
        require(result["reviewedActive"],"exposed profile recovery failed")
        child=start()
        login(page,f)
        require(any(row["email"]=="target-only@example.test" for row in api(page,"accounts")),"new target write lost during recovery")
        passed("post-write rollback rejected; reviewed target restart retains new writes")
        context.close();browser.close()


def main():
    p=argparse.ArgumentParser()
    p.add_argument("binary",type=Path)
    args=p.parse_args()
    with tempfile.TemporaryDirectory(prefix="alera-supervisor-recovery-qa-") as path:
        f=Fixture(args.binary.resolve(strict=True),Path(path))
        try:
            smoke(f)
        except Exception:
            log=f.root/"supervisor.log"
            if log.is_file():
                print("Fixture log:",log.read_text(encoding="utf-8",errors="replace")[-5000:].replace(f.key,"[redacted]").replace(f.owner_password,"[redacted]"),flush=True)
            raise
        finally:
            f.close()
            try:
                poll(lambda:json.loads(f.cli("maintenance-status"))["offlineAvailable"],"fixture cleanup timeout",seconds=50)
            except Exception:
                pass
    print("PRIVATE_SUPERVISOR_RECOVERY_SMOKE_OK",flush=True)


if __name__=="__main__":
    main()
