//! Existing local automation catalog and approved-state operations.
use crate::runtime_host_client::RuntimeHostRpcClient;
use serde_json::{json, Value};
use std::io::Read;
use alera_core::runtime::{AutomationDefinition,AutomationState,AutomationActor,AutomationActorKind,AutomationSchedule,AutomationTarget};

fn invalid()->String{"Automation operation unavailable or changed; refresh first".into()}
fn valid_id(s:&str)->bool{
    !s.is_empty()&&s.len()<=128&&s.as_bytes()[0].is_ascii_alphanumeric()
        &&s.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_'|b'.'))
}
fn string(v:&Value,key:&str,max:usize)->Option<String>{
    v[key].as_str().map(|s|s.chars().filter(|c|!c.is_control()||matches!(c,'\n'|'\t')).take(max).collect())
}
fn catalog_row(v:&Value)->Option<Value>{
    let id=v["id"].as_str().filter(|s|valid_id(s))?;
    let state=v["state"].as_str().filter(|s|matches!(*s,"draft"|"active"|"paused"|"blocked"|"archived"|"trashed"))?;
    let revision=v["revision"].as_i64().filter(|n|*n>=0)?;
    let approved=v["approvedRevision"].as_i64();
    let updated=v["updatedAt"].as_str().filter(|s|chrono::DateTime::parse_from_rfc3339(s).is_ok())?;
    let schedule=v["schedule"].as_object()?;
    let target=v["target"].as_object()?;
    let schedule_kind=if schedule.contains_key("recurring"){"Recurring"}else if schedule.contains_key("oneTime"){"One-time"}else{return None;};
    let target_kind=if target.contains_key("existingTab"){"Existing tab"}else if target.contains_key("freshTab"){"Fresh tab"}else if target.contains_key("managedWorkspace"){"Managed workspace"}else{return None;};
    Some(json!({"id":id,"name":string(v,"name",256)?,"description":string(v,"description",512).unwrap_or_default(),
        "state":state,"revision":revision,"approved":approved==Some(revision),"updatedAt":updated,
        "scheduleKind":schedule_kind,"targetKind":target_kind,"circuitOpened":v["circuitOpened"].as_bool().unwrap_or(false)}))
}

// Explicit owner-authored configuration only; actor, approval, revision and
// timestamps are managed by the existing Host, never by the editor.
const EDIT_FIELDS:&[&str]=&["name","slug","description","projectId","tagIds","promptTemplate","schedule","target",
    "setupPolicy","cleanupPolicy","overlapPolicy","queueCap","inactivityTimeoutSeconds","heartbeatIntervalSeconds",
    "misfireGraceSeconds","misfirePolicy","retryMaxAttempts","retryBackoffSeconds","circuitFailureThreshold",
    "circuitOpenSeconds","precheck","notifyOnSuccess"];

