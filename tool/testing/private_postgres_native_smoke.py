"""Native Windows pg_dump/pg_restore and Supervisor acceptance.
Usage: python tool/testing/private_postgres_native_smoke.py ALERA_CLOUD PG_BIN_DIR

Use trusted PostgreSQL clients at least as new as the cached PostgreSQL 17
fixture image. No client installer, global PATH changes, or host database.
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
from urllib.parse import quote
from private_web_admin_smoke import Fixture, api, b64, login, poll, port, require, passed, request
from playwright.sync_api import sync_playwright


def secret_file(path,value):
    fd=os.open(path,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
    with os.fdopen(fd,"w",encoding="utf-8") as out:out.write(value)


def smoke(f,bin_dir):
    require(os.name=="nt","Windows native acceptance requires Windows")
    for exe in ("pg_dump.exe","pg_restore.exe"):
        result=subprocess.run([str(bin_dir/exe),"--version"],capture_output=True,timeout=10,check=True)
        print(result.stdout.decode(errors="replace").strip(),flush=True)
    engine=shutil.which("wslc") or shutil.which("docker")
    require(engine is not None,"WSLC or Docker required for isolated PostgreSQL fixture")
    name="alera-native-pg-backup-qa-"+secrets.token_hex(6)
    pg_port=port()
    # Exercise libpq passfile escaping, not merely alphanumeric passwords.
    password=secrets.token_urlsafe(24)+":\\qa"
    env_file=f.root/"postgres-env"
    secret_file(env_file,"POSTGRES_PASSWORD="+password+"\nPOSTGRES_DB=alera_source_qa\n")
    def pg(*args,check=True,timeout=60):
        r=subprocess.run([engine,*args],capture_output=True,timeout=timeout)
        if check:require(r.returncode==0,"isolated PostgreSQL container command failed: "+args[0])
        return r
    def sql(db,statement):
        return pg("exec",name,"psql","-v","ON_ERROR_STOP=1","-U","postgres","-d",db,"-Atc",statement).stdout.decode().strip()
    def status():return json.loads(f.cli("supervisor-status"))
    def denied(*args,env=None):
        r=subprocess.run([str(f.binary),"private",*args],env=f.env if env is None else env,capture_output=True,timeout=30)
        require(r.returncode!=0,"unexpected successful private operation: "+args[0])
    try:
        pg("run","--rm","--detach","--pull","never","--name",name,"--publish",f"127.0.0.1:{pg_port}:5432","--memory","512m","--env-file",str(env_file),"postgres:17-alpine")
        def ready():
            try:
                with socket.create_connection(("127.0.0.1",pg_port),timeout=1):pass
                return pg("exec",name,"pg_isready","-h","127.0.0.1","-U","postgres","-d","alera_source_qa",check=False).returncode==0
            except OSError:return False
        poll(ready,"PostgreSQL TCP readiness failed",seconds=60)
        pg("exec",name,"createdb","-U","postgres","-T","template0","alera_restore_qa")
        source_file=f.root/"postgres-source-url"
        target_file=f.root/"postgres-target-url"
        authority=f"postgresql://postgres:{quote(password,safe='')}@127.0.0.1:{pg_port}/"
        secret_file(source_file,authority+"alera_source_qa")
        secret_file(target_file,authority+"alera_restore_qa")
        f.env.pop("ALERA_SQLITE_PATH",None)
        f.env.pop("ALERA_SQLITE_BACKUP_DIR",None)
        f.env.update(DATABASE_DRIVER="postgres",DATABASE_URL_FILE=str(source_file),
            ALERA_PRIVATE_MAINTENANCE_FENCE="1",ALERA_POSTGRES_BACKUP_DIR=str(f.backups),
            ALERA_POSTGRES_BACKUP_BIN_DIR=str(bin_dir),ALERA_POSTGRES_BACKUP_ENABLED="1",
            ALERA_POSTGRES_BACKUP_KEEP="3",ALERA_WEB_ADMIN_RESTORE_POSTGRES_URL_FILE=str(target_file))
        f.cli("maintenance-init")
        f.init()
        def start():
            with (f.root/"supervisor.log").open("ab") as log:
                child=subprocess.Popen([str(f.binary),"private","supervise"],env=f.env,stdin=subprocess.DEVNULL,stdout=log,stderr=log)
            f.children["supervisor"]=child
            def running():
                require(child.poll() is None,"native supervisor stopped unexpectedly")
                return status()["running"]
            poll(running,"native supervisor readiness failed",seconds=50)
            return child
        child=start()
        with sync_playwright() as pw:
            browser=pw.chromium.launch(headless=True)
            context=browser.new_context(viewport={"width":390,"height":844})
            page=context.new_page()
            page.set_default_timeout(30000)
            login(page,f)
            def inventory():return api(page,"backups")["scheduled"]
            poll(lambda:inventory()["completedCount"]>=1,"Windows scheduled PostgreSQL archive missing",seconds=60)
            session=f.runtime_login()
            request(f.relay,"/v1/relay/identity",{"publicKey":b64(bytes([2])*32),"keyVersion":1},session["accessToken"])
            f.cli("device-policy",f.account,"runtime","browser-fixture-runtime","full")
            require(sql("alera_source_qa","SELECT count(*) FROM alera_private.relay_devices WHERE relay_enabled")=="1","source device setup failed")
            snapshot=api(page,"backups/action",{"action":"create","confirmation":"BACKUP"})["id"]
            verified=api(page,"backups/action",{"action":"verify","id":snapshot,"confirmation":"VERIFY"})
            require(verified["restoreExecutionVerified"] is False,"archive decode misrepresented as actual restore")
            api(page,"accounts",{"email":"after-backup@example.test","password":secrets.token_urlsafe(24)})
            extra=api(page,"backups/action",{"action":"create","confirmation":"BACKUP"})["id"]
            api(page,"backups/action",{"action":"create","confirmation":"BACKUP"})
            require(inventory()["completedCount"]==3 and snapshot in {r["id"] for r in inventory()["snapshots"]},"Windows retention failed")
            # Same-size corruption of a disposable non-selected archive only.
            matches=list(f.backups.glob("*/snapshot-"+extra.split(":",1)[1]+"/private.dump"))
            require(len(matches)==1,"fixture archive not found")
            with matches[0].open("r+b") as out:out.write(b"X")
            denied("verify-postgres-backup",extra)
            require(inventory()["completedCount"]==3,"failed verify removed archive")
            require(not list(f.backups.glob("*/.partial-*")),"temporary archive directories leaked")
            passed("native Windows schedule, manual pg_dump and pg_restore decode, escaped passfile, retention, corruption denial")
            job=api(page,"maintenance",{"request":{"kind":"restore","backupId":snapshot},"expectedJobId":None,"confirmation":"QUEUE OFFLINE"})
            generation=status()["state"]["generation"]
            f.cli("supervisor-switch",generation,job["id"],"confirm-cutover-backed-up")
            def switched():
                require(child.poll() is None,"native supervisor stopped during cutover")
                s=status()
                return s["running"] and s["state"]["generation"]!=generation and (s["activeProfile"] or {}).get("jobId")==job["id"]
            poll(switched,"native Windows restore and cutover failed",seconds=120)
            login(page,f)
            report=api(page,"maintenance")
            require(report["job"]["sourceBackupCreated"] and report["job"]["report"]["postgresRestore"]["restoreExecutionVerified"],"verified restore report missing")
            require(report["supervisor"]["recovery"]["phase"]=="exposed" and not report["supervisor"]["recovery"]["rollbackAllowed"],"exposure marker missing")
            require(len(api(page,"accounts"))==1 and api(page,"accounts")[0]["id"]==f.account,"restored account mismatch")
            require(sql("alera_source_qa","SELECT count(*) FROM alera_private.accounts")=="2","source database changed")
            require(sql("alera_restore_qa","SELECT count(*) FROM alera_private.refresh_token_families")=="0","old sessions resurrected")
            require(sql("alera_restore_qa","SELECT count(*) FROM alera_private.relay_devices WHERE relay_enabled OR mcp_access <> 'off'")=="0","old device permissions resurrected")
            require(f.runtime_login()["expiresIn"]==900,"restored runtime login failed")
            denied("accounts")
            raw=(f.state/"supervisor-active.json").read_text(encoding="utf-8")
            require("postgresql://" not in raw and password not in raw,"secret persisted in active profile")
            passed("native Windows transactional pg_restore, independent source recovery archive, sanitized candidate, automatic cutover, real login")
            before=status()["state"]["generation"]
            f.cli("supervisor-restart",before,"confirm-restart")
            poll(lambda:status()["running"] and status()["state"]["generation"]!=before,"Windows restored deployment restart failed",seconds=70)
            login(page,f)
            require(len(api(page,"accounts"))==1,"restart reopened old source")
            require(f.runtime_login()["expiresIn"]==900,"restored login lost on restart")
            passed("native Windows Supervisor restart retains restored PostgreSQL locator")
            # Accept a fresh write in the restored database, then simulate a
            # parent process failure. An exposed target must never roll back.
            added=api(page,"accounts",{"email":"restored-new@example.test","password":secrets.token_urlsafe(24)})["accountId"]
            current=status()["state"]["generation"]
            child.terminate();child.wait(timeout=15)
            poll(lambda:json.loads(f.cli("maintenance-status"))["offlineAvailable"],"Windows child lease cleanup failed",seconds=50)
            denied("supervisor-rollback",current,job["id"],"confirm-unopened-isolated")
            recovered=json.loads(f.cli("supervisor-recover-active",current,job["id"],"confirm-reviewed-target"))
            require(recovered["reviewedActive"],"reviewed active recovery failed")
            child=start()
            login(page,f)
            require(any(row["id"]==added for row in api(page,"accounts")),"fresh target write lost after parent failure")
            require(sql("alera_source_qa","SELECT count(*) FROM alera_private.accounts WHERE id='"+added+"'")=="0","write leaked to source")
            passed("fresh Windows supervisor after parent failure keeps target-only write; unsafe rollback denied")
            context.close();browser.close()
    finally:
        try:
            f.close()
            if f.state.joinpath("maintenance.lock").exists():
                poll(lambda:json.loads(f.cli("maintenance-status"))["offlineAvailable"],"fixture children did not stop",seconds=50)
        finally:
            pg("stop",name,check=False);pg("rm",name,check=False)
            require(pg("inspect",name,check=False).returncode!=0,"fixture container cleanup failed")
            passed("disposable PostgreSQL container removed")


def main():
    p=argparse.ArgumentParser()
    p.add_argument("binary",type=Path)
    p.add_argument("pg_bin_dir",type=Path)
    a=p.parse_args()
    with tempfile.TemporaryDirectory(prefix="alera-native-pg-backup-qa-") as directory:
        f=Fixture(a.binary.resolve(strict=True),Path(directory))
        try:smoke(f,a.pg_bin_dir.resolve(strict=True))
        except Exception:
            # The Relay logs never contain database URLs/passwords; only show
            # the bounded error tail and redact the fixture operator/account keys.
            log=f.root/"supervisor.log"
            if log.is_file():
                print("Fixture log:",log.read_text(encoding="utf-8",errors="replace")[-3000:].replace(f.key,"[redacted]").replace(f.owner_password,"[redacted]"),flush=True)
            raise
    print("PRIVATE_POSTGRES_NATIVE_SMOKE_OK",flush=True)


if __name__=="__main__":main()
