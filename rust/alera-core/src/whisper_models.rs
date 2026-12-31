//! Classic's fixed, local-only Whisper file layout and verification contract.
//! No model URI or filesystem component is supplied by an Agent.
use sha2::{Digest,Sha256};
use std::{fs::{self,File,OpenOptions},io::{self,Read},path::{Path,PathBuf}};

pub const LOCAL_MODEL_PATH:&str="aiDictation.localModelId";
pub const DEFAULT_MODEL:&str="whisper-base";
pub const LEGACY_MODEL:&str="whisper-cpp-base";

#[derive(Clone,Copy,Debug)]
pub struct WhisperModel {
    pub id:&'static str,
    pub label:&'static str,
    pub file:&'static str,
    pub bytes:u64,
    pub sha256:&'static str,
    pub coreml:(&'static str,u64,&'static str),
}
pub const MODELS:[WhisperModel;4]=[
    WhisperModel{id:"whisper-tiny",label:"Whisper Tiny",file:"ggml-tiny.bin",bytes:77_691_713,sha256:"be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21",
        coreml:("ggml-tiny-encoder.mlmodelc",15_037_446,"c88cbd2648e1f5415092bcf5256add463a0f19943e6938f46e8d4ffdebd47739")},
    WhisperModel{id:DEFAULT_MODEL,label:"Whisper Base",file:"ggml-base.bin",bytes:147_951_465,sha256:"60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
        coreml:("ggml-base-encoder.mlmodelc",37_922_638,"7e6ab77041942572f239b5b602f8aaa1c3ed29d73e3d8f20abea03a773541089")},
    WhisperModel{id:"whisper-small",label:"Whisper Small",file:"ggml-small.bin",bytes:487_601_967,sha256:"1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
        coreml:("ggml-small-encoder.mlmodelc",163_083_239,"de43fb9fed471e95c19e60ae67575c2bf09e8fb607016da171b06ddad313988b")},
    WhisperModel{id:"whisper-large-v3-turbo-q5-0",label:"Whisper Large V3 Turbo Q5_0",file:"ggml-large-v3-turbo-q5_0.bin",bytes:574_041_195,sha256:"394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        coreml:("ggml-large-v3-turbo-encoder.mlmodelc",1_173_393_014,"84bedfe895bd7b5de6e8e89a0803dfc5addf8c0c5bc4c937451716bf7cf7988a")},
];

pub fn model(id:&str)->Option<&'static WhisperModel>{
    let id=if id==LEGACY_MODEL{DEFAULT_MODEL}else{id};
    MODELS.iter().find(|m|m.id==id)
}
pub fn valid_model_selection(value:&serde_json::Value)->bool{
    value.as_str().is_some_and(|id|MODELS.iter().any(|m|m.id==id))
}

/// Matches Flutter path_provider's ordinary stable desktop support directory.
/// No workspace-relative or environment-supplied arbitrary download filename.
pub fn classic_support_directory()->Option<PathBuf>{
    #[cfg(windows)]
    let path=PathBuf::from(std::env::var_os("APPDATA")?).join("dev.leynier").join("Alera");
    #[cfg(target_os="macos")]
    let path=PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support/dev.leynier.alera");
    #[cfg(all(not(windows),not(target_os="macos")))]
    let path=std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
        .or_else(||std::env::var_os("HOME").map(|h|PathBuf::from(h).join(".local/share")))?.join("dev.leynier.alera");
    (path.is_absolute()&&!path.components().any(|c|matches!(c,std::path::Component::ParentDir))).then_some(path)
}
fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"Unsafe Whisper model storage entry")}
fn linked(meta:&fs::Metadata)->bool{
    #[cfg(windows)] {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes()&0x400!=0
    }
    #[cfg(not(windows))] { meta.file_type().is_symlink() }
}
/// All fixed descendants must be real directories. The OS support directory
/// itself can be redirected by the user's OS profile settings.
pub fn checked_directory(root:&Path,components:&[&str],create:bool)->io::Result<PathBuf>{
    if !root.is_absolute(){return Err(invalid());}
    if create{fs::create_dir_all(root)?;}
    let mut path=root.to_owned();
    for component in components{
        path.push(component);
        match fs::symlink_metadata(&path){
            Ok(meta) if meta.is_dir()&&!linked(&meta)=>{},
            Ok(_)=>return Err(invalid()),
            Err(e) if e.kind()==io::ErrorKind::NotFound=>{
                if create{ match fs::create_dir(&path){
                    Ok(())=>{},Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e)
                }
                    let meta=fs::symlink_metadata(&path)?;
                    if !meta.is_dir()||linked(&meta){return Err(invalid());}
                }
            },
            Err(e)=>return Err(e),
        }
    }
    Ok(path)
}
pub fn checked_file_len(path:&Path)->io::Result<Option<u64>>{
    match fs::symlink_metadata(path){
        Ok(meta) if meta.is_file()&&!linked(&meta)=>Ok(Some(meta.len())),
        Ok(_)=>Err(invalid()),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(None),
        Err(e)=>Err(e),
    }
}
pub fn marker_matches(path:&Path,expected:&str)->io::Result<bool>{
    if !checked_file_len(path)?.is_some_and(|n|n<=128){return Ok(false);}
    let mut bytes=Vec::new();
    File::open(path)?.take(129).read_to_end(&mut bytes)?;
    Ok(std::str::from_utf8(&bytes).is_ok_and(|text|text.trim()==expected))
}

