//! Native model transfer reuses Classic's files. No generic URL, path, proxy
//! credential or arbitrary model import is accepted through this command.
use alera_core::whisper_models::{self as models, WhisperModel, StoreLock, checked_file_len, suffixed, hash_file};
use anyhow::{anyhow,bail,Result};
use reqwest::{Client,StatusCode,header};
use serde_json::json;
use std::{fs::{self,OpenOptions},io::{Read,Write},path::Path,time::Duration};

fn replace_small_file(path:&Path,bytes:&[u8])->Result<()>{
    checked_file_len(path)?;
    let tmp=suffixed(path,".tmp");
    checked_file_len(&tmp)?;
    let mut file=OpenOptions::new().create(true).truncate(true).write(true).open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(tmp,path)?;
    Ok(())
}
fn remove_file_if_present(path:&Path)->Result<()>{
    if checked_file_len(path)?.is_some(){fs::remove_file(path)?;}
    Ok(())
}

async fn transfer(root:&Path,model:&WhisperModel,client:&Client,url:&str)->Result<()>{
    let path=model.path(root,true)?;
    let part=suffixed(&path,".part");
    let marker=suffixed(&path,".sha256");
    let intent=suffixed(&path,".resume.json");
    // Repair an interrupted final marker write, or reuse the existing Classic
    // file after actual checksum verification. No duplicate HTTP request.
    if checked_file_len(&path)?==Some(model.bytes) && hash_file(&path,model.bytes)?==model.sha256 {
        if !models::marker_matches(&marker,model.sha256)?{
            replace_small_file(&marker,model.sha256.as_bytes())?;
        }
        remove_file_if_present(&intent)?;
        return Ok(());
    }
    replace_small_file(&intent,&serde_json::to_vec(&json!({
        "modelId":model.id,"sha256":model.sha256,"sizeBytes":model.bytes,"storageVersion":1
    }))?)?;
    let mut offset=checked_file_len(&part)?.unwrap_or(0);
    if offset>model.bytes {
        remove_file_if_present(&part)?;offset=0;
    }
    if offset<model.bytes {
        let mut req=client.get(url).header(header::ACCEPT_ENCODING,"identity");
        if offset>0 {req=req.header(header::RANGE,format!("bytes={offset}-"));}
        let mut response=req.send().await?;
        if response.status()==StatusCode::PARTIAL_CONTENT && offset>0 {
            let expected=format!("bytes {offset}-{}/{}",model.bytes-1,model.bytes);
            if response.headers().get(header::CONTENT_RANGE).and_then(|v|v.to_str().ok())!=Some(expected.as_str()){
                bail!("Invalid model resume range");
            }
        } else if response.status()==StatusCode::OK {
            // A server that ignores Range cannot be appended to a partial.
            offset=0;
        } else {bail!("Model download rejected by server");}
        if response.content_length().is_some_and(|n|n!=model.bytes-offset){
            bail!("Unexpected model response length");
        }
        checked_file_len(&part)?;
        let mut file=OpenOptions::new().create(true).write(true).truncate(offset==0).append(offset>0).open(&part)?;
        let mut received=offset;
        while let Some(chunk)=response.chunk().await?{
            let next=received.checked_add(chunk.len() as u64).ok_or_else(||anyhow!("Model response overflow"))?;
            if next>model.bytes{bail!("Model response exceeds declared size");}
            file.write_all(&chunk)?;
            received=next;
        }
        file.sync_all()?;
        if received!=model.bytes{bail!("Incomplete model download");}
    }
    if hash_file(&part,model.bytes)?!=model.sha256 {
        // A complete corrupt part must not remain an endlessly failing resume.
        // Existing installed files are never deleted to repair a bad download.
        remove_file_if_present(&part)?;
        bail!("Model checksum mismatch; retry download");
    }
    checked_file_len(&path)?;
    checked_file_len(&marker)?;
    fs::rename(&part,&path)?;
    replace_small_file(&marker,model.sha256.as_bytes())?;
    remove_file_if_present(&intent)?;
    Ok(())
}

