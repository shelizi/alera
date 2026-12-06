//! Narrow Classic-compatible remote speech settings. Never include a token,
 //! consent flag, raw configuration document, audio, or credentials in this projection.
use serde::{Deserialize,Serialize};
use serde_json::Value;

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct RemoteDictationConfig{
    pub base_url:Option<String>,
    pub model:Option<String>,
    pub codex_model:Option<String>,
}
impl Default for RemoteDictationConfig{
    fn default()->Self{Self{base_url:Some("https://api.openai.com/v1".into()),model:Some("gpt-4o-mini-transcribe".into()),codex_model:None}}
}

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum RemoteCredentialStatus{Missing,Matched,OtherOrigin,Unavailable}

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct RemoteDictationSnapshot{
    pub config:RemoteDictationConfig,
    pub credential:RemoteCredentialStatus,
}

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct RemoteDictationEdit{
    pub expected:RemoteDictationConfig,
    pub next:RemoteDictationConfig,
}

/// Explicit credential mutation. Deliberately no Debug implementation,
/// no secret in a snapshot and no generic settings/portable persistence.
#[derive(Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct RemoteCredentialEdit{
    pub expected:RemoteDictationConfig,
    pub expected_status:RemoteCredentialStatus,
    pub action:RemoteCredentialAction,
}

#[derive(Serialize,Deserialize)]
#[serde(tag="operation",rename_all="camelCase",deny_unknown_fields)]
pub enum RemoteCredentialAction{
    Save{token:String},
    Clear,
}
impl RemoteCredentialEdit{
    pub fn valid_shape(&self)->bool{
        self.expected.validate_shape().is_ok() && self.expected_status!=RemoteCredentialStatus::Unavailable
            && match &self.action{
                RemoteCredentialAction::Save{token}=>self.expected.base_url.is_some()&&valid_remote_token(token),
                RemoteCredentialAction::Clear=>matches!(self.expected_status,RemoteCredentialStatus::Matched|RemoteCredentialStatus::OtherOrigin),
            }
    }
}

pub fn valid_remote_token(token:&str)->bool{
    !token.is_empty()&&token.len()<=4096&&token.bytes().all(|b|(0x21..=0x7e).contains(&b))
}

/// Exact settings reviewed before a recording may leave the machine.
/// The acknowledgement is ephemeral, not a portable/cloud consent field.
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct RemoteDictationPlan{
    pub engine:String,
    pub config:RemoteDictationConfig,
    pub language:Option<String>,
    pub timeout_seconds:u64,
    pub rewrite_mode:String,
    pub credential:RemoteCredentialStatus,
}
impl RemoteDictationPlan{
    pub fn from_saved(snapshot:&Value,remote:&RemoteDictationSnapshot)->Result<Self,&'static str>{
        let values=&snapshot["values"];
        if values["aiDictation.enabled"]!=true{return Err("Enable AI Dictation before recording.");}
        let engine=values["aiDictation.transcriptionEngine"].as_str()
            .filter(|s|matches!(*s,"openAiCompatible"|"codexSubscription"))
            .ok_or("Select a supported remote engine.")?;
        remote.config.validate_shape()?;
        if engine=="openAiCompatible"{
            if remote.config.base_url.is_none()||remote.config.model.is_none(){return Err("Save an API endpoint and transcription model first.");}
            if !matches!(remote.credential,RemoteCredentialStatus::Matched|RemoteCredentialStatus::Missing){
                return Err("The saved credential is unavailable or belongs to another API origin.");
            }
        }
        let language=match values.get("aiDictation.language"){
            Some(Value::Null)=>None,
            Some(Value::String(s)) if crate::desktop_settings_contract::valid_extended_portable("aiDictation.language",&Value::String(s.clone()))=>Some(s.clone()),
            _=>return Err("Invalid saved dictation language"),
        };
        let timeout_seconds=values["aiDictation.timeoutSeconds"].as_u64().filter(|n|(5..=300).contains(n)).ok_or("Invalid saved dictation timeout")?;
        let rewrite_mode=values["aiDictation.rewriteMode"].as_str().filter(|s|matches!(*s,"off"|"cleanUp"|"summarize"))
            .ok_or("Invalid saved speech processing mode")?.to_owned();
        Ok(Self{engine:engine.into(),config:remote.config.clone(),language,timeout_seconds,rewrite_mode,
            credential:if engine=="openAiCompatible"{remote.credential}else{RemoteCredentialStatus::Missing}})
    }
    pub fn matches_shared(&self,snapshot:&Value)->bool{
        Self::from_saved(snapshot,&RemoteDictationSnapshot{config:self.config.clone(),credential:self.credential})
            .as_ref()==Ok(self)
    }
    pub fn provider_label(&self)->&str{
        if self.engine=="codexSubscription"{"Codex subscription"}else{self.config.base_url.as_deref().unwrap_or("Unknown API")}
    }
    pub fn model_label(&self)->&str{
        if self.engine=="codexSubscription"{self.config.codex_model.as_deref().unwrap_or("Subscription default")}
        else{self.config.model.as_deref().unwrap_or("Unknown model")}
    }
}

