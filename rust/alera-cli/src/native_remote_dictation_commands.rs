//! Native-only remote speech Settings bridge. Uses the existing authenticated
//! Host and a fixed typed request, not a shell, arbitrary RPC, or new Host.
use alera_core::native_remote_dictation_contract::{RemoteDictationEdit,RemoteDictationSnapshot};
use serde_json::json;
#[cfg(test)]
use serde_json::Value;
use std::{io::{self,Read},path::Path};

fn read_edit(mut reader:impl Read)->io::Result<RemoteDictationEdit>{
    let mut header=[0u8;4];
    reader.read_exact(&mut header)?;
    let len=u32::from_le_bytes(header) as usize;
    if len==0||len>16*1024{return Err(io::Error::new(io::ErrorKind::InvalidData,"Invalid remote settings frame"));}
    let mut bytes=vec![0;len];
    reader.read_exact(&mut bytes)?;
    serde_json::from_slice(&bytes).map_err(|_|io::Error::new(io::ErrorKind::InvalidData,"Invalid remote settings edit"))
}
pub async fn settings(runtime:&Path,save:bool)->i32{
    let payload=if save{
        let Ok(edit)=read_edit(std::io::stdin().lock())else{return 1;};
        if edit.expected.validate_native().is_err()||edit.next.validate_native().is_err(){return 1;}
        match serde_json::to_value(edit){Ok(value)=>value,Err(_)=>return 1}
    }else{json!({})};
    let Ok(Some(mut host))=crate::runtime_host_client::RuntimeHostRpcClient::connect(runtime).await else{return 1;};
    let method=if save{"aiDictation.nativeSettings.cas"}else{"aiDictation.nativeSettings.get"};
    let result=host.request_value_with_deadline(method,&payload,10_000).await;
    match result.ok().and_then(|value|serde_json::from_value::<RemoteDictationSnapshot>(value).ok()){
        Some(snapshot) if snapshot.config.validate_native().is_ok()=>{
            println!("{}",serde_json::to_string(&snapshot).expect("typed remote settings reply"));
            0
        }
        _=>1
    }
}

pub async fn credential(runtime:&Path,confirmed:bool)->i32{
    use alera_core::native_remote_dictation_contract::{RemoteCredentialEdit,RemoteCredentialAction,RemoteCredentialStatus};
    if !confirmed{return 1;}
    let mut reader=std::io::stdin().lock();
    let mut header=[0u8;4];
    if reader.read_exact(&mut header).is_err(){return 1;}
    let len=u32::from_le_bytes(header) as usize;
    if len==0||len>16*1024{return 1;}
    let mut bytes=vec![0;len];
    if reader.read_exact(&mut bytes).is_err(){bytes.fill(0);return 1;}
    let edit=serde_json::from_slice::<RemoteCredentialEdit>(&bytes);
    bytes.fill(0);
    let Ok(edit)=edit else{return 1;};
    if !edit.valid_shape()||edit.expected.validate_native().is_err(){return 1;}
    let expected_status=match &edit.action{
        RemoteCredentialAction::Save{..}=>RemoteCredentialStatus::Matched,
        RemoteCredentialAction::Clear=>RemoteCredentialStatus::Missing,
    };
    let expected=edit.expected.clone();
    drop(reader);
    let Ok(Some(mut host))=crate::runtime_host_client::RuntimeHostRpcClient::connect(runtime).await else{return 1;};
    let Ok(reply)=host.request_value_with_deadline("aiDictation.nativeCredentials.edit",
        &json!({"confirmCredential":true,"edit":edit}),10_000).await else{return 1;};
    let Ok(snapshot)=serde_json::from_value::<RemoteDictationSnapshot>(reply)else{return 1;};
    if snapshot.config!=expected||snapshot.credential!=expected_status{return 1;}
    println!("{}",serde_json::to_string(&snapshot).expect("typed credential readback"));
    0
}

pub async fn speech(runtime:&Path,confirmed:bool)->i32{
    use alera_core::native_ai_assist_contract::{NativeSpeechPlan,NativeSpeechRequest,valid_native_speech_text};
    if !confirmed{
        let Ok(Some(mut host))=crate::runtime_host_client::RuntimeHostRpcClient::connect(runtime).await else{return 1;};
        let Ok(value)=host.request_value_with_deadline("aiText.nativeSpeech.plan",&json!({}),10_000).await else{return 1;};
        let Some(plan_value)=value.get("plan")else{return 1;};
        let Ok(plan)=serde_json::from_value::<Option<NativeSpeechPlan>>(plan_value.clone())else{return 1;};
        if plan.as_ref().is_some_and(|plan|!plan.valid()){return 1;}
        println!("{}",json!({"plan":plan}));return 0;
    }
    let mut reader=std::io::stdin().lock();
    let mut header=[0u8;4];
    if reader.read_exact(&mut header).is_err(){return 1;}
    let len=u32::from_le_bytes(header) as usize;
    // JSON escaping may expand a 64 KiB transcript.
    if len==0||len>512*1024{return 1;}
    let mut bytes=vec![0;len];
    if reader.read_exact(&mut bytes).is_err(){return 1;}
    let request=serde_json::from_slice::<NativeSpeechRequest>(&bytes);
    bytes.fill(0);
    let Ok(request)=request else{return 1;};
    if !request.plan.valid()||!valid_native_speech_text(&request.text){return 1;}
    drop(reader);
    let (cancel_tx,mut cancel_rx)=tokio::sync::oneshot::channel::<()>();
    std::thread::spawn(move||{let _=std::io::stdin().read(&mut [0u8;1]);let _=cancel_tx.send(());});
    let Ok(Some(mut host))=crate::runtime_host_client::RuntimeHostRpcClient::connect(runtime).await else{return 1;};
    if cancel_rx.try_recv().is_ok(){return 1;}
    let id=uuid::Uuid::new_v4().to_string();
    let payload=json!({"operationId":id,"confirmProcessing":true,"request":request});
    let reply=tokio::select!{
        biased;
        _=&mut cancel_rx=>None,
        reply=host.request_value_with_deadline("aiText.nativeSpeech.generate",&payload,(request.plan.timeout_seconds+10)*1000)=>Some(reply)
    };
    let Some(Ok(reply))=reply else{
        if let Ok(Some(mut control))=crate::runtime_host_client::RuntimeHostRpcClient::connect(runtime).await{
            let _=control.request_value_with_deadline("aiText.cancel",&json!({"operationId":id}),3000).await;
        }
        println!("{}",json!({"status":"failed"}));return 0;
    };
    let plan=serde_json::from_value::<NativeSpeechPlan>(reply["plan"].clone()).ok();
    let Some(text)=reply["text"].as_str().filter(|text|valid_native_speech_text(text))else{return 1;};
    if reply["operationId"]!=id||plan.as_ref()!=Some(&request.plan){return 1;}
    println!("{}",json!({"status":"processed","plan":request.plan,"text":text}));0
}