// Dropping the transfer future closes its response and file before clearing
// the resume intent. A failed intent cleanup must not be reported as paused.
async fn transfer_with_pause(
    root:&Path,model:&WhisperModel,client:&Client,url:&str,
    pause:impl std::future::Future<Output=()>
)->&'static str{
    let result=tokio::select!{
        biased;
        result=transfer(root,model,client,url)=>Some(result),
        _=pause=>None,
    };
    match result{
        Some(Ok(()))=>"installed",
        Some(Err(_))=>"failed",
        None=>match model.path(root,false).and_then(|path|{
            let intent=suffixed(&path,".resume.json");
            if checked_file_len(&intent)?.is_some(){fs::remove_file(intent)?;}
            Ok(())
        }){
            Ok(())=>"paused",
            Err(_)=>"failed",
        }
    }
}

pub async fn run(id:&str,confirmed:bool,stdin_lease:bool)->i32{
    let Some(model)=models::model(id).filter(|m|m.id==id) else {
        println!("{}",json!({"status":"invalidModel"}));return 1;
    };
    if !confirmed {return 1;}
    // macOS Classic also requires the matched Core ML archive. Until its
    // installer is shared, don't leave a GGML-only installation advertised.
    if cfg!(target_os="macos") {
        println!("{}",json!({"status":"classicRequired","model":id}));return 0;
    }
    let Some(root)=models::classic_support_directory() else {
        println!("{}",json!({"status":"storageUnavailable","model":id}));return 0;
    };
    let url=model.url();
    run_transfer(&root,model,&url,stdin_lease).await
}

async fn run_transfer(root:&Path,model:&WhisperModel,url:&str,stdin_lease:bool)->i32{
    let id=model.id;
    let _lock=match StoreLock::acquire(root,model){
        Ok(lock)=>lock,
        Err(_)=>{println!("{}",json!({"status":"busy","model":id}));return 0;}
    };
    let builder=Client::builder();
    #[cfg(all(debug_assertions,feature="isolated-host-conformance"))]
    let builder=if url.starts_with("http://127.0.0.1:"){builder.no_proxy()}else{builder};
    let client=match builder
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(45))
        .timeout(Duration::from_secs(3600))
        .redirect(reqwest::redirect::Policy::limited(8)).build(){
        Ok(client)=>client,
        Err(_)=>{println!("{}",json!({"status":"failed","model":id}));return 0;}
    };
    let status=if stdin_lease {
        // A blocking reader in its own thread owns the stdin lease. CLI main
        // exits the process explicitly, so successful transfers need not wait
        // for the parent to close its pipe.
        let (tx,rx)=tokio::sync::oneshot::channel::<()>();
        std::thread::spawn(move||{let _=std::io::stdin().read(&mut [0u8;1]);let _=tx.send(());});
        transfer_with_pause(root,model,&client,url,async{let _=rx.await;}).await
    }else{transfer_with_pause(root,model,&client,url,std::future::pending()).await};
    println!("{}",json!({"status":status,"model":id}));
    0
}