fn optional_text(value:&Value,field:&str,default:Option<String>)->Result<Option<String>,&'static str>{
    match value.get(field){
        None=>Ok(default),
        Some(Value::Null)=>Ok(None),
        Some(Value::String(s))=>Ok(Some(s.clone())),
        _=>Err("Unsupported Classic remote dictation preference"),
    }
}

impl RemoteDictationConfig{
    pub fn from_classic(value:&Value)->Result<Self,&'static str>{
        let defaults=Self::default();
        let result=Self{
            base_url:optional_text(value,"remoteBaseUrl",defaults.base_url)?,
            model:optional_text(value,"remoteModel",defaults.model)?,
            codex_model:optional_text(value,"codexRealtimeModel",defaults.codex_model)?,
        };
        result.validate_shape()?;
        Ok(result)
    }
    pub fn validate_shape(&self)->Result<(),&'static str>{
        if self.base_url.as_ref().is_some_and(|s|s.is_empty()||s.len()>2048||s.trim()!=s||s.chars().any(char::is_control)){
            return Err("Invalid remote transcription endpoint");
        }
        for model in [&self.model,&self.codex_model]{
            if model.as_ref().is_some_and(|s|s.is_empty()||s.len()>256||s.trim()!=s||s.chars().any(char::is_control)){
                return Err("Invalid remote transcription model");
            }
        }
        Ok(())
    }

    /// The Native settings card intentionally rejects URLs containing
    /// credentials or arbitrary query values. Classic can still preserve
    /// older custom endpoints without leaking them to this projection.
    #[cfg(feature="runtime")]
    pub fn validate_native(&self)->Result<(),&'static str>{
        self.validate_shape()?;
        if let Some(base)=self.base_url.as_deref(){
            let url=url::Url::parse(base).map_err(|_|"Invalid remote transcription endpoint")?;
            if !matches!(url.scheme(),"http"|"https")||url.host_str().is_none()
                ||!url.username().is_empty()||url.password().is_some()||url.fragment().is_some()
                ||url.query_pairs().any(|(key,value)|key!="api-version"||value.is_empty()||value.len()>64
                    ||!value.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'.'|b'_'))){
                return Err("Native remote endpoint must use HTTP(S) without URL credentials or private query parameters");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use serde_json::json;
    #[test]
    fn native_remote_dictation_projection_omits_private_fields(){
        let config=RemoteDictationConfig::from_classic(&json!({
            "remoteBaseUrl":"https://speech.example/v1","remoteModel":"test-model",
            "codexRealtimeModel":null,"remoteConsentVersion":1,"token":"secret","unknown":true
        })).unwrap();
        let projected=serde_json::to_value(config).unwrap();
        assert_eq!(projected,json!({"baseUrl":"https://speech.example/v1","model":"test-model","codexModel":null}));
        assert_eq!(RemoteDictationConfig::from_classic(&json!({})).unwrap(),RemoteDictationConfig::default());
    }
    #[cfg(feature="runtime")]
    #[test]
    fn native_remote_dictation_endpoint_rejects_url_secrets(){
        for url in ["file:///private","https://user:pass@host/v1","https://host/v1?api_key=secret","https://host/#secret"]{
            assert!(RemoteDictationConfig{base_url:Some(url.into()),..Default::default()}.validate_native().is_err());
        }
        for url in ["http://127.0.0.1:1234/v1","http://192.168.1.1:1234/v1","https://host/custom?api-version=2026-01-01"]{
            assert!(RemoteDictationConfig{base_url:Some(url.into()),..Default::default()}.validate_native().is_ok());
        }
    }
}
