//! Native local-only dictation. Audio is a bounded, length-framed PCM buffer
//! on stdin, never a command-line argument, file, log, or network request.
use serde_json::json;
use std::io::{self,Read};

pub const MAX_AUDIO_SAMPLES:usize=12_500_000; // Host's existing 25 MB WAV bound.
const MAX_NATIVE_SAMPLES:usize=16_000*120;
const MAX_TRANSCRIPT_BYTES:usize=64*1024;

pub(crate) fn read_pcm(reader:&mut impl Read)->io::Result<Vec<i16>>{
    let mut len=[0u8;4];
    reader.read_exact(&mut len)?;
    let bytes=u32::from_le_bytes(len) as usize;
    if bytes==0||bytes%2!=0||bytes>MAX_NATIVE_SAMPLES*2{
        return Err(io::Error::new(io::ErrorKind::InvalidData,"Invalid PCM frame size"));
    }
    let mut data=vec![0u8;bytes];
    reader.read_exact(&mut data)?;
    let samples=data.chunks_exact(2).map(|chunk|i16::from_le_bytes([chunk[0],chunk[1]])).collect();
    data.fill(0);
    Ok(samples)
}

fn emit(status:&str,id:&str){
    println!("{}",json!({"status":status,"model":id}));
}

fn language_valid(language:Option<&str>)->bool{
    language.is_none_or(|v|!v.is_empty()&&v.len()<=64&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_'))
}

pub async fn run(probe:bool,id:&str,language:Option<&str>,confirmed:bool)->i32{
    use alera_core::whisper_models as models;
    let Some(model)=models::model(id).filter(|m|m.id==id) else{
        emit("invalidModel",id);
        return 1;
    };
    if !language_valid(language){emit("invalidLanguage",id);return 1;}
    let Some(root)=models::classic_support_directory()else{emit("storageUnavailable",id);return 0;};
    if probe {
        let installed=model.status(&root,cfg!(target_os="macos")).is_ok_and(|s|s.installed);
        println!("{}",json!({"status":"capabilities","model":id,
            "available":cfg!(feature="local-whisper"),"installed":installed,
            "accelerated":cfg!(all(feature="local-whisper",any(target_os="macos",feature="local-whisper-vulkan")))}));
        return 0;
    }
    if !confirmed{return 1;}
    #[cfg(not(feature="local-whisper"))]
    {let _=root;emit("unavailable",id);0}
    #[cfg(feature="local-whisper")]
    {
        run_inference(&root,model,language).await
    }
}

#[cfg(feature="local-whisper")]
async fn run_inference(root:&std::path::Path,model:&alera_core::whisper_models::WhisperModel,language:Option<&str>)->i32{
    use std::sync::{Arc,atomic::{AtomicBool,Ordering}};
    use alera_core::whisper_models::StoreLock;
    use crate::terminal_host::server::ai_dictation_requests::{transcribe_samples,normalize_whisper_language};
    let id=model.id;
    let mut stdin=std::io::stdin().lock();
    let mut samples=match read_pcm(&mut stdin){
        Ok(samples)=>samples,
        Err(_)=>{emit("invalidAudio",id);return 0;}
    };
    // A quiet recording should not invoke Whisper, which can hallucinate
    // speech from silence. This is not a general voice-activity classifier.
    if samples.len()<1600||samples.iter().all(|v|v.unsigned_abs()<32){
        samples.fill(0);emit("noSpeech",id);return 0;
    }
    drop(stdin);
    let cancelled=Arc::new(AtomicBool::new(false));
    let flag=cancelled.clone();
    std::thread::spawn(move||{
        let _=std::io::stdin().read(&mut[0u8;1]);
        flag.store(true,Ordering::Release);
    });
    let _lock=match StoreLock::acquire(root,model){
        Ok(lock)=>lock,
        Err(_)=>{samples.fill(0);emit("busy",id);return 0;}
    };
    if !model.verify(root,cfg!(target_os="macos")).unwrap_or(false){
        samples.fill(0);emit("modelUnavailable",id);return 0;
    }
    if cancelled.load(Ordering::Acquire){samples.fill(0);emit("cancelled",id);return 0;}
    let Some(path)=model.path(root,false).ok().and_then(|p|p.to_str().map(str::to_owned)) else{
        samples.fill(0);emit("modelUnavailable",id);return 0;
    };
    let language=normalize_whisper_language(language);
    let result=transcribe_samples(&samples,&path,language.as_deref(),None,&cancelled);
    samples.fill(0);
    if cancelled.load(Ordering::Acquire){emit("cancelled",id);return 0;}
    match result{
        Ok((text,detected,duration)) if !text.trim().is_empty()&&text.len()<=MAX_TRANSCRIPT_BYTES=>{
            // Never forward raw C++ errors, paths, audio or logs to the UI.
            println!("{}",json!({"status":"transcribed","model":id,"text":text,"language":detected,"durationMillis":duration}));
        }
        _=>emit("inferenceFailed",id),
    }
    0
}

// Synthetic PCM conformance verifies the same framing/cancellation pipe but
// does not open a microphone, load a model, or claim real inference.
#[cfg(all(debug_assertions,feature="isolated-host-conformance"))]
pub fn run_fixture(id:&str,probe:bool)->i32{
    if probe{
        println!("{}",json!({"status":"capabilities","model":id,"available":true,"installed":true,"accelerated":false}));
        return 0;
    }
    let mut reader=std::io::stdin().lock();
    match read_pcm(&mut reader){
        Ok(samples) if samples.len()==3200&&samples.iter().all(|v|*v==256)=>{
            println!("{}",json!({"status":"transcribed","model":id,"text":"fixture dictated text","language":"en","durationMillis":200}));
        }
        _=>emit("invalidAudio",id),
    }
    0
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn local_dictation_pcm_frame_is_bounded_and_exact(){
        let mut frame=Vec::from(4u32.to_le_bytes());
        frame.extend([0,128,255,127]);
        assert_eq!(read_pcm(&mut frame.as_slice()).unwrap(),[i16::MIN,i16::MAX]);
        for len in [0,1,3,u32::MAX,MAX_NATIVE_SAMPLES as u32*2+2]{
            assert!(read_pcm(&mut len.to_le_bytes().as_slice()).is_err());
        }
        assert!(read_pcm(&mut [4u8,0,0,0,1,2].as_slice()).is_err());
        assert!(language_valid(Some("zh-TW")));
        assert!(!language_valid(Some("../outside")));
    }
}
