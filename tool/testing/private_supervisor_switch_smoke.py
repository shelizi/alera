"""Isolated native automatic cutover, including failure and persistence.
Usage: python tool/testing/private_supervisor_switch_smoke.py <alera-cloud executable>
"""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import secrets
import subprocess
import tempfile
import urllib.error
import urllib.request
from private_web_admin_smoke import Fixture, api, login, navigate, poll, require, passed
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
    child=start()
    first=status()["state"]["generation"]
    with sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True)
        context=browser.new_context(viewport={"width":390,"height":844})
        page=context.new_page()
        page.set_default_timeout(15000)
        login(page,f)
        api(page,"backups/action",{"action":"create","confirmation":"BACKUP"})
        snapshot=api(page,"backups")["manual"][0]["id"]
        # This later-created account must remain in the old database, not in
        # the restored snapshot. This makes a false "cutover" detectable.
        new=api(page,"accounts",{"email":"after-snapshot@example.test","password":secrets.token_urlsafe(24)})["accountId"]
        require(len(api(page,"accounts"))==2,"fixture post-snapshot account missing")
        job=api(page,"maintenance",{"request":{"kind":"restore","backupId":snapshot},"expectedJobId":None,"confirmation":"QUEUE OFFLINE"})
        rejected("maintenance-run-activate",job["id"],first,"confirm-cutover-backed-up")
        f.cli("supervisor-switch",first,job["id"],"confirm-cutover-backed-up")
        def switched():
            require(child.poll() is None,"supervisor exited during automatic cutover")
            s=status()
            return s["running"] and s["state"]["generation"]!=first and (s["activeProfile"] or {}).get("jobId")==job["id"]
        poll(switched,"automatic cutover timeout",seconds=90)
        second=status()["state"]["generation"]
        login(page,f)
        rows=api(page,"accounts")
        require(len(rows)==1 and rows[0]["id"]==f.account,"services are not using restored database")
        require(f.runtime_login()["expiresIn"]==900,"restored Relay account cannot log in")
        require(api(page,"maintenance")["supervisor"]["activeProfile"]["jobId"]==job["id"],"active profile status missing")
        rejected("accounts")
        rejected("serve")
        rejected("supervisor-switch",first,job["id"],"confirm-cutover-backed-up")
        # Inspect old fixture file read-only through an isolated sqlite client.
        import sqlite3
        with closing(sqlite3.connect(f.db.as_uri()+"?mode=ro",uri=True)) as db:
            require(db.execute("SELECT COUNT(*) FROM accounts").fetchone()[0]==2,"old source database changed")
        profile=f.state/"supervisor-active.json"
        require(profile.is_file() and job["id"] in profile.read_text(encoding="utf-8"),"active profile missing")
        require((f.state/f"activation-{job['id']}"/"diagnostics").is_dir(),"new diagnostic namespace missing")
        passed("actual automatic restore cutover, authenticated health, original source preserved and stale writers rejected")
        # A regular settings restart must use the durable active locator, not
        # the supervisor parent's original database environment.
        f.cli("supervisor-restart",second,"confirm-restart")
        poll(lambda:status()["running"] and status()["state"]["generation"]!=second,"restart after cutover failed",seconds=65)
        third=status()["state"]["generation"]
        login(page,f)
        require(len(api(page,"accounts"))==1,"restart reverted active profile")
        passed("ordinary supervised restart preserves active profile")
        # Test-only process death; after heartbeat expiration new supervisor
        # needs review, then must reload the persisted locator despite old env.
        child.terminate();child.wait(timeout=15)
        poll(lambda:json.loads(f.cli("maintenance-status"))["offlineAvailable"],"heartbeat child cleanup failed",seconds=50)
        f.cli("supervisor-acknowledge",third,"confirm-reviewed")
        child=start()
        fourth=status()["state"]["generation"]
        login(page,f)
        require(len(api(page,"accounts"))==1,"fresh supervisor reverted active profile")
        require(status()["activeProfile"]["jobId"]==job["id"],"persisted profile not loaded")
        passed("fresh supervisor process reloads durable profile with original environment")
        # Deliberately invalid backup: fail before activation publication.
        bad_id=str(__import__("uuid").uuid4())
        bad=f.state/"manual-backups"/f"backup-{bad_id}.sqlite"
        fd=os.open(bad,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
        with os.fdopen(fd,"wb") as out:out.write(b"invalid fixture database")
        failed=api(page,"maintenance",{"request":{"kind":"restore","backupId":"manual:"+bad_id},"expectedJobId":job["id"],"confirmation":"QUEUE OFFLINE"})
        f.cli("supervisor-switch",fourth,failed["id"],"confirm-cutover-backed-up")
        require(child.wait(timeout=90)!=0,"invalid backup cutover unexpectedly succeeded")
        state=status()
        require(state["state"]["phase"]=="needsReview" and state["activeProfile"]["jobId"]==job["id"],"failed cutover replaced valid profile")
        require(json.loads(f.cli("maintenance-job-status"))["job"]["stage"]=="needsReview","failed job not retained")
        require(json.loads(f.cli("maintenance-status"))["offlineAvailable"],"failed cutover left live writers")
        rejected("supervise")
        passed("failed target preparation preserves prior profile and holds both services offline")
        context.close();browser.close()


def main():
    p=argparse.ArgumentParser()
    p.add_argument("binary",type=Path)
    args=p.parse_args()
    with tempfile.TemporaryDirectory(prefix="alera-supervisor-switch-qa-") as path:
        f=Fixture(args.binary.resolve(strict=True),Path(path))
        try:
            smoke(f)
        except Exception:
            log=f.root/"supervisor.log"
            if log.is_file():
                print("Fixture log:",log.read_text(encoding="utf-8",errors="replace")[-6000:].replace(f.key,"[redacted]"),flush=True)
            raise
        finally:
            f.close()
            try:
                poll(lambda:json.loads(f.cli("maintenance-status"))["offlineAvailable"],"fixture cleanup timeout",seconds=50)
            except Exception:
                pass
    print("PRIVATE_SUPERVISOR_SWITCH_SMOKE_OK",flush=True)


if __name__=="__main__":
    main()