impl WhisperModel {
    pub fn path(&self,root:&Path,create:bool)->io::Result<PathBuf>{
        Ok(checked_directory(root,&["models","ai-dictation",self.id,"1"],create)?.join(self.file))
    }
    pub fn url(&self)->String{
        format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{}?download=true",self.file)
    }
    pub fn total_bytes(&self,coreml:bool)->u64{self.bytes+if coreml{self.coreml.1}else{0}}
    pub fn status(&self,root:&Path,coreml:bool)->io::Result<ModelStatus>{
        let path=self.path(root,false)?;
        let file_len=checked_file_len(&path)?;
        let marked=file_len==Some(self.bytes)&&marker_matches(&suffixed(&path,".sha256"),self.sha256)?;
        let partial=checked_file_len(&suffixed(&path,".part"))?.unwrap_or(0);
        let mut installed=marked;
        let mut received=if marked{self.bytes}else{partial.min(self.bytes)};
        if coreml {
            let enc=checked_directory(root,&["models","ai-dictation",self.id,"1",self.coreml.0],false)?;
            let ready=marker_matches(&enc.join(".archive.sha256"),self.coreml.2)?;
            installed &=ready;
            if marked {received+=if ready{self.coreml.1}else{checked_file_len(&suffixed(&path,".coreml.part.zip"))?.unwrap_or(0).min(self.coreml.1)};}
        }
        Ok(ModelStatus{installed,received,total:self.total_bytes(coreml),needs_verification:file_len.is_some()&&!marked})
    }
    /// Selection and reuse verify actual bytes; a marker is not proof that a
    /// file has not been changed since Classic completed its original download.
    pub fn verify(&self,root:&Path,coreml:bool)->io::Result<bool>{
        let path=self.path(root,false)?;
        if !self.status(root,coreml)?.installed{return Ok(false);}
        Ok(hash_file(&path,self.bytes)?==self.sha256)
    }
}