fn editable_document(row:&Value)->Option<Value>{
    let mut doc=serde_json::Map::new();
    for key in EDIT_FIELDS{if let Some(value)=row.get(*key){doc.insert((*key).into(),value.clone());}}
    let prompt=doc.get("promptTemplate")?.as_str()?;
    if prompt.len()>128*1024||serde_json::to_vec(&doc).ok()?.len()>512*1024{return None;}
    Some(Value::Object(doc))
}
fn read_document()->Result<Value,String>{
    let mut data=Vec::new();
    std::io::stdin().take(512*1024+1).read_to_end(&mut data).map_err(|_|invalid())?;
    if data.len()>512*1024{return Err(invalid());}
    let value:Value=serde_json::from_slice(&data).map_err(|_|invalid())?;
    if !value.is_object(){return Err(invalid());}
    Ok(value)
}
fn apply_document(previous:Option<&AutomationDefinition>,document:&Value)->Result<AutomationDefinition,String>{
    let fields=document.as_object().ok_or_else(invalid)?;
    if fields.keys().any(|k|!EDIT_FIELDS.contains(&k.as_str())){return Err(invalid());}
    for field in ["name","slug","promptTemplate"]{
        let max=if field=="promptTemplate"{128*1024}else{256};
        if !fields.get(field).and_then(Value::as_str).is_some_and(|s|!s.trim().is_empty()&&s.len()<=max){return Err(invalid());}
    }
    let schedule:AutomationSchedule=serde_json::from_value(document["schedule"].clone()).map_err(|_|invalid())?;
    alera_core::runtime::validate_schedule(&schedule).map_err(|_|invalid())?;
    alera_core::runtime::validate_prompt_template(document["promptTemplate"].as_str().ok_or_else(invalid)?).map_err(|_|invalid())?;
    let target:AutomationTarget=serde_json::from_value(document["target"].clone()).map_err(|_|invalid())?;
    let valid=match &target{
        AutomationTarget::ExistingTab{workspace_id,tab_id,conversation_id}=>valid_id(workspace_id)&&valid_id(tab_id)&&conversation_id.as_ref().is_some_and(|s|!s.trim().is_empty()&&s.len()<=512),
        AutomationTarget::FreshTab{workspace_id,agent_profile_id}=>valid_id(workspace_id)&&valid_id(agent_profile_id),
        AutomationTarget::ManagedWorkspace{source_workspace_id,source_branch,name_template,agent_profile_id}=>
            valid_id(source_workspace_id)&&valid_id(agent_profile_id)&&!source_branch.trim().is_empty()&&!source_branch.starts_with('-')&&source_branch.len()<=512&&!name_template.trim().is_empty()&&name_template.len()<=512,
    };
    if !valid{return Err(invalid());}
    let actor=AutomationActor{kind:AutomationActorKind::LocalCli,id:None,label:None};
    let now=chrono::Utc::now();
    let mut raw=if let Some(old)=previous{
        if !old.state.is_editable(){return Err(invalid());}
        serde_json::to_value(old).map_err(|_|invalid())?
    }else{json!({"id":uuid::Uuid::new_v4().to_string(),"state":"draft","revision":0,"approvedRevision":null,
        "createdAt":now,"updatedAt":now,"createdBy":actor,"modifiedBy":actor})};
    for (key,value) in fields{raw[key]=value.clone();}
    let mut result:AutomationDefinition=serde_json::from_value(raw).map_err(|_|invalid())?;
    // The Host's material fingerprint still owns revision/approval invalidation.
    if previous.is_none(){result.state=AutomationState::Draft;result.approved_revision=None;}
    Ok(result)
}
async fn save(client:&mut RuntimeHostRpcClient,id:Option<&str>,revision:Option<i64>,updated:Option<&str>)->Result<Value,String>{
    let document=read_document()?;
    let old=if let Some(id)=id{
        if !valid_id(id){return Err(invalid());}
        let response=client.request_value("automation.show",&json!({"id":id})).await.map_err(|_|invalid())?;
        let row=catalog_row(&response["automation"]).ok_or_else(invalid)?;
        if row["id"]!=id||row["revision"].as_i64()!=revision||row["updatedAt"].as_str()!=updated||revision.is_none()||updated.is_none(){return Err(invalid());}
        Some(serde_json::from_value::<AutomationDefinition>(response["automation"].clone()).map_err(|_|invalid())?)
    }else{
        if revision.is_some()||updated.is_some(){return Err(invalid());}None
    };
    let definition=apply_document(old.as_ref(),&document)?;
    let id=definition.id.clone();
    let request=json!({"automation":definition,"expectedRevision":revision,"expectedUpdatedAt":updated,
        "expectedState":old.as_ref().map(|d|d.state.as_str())});
    let saved=client.request_value("automation.upsert",&request).await.map_err(|_|invalid())?;
    let expected=revision.unwrap_or(0).checked_add(1).ok_or_else(invalid)?;
    if saved["id"]!=id||saved["revision"].as_i64()!=Some(expected)||old.is_none()&&saved["state"]!="draft"{return Err(invalid());}
    let after=show(client,&id).await?;
    if after["automation"]["revision"].as_i64()!=Some(expected){return Err(invalid());}
    Ok(after)
}

