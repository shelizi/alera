//! Reviewed local quota configuration. Only account labels, paths and
//! environment variable names are returned; no provider credential is read.
use alera_core::runtime::{RuntimeAgentQuotaSettings,RuntimeClaudeQuotaProfile,RuntimeAgentQuotaEnvironment};
use crate::runtime_host_client::RuntimeHostRpcClient;
use serde_json::{json,Value};
use std::{collections::HashSet,io::Read,path::Path};

fn invalid()->String{"Quota settings are invalid or changed; refresh and retry".into()}
fn decode(value:&Value)->Result<(i64,RuntimeAgentQuotaSettings),String>{
    let revision=value["revision"].as_i64().filter(|r|(0..i64::MAX).contains(r)).ok_or_else(invalid)?;
    let quotas=value.get("agentQuotas").filter(|v|v.is_object()).ok_or_else(invalid)?;
    let settings:RuntimeAgentQuotaSettings=serde_json::from_value(quotas.clone()).map_err(|_|invalid())?;
    if settings.claude_profiles.len()>128{return Err(invalid());}
    Ok((revision,settings))
}
fn projection(revision:i64,settings:&RuntimeAgentQuotaSettings)->Value{
    json!({"revision":revision,"claudeDefaultEnabled":settings.claude_default_enabled,
        "claudeDefaultShowInUsage":settings.claude_default_show_in_usage,
        "claudeProfiles":settings.claude_profiles,"environment":settings.environment})
}
fn bounded(value:&str,max:usize)->bool{!value.is_empty()&&value.len()<=max&&value.trim()==value&&!value.chars().any(char::is_control)}
fn valid_profile(row:&RuntimeClaudeQuotaProfile)->bool{
    bounded(&row.alias,256)&&bounded(&row.profile,1024)&&row.profile!="default"
        &&(Path::new(&row.profile).is_absolute()||
            (!row.profile.starts_with('-')&&!matches!(row.profile.as_str(),"."|"..")
                &&!row.profile.contains(['/', '\\', ':'])))
        &&row.usage_display_name.as_deref().is_none_or(|name|bounded(name,256))
}
const ENV_KEYS:[&str;5]=["kimiApiKey","zaiApiKey","zaiBaseUrl","minimaxApiKey","minimaxApiHost"];
fn valid_env_name(value:&str)->bool{
    bounded(value,128)&&value.bytes().next().is_some_and(|b|b.is_ascii_alphabetic()||b==b'_')
        &&value.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_')
}
fn apply_edit(settings:&mut RuntimeAgentQuotaSettings,edit:&Value)->Result<(),String>{
    let object=edit.as_object().ok_or_else(invalid)?;
    match edit["action"].as_str(){
        Some("profiles")=>{
            if object.keys().any(|k|!matches!(k.as_str(),"expectedRevision"|"action"|"profiles")){return Err(invalid());}
            let profiles:Vec<RuntimeClaudeQuotaProfile>=serde_json::from_value(edit["profiles"].clone()).map_err(|_|invalid())?;
            let mut aliases=HashSet::new();let mut ids=HashSet::new();
            if profiles.len()>128||profiles.iter().any(|p|!valid_profile(p)||!aliases.insert(p.alias.as_str())||!ids.insert(p.profile.as_str())){return Err(invalid());}
            settings.claude_profiles=profiles;
        }
        Some("defaultQuota"|"defaultUsage")=>{
            if object.keys().any(|k|!matches!(k.as_str(),"expectedRevision"|"action"|"enabled")){return Err(invalid());}
            let enabled=edit["enabled"].as_bool().ok_or_else(invalid)?;
            if edit["action"]=="defaultQuota"{settings.claude_default_enabled=enabled;}else{settings.claude_default_show_in_usage=enabled;}
        }
        Some("environment")=>{
            if object.keys().any(|k|!matches!(k.as_str(),"expectedRevision"|"action"|"environment")){return Err(invalid());}
            let env=edit["environment"].as_object().ok_or_else(invalid)?;
            if env.len()!=ENV_KEYS.len()||ENV_KEYS.iter().any(|key|!env.get(*key).and_then(Value::as_str).is_some_and(valid_env_name)){return Err(invalid());}
            let next:RuntimeAgentQuotaEnvironment=serde_json::from_value(edit["environment"].clone()).map_err(|_|invalid())?;
            settings.environment=next;
        }
        _=>return Err(invalid()),
    }
    Ok(())
}
fn read_edit()->Result<Value,String>{
    let mut bytes=Vec::new();
    std::io::stdin().take(256*1024+1).read_to_end(&mut bytes).map_err(|_|invalid())?;
    if bytes.len()>256*1024{return Err(invalid());}
    serde_json::from_slice(&bytes).map_err(|_|invalid())
}
pub(super) async fn run(client:&mut RuntimeHostRpcClient,edit:bool)->Result<Value,String>{
    let response=client.request_value("runtimeSettings.get",&json!({})).await.map_err(|_|invalid())?;
    let (revision,mut settings)=decode(&response)?;
    if !edit{return Ok(projection(revision,&settings));}
    let request=read_edit()?;
    if request["expectedRevision"].as_i64()!=Some(revision){return Err(invalid());}
    apply_edit(&mut settings,&request)?;
    let expected=projection(revision+1,&settings);
    let response=client.request_value("runtimeSettings.update",&json!({"expectedRevision":revision,"agentQuotas":settings})).await.map_err(|_|invalid())?;
    let (revision,settings)=decode(&response)?;
    let actual=projection(revision,&settings);
    if actual!=expected{return Err(invalid());}
    Ok(actual)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn profile_updates_preserve_other_provider_settings_and_reject_duplicates(){
        let mut settings=RuntimeAgentQuotaSettings::default();
        settings.enabled_providers=vec!["codex".into(),"claude".into()];
        let original=settings.clone();
        let row=json!({"alias":"Work","profile":"work","showInUsage":false,"usageDisplayName":"Work usage"});
        apply_edit(&mut settings,&json!({"action":"profiles","profiles":[row.clone()]})).unwrap();
        assert_eq!(settings.claude_profiles[0].usage_label(),"Work usage");
        assert!(!settings.claude_profiles[0].show_in_usage);
        let mut expected=original;expected.claude_profiles=settings.claude_profiles.clone();
        assert_eq!(settings,expected);
        assert!(apply_edit(&mut settings,&json!({"action":"profiles","profiles":[row.clone(),row]})).is_err());
        assert!(apply_edit(&mut settings,&json!({"action":"profiles","profiles":[{"alias":"Bad","profile":"../bad"}]})).is_err());
    }
    #[test]
    fn environment_is_only_variable_names_and_default_switches_are_independent(){
        let mut settings=RuntimeAgentQuotaSettings::default();
        let mut env=serde_json::to_value(&settings.environment).unwrap();
        env["kimiApiKey"]=json!("MY_KIMI_KEY");
        apply_edit(&mut settings,&json!({"action":"environment","environment":env.clone()})).unwrap();
        assert_eq!(projection(1,&settings)["environment"],env);
        env["kimiApiKey"]=json!("bad value");
        assert!(apply_edit(&mut settings,&json!({"action":"environment","environment":env})).is_err());
        apply_edit(&mut settings,&json!({"action":"defaultQuota","enabled":false})).unwrap();
        assert!(!settings.claude_default_enabled&&settings.claude_default_show_in_usage);
    }
}