// Explicit opt-in debug conformance executable only. The shipping command
// has no arbitrary URL/path or synthetic catalog parameters.
#[cfg(all(debug_assertions,feature="isolated-host-conformance"))]
pub async fn run_fixture(root:&Path,id:&str,port:u16)->i32{
    if !root.is_absolute()||port==0{return 1;}
    let Some(model)=models::model(id).filter(|m|m.id==id)else{return 1;};
    let fixture=WhisperModel{bytes:4,sha256:"9f64a747e1b97f131fabb6b447296c9b6f0201e79fb3c5356e6c77e89b6a806a",..*model};
    let url=format!("http://127.0.0.1:{port}/model/{id}");
    run_transfer(root,&fixture,&url,true).await
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::io::{BufRead,BufReader};
    const FIXTURE:WhisperModel=WhisperModel{id:"whisper-tiny",label:"Fixture",file:"fixture.bin",bytes:4,
        sha256:"9f64a747e1b97f131fabb6b447296c9b6f0201e79fb3c5356e6c77e89b6a806a",
        coreml:("unused",0,"unused")};
    // The production URL is never configurable. Only this private test calls
    // the transfer worker with a one-shot local HTTP fixture.
    fn server(response:&'static [u8])->(String,std::thread::JoinHandle<String>){
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url=format!("http://{}/fixture",listener.local_addr().unwrap());
        let worker=std::thread::spawn(move||{
            let(mut socket,_)=listener.accept().unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut reader=BufReader::new(&socket);
            let mut request=String::new();
            loop{
                let mut line=String::new();
                if reader.read_line(&mut line).unwrap()==0{break;}
                request.push_str(&line);
                if line=="\r\n"{break;}
            }
            drop(reader);socket.write_all(response).unwrap();request
        });
        (url,worker)
    }
    #[tokio::test]
    async fn whisper_transfer_resumes_classic_partial_and_reuses_verified_model(){
        let root=tempfile::tempdir().unwrap();
        let path=FIXTURE.path(root.path(),true).unwrap();
        fs::write(suffixed(&path,".part"),[1,2]).unwrap();
        let (url,server)=server(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 2-3/4\r\nContent-Length: 2\r\nConnection: close\r\n\r\n\x03\x04");
        let client=Client::builder().no_proxy().timeout(Duration::from_secs(5)).build().unwrap();
        transfer(root.path(),&FIXTURE,&client,&url).await.unwrap();
        assert!(server.join().unwrap().to_lowercase().contains("range: bytes=2-"));
        assert_eq!(fs::read(&path).unwrap(),[1,2,3,4]);
        assert!(FIXTURE.verify(root.path(),false).unwrap());
        assert!(!suffixed(&path,".resume.json").exists());
        // A dead URL proves the already installed file needs no HTTP request.
        transfer(root.path(),&FIXTURE,&client,"http://127.0.0.1:1/unreachable").await.unwrap();
        fs::remove_file(suffixed(&path,".sha256")).unwrap();
        transfer(root.path(),&FIXTURE,&client,"http://127.0.0.1:1/unreachable").await.unwrap();
        assert!(FIXTURE.verify(root.path(),false).unwrap());
    }
    #[tokio::test]
    async fn whisper_transfer_pause_retains_prefix_and_clears_intent_then_resumes(){
        let root=tempfile::tempdir().unwrap();
        let path=FIXTURE.path(root.path(),true).unwrap();
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url=format!("http://{}/fixture",listener.local_addr().unwrap());
        let (stop_tx,stop_rx)=std::sync::mpsc::channel();
        let worker=std::thread::spawn(move||{
            let(mut socket,_)=listener.accept().unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut reader=BufReader::new(&socket);
            loop{
                let mut line=String::new();
                if reader.read_line(&mut line).unwrap()==0||line=="\r\n"{break;}
            }
            drop(reader);
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\n\x01\x02").unwrap();
            let _=stop_rx.recv_timeout(Duration::from_secs(10));
        });
        let client=Client::builder().no_proxy().timeout(Duration::from_secs(8)).build().unwrap();
        let part=suffixed(&path,".part");
        let wait_prefix=async{
            tokio::time::timeout(Duration::from_secs(5),async{
                while checked_file_len(&part).unwrap()!=Some(2){tokio::time::sleep(Duration::from_millis(10)).await;}
            }).await.unwrap();
        };
        let lease=StoreLock::acquire(root.path(),&FIXTURE).unwrap();
        assert_eq!(transfer_with_pause(root.path(),&FIXTURE,&client,&url,wait_prefix).await,"paused");
        stop_tx.send(()).unwrap();
        worker.join().unwrap();
        assert_eq!(fs::read(&part).unwrap(),[1,2]);
        assert!(!suffixed(&path,".resume.json").exists());
        assert!(!path.exists());
        drop(lease);
        let (url,worker)=server(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 2-3/4\r\nContent-Length: 2\r\nConnection: close\r\n\r\n\x03\x04");
        let _lease=StoreLock::acquire(root.path(),&FIXTURE).unwrap();
        assert_eq!(transfer_with_pause(root.path(),&FIXTURE,&client,&url,std::future::pending()).await,"installed");
        assert!(worker.join().unwrap().to_lowercase().contains("range: bytes=2-"));
        assert!(FIXTURE.verify(root.path(),false).unwrap());
    }

    /// Opt-in real CPU inference acceptance. Downloads only the fixed
    /// catalog Tiny model and the upstream public 11-second WAV example.
    /// All files stay in an owned temporary directory inside the workspace's
    /// ignored .worktrees directory; no APPDATA override, microphone or user model.
    #[cfg(all(feature="local-whisper",not(target_os="macos")))]
    #[tokio::test]
    #[ignore = "downloads 77.7 MB of public model weights; explicitly opt in"]
    async fn whisper_real_cpu_public_sample(){
        use crate::terminal_host::server::ai_dictation_requests::transcribe_samples;
        use std::sync::{Arc,atomic::AtomicBool};
        let repo=std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..").canonicalize().unwrap();
        let fixture_dir=models::checked_directory(&repo,&[".worktrees"],true).unwrap();
        let root=tempfile::Builder::new().prefix("whisper-public-qa-").tempdir_in(fixture_dir).unwrap();
        let client=Client::builder().connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(25)).timeout(Duration::from_secs(100))
            .redirect(reqwest::redirect::Policy::limited(8)).build().unwrap();
        let mut response=client.get("https://raw.githubusercontent.com/ggml-org/whisper.cpp/v1.7.6/samples/jfk.wav")
            .send().await.expect("public WAV fixture request failed")
            .error_for_status().expect("public WAV fixture unavailable");
        let mut bytes=Vec::new();
        while let Some(chunk)=response.chunk().await.expect("public WAV fixture read failed"){
            assert!(bytes.len()+chunk.len()<=1024*1024,"oversized public fixture");
            bytes.extend_from_slice(&chunk);
        }
        let mut reader=hound::WavReader::new(std::io::Cursor::new(bytes)).expect("invalid public WAV");
        let spec=reader.spec();
        assert_eq!((spec.channels,spec.sample_rate,spec.bits_per_sample,spec.sample_format),
            (1,16_000,16,hound::SampleFormat::Int));
        let samples=reader.samples::<i16>().collect::<Result<Vec<_>,_>>().unwrap();
        assert_eq!(samples.len(),176_000,"unexpected upstream fixture duration");
        println!("WHISPER_PUBLIC_AUDIO PASS samples={} duration_ms=11000",samples.len());
        let model=&models::MODELS[0];
        let lease=StoreLock::acquire(root.path(),model).unwrap();
        let started=std::time::Instant::now();
        transfer(root.path(),model,&client,&model.url()).await.expect("fixed catalog model download failed");
        assert!(model.verify(root.path(),false).unwrap());
        println!("WHISPER_PUBLIC_MODEL PASS bytes={} verified_download_ms={}",model.bytes,started.elapsed().as_millis());
        let path=model.path(root.path(),false).unwrap();
        let cancelled=Arc::new(AtomicBool::new(false));
        let started=std::time::Instant::now();
        let (text,language,duration)=transcribe_samples(&samples,path.to_str().unwrap(),Some("en"),None,&cancelled)
            .expect("real Whisper CPU inference failed");
        assert_eq!(duration,11_000);
        assert_eq!(language.as_deref(),Some("en"));
        let words=text.to_ascii_lowercase();
        assert!(words.contains("fellow")&&words.contains("country")&&words.contains("ask"),
            "unexpected transcript from public fixture: {text}");
        println!("WHISPER_PUBLIC_INFERENCE PASS audio_ms={} inference_ms={} transcript={}",duration,started.elapsed().as_millis(),text);
        drop(lease);
        root.close().unwrap();
        println!("WHISPER_PUBLIC_FIXTURE_CLEANUP PASS");
    }

    #[tokio::test]
    async fn whisper_transfer_rejects_bad_range_and_bad_checksum(){
        let root=tempfile::tempdir().unwrap();
        let path=FIXTURE.path(root.path(),true).unwrap();
        fs::write(suffixed(&path,".part"),[1,2]).unwrap();
        let client=Client::builder().no_proxy().timeout(Duration::from_secs(5)).build().unwrap();
        let (url,worker)=server(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 1-3/4\r\nContent-Length: 3\r\nConnection: close\r\n\r\n\x02\x03\x04");
        assert!(transfer(root.path(),&FIXTURE,&client,&url).await.is_err());
        worker.join().unwrap();
        assert_eq!(fs::read(suffixed(&path,".part")).unwrap(),[1,2]);
        let (url,worker)=server(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\n\x04\x03\x02\x01");
        assert!(transfer(root.path(),&FIXTURE,&client,&url).await.is_err());
        worker.join().unwrap();
        assert!(!path.exists());
        assert!(!suffixed(&path,".part").exists());
        assert!(!suffixed(&path,".sha256").exists());
    }
}