fn detail_projection(v:&Value)->Option<Value>{
    let row=catalog_row(&v["automation"])?;
    let mut runs=Vec::new();let mut audit=Vec::new();let mut occurrences=Vec::new();
    for run in v["runs"].as_array()?.iter().take(100){
        if run["automationId"]!=row["id"]{return None;}
        runs.push(json!({"number":run["number"].as_i64()?,"status":string(run,"status",64)?,
            "trigger":string(run,"trigger",64)?,"scheduledAt":string(run,"scheduledAt",64)?,
            "finishedAt":string(run,"finishedAt",64),"summary":string(run,"summary",512),"error":string(run,"error",512)}));
    }
    for event in v["audit"].as_array()?.iter().take(100){
        audit.push(json!({"action":string(event,"action",64)?,"createdAt":string(event,"createdAt",64)?,
            "revision":event["revision"].as_i64(),"actorKind":event["actor"]["kind"].as_str().unwrap_or("unknown")}));
    }
    for item in v["occurrences"].as_array()?.iter().take(6){
        occurrences.push(json!({"scheduledAt":string(item,"scheduledAt",64)?,"localTime":string(item,"localTime",128)?}));
    }
    // Deliberately do not return run rendered prompts, command output,
    // credentials, session identity or arbitrary policy/audit payloads.
    Some(json!({"automation":row,"runs":runs,"audit":audit,"occurrences":occurrences,
        "prompt":string(&v["automation"],"promptTemplate",8192).unwrap_or_default(),
        "promptTruncated":v["automation"]["promptTemplate"].as_str().is_some_and(|s|s.chars().count()>8192),
        "definition":editable_document(&v["automation"])}))
}
async fn show(client:&mut RuntimeHostRpcClient,id:&str)->Result<Value,String>{
    let value=client.request_value("automation.show",&json!({"id":id})).await.map_err(|_|invalid())?;
    let projected=detail_projection(&value).ok_or_else(invalid)?;
    if projected["automation"]["id"]!=id{return Err(invalid());}
    Ok(projected)
}
fn reviewed_change(row:&Value,operation:&str,revision:Option<i64>,updated:Option<&str>)->bool{
    row["revision"].as_i64()==revision&&revision.is_some()&&row["updatedAt"].as_str()==updated&&updated.is_some()
        && match operation{
            "approve"=>matches!(row["state"].as_str(),Some("draft"|"paused"|"blocked"))&&row["approved"]!=true&&row["circuitOpened"]!=true,
            "runNow"=>matches!(row["state"].as_str(),Some("draft"|"active"|"paused"|"blocked"))&&row["circuitOpened"]!=true,
            "trash"=>matches!(row["state"].as_str(),Some("draft"|"active"|"paused"|"blocked")),
            "restore"=>row["state"]=="trashed",
            "pause"=>row["state"]=="active",
            "resume"=>matches!(row["state"].as_str(),Some("paused"|"draft"))&&row["approved"]==true&&row["circuitOpened"]!=true,
            _=>false
        }
}
fn manual_payload(row:&Value,options:&Value)->Result<Value,String>{
    let map=options.as_object().ok_or_else(invalid)?;
    if map.len()!=3||map.keys().any(|k|!matches!(k.as_str(),"precheck"|"overlap"|"mode")){return Err(invalid());}
    let precheck=options["precheck"].as_bool().ok_or_else(invalid)?;
    let overlap=options["overlap"].as_str().filter(|s|matches!(*s,"skip"|"queue"|"runLatestOnce"|"forceParallel")).ok_or_else(invalid)?;
    let mode=options["mode"].as_str().filter(|s|matches!(*s,"approved"|"draftTest"|"exactRevision")).ok_or_else(invalid)?;
    if row["circuitOpened"]==true||!matches!(row["state"].as_str(),Some("draft"|"active"|"paused"|"blocked"))
        ||mode=="approved"&&(row["state"]!="active"||row["approved"]!=true){return Err(invalid());}
    let mut payload=json!({"id":row["id"],"expectedRevision":row["revision"],"expectedUpdatedAt":row["updatedAt"],"expectedState":row["state"],
        "precheck":precheck,"overlap":overlap,"draftTest":mode=="draftTest"});
    // Preserve the Classic distinction: one-off approval is not persistent
    // approval, and a draft test remains a draft test in the Host audit.
    if mode=="exactRevision"{payload["revision"]=row["revision"].clone();}
    Ok(payload)
}
async fn manual_run(client:&mut RuntimeHostRpcClient,before:&Value)->Result<Value,String>{
    if !before["definition"].is_object(){return Err(invalid());}
    let options=read_document()?;
    let row=&before["automation"];
    let payload=manual_payload(row,&options)?;
    let id=row["id"].as_str().ok_or_else(invalid)?;
    let run=client.request_value("automation.runNow",&payload).await
        .map_err(|_|"Run outcome unconfirmed; refresh run history before retrying".to_owned())?;
    if run["automationId"]!=id||run["number"].as_i64().is_none()||run["status"].as_str().is_none(){return Err(invalid());}
    let mut after=show(client,id).await?;
    after["manualRun"]=json!({"number":run["number"],"status":string(&run,"status",64).ok_or_else(invalid)?});
    Ok(after)
}

