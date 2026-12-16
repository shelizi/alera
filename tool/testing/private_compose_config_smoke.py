"""Validate actual Compose merged models without a daemon or production env.
Run from the repository with Docker Compose installed, or use the isolated
official docker:27-cli image through WSLC (no Docker socket mounted).
"""
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile

ROOT=Path(__file__).resolve().parents[2]/"cloud"
BASE="docker-compose.private.yml"
HTTPS="docker-compose.private.https.yml"
ADMIN="docker-compose.private.admin.yml"
PG="docker-compose.private.postgres.yml"
PG_ADMIN="docker-compose.private.admin.postgres.yml"
BACKUP="docker-compose.private.postgres-backups.yml"
ADMIN_BACKUP="docker-compose.private.admin.postgres-backups.yml"
FILES=(BASE,HTTPS,ADMIN,PG,PG_ADMIN,BACKUP,ADMIN_BACKUP)
ENV={
    "ALERA_PRIVATE_DOMAIN":"relay.fixture.invalid",
    "ALERA_PRIVATE_LISTEN_IP":"127.0.0.1",
    "ALERA_PRIVATE_ALLOWED_CIDRS":"127.0.0.1/32",
    "ALERA_WEB_ADMIN_DOMAIN":"admin.fixture.invalid",
    "ALERA_PRIVATE_MAINTENANCE_FENCE":"1",
    "ALERA_WEB_ADMIN_TARGET_POSTGRES_URL_FILE":"/run/secrets/alera-admin/target-postgres-url",
    "ALERA_WEB_ADMIN_TARGET_SQLITE_PATH":"/var/lib/alera-admin/target.sqlite",
    "ALERA_WEB_ADMIN_RESTORE_POSTGRES_URL_FILE":"/run/secrets/alera-admin/restore-postgres-url",
}

def config(files):
    args=["--profile","maintenance"]
    for name in files:args+=["-f",name]
    args+=["config","--format","json"]
    docker=shutil.which("docker")
    if docker:
        env={k:v for k,v in os.environ.items() if not k.startswith(("ALERA_","COMPOSE_","DATABASE_"))}
        env.update(ENV)
        # Empty explicit env file: never load the deployment host's .env.
        import tempfile
        with tempfile.NamedTemporaryFile() as empty:
            result=subprocess.run([docker,"compose","--env-file",empty.name,*args],cwd=ROOT,env=env,capture_output=True,timeout=30)
    else:
        engine=shutil.which("wslc")
        if not engine:raise RuntimeError("Docker Compose or WSLC required")
        data=io.BytesIO()
        with tarfile.open(fileobj=data,mode="w") as archive:
            for name in FILES:archive.add(ROOT/name,arcname=name)
        env_args=[arg for k,v in ENV.items() for arg in ("--env",k+"="+v)]
        result=subprocess.run([engine,"run","--rm","--interactive","--pull","never",*env_args,
            "--entrypoint","sh","docker:27-cli","-ec",
            'mkdir /fixture; tar -xf - -C /fixture; cd /fixture; docker compose "$@"',
            "compose-config",*args],input=data.getvalue(),capture_output=True,timeout=45)
    if result.returncode:
        raise RuntimeError("Compose config failed: "+result.stderr.decode(errors="replace")[-2000:])
    return json.loads(result.stdout)

def check(ok,message):
    if not ok:raise RuntimeError(message)

def volume(service,target):
    return next(v for v in service["volumes"] if v["target"]==target)

def smoke():
    matrices=(
        ("SQLite",(BASE,)),
        ("SQLite HTTPS",(BASE,HTTPS)),
        ("SQLite Admin",(BASE,ADMIN)),
        ("SQLite HTTPS Admin",(BASE,HTTPS,ADMIN)),
        ("PostgreSQL",(BASE,PG)),
        ("PostgreSQL Admin",(BASE,PG,ADMIN,PG_ADMIN)),
        ("PostgreSQL backups",(BASE,PG,BACKUP)),
        ("PostgreSQL HTTPS Admin backups",(BASE,PG,HTTPS,ADMIN,PG_ADMIN,BACKUP,ADMIN_BACKUP)),
    )
    for label,files in matrices:
        services=config(files)["services"]
        cloud=services["cloud"]
        check(cloud["environment"]["DATABASE_DRIVER"]==("postgres" if PG in files else "sqlite"),"driver mismatch")
        check(not any(int(p["target"]) in (6769,6770) for p in cloud["ports"]),"Rust internal ports published")
        check(cloud.get("read_only") and "ALL" in cloud.get("cap_drop",[]),"Cloud sandbox missing")
        if BACKUP in files:
            check(cloud["build"]["target"]=="private-postgres-backup","wrong backup image")
            check(not volume(cloud,"/var/lib/alera-pg-backups").get("read_only",False),"backup storage not writable")
        if ADMIN in files:
            admin=services["web-admin"]
            helper=services["maintenance"]
            check(admin["network_mode"]=="service:cloud","Web Admin namespace changed")
            check("maintenance" in helper["profiles"] and not helper.get("depends_on") and not helper.get("ports") and not helper.get("network_mode"),"offline helper depends on live service")
            check(helper["image"]==cloud["image"]==admin["image"],"helper image differs")
            check(helper["environment"]==admin["environment"],"offline helper configuration differs")
            check(helper.get("restart")=="no" and helper.get("read_only") and "ALL" in helper.get("cap_drop",[]),"helper sandbox missing")
            check(helper["command"]==["private","maintenance-job-status"],"unsafe default maintenance action")
            check(volume(cloud,"/var/lib/alera-admin").get("read_only") and not volume(helper,"/var/lib/alera-admin").get("read_only",False),"state mount boundaries incorrect")
            check(volume(helper,"/run/secrets/alera-admin").get("read_only"),"operator secrets writable")
            check(volume(helper,"/var/lib/alera-diagnostics").get("read_only"),"diagnostics writable from offline CLI")
            check(not any(int(p["target"])==8444 and p.get("host_ip")!="127.0.0.1" for p in cloud["ports"]),"admin port exposed")
            if PG_ADMIN in files:
                check(helper["environment"]["DATABASE_DRIVER"]=="postgres" and helper["environment"]["ALERA_WEB_ADMIN_RESTORE_POSTGRES_URL_FILE"]==ENV["ALERA_WEB_ADMIN_RESTORE_POSTGRES_URL_FILE"],"PG offline target configuration missing")
                check(volume(helper,"/run/secrets/alera-db/postgres-url").get("read_only"),"PG credential mount writable")
                check(volume(helper,"/var/lib/alera-cloud").get("read_only"),"old SQLite volume writable")
            if ADMIN_BACKUP in files:
                check(not volume(helper,"/var/lib/alera-pg-backups").get("read_only",False),"maintenance backup directory not writable")
        else:
            check("maintenance" not in services,"helper not opt-in")
        print("PASS: actual Compose merged configuration:",label,flush=True)
    print("PRIVATE_COMPOSE_CONFIG_SMOKE_OK",flush=True)

if __name__=="__main__":
    smoke()
