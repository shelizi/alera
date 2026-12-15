"""Real PostgreSQL archive, retention, checksum and isolated restore acceptance.
Usage: python tool/testing/private_postgres_backup_container_smoke.py CLOUD_IMAGE PROXY_IMAGE
"""
import argparse
import json
import secrets
import shutil
from private_web_admin_container_smoke import Fixture, poll, require, passed
from private_web_admin_smoke import api
from playwright.sync_api import sync_playwright


class BackupFixture(Fixture):
    def __init__(self,engine,cloud_image,proxy_image):
        super().__init__(engine,cloud_image,proxy_image,True)
        self.volumes["pg-backups"]=self.prefix+"-pg-backups"
        self.base_env.update(ALERA_POSTGRES_BACKUP_DIR="/var/lib/alera-pg-backups",
                             ALERA_POSTGRES_BACKUP_BIN_DIR="/opt/alera-pg/bin",
                             ALERA_POSTGRES_BACKUP_KEEP="2")
    def cloud_mounts(self):
        return super().cloud_mounts()+self.mounts([("pg-backups","/var/lib/alera-pg-backups",False)])
    def admin_mounts(self):
        return super().admin_mounts()+self.mounts([("pg-backups","/var/lib/alera-pg-backups",False)])


def smoke(f):
    f.prepare()
    f.start()
    passed("five isolated PostgreSQL HTTPS containers started")
    with sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True,args=["--ignore-certificate-errors-spki-list="+f.pin])
        context=browser.new_context(viewport={"width":390,"height":844})
        page=context.new_page()
        page.set_default_timeout(30000)
        page.goto(f.admin_origin)
        page.locator("#login-panel").wait_for(state="visible")
        page.locator("#operator-key").fill(f.key)
        page.locator("#login-form button").click()
        page.locator("#app").wait_for(state="visible")
        def inventory():
            return api(page,"backups")["scheduled"]
        poll(lambda:inventory().get("completedCount",0)>=1,"scheduled PostgreSQL archive missing",seconds=60)
        before=inventory()["snapshots"][0]["id"]
        require(inventory()["clientReady"] and inventory()["keep"]==2,"backup policy not applied")
        require(api(page,"backups")["manualEnabled"],"manual backup not enabled")
        require(api(page,"backups")["restoreSupported"] is False,"live PostgreSQL restore exposed")
        page.locator('nav button[data-page="backups"]').click()
        page.get_by_role("heading",name="PostgreSQL 備份與排程",exact=True).wait_for()
        require(page.evaluate("document.documentElement.scrollWidth<=document.documentElement.clientWidth+1"),"backup UI overflow")
        new=api(page,"accounts",{"email":"after-scheduled@example.test","password":secrets.token_urlsafe(24)})["accountId"]
        first=api(page,"backups/action",{"action":"create","confirmation":"BACKUP"})["id"]
        second=api(page,"backups/action",{"action":"create","confirmation":"BACKUP"})["id"]
        remaining=inventory()["snapshots"]
        require(len(remaining)==2 and {row["id"] for row in remaining}=={first,second},"retention did not retain latest two archives")
        require(before not in {row["id"] for row in remaining},"old scheduled snapshot not pruned")
        verified=api(page,"backups/action",{"action":"verify","id":second,"confirmation":"VERIFY"})
        require(verified["restoreExecutionVerified"] is False,"decode verification overstated restore execution")
        passed("actual scheduler, responsive backup UI, manual archive creation, checksum/decode and retention")
        # Restore only into a new disposable DB in the test container. Stream
        # archive bytes directly without writing to the host or showing data.
        pg=f.names["postgres"]
        f.cmd("exec",pg,"createdb","-U","postgres","-T","template0","alera_restore_qa")
        raw=second.split(":",1)[1]
        archive=f.cmd("exec",f.names["cloud"],"sh","-ec",'find /var/lib/alera-pg-backups -name private.dump -path "*/snapshot-'+raw+'/*"').stdout.decode().strip()
        require(archive.startswith("/var/lib/alera-pg-backups/") and "\n" not in archive,"backup locator invalid")
        data=f.cmd("exec",f.names["cloud"],"cat",archive).stdout
        require(data.startswith(b"PGDMP"),"custom archive magic missing")
        f.cmd("exec","--interactive",pg,"pg_restore","-U","postgres","--dbname=alera_restore_qa","--no-owner","--no-privileges","--exit-on-error",data=data)
        for db in ("alera_admin_qa","alera_restore_qa"):
            count=f.cmd("exec",pg,"psql","-U","postgres","-d",db,"-Atc","SELECT count(*) FROM alera_private.accounts").stdout.decode().strip()
            require(count=="2","actual restored account rows differ")
            creds=f.cmd("exec",pg,"psql","-U","postgres","-d",db,"-Atc","SELECT count(*) FROM alera_private.local_credentials").stdout.decode().strip()
            require(creds=="2","actual restored credential rows differ")
        passed("real pg_restore into isolated empty database; accounts and credentials verified")
        # Deliberate same-size corruption in disposable fixture only.
        f.cmd("exec",f.names["cloud"],"sh","-ec",'printf X | dd of="'+archive+'" bs=1 count=1 conv=notrunc 2>/dev/null')
        code,headers,_=f.request(f.admin_origin,"/api/login",{"key":f.key},{"X-Alera-Admin":"1","Origin":f.admin_origin})
        require(code==200,"test API login failed")
        cookie=headers.get("Set-Cookie","").split(";",1)[0]
        headers={"X-Alera-Admin":"1","Origin":f.admin_origin,"Cookie":cookie}
        code,_,_=f.request(f.admin_origin,"/api/backups/action",{"action":"verify","id":second,"confirmation":"VERIFY"},headers)
        require(code>=400,"corrupted archive accepted")
        require(inventory()["completedCount"]==2,"failed verification removed existing archives")
        code,_,_=f.request(f.admin_origin,"/api/backups/action",{"action":"restore","id":first,"confirmation":"RESTORE NEW"},headers)
        require(code==403,"web restore not blocked")
        passed("tampered archive rejected, archives preserved, direct restore blocked")
        context.close();browser.close()


def main():
    p=argparse.ArgumentParser()
    p.add_argument("cloud_image");p.add_argument("proxy_image")
    args=p.parse_args()
    engine=shutil.which("wslc") or shutil.which("docker")
    require(engine is not None,"WSLC or Docker required")
    f=BackupFixture(engine,args.cloud_image,args.proxy_image)
    try:smoke(f)
    except Exception:
        if f.names["admin"] in f.started:
            result=f.cmd("exec",f.names["admin"],"alera-cloud","private","backups",check=False)
            print("Inventory diagnostic:",result.returncode,result.stderr.decode("utf-8",errors="replace")[-1500:],flush=True)
            listing=f.cmd("exec",f.names["admin"],"sh","-ec","find /var/lib/alera-pg-backups -maxdepth 3 -printf '%m %y %f\\n'",check=False)
            print("Backup permissions:",listing.stdout.decode("utf-8",errors="replace")[-2500:],flush=True)
        for role in ("cloud","admin"):
            if f.names[role] in f.started:
                result=f.cmd("logs",f.names[role],check=False)
                print("Fixture",role,"log:",(result.stdout+result.stderr).decode("utf-8",errors="replace").replace(f.key,"[redacted]")[-2500:],flush=True)
        raise
    finally:f.close()
    print("PRIVATE_POSTGRES_BACKUP_CONTAINER_SMOKE_OK",flush=True)


if __name__=="__main__":
    main()