pub async fn transcribe(runtime:&Path,confirmed:bool)->i32{
    use base64::Engine as _;
    use alera_core::native_remote_dictation_contract::RemoteDictationPlan;
    if !confirmed{return 1;}
    let mut reader=std::io::stdin().lock();
    let mut header=[0u8;4];
    if reader.read_exact(&mut header).is_err(){return 1;}
    let len=u32::from_le_bytes(header) as usize;
    if len==0||len>16*1024{return 1;}
    let mut bytes=vec![0;len];
    if reader.read_exact(&mut bytes).is_err(){return 1;}
    let Ok(plan)=serde_json::from_slice::<RemoteDictationPlan>(&bytes)else{return 1;};
    if plan.config.validate_native().is_err()||!(5..=300).contains(&plan.timeout_seconds){return 1;}
    let mut pcm=match crate::local_dictation_commands::read_pcm(&mut reader){Ok(pcm)=>pcm,Err(_)=>return 1};
    let duration=(pcm.len() as u64*1000/16_000) as i64;
    let mut raw=Vec::with_capacity(pcm.len()*2);
    for sample in &pcm{raw.extend_from_slice(&sample.to_le_bytes());}
    pcm.fill(0);
    drop(pcm);
    let audio=base64::engine::general_purpose::STANDARD.encode(&raw);
    raw.fill(0);
    drop(raw);
    drop(reader);

    let (cancel_tx,mut cancel_rx)=tokio::sync::oneshot::channel::<()>();
    std::thread::spawn(move||{let _=std::io::stdin().read(&mut [0u8;1]);let _=cancel_tx.send(());});
    let Ok(Some(mut host))=crate::runtime_host_client::RuntimeHostRpcClient::connect(runtime).await else{return 1;};
    if cancel_rx.try_recv().is_ok(){return 1;}
    let id=uuid::Uuid::new_v4().to_string();
    let payload=json!({"requestId":id,"confirmRemote":true,"plan":plan,"audioBase64":audio});
    let result=tokio::select!{
        biased;
        _=&mut cancel_rx=>None,
        result=host.request_value_with_deadline("aiDictation.nativeTranscribe",&payload,(plan.timeout_seconds+10)*1000)=>Some(result),
    };
    let Some(Ok(reply))=result else{
        // Cancel via a separate authenticated connection. Do not return any
        // raw provider error, request contents or credentials.
        if let Ok(Some(mut control))=crate::runtime_host_client::RuntimeHostRpcClient::connect(runtime).await{
            let _=control.request_value_with_deadline("aiDictation.cancel",&json!({"requestId":id}),3000).await;
        }
        println!("{}",json!({"status":"failed"}));
        return 0;
    };
    let provider=if plan.engine=="openAiCompatible"{"openai-compatible"}else{"codex-subscription"};
    let Some(text)=reply["text"].as_str().filter(|s|!s.trim().is_empty()&&s.len()<=64*1024
        &&!s.chars().any(|ch|ch.is_control()&&!matches!(ch,'\n'|'\r'|'\t')))else{return 1;};
    if reply["requestId"]!=id||reply["providerId"]!=provider||reply["durationMillis"].as_i64()!=Some(duration){return 1;}
    println!("{}",json!({"status":"transcribed","providerId":provider,"text":text,"durationMillis":duration}));
    0
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn remote_settings_frame_is_strict_and_bounded(){
        let frame=|value:Value|{
            let bytes=serde_json::to_vec(&value).unwrap();
            let mut frame=Vec::from((bytes.len() as u32).to_le_bytes());
            frame.extend_from_slice(&bytes);frame
        };
        let valid=json!({"expected":{"baseUrl":"https://example.test/v1","model":"speech","codexModel":null},
            "next":{"baseUrl":"https://example.test/v1","model":"new-speech","codexModel":null}});
        assert!(read_edit(frame(valid.clone()).as_slice()).is_ok());
        let mut unsafe_edit=valid;
        unsafe_edit["next"]["token"]=json!("must-not-be-accepted");
        assert!(read_edit(frame(unsafe_edit).as_slice()).is_err());
        assert!(read_edit(16385u32.to_le_bytes().as_slice()).is_err());
    }
}
