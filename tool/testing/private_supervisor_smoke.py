"""Real native supervisor smoke; all processes and data are disposable.
Usage: python tool/testing/private_supervisor_smoke.py <alera-cloud executable>
"""
import argparse
import json
import subprocess
import tempfile
from pathlib import Path
from private_web_admin_smoke import Fixture, api, login, navigate, poll, require, passed
from playwright.sync_api import sync_playwright


def smoke(fixture):
    fixture.env["ALERA_PRIVATE_MAINTENANCE_FENCE"]="1"
    fixture.cli("maintenance-init")
    fixture.init()
    def status():
        return json.loads(fixture.cli("supervisor-status"))
    def start():
        log=fixture.root/"supervisor.log"
        with log.open("ab") as out:
            child=subprocess.Popen([str(fixture.binary),"private","supervise"],env=fixture.env,
                                   stdin=subprocess.DEVNULL,stdout=out,stderr=out)
        fixture.children["supervisor"]=child
        def ready():
            require(child.poll() is None,"supervisor exited early")
            return status().get("running") is True
        poll(ready,"supervisor readiness failed",seconds=45)
        return child
    child=start()
    first=status()["state"]["generation"]
    require(not json.loads(fixture.cli("maintenance-status"))["offlineAvailable"],"children did not hold fence")
    passed("real supervisor starts both private child processes and verifies health")
    with sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True)
        context=browser.new_context(viewport={"width":390,"height":844})
        page=context.new_page()
        page.set_default_timeout(15000)
        login(page,fixture)
        current=api(page,"maintenance")["supervisor"]
        require(current["running"] and current["state"]["generation"]==first,"browser supervisor status mismatch")
        settings=api(page,"settings")
        values=dict(settings["values"])
        values["ALERA_PRIVATE_SOCKET_LIMIT"]=80
        values["ALERA_PRIVATE_ACCESS_TOKEN_SECONDS"]=300
        api(page,"settings",{"expectedRevision":settings["revision"],"values":values,"confirmation":"SAVE"})
        navigate(page,"database")
        page.get_by_role("button",name="重新啟動 Relay 與 Web Admin",exact=True).wait_for()
        page.get_by_label("確認文字：RESTART",exact=True).fill("RESTART")
        page.get_by_role("button",name="重新啟動 Relay 與 Web Admin",exact=True).click()
        poll(lambda:status()["running"] and status()["state"]["generation"]!=first,
             "web-authorized restart did not create a fresh ready generation",seconds=65)
        second=status()["state"]["generation"]
        require(child.poll() is None,"supervisor exited during restart")
        login(page,fixture)
        require(not api(page,"settings")["pendingRestart"],"settings not reloaded")
        poll(lambda:api(page,"status")["liveRelay"].get("socketLimit")==80,"Relay did not load changed settings")
        require(fixture.runtime_login()["expiresIn"]==300,"Relay access-token lifetime not reloaded")
        require(any(e["action"]=="supervisor_restart" and e["status"]==200 for e in api(page,"audit")["entries"]),
                "restart action not audited")
        stale=subprocess.run([str(fixture.binary),"private","supervisor-restart",first,"confirm-restart"],env=fixture.env,capture_output=True,timeout=15)
        require(stale.returncode!=0,"stale generation accepted")
        passed("mobile UI restart, generation guard, persisted settings applied and audited")
        backup=api(page,"backups/action",{"action":"create","confirmation":"BACKUP"})
        job=api(page,"maintenance",{"request":{"kind":"restore","backupId":backup["id"]},
                                   "expectedJobId":None,"confirmation":"QUEUE OFFLINE"})
        require(job["stage"]=="queued","queued restoration missing")
        # Confirmed local authorization, not a browser-issued system command.
        fixture.cli("supervisor-maintain",second,job["id"],"confirm-offline-backed-up")
        require(child.wait(timeout=90)==0,"supervised maintenance failed")
        state=status()["state"]
        require(state["phase"]=="held" and state["jobId"]==job["id"],"supervisor did not retain offline hold")
        report=json.loads(fixture.cli("maintenance-job-status"))["job"]
        require(report["stage"]=="prepared" and report["sourceBackupCreated"],"offline task failed")
        require(json.loads(fixture.cli("maintenance-status"))["offlineAvailable"],"offline fence not released")
        target=fixture.state/"maintenance-output"/f"restore-{job['id']}.sqlite"
        require(target.is_file(),"verified restore candidate missing")
        restart=subprocess.run([str(fixture.binary),"private","supervise"],env=fixture.env,capture_output=True,timeout=15)
        require(restart.returncode!=0,"supervisor silently reopened original database")
        passed("supervisor stopped both services, prepared offline restoration, blocked automatic source reopening")
        # Operator acknowledges a verified manual cutover; launch the
        # supervisor using the new candidate configuration (not source).
        fixture.cli("supervisor-acknowledge",second,"confirm-reviewed")
        fixture.env["ALERA_SQLITE_PATH"]=str(target)
        # Diagnostics and scheduled backup observations are scoped to the
        # original database. Preserve them instead of reusing their identity.
        new_diagnostics=fixture.root/"restored-diagnostics"
        new_backups=fixture.root/"restored-backups"
        new_diagnostics.mkdir(mode=0o700)
        new_backups.mkdir(mode=0o700)
        fixture.env["ALERA_PRIVATE_DIAGNOSTICS_DIR"]=str(new_diagnostics)
        fixture.env["ALERA_SQLITE_BACKUP_DIR"]=str(new_backups)
        child=start()
        third=status()["state"]["generation"]
        require(third!=second,"new generation not created")
        login(page,fixture)
        require(api(page,"status")["storage"]=="sqlite","new deployment unhealthy")
        require(any(row["id"]==fixture.account for row in api(page,"accounts")),"restored account missing")
        require(fixture.runtime_login()["expiresIn"]==300,"restored Relay login failed")
        passed("explicit reviewed cutover to restored candidate and successful restarted login")
        context.close()
        browser.close()
    # Test-only parent termination triggers child heartbeat expiry and does
    # not permit automatic restart. Wait for owned child ports to close.
    child.terminate()
    child.wait(timeout=15)
    poll(lambda:json.loads(fixture.cli("maintenance-status"))["offlineAvailable"],
         "children did not stop when supervisor heartbeat expired",seconds=50)
    stale=subprocess.run([str(fixture.binary),"private","supervise"],env=fixture.env,capture_output=True,timeout=15)
    require(stale.returncode!=0,"crashed supervisor state was replayed")
    fixture.cli("supervisor-acknowledge",third,"confirm-reviewed")
    passed("orphaned children exit after heartbeat expires; crash requires explicit review")


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("binary",type=Path)
    args=parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="alera-supervisor-smoke-") as path:
        fixture=Fixture(args.binary.resolve(strict=True),Path(path))
        try:
            smoke(fixture)
        except Exception:
            log=fixture.root/"supervisor.log"
            if log.is_file():
                print("Supervisor fixture log:",log.read_text(encoding="utf-8",errors="replace")[-6000:].replace(fixture.key,"[redacted]"),flush=True)
            raise
        finally:
            fixture.close()
            # A fixture-only orphan cannot outlive the heartbeat lease.
            try:
                poll(lambda:json.loads(fixture.cli("maintenance-status"))["offlineAvailable"],"fixture child cleanup timeout",seconds=50)
            except Exception:
                pass
    print("PRIVATE_SUPERVISOR_SMOKE_OK",flush=True)


if __name__=="__main__":
    main()
