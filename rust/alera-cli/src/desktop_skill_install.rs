//! Native local bridge for Classic's existing Host installer. Only fixed
//! skill identifiers and runner choices are admitted, with no arbitrary command.
use crate::runtime_host_client::RuntimeHostRpcClient;
use serde_json::{json,Value};

fn invalid()->String{"Skill installation result unavailable; inspect the installation before retrying".into()}

fn project(skill:&str,value:&Value)->Result<Value,String>{
    let success=value["succeeded"].as_bool().ok_or_else(invalid)?;
    let rows=value["attempts"].as_array().filter(|rows|(1..=2).contains(&rows.len())).ok_or_else(invalid)?;
    let mut attempts=Vec::new();
    for row in rows {
        let runner=row["runner"].as_str().filter(|r|matches!(*r,"npx"|"bunx")).ok_or_else(invalid)?;
        let code=row["exitCode"].as_i64().filter(|v|i32::try_from(*v).is_ok()).ok_or_else(invalid)?;
        let missing=row["runnerMissing"].as_bool().ok_or_else(invalid)?;
        let output=row["output"].as_str().filter(|s|s.len()<=4096).ok_or_else(invalid)?;
        let output:String=output.chars().filter(|c|!c.is_control()||matches!(*c,'\r'|'\n'|'\t')).collect();
        attempts.push(json!({"runner":runner,"exitCode":code,"runnerMissing":missing,"output":output}));
    }
    if (attempts.last().and_then(|a|a["exitCode"].as_i64())==Some(0))!=success{return Err(invalid());}
    let warnings=if success&&skill=="orchestration"{
        value["hookWarnings"].as_array().filter(|rows|rows.len()<=128).map(|rows|rows.len())
    }else{None};
    Ok(json!({"skill":skill,"succeeded":success,"attempts":attempts,"hookWarningCount":warnings}))
}
pub(super) async fn run(client:&mut RuntimeHostRpcClient,skill:&str,runner:&str)->Result<Value,String>{
    if !matches!(skill,"cli"|"orchestration"|"agentProfiles")||!matches!(runner,"auto"|"npx"|"bunx"){return Err(invalid());}
    let value=client.request_value_with_deadline("agentSkill.install",&json!({"operationId":uuid::Uuid::new_v4().to_string(),"skill":skill,"runner":runner}),180_000).await.map_err(|_|invalid())?;
    project(skill,&value)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn projects_attempts_and_hook_status_without_arbitrary_fields(){
        let value=json!({"succeeded":true,"summary":"not forwarded","attempts":[{"runner":"npx","exitCode":0,"runnerMissing":false,"output":"done"}],"hookWarnings":["warning"],"unrelated":"not forwarded"});
        let result=project("orchestration",&value).unwrap();
        assert_eq!(result["hookWarningCount"],1);
        assert_eq!(result["attempts"][0]["exitCode"],0);
        assert!(result.get("summary").is_none()&&result.get("unrelated").is_none());
        assert_eq!(project("cli",&value).unwrap()["hookWarningCount"],Value::Null);
    }
    #[test]
    fn rejects_inconsistent_success(){
        let value=json!({"succeeded":true,"attempts":[{"runner":"npx","exitCode":1,"runnerMissing":false,"output":"failed"}]});
        assert!(project("cli",&value).is_err());
    }
}
