"""Native SQLite -> PostgreSQL -> SQLite automatic cutover on disposable data.
Requires cached postgres:17-alpine, WSLC or Docker, and Chromium.
"""
import argparse
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import subprocess
import tempfile
from private_web_admin_smoke import Fixture, api, login, poll, port, require, passed
from playwright.sync_api import sync_playwright


def smoke(f):
    engine=shutil.which("wslc") or shutil.which("docker")
    require(engine is not None,"WSLC or Docker required")
    name="alera-supervisor-pg-qa-"+secrets.token_hex(5)
    pg_port=port()
    credential=secrets.token_hex(32)
    env_file=f.root/"postgres-env"
    fd=os.open(env_file,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
    with os.fdopen(fd,"w") as out:out.write("POSTGRES_PASSWORD="+credential+"\nPOSTGRES_DB=alera_switch_qa\n")
    def command(*args,checked=True):
        result=subprocess.run([engine,*args],capture_output=True,timeout=60)
        if checked:require(result.returncode==0,"container command failed: "+args[0])
        return result.returncode==0
    try:
        command("run","--rm","--detach","--pull","never","--name",name,
                "--publish",f"127.0.0.1:{pg_port}:5432","--memory","512m",
                "--env-file",str(env_file),"postgres:17-alpine")
        def ready():
            try:
                with socket.create_connection(("127.0.0.1",pg_port),timeout=1):
                    return command("exec",name,"pg_isready","-h","127.0.0.1","-U","postgres","-d","alera_switch_qa",checked=False)
            except OSError:return False
        poll(ready,"PostgreSQL readiness failed",seconds=60)
        url_file=f.root/"postgres-url"
        fd=os.open(url_file,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
        with os.fdopen(fd,"w") as out:out.write(f"postgresql://postgres:{credential}@127.0.0.1:{pg_port}/alera_switch_qa")
        f.env["ALERA_PRIVATE_MAINTENANCE_FENCE"]="1"
        f.cli("maintenance-init")
        f.init()
        target=f.root/"migrated-back.sqlite"
        f.cli("init",env=dict(f.env,ALERA_SQLITE_PATH=str(target)))
        pg_env=dict(f.env,DATABASE_DRIVER="postgres",DATABASE_URL_FILE=str(url_file))
        pg_env.pop("ALERA_SQLITE_PATH",None)
        pg_env.pop("ALERA_SQLITE_BACKUP_DIR",None)
        f.cli("init",env=pg_env)
        f.env.update(ALERA_WEB_ADMIN_TARGET_POSTGRES_URL_FILE=str(url_file),ALERA_WEB_ADMIN_TARGET_SQLITE_PATH=str(target))
        def status():return json.loads(f.cli("supervisor-status"))
        with (f.root/"supervisor.log").open("ab") as out:
            child=subprocess.Popen([str(f.binary),"private","supervise"],env=f.env,stdin=subprocess.DEVNULL,stdout=out,stderr=out)
        f.children["supervisor"]=child
        def running():
            require(child.poll() is None,"supervisor exited during fixture")
            return status()["running"]
        poll(running,"supervisor startup timeout",seconds=45)
        with sync_playwright() as pw:
            browser=pw.chromium.launch(headless=True)
            context=browser.new_context(viewport={"width":390,"height":844})
            page=context.new_page()
            page.set_default_timeout(15000)
            login(page,f)
            previous=None
            for driver in ("postgres","sqlite"):
                before=status()["state"]["generation"]
                job=api(page,"maintenance",{"request":{"kind":"migrate"},"expectedJobId":previous,"confirmation":"QUEUE OFFLINE"})
                require(job["targetDriver"]==driver,"wrong requested destination")
                f.cli("supervisor-switch",before,job["id"],"confirm-cutover-backed-up")
                def switched():
                    if not running():return False
                    s=status()
                    return s["state"]["generation"]!=before and (s["activeProfile"] or {}).get("jobId")==job["id"]
                poll(switched,"automatic migration cutover timed out",seconds=100)
                login(page,f)
                require(api(page,"status")["storage"]==driver,"actual destination driver mismatch")
                require(any(row["id"]==f.account for row in api(page,"accounts")),"migrated account missing")
                require(f.runtime_login()["expiresIn"]==900,"migrated local credentials cannot log in")
                record=api(page,"maintenance")["job"]
                require(record["stage"]=="prepared" and record["report"]["migration"]["rows"]["accounts"]==1,"migration report mismatch")
                raw=(f.state/"supervisor-active.json").read_text(encoding="utf-8")
                require(credential not in raw and "postgresql://" not in raw,"credential stored in profile")
                passed("actual native automatic cutover to "+driver+"; account/login verified, locator persisted without credentials")
                previous=job["id"]
            context.close();browser.close()
        child.terminate();child.wait(timeout=15)
        poll(lambda:json.loads(f.cli("maintenance-status"))["offlineAvailable"],"children did not stop",seconds=50)
    finally:
        f.close()
        # A child can outlive its supervisor until the heartbeat expires.
        try:poll(lambda:json.loads(f.cli("maintenance-status"))["offlineAvailable"],"fixture cleanup timeout",seconds=50)
        except Exception:pass
        command("stop",name,checked=False)
        command("rm",name,checked=False)
        require(not command("inspect",name,checked=False),"fixture PostgreSQL cleanup failed")
        passed("disposable PostgreSQL container removed")


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("binary",type=Path)
    args=parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="alera-supervisor-pg-qa-") as directory:
        f=Fixture(args.binary.resolve(strict=True),Path(directory))
        try:smoke(f)
        except Exception:
            log=f.root/"supervisor.log"
            if log.is_file():print("Fixture log:",log.read_text(encoding="utf-8",errors="replace")[-4000:].replace(f.key,"[redacted]"),flush=True)
            raise
    print("PRIVATE_SUPERVISOR_POSTGRES_SWITCH_SMOKE_OK",flush=True)
