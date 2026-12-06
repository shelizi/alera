//! Native Remote Hosts pane backed by Classic's existing local Host RPCs.
use alera_core::runtime::{SshTarget,SshAuthKind,SshBootstrapStatus};
use serde_json::{Value,json};
use crate::{runtime_host_client::RuntimeHostRpcClient,ssh_bootstrap::SshTargetBootstrapPlan};
use std::io::Read;

fn invalid()->String{"Remote host settings unavailable or changed; refresh and retry".into()}
fn field<'a>(v:&'a Value,key:&str,max:usize)->Result<&'a str,String>{
    v[key].as_str().map(str::trim).filter(|s|!s.is_empty()&&s.len()<=max&&!s.chars().any(char::is_control)).ok_or_else(invalid)
}
fn optional(v:&Value,key:&str,max:usize)->Result<Option<String>,String>{
    if v[key].is_null(){Ok(None)}else{Ok(Some(field(v,key,max)?.to_owned()))}
}
fn id_valid(id:&str)->bool{
    !id.is_empty()&&id.len()<=128&&id.as_bytes()[0].is_ascii_alphanumeric()&&id.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_'|b'.'))
}
fn host_valid(host:&str)->bool{
    if host.parse::<std::net::IpAddr>().is_ok(){return true;}
    !host.starts_with('-')&&!host.ends_with('-')&&host.split('.').all(|part|!part.is_empty()&&part.len()<=63&&part.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_')))
}
fn list_projection(value:Value)->Result<Vec<SshTarget>,String>{
    let targets:Vec<SshTarget>=serde_json::from_value(value).map_err(|_|invalid())?;
    let mut ids=std::collections::HashSet::new();
    if targets.len()>256||targets.iter().any(|t|!id_valid(&t.id)||!ids.insert(t.id.clone())||!(1..=65535).contains(&t.port)){return Err(invalid());}
    Ok(targets)
}
async fn targets(client:&mut RuntimeHostRpcClient)->Result<Vec<SshTarget>,String>{
    list_projection(client.request_value("sshTarget.list",&json!({})).await.map_err(|_|invalid())?)
}
fn snapshot(rows:Vec<SshTarget>,plan:Option<Value>,selected:Option<&str>)->Value{
    // Never print raw SSH errors or unrelated Host data. State and version are
    // enough to display status; detailed errors remain in the existing Host log.
    let rows=rows.into_iter().map(|mut row|{row.last_error=None;row.last_status=None;row}).collect::<Vec<_>>();
    json!({"targets":rows,"plan":plan,"selectedId":selected})
}
fn current<'a>(rows:&'a[SshTarget],request:&Value)->Result<&'a SshTarget,String>{
    let id=field(request,"id",128)?;
    let expected=field(request,"expectedUpdatedAt",64)?;
    let observed=chrono::DateTime::parse_from_rfc3339(expected).map_err(|_|invalid())?;
    rows.iter().find(|row|row.id==id&&row.updated_at==observed.with_timezone(&chrono::Utc)).ok_or_else(invalid)
}
fn editable_target(request:&Value,previous:Option<&SshTarget>)->Result<SshTarget,String>{
    let alias=field(request,"alias",256)?.to_owned();
    let host=field(request,"host",253)?.to_owned();
    let username=field(request,"username",128)?.to_owned();
    if !host_valid(&host)||username.starts_with('-')||!username.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_'|b'.'|b'@')){return Err(invalid());}
    let port=request["port"].as_i64().filter(|v|(1..=65535).contains(v)).ok_or_else(invalid)?;
    let platform=optional(request,"platform",16)?;
    let arch=optional(request,"arch",16)?;
    if platform.as_deref().is_some_and(|v|!matches!(v,"windows"|"linux"|"macos"))||arch.as_deref().is_some_and(|v|!matches!(v,"x64"|"arm64")){return Err(invalid());}
    let auth_kind=match request["authKind"].as_str(){
        Some("agent")=>SshAuthKind::Agent,
        Some("key")=>SshAuthKind::Key,
        Some("password") if previous.is_some_and(|p|p.auth_kind==SshAuthKind::Password)=>SshAuthKind::Password,
        _=>return Err(invalid())
    };
    let install_dir=optional(request,"installDir",1024)?;
    let now=chrono::Utc::now();
    let mut row=previous.cloned().unwrap_or_else(||SshTarget{id:format!("ssh-{}",uuid::Uuid::new_v4()),alias:String::new(),host:String::new(),port:22,username:String::new(),platform:None,arch:None,auth_kind:SshAuthKind::Agent,created_at:now,updated_at:now,last_status:None,install_dir:None,runtime_version:None,runtime_platform:None,runtime_arch:None,bootstrap_status:SshBootstrapStatus::NotInstalled,last_bootstrap_at:None,last_checked_at:None,last_error:None});
    row.alias=alias;row.host=host;row.port=port;row.username=username;row.platform=platform;row.arch=arch;row.auth_kind=auth_kind;row.install_dir=install_dir;row.updated_at=now;
    Ok(row)
}
fn input()->Result<Value,String>{
    let mut data=Vec::new();
    std::io::stdin().take(32*1024+1).read_to_end(&mut data).map_err(|_|invalid())?;
    if data.len()>32*1024{return Err(invalid());}
    let v:Value=serde_json::from_slice(&data).map_err(|_|invalid())?;
    if !v.is_object(){return Err(invalid());}Ok(v)
}
async fn plan(client:&mut RuntimeHostRpcClient,row:&SshTarget)->Result<Value,String>{
    if row.auth_kind==SshAuthKind::Password||row.bootstrap_status==SshBootstrapStatus::Installing{return Err(invalid());}
    let result=client.request_value("sshTarget.bootstrap.plan",&json!({"targetId":row.id})).await.map_err(|_|invalid())?;
    let plan:SshTargetBootstrapPlan=serde_json::from_value(result).map_err(|_|invalid())?;
    if plan.target_id!=row.id||plan.host!=row.host||plan.port!=row.port||plan.username!=row.username
        ||plan.trust!="signedArchive"||plan.artifact_source!="githubRelease"||plan.status!="planned"||plan.steps.len()>32{return Err(invalid());}
    serde_json::to_value(plan).map_err(|_|invalid())
}
pub(super) async fn run(client:&mut RuntimeHostRpcClient,operation:&str)->Result<Value,String>{
    let rows=targets(client).await?;
    if operation=="list"{return Ok(snapshot(rows,None,None));}
    let req=input()?;
    let prior=if operation=="save"&&req["id"].is_null(){None}else{Some(current(&rows,&req)?)};
    if operation=="save"{
        if prior.is_some_and(|r|r.bootstrap_status==SshBootstrapStatus::Installing){return Err(invalid());}
        let row=editable_target(&req,prior)?;
        let id=row.id.clone();
        let mut payload=serde_json::to_value(row).map_err(|_|invalid())?;
        payload["expectedUpdatedAt"]=req["expectedUpdatedAt"].clone();
        let saved=client.request_value("sshTarget.upsert",&payload).await.map_err(|_|invalid())?;
        if saved["id"]!=id{return Err(invalid());}
        return Ok(snapshot(targets(client).await?,None,Some(&id)));
    }
    let row=prior.ok_or_else(invalid)?;
    let id=row.id.clone();
    let expected=req["expectedUpdatedAt"].clone();
    match operation{
        "remove" if row.bootstrap_status!=SshBootstrapStatus::Installing=>{
            client.request_value("sshTarget.remove",&json!({"id":id,"expectedUpdatedAt":expected})).await.map_err(|_|invalid())?;
            let next=targets(client).await?;
            if next.iter().any(|r|r.id==id){return Err(invalid());}
            Ok(snapshot(next,None,None))
        }
        "plan"=>{let reviewed=plan(client,row).await?;Ok(snapshot(rows,Some(reviewed),Some(&id)))}
        "bootstrap"=>{
            let reviewed=plan(client,row).await?;
            if req["plan"]!=reviewed{return Err(invalid());}
            let job=client.request_value("sshTarget.bootstrap.start",&json!({"targetId":id,"expectedUpdatedAt":expected})).await.map_err(|_|invalid())?;
            if job["targetId"]!=id||job["jobId"].as_str().is_none(){return Err(invalid());}
            Ok(snapshot(targets(client).await?,None,Some(&id)))
        }
        "cancel" if row.bootstrap_status==SshBootstrapStatus::Installing=>{
            client.request_value("sshTarget.bootstrap.cancel",&json!({"id":id,"expectedUpdatedAt":expected})).await.map_err(|_|invalid())?;
            Ok(snapshot(targets(client).await?,None,Some(&id)))
        }
        _=>Err(invalid())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn native_remote_host_fields_and_legacy_password(){
        let request=json!({"alias":"Remote","host":"192.168.1.2","username":"alera","port":22,"authKind":"agent","platform":"linux","arch":"x64","installDir":"/srv/alera"});
        let saved=editable_target(&request,None).unwrap();
        assert_eq!(saved.port,22);
        assert_eq!(saved.install_dir.as_deref(),Some("/srv/alera"));
        let mut invalid=request.clone();invalid["host"]=json!("-oProxyCommand");assert!(editable_target(&invalid,None).is_err());
        let mut invalid=request.clone();invalid["authKind"]=json!("password");assert!(editable_target(&invalid,None).is_err());
        let mut legacy=saved;legacy.auth_kind=SshAuthKind::Password;assert!(editable_target(&invalid,Some(&legacy)).is_ok());
    }
}