pub(super) async fn run(client:&mut RuntimeHostRpcClient,operation:&str,id:Option<&str>,revision:Option<i64>,updated:Option<&str>,include_trashed:bool)->Result<Value,String>{
    if operation=="save"{return save(client,id,revision,updated).await;}
    if operation=="list"{
        let value=client.request_value("automation.list",&json!({"includeTrashed":include_trashed})).await.map_err(|_|invalid())?;
        let items=value["items"].as_array().ok_or_else(invalid)?;
        let rows=items.iter().take(200).map(catalog_row).collect::<Option<Vec<_>>>().ok_or_else(invalid)?;
        return Ok(json!({"items":rows,"total":items.len()}));
    }
    let id=id.filter(|s|valid_id(s)).ok_or_else(invalid)?;
    let before=show(client,id).await?;
    if operation=="show"{return Ok(before);}
    if !reviewed_change(&before["automation"],operation,revision,updated){return Err(invalid());}
    if operation=="runNow"{return manual_run(client,&before).await;}
    if operation=="approve"&&before["definition"].is_null(){return Err(invalid());}
    let request=match operation{"pause"=>"automation.pause","resume"=>"automation.resume","approve"=>"automation.approve","trash"=>"automation.trash","restore"=>"automation.restore",_=>return Err(invalid())};
    let mut payload=json!({"id":id,"expectedRevision":revision,"expectedUpdatedAt":updated,
        "expectedState":before["automation"]["state"]});
    if operation=="pause"{payload["activeRuns"]=json!("continue-active");}
    if operation=="approve"{payload["revision"]=json!(revision);}
    let changed=client.request_value(request,&payload).await.map_err(|_|invalid())?;
    let expected=match operation{"pause"=>"paused","trash"=>"trashed","restore"=>"draft",_=>"active"};
    if changed["id"]!=id||changed["state"]!=expected||changed["revision"].as_i64()!=revision{return Err(invalid());}
    let after=show(client,id).await?;
    if after["automation"]["state"]!=expected||after["automation"]["revision"].as_i64()!=revision||operation=="approve"&&after["automation"]["approved"]!=true{return Err(invalid());}
    Ok(after)
}
#[cfg(test)]
mod tests{
    use super::*;
    fn fixture()->Value{json!({"id":"automation-1","name":"Review","description":"Fixture","state":"paused","revision":2,"approvedRevision":2,"updatedAt":"2026-12-06T00:00:00Z","schedule":{"recurring":{}},"target":{"freshTab":{}},"circuitOpened":false})}
    #[test]fn only_reviewed_approved_revision_may_resume(){
        let row=catalog_row(&fixture()).unwrap();
        assert!(reviewed_change(&row,"resume",Some(2),Some("2026-12-06T00:00:00Z")));
        assert!(!reviewed_change(&row,"resume",Some(1),Some("2026-12-06T00:00:00Z")));
        assert!(!reviewed_change(&row,"resume",Some(2),Some("2026-12-05T00:00:00Z")));
        let mut v=fixture();v["approvedRevision"]=json!(1);
        assert!(!reviewed_change(&catalog_row(&v).unwrap(),"resume",Some(2),Some("2026-12-06T00:00:00Z")));
    }
    #[test]fn draft_creation_and_edit_preserve_policy_and_approval_authority(){
        let doc=json!({"name":"Fixture","slug":"fixture","promptTemplate":"Review changes","schedule":{"recurring":{"cron":"0 9 * * 1-5","timezone":"UTC"}},"target":{"freshTab":{"workspace_id":"workspace-1","agent_profile_id":"profile-1"}}});
        let first=apply_document(None,&doc).unwrap();
        assert_eq!(first.state,AutomationState::Draft);
        assert_eq!(first.approved_revision,None);
        let mut old=first;old.queue_cap=4;old.revision=7;
        let mut doc=doc;doc["name"]=json!("Changed");
        let changed=apply_document(Some(&old),&doc).unwrap();
        assert_eq!(changed.id,old.id);assert_eq!(changed.queue_cap,4);assert_eq!(changed.revision,7);
        doc["state"]=json!("active");assert!(apply_document(None,&doc).is_err());
    }
    #[test]fn manual_options_are_explicit_and_preserve_audit_mode(){
        let mut row=catalog_row(&fixture()).unwrap();
        let opts=json!({"precheck":true,"overlap":"queue","mode":"approved"});
        assert!(manual_payload(&row,&opts).is_err());
        row["state"]=json!("active");
        let payload=manual_payload(&row,&opts).unwrap();
        assert_eq!(payload["precheck"],true);assert_eq!(payload["overlap"],"queue");assert!(payload.get("revision").is_none());
        row["state"]=json!("draft");row["approved"]=json!(false);
        for overlap in ["skip","queue","runLatestOnce","forceParallel"]{
            let test=manual_payload(&row,&json!({"precheck":false,"overlap":overlap,"mode":"draftTest"})).unwrap();
            assert_eq!(test["draftTest"],true);assert!(test.get("revision").is_none());
            let exact=manual_payload(&row,&json!({"precheck":true,"overlap":overlap,"mode":"exactRevision"})).unwrap();
            assert_eq!(exact["revision"],2);assert_eq!(exact["draftTest"],false);
        }
        assert!(manual_payload(&row,&json!({"precheck":true,"overlap":"bad","mode":"draftTest"})).is_err());
        row["state"]=json!("trashed");
        assert!(manual_payload(&row,&json!({"precheck":true,"overlap":"skip","mode":"draftTest"})).is_err());
        assert!(reviewed_change(&row,"restore",Some(2),Some("2026-12-06T00:00:00Z")));
    }
    #[test]fn detail_projection_does_not_forward_execution_identity(){
        let mut row=fixture();row["promptTemplate"]=json!("Review changes");
        let d=detail_projection(&json!({"automation":row,"runs":[{"automationId":"automation-1","number":1,"status":"success","trigger":"manual","scheduledAt":"2026-12-06T00:00:00Z","targetIdentity":{"sessionId":"not returned"},"renderedPrompt":"not returned"}],"audit":[],"occurrences":[]})).unwrap();
        assert_eq!(d["runs"][0]["status"],"success");
        assert!(d["runs"][0].get("targetIdentity").is_none());
        assert!(d["runs"][0].get("renderedPrompt").is_none());
    }
}
