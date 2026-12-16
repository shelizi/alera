"""Independent one-shot offline maintenance with all shared services stopped.
Uses real Linux containers matching Compose volume roles. WSLC has no Compose
daemon API; private_compose_config_smoke.py separately verifies actual models.
"""
import argparse
import json
import shutil
from private_web_admin_container_smoke import Fixture
from private_postgres_restore_container_smoke import browser_login
from private_web_admin_smoke import api, require, passed
from playwright.sync_api import sync_playwright

class FencedFixture(Fixture):
    def __init__(self,engine,cloud_image,proxy_image):
        super().__init__(engine,cloud_image,proxy_image,False)
        self.base_env["ALERA_PRIVATE_MAINTENANCE_FENCE"]="1"
    def maintenance(self,*args,check=True):
        env=dict(self.base_env)
        for key in ("ALERA_SIGNING_SEED_B64URL_FILE","ALERA_SIGNING_KEY_ID","ALERA_PUBLIC_BASE_URL"):
            env.pop(key,None)
        # This one-shot container never joins cloud's namespace or publishes
        # ports. Writable protected state, database and read-only input mounts.
        return self.cmd("run","--rm","--pull","never","--user","65532:65532",
            "--cap-drop","ALL",*self.admin_mounts(),*self.env_args(env),self.cloud_image,"private",*args,check=check)
    def prepare(self):
        super().prepare()
        self.maintenance("maintenance-init")
    def remove_role(self,role):
        name=self.names[role]
        self.cmd("stop",name,check=False)
        self.cmd("rm",name,check=False)
        require(self.cmd("inspect",name,check=False).returncode!=0,"role cleanup failed")
        self.started.remove(name)

def smoke(f):
    f.prepare();f.start()
    with sync_playwright() as pw:
        browser=pw.chromium.launch(headless=True,args=["--ignore-certificate-errors-spki-list="+f.pin])
        context=browser.new_context(viewport={"width":390,"height":844})
        page=context.new_page()
        page.set_default_timeout(30000)
        browser_login(page,f)
        api(page,"backups/action",{"action":"create","confirmation":"BACKUP"})
        backup=api(page,"backups")["manual"][0]["id"]
        job=api(page,"maintenance",{"request":{"kind":"restore","backupId":backup},"expectedJobId":None,"confirmation":"QUEUE OFFLINE"})
        args=("maintenance-run",job["id"],"confirm-offline-backed-up")
        require(json.loads(f.maintenance("maintenance-status").stdout)["offlineAvailable"] is False,"live processes missing maintenance fence")
        require(f.maintenance(*args,check=False).returncode!=0,"live database maintenance accepted")
        passed("independent helper cannot run maintenance while Relay and Admin are live")
        f.remove_role("admin-proxy")
        f.remove_role("admin")
        require(f.maintenance(*args,check=False).returncode!=0,"maintenance accepted while Relay remains live")
        passed("shared read-only Relay state lock independently blocks exclusive job")
        f.remove_role("proxy")
        f.remove_role("cloud")
        require(json.loads(f.maintenance("maintenance-status").stdout)["offlineAvailable"] is True,"fence not released after shutdown")
        report=json.loads(f.maintenance(*args).stdout)
        require(report["stage"]=="prepared" and report["sourceBackupCreated"],"offline helper restore failed")
        require(report["report"]["restore"]["accounts"]==1,"candidate account inventory mismatch")
        require(f.maintenance(*args,check=False).returncode!=0,"completed job replay accepted")
        require(json.loads(f.maintenance("maintenance-job-status").stdout)["job"]["stage"]=="prepared","persistent job missing")
        passed("all shared services removed; independent Linux helper creates verified candidate and blocks replay")
        context.close();browser.close()

def main():
    p=argparse.ArgumentParser();p.add_argument("cloud_image");p.add_argument("proxy_image")
    a=p.parse_args()
    engine=shutil.which("wslc") or shutil.which("docker")
    require(engine is not None,"WSLC or Docker required")
    f=FencedFixture(engine,a.cloud_image,a.proxy_image)
    try:smoke(f)
    finally:f.close()
    print("PRIVATE_OFFLINE_CONTAINER_SMOKE_OK",flush=True)

if __name__=="__main__":main()