pub fn suffixed(path:&Path,suffix:&str)->PathBuf{
    let mut name=path.as_os_str().to_os_string();name.push(suffix);PathBuf::from(name)
}
pub fn hash_file(path:&Path,expected:u64)->io::Result<String>{
    if checked_file_len(path)?!=Some(expected){return Err(invalid());}
    let mut file=File::open(path)?;
    let mut digest=Sha256::new();
    let mut buf=vec![0;256*1024];
    let mut count=0u64;
    loop{
        let n=file.read(&mut buf)?;
        if n==0{break;}
        count=count.checked_add(n as u64).ok_or_else(invalid)?;
        if count>expected{return Err(invalid());}
        digest.update(&buf[..n]);
    }
    if count!=expected{return Err(invalid());}
    Ok(hex::encode(digest.finalize()))
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct ModelStatus{pub installed:bool,pub received:u64,pub total:u64,pub needs_verification:bool}

/// One writer per fixed model. Different models cannot corrupt one another.
/// Classic's RandomAccessFile
/// uses an exclusive byte-range lock (Windows LockFileEx / Unix fcntl).
/// The lock file is deliberately never deleted: an interrupted process releases
/// its OS lock automatically, so resumable files remain usable.
pub struct StoreLock {
    // File must close before the process-local reservation is released:
    // POSIX record locks are process-scoped and close releases the lock.
    file: Option<File>,
    key: PathBuf,
    model_id: &'static str,
}
static PROCESS_LOCKS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<PathBuf>>> =
    std::sync::LazyLock::new(||std::sync::Mutex::new(std::collections::HashSet::new()));

impl StoreLock {
    pub fn acquire(root:&Path,model:&WhisperModel)->io::Result<Self>{
        if crate::whisper_models::model(model.id).is_none(){return Err(invalid());}
        let dir=checked_directory(root,&["models","ai-dictation"],true)?;
        let path=dir.join(format!(".{}.transfer.lock",model.id));
        checked_file_len(&path)?;
        let key=dunce::canonicalize(&dir)?.join(format!(".{}.transfer.lock",model.id));
        if !PROCESS_LOCKS.lock().map_err(|_|io::Error::other("Whisper lock registry unavailable"))?.insert(key.clone()){
            return Err(io::Error::new(io::ErrorKind::WouldBlock,"Whisper model is in use"));
        }
        let mut guard=Self{file:None,key,model_id:model.id};
        let file=OpenOptions::new().create(true).truncate(false).read(true).write(true).open(path)?;
        #[cfg(windows)]
        file.try_lock().map_err(|e|io::Error::new(io::ErrorKind::WouldBlock,format!("Whisper model store busy: {e}")))?;
        #[cfg(unix)] {
            use std::os::fd::AsRawFd;
            let mut lock:libc::flock=unsafe{std::mem::zeroed()};
            lock.l_type=libc::F_WRLCK as _;
            lock.l_whence=libc::SEEK_SET as _;
            lock.l_start=0;lock.l_len=1;
            if unsafe{libc::fcntl(file.as_raw_fd(),libc::F_SETLK,&lock)}==-1{
                return Err(io::Error::last_os_error());
            }
        }
        guard.file=Some(file);
        Ok(guard)
    }

    /// Only an ordinary curated Classic model path gets a shared lock.
    /// External custom Host model paths are outside this managed store.
    pub fn for_managed_model_file(path:&Path)->io::Result<Option<Self>> {
        let Some(version)=path.parent() else{return Ok(None);};
        let Some(id_dir)=version.parent() else{return Ok(None);};
        let Some(store)=id_dir.parent() else{return Ok(None);};
        let Some(models_dir)=store.parent() else{return Ok(None);};
        let Some(root)=models_dir.parent() else{return Ok(None);};
        if version.file_name().and_then(|n|n.to_str())!=Some("1")
            || store.file_name().and_then(|n|n.to_str())!=Some("ai-dictation")
            || models_dir.file_name().and_then(|n|n.to_str())!=Some("models"){return Ok(None);}
        let model=id_dir.file_name().and_then(|n|n.to_str()).and_then(crate::whisper_models::model);
        let Some(model)=model else{return Ok(None);};
        if id_dir.file_name().and_then(|n|n.to_str())!=Some(model.id)||path.file_name().and_then(|n|n.to_str())!=Some(model.file){return Ok(None);}
        let expected=model.path(root,false)?;
        if expected!=path{return Err(invalid());}
        let lock=Self::acquire(root,model)?;
        if checked_file_len(path)?.is_none(){return Err(io::Error::new(io::ErrorKind::NotFound,"Whisper model was removed"));}
        Ok(Some(lock))
    }

    /// Remove only the reviewed regular files, never the version directory,
    /// unknown neighboring files, symlinks, or the OS lock inode itself.
    /// Caller holds this lock while reading the current authoritative selection.
    pub fn remove_unselected(&self,root:&Path,model:&WhisperModel,selected:&str)->io::Result<u64>{
        let selected=crate::whisper_models::model(selected).ok_or_else(invalid)?;
        if selected.id==model.id{return Err(io::Error::new(io::ErrorKind::PermissionDenied,"Selected Whisper model cannot be removed"));}
        let dir=checked_directory(root,&["models","ai-dictation"],false)?;
        if self.model_id!=model.id||self.key!=dunce::canonicalize(dir)?.join(format!(".{}.transfer.lock",model.id)){return Err(invalid());}
        let path=model.path(root,false)?;
        let mut files=vec![path.clone()];
        for suffix in [".sha256",".part",".resume.json",".resume.json.tmp",".sha256.tmp"]{files.push(suffixed(&path,suffix));}
        // Preflight every entry before changing any file.
        let entries=files.into_iter().map(|path|checked_file_len(&path).map(|len|(path,len))).collect::<io::Result<Vec<_>>>()?;
        let mut removed=0u64;
        for (path,len) in entries{
            if let Some(len)=len{fs::remove_file(path)?;removed=removed.saturating_add(len);}
        }
        Ok(removed)
    }
}
impl Drop for StoreLock {
    fn drop(&mut self){
        // The owned file closes immediately after drop; releasing the OS lock
        // does not remove the inode used by other Classic/Native processes.
        if let Some(file)=self.file.take(){
            #[cfg(windows)] {let _=file.unlock();}
            drop(file);
        }
        if let Ok(mut locks)=PROCESS_LOCKS.lock(){locks.remove(&self.key);}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    const FIXTURE:WhisperModel=WhisperModel{id:"whisper-tiny",label:"Fixture",file:"fixture.bin",bytes:4,
        sha256:"9f64a747e1b97f131fabb6b447296c9b6f0201e79fb3c5356e6c77e89b6a806a",
        coreml:("encoder.mlmodelc",10,"fixture-encoder")};
    #[test]
    fn whisper_models_classic_inventory_requires_marker_and_real_hash_for_selection(){
        let root=tempfile::tempdir().unwrap();
        let path=FIXTURE.path(root.path(),true).unwrap();
        assert_eq!(FIXTURE.status(root.path(),false).unwrap().received,0);
        fs::write(suffixed(&path,".part"),[1,2]).unwrap();
        assert_eq!(FIXTURE.status(root.path(),false).unwrap().received,2);
        fs::write(&path,[1,2,3,4]).unwrap();
        assert!(FIXTURE.status(root.path(),false).unwrap().needs_verification);
        fs::write(suffixed(&path,".sha256"),FIXTURE.sha256).unwrap();
        assert!(FIXTURE.status(root.path(),false).unwrap().installed);
        assert!(FIXTURE.verify(root.path(),false).unwrap());
        assert!(!FIXTURE.verify(root.path(),true).unwrap());
        let encoder=checked_directory(root.path(),&["models","ai-dictation",FIXTURE.id,"1",FIXTURE.coreml.0],true).unwrap();
        fs::write(encoder.join(".archive.sha256"),FIXTURE.coreml.2).unwrap();
        assert!(FIXTURE.verify(root.path(),true).unwrap());
        fs::write(&path,[4,3,2,1]).unwrap();
        assert!(!FIXTURE.verify(root.path(),false).unwrap());
    }
    #[test]
    fn whisper_models_catalog_exact_ids_and_sizes(){
        assert_eq!(MODELS.len(),4);
        assert_eq!(model(LEGACY_MODEL).unwrap().id,DEFAULT_MODEL);
        assert!(model("../private").is_none());
        assert_eq!(MODELS.iter().map(|m|m.bytes).sum::<u64>(),1_287_286_340);
        assert!(MODELS.iter().all(|m|m.sha256.len()==64&&m.url().starts_with("https://huggingface.co/ggerganov/whisper.cpp/")));
    }
    #[test]
    fn whisper_models_catalog_matches_classic_source(){
        let dart=include_str!("../../../lib/src/features/ai_dictation/infra/ai_dictation_model_store.dart");
        for m in MODELS {
            assert!(dart.contains(m.id)&&dart.contains(m.file)&&dart.contains(m.sha256)&&dart.contains(&m.bytes.to_string()));
            assert!(dart.contains(m.coreml.0)&&dart.contains(&m.coreml.1.to_string())&&dart.contains(m.coreml.2));
        }
    }
    /// No downloads or model content: a child process probes the same OS lock.
    #[test]
    #[ignore = "subprocess probe used by lock interoperability tests"]
    fn whisper_lock_probe(){
        let root=PathBuf::from(std::env::var_os("ALERA_TEST_WHISPER_LOCK_ROOT").expect("test-only fixture root"));
        let want_busy=std::env::var("ALERA_TEST_WHISPER_LOCK_BUSY").as_deref()==Ok("1");
        let lock=StoreLock::acquire(&root,&MODELS[0]);
        assert_eq!(lock.is_err(),want_busy);
    }
    #[test]
    fn whisper_models_lock_is_cross_process_and_releases(){
        let root=tempfile::tempdir().unwrap();
        let probe=|busy:bool|{
            let status=std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--ignored","--exact","whisper_models::tests::whisper_lock_probe"])
                .env("ALERA_TEST_WHISPER_LOCK_ROOT",root.path())
                .env("ALERA_TEST_WHISPER_LOCK_BUSY",if busy{"1"}else{"0"})
                .output().unwrap();
            assert!(status.status.success(),"{}",String::from_utf8_lossy(&status.stdout));
        };
        let lock=StoreLock::acquire(root.path(),&MODELS[0]).unwrap();
        probe(true);
        drop(lock);
        probe(false);
    }
    #[test]
    fn whisper_models_remove_only_unselected_known_files_and_preserve_neighbors(){
        let root=tempfile::tempdir().unwrap();
        let path=FIXTURE.path(root.path(),true).unwrap();
        fs::write(&path,[1,2,3,4]).unwrap();
        fs::write(suffixed(&path,".sha256"),FIXTURE.sha256).unwrap();
        fs::write(suffixed(&path,".part"),[1,2]).unwrap();
        let neighbor=path.parent().unwrap().join("keep.txt");
        fs::write(&neighbor,"untouched").unwrap();
        let lock=StoreLock::acquire(root.path(),&FIXTURE).unwrap();
        assert!(StoreLock::acquire(root.path(),&FIXTURE).is_err());
        assert!(lock.remove_unselected(root.path(),&FIXTURE,FIXTURE.id).is_err());
        assert!(lock.remove_unselected(root.path(),&FIXTURE,"unknown").is_err());
        assert!(path.exists());
        let bad=suffixed(&path,".resume.json");
        fs::create_dir(&bad).unwrap();
        assert!(lock.remove_unselected(root.path(),&FIXTURE,DEFAULT_MODEL).is_err());
        assert!(path.exists());
        fs::remove_dir(bad).unwrap();
        assert_eq!(lock.remove_unselected(root.path(),&FIXTURE,DEFAULT_MODEL).unwrap(),70);
        assert!(!path.exists()&&!suffixed(&path,".part").exists());
        assert_eq!(fs::read_to_string(neighbor).unwrap(),"untouched");
        drop(lock);
        assert!(StoreLock::acquire(root.path(),&FIXTURE).is_ok());
    }
    #[test]
    fn whisper_models_managed_file_usage_refuses_concurrent_removal(){
        let root=tempfile::tempdir().unwrap();
        let path=MODELS[0].path(root.path(),true).unwrap();
        fs::write(&path,[1,2,3,4]).unwrap();
        let lease=StoreLock::for_managed_model_file(&path).unwrap().unwrap();
        assert!(StoreLock::acquire(root.path(),&MODELS[0]).is_err());
        drop(lease);
        assert!(StoreLock::acquire(root.path(),&MODELS[0]).is_ok());
        fs::remove_file(&path).unwrap();
        assert!(StoreLock::for_managed_model_file(&path).is_err());
    }

    #[test]
    fn whisper_models_unsafe_non_file_entries_refused(){
        let root=tempfile::tempdir().unwrap();
        let path=FIXTURE.path(root.path(),true).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(FIXTURE.status(root.path(),false).is_err());
    }
}
