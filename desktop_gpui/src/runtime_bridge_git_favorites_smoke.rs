//! Explicit opt-in, real isolated Host acceptance. Never connects to a
//! user's running Host or settings. Use ALERA_TEST_CLI_PATH to select a
//! reviewed local CLI executable and run the ignored test explicitly.
use super::*;
use serde_json::json;
use std::io::{BufRead,BufReader};
use std::net::TcpStream;

struct Host(Child);
impl Drop for Host {
    fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}
}

struct Client {
    reader:BufReader<TcpStream>,
    writer:TcpStream,
    id:u64,
    favorites_events:usize,
}
impl Client {
    fn connect(port:u16,token:&str)->Self {
        let writer=TcpStream::connect(("127.0.0.1",port)).unwrap();
        writer.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut client=Self{reader:BufReader::new(writer.try_clone().unwrap()),writer,id:0,favorites_events:0};
        let hello=client.request("hello",json!({"protocolVersion":4,"token":token,"clientKind":"app"}));
        assert_eq!(hello["ok"],true,"isolated Classic handshake rejected");
        client
    }
    fn read(&mut self)->Value{
        let mut line=String::new();
        assert!(self.reader.read_line(&mut line).unwrap()>0,"isolated Host closed socket");
        let message:Value=serde_json::from_str(&line).unwrap();
        if message["event"]=="gitFavoritesChanged"{self.favorites_events+=1;}
        message
    }
    fn request(&mut self,kind:&str,payload:Value)->Value{
        self.id+=1;
        serde_json::to_writer(&mut self.writer,&json!({"id":self.id,"type":kind,"payload":payload})).unwrap();
        self.writer.write_all(b"\n").unwrap();
        self.writer.flush().unwrap();
        loop{
            let message=self.read();
            if message["id"]==self.id{return message;}
        }
    }
    fn ok(&mut self,kind:&str,payload:Value)->Value{
        let response=self.request(kind,payload);
        assert_eq!(response["ok"],true,"isolated Host request {kind} refused: {response}");
        response["payload"].clone()
    }
    fn wait_favorites_event(&mut self,previous:usize){
        while self.favorites_events<=previous{self.read();}
    }
}

#[test]
#[ignore="requires explicit ALERA_TEST_CLI_PATH and isolated local Host startup"]
fn real_classic_protocol_and_gpui_cli_share_favorites(){
    let executable=std::env::var_os("ALERA_TEST_CLI_PATH").map(PathBuf::from).expect("Set explicit test CLI path");
    assert!(executable.is_absolute()&&executable.is_file());
    let fixture=tempfile::tempdir().unwrap();
    let root=fixture.path().join("repo");
    let linked=fixture.path().join("linked");
    std::fs::create_dir_all(&root).unwrap();
    let repo=git2::Repository::init(&root).unwrap();
    let signature=git2::Signature::now("Fixture","fixture@example.invalid").unwrap();
    let tree=repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
    let original=repo.commit(Some("HEAD"),&signature,&signature,"fixture",&tree,&[]).unwrap();
    repo.worktree("fixture-linked",&linked,None).unwrap();
    let runtime=fixture.path().join("host");
    std::fs::create_dir_all(&runtime).unwrap();
    let control=runtime.join("runtime-host.json");
    let token="isolated-git-favorites-test-token";
    let mut command=windowless_command(&executable);
    command.arg("runtime-host").arg("--runtime-dir").arg(&runtime)
        .arg("--control-file").arg(&control).arg("--token").arg(token)
        .arg("--empty-shutdown-delay-seconds").arg("60")
        .arg("--detached-session-shutdown-delay-seconds").arg("60")
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut host=Host(command.spawn().expect("Start isolated test Host"));
    let deadline=Instant::now()+Duration::from_secs(20);
    let port=loop{
        if let Ok(bytes)=std::fs::read(&control){
            if let Ok(value)=serde_json::from_slice::<Value>(&bytes){
                if let Some(port)=value["port"].as_u64(){break u16::try_from(port).unwrap();}
            }
        }
        assert!(host.0.try_wait().unwrap().is_none(),"isolated Host exited before startup");
        assert!(Instant::now()<deadline,"isolated Host startup timed out");
        thread::sleep(Duration::from_millis(50));
    };
    let mut classic=Client::connect(port,token);
    let mut observer=Client::connect(port,token);
    let root=dunce::canonicalize(&root).unwrap();
    let linked=dunce::canonicalize(&linked).unwrap();
    let now="2026-12-02T00:00:00Z";
    classic.ok("project.upsert",json!({"id":"fixture-project","name":"Fixture","repoPath":root,"createdAt":now,"updatedAt":now,"kind":"gitRepository"}));
    classic.ok("workspace.upsert",json!({
        "id":"fixture-linked","instanceId":"fixture-linked-instance","hostId":"local","projectId":"fixture-project",
        "name":"Linked","branch":"fixture-linked","path":linked,"createdAt":now,"updatedAt":now,
        "kind":"linked","status":"active","sourceBranch":null,"reusesExistingBranch":false,
        "isPinned":false,"tagIds":[],"tagNames":[],"sectionId":null,"parentWorkspaceId":null,"childCount":0,"archivedAt":null
    }));
    let scope=json!(["fixture-project",null]).to_string();
    let nested=json!(["fixture-project","nested/repo"]).to_string();
    let nested_path=root.join("nested").join("repo");
    std::fs::create_dir_all(nested_path.join("src")).unwrap();
    let nested_repo=git2::Repository::init(&nested_path).unwrap();
    std::fs::create_dir_all(root.join("ordinary")).unwrap();
    let bridge=RuntimeCliBridge::new(&executable,&runtime);
    let initial=bridge.git_favorites_for_workspace(&root).unwrap();
    assert_eq!(initial["present"],false);
    let before_event=observer.favorites_events;
    classic.ok("gitFavorites.seedClassic",json!({"scopes":{scope.clone():["main","feature/classic"],nested.clone():["nested-only"]}}));
    observer.wait_favorites_event(before_event);
    let native=parse_workspace_git_favorites(&bridge.git_favorites_for_workspace(&linked).unwrap()).unwrap();
    assert_eq!(native.scope_key,scope);
    assert_eq!(native.branches,["main","feature/classic"]);
    // Old Native JSON must never overwrite a real Classic selection.
    assert_eq!(bridge.git_favorites_seed_native(&linked,&["legacy/native".into()]).unwrap()["branches"],json!(native.branches));
    println!("PASS Classic protocol seed and notification -> GPUI CLI root/linked read");
    classic.ok("gitFavorites.get",json!({}));
    let before_event=classic.favorites_events;
    let next=vec!["main".into(),"refs/remotes/origin/feature".into()];
    let saved=parse_workspace_git_favorites(&bridge.git_favorites_compare_and_set(&linked,&native.branches,&next).unwrap()).unwrap();
    assert_eq!(saved.branches,next);
    classic.wait_favorites_event(before_event);
    let snapshot=classic.ok("gitFavorites.get",json!({}));
    assert_eq!(snapshot["scopes"][&scope],json!(next));
    assert_eq!(snapshot["scopes"][&nested],json!(["nested-only"]));
    println!("PASS GPUI CLI CAS -> Classic authenticated event and exact readback");
    let stale=classic.request("gitFavorites.compareAndSet",json!({"scopeKey":scope,"expected":native.branches,"value":["stale"]}));
    assert_eq!(stale["ok"],false);
    assert!(bridge.git_favorites_compare_and_set(&root,&native.branches,&["stale-native".into()]).is_err());
    assert_eq!(bridge.git_favorites_for_workspace(&root).unwrap()["branches"],json!(next));
    observer.ok("gitFavorites.get",json!({}));
    let before_event=observer.favorites_events;
    classic.ok("gitFavorites.compareAndSet",json!({"scopeKey":scope,"expected":next,"value":[]}));
    observer.wait_favorites_event(before_event);
    assert_eq!(bridge.git_favorites_for_workspace(&linked).unwrap()["branches"],json!([]));
    assert_eq!(bridge.git_favorites_seed_native(&root,&["legacy/native".into()]).unwrap()["branches"],json!([]));
    let final_snapshot=classic.ok("gitFavorites.get",json!({}));
    assert_eq!(final_snapshot["scopes"][&scope],json!([]));
    assert_eq!(final_snapshot["scopes"][&nested],json!(["nested-only"]));
    let directory_snapshot=bridge.git_favorites_for_directory(&root,"ordinary").unwrap();
    assert_eq!(directory_snapshot.scope_key,scope);
    let nested_snapshot=bridge.git_favorites_for_directory(&root,"nested/repo/src").unwrap();
    assert_eq!(nested_snapshot.scope_key,nested);
    assert_eq!(nested_snapshot.branches,["nested-only"]);
    assert!(bridge.git_favorites_cas_for_directory(&root,"nested/repo",&scope,&nested_snapshot.branches,&["wrong-scope".into()]).is_err());
    assert!(bridge.git_favorites_for_directory(&root,"../linked").is_err());
    classic.ok("gitFavorites.get",json!({}));
    let before_event=classic.favorites_events;
    let new_pins=vec!["nested-native".into(),"refs/remotes/origin/nested".into()];
    let saved=bridge.git_favorites_cas_for_directory(&root,"nested/repo/src",&nested,&nested_snapshot.branches,&new_pins).unwrap();
    assert_eq!(saved.branches,new_pins);
    classic.wait_favorites_event(before_event);
    let catalog=classic.ok("gitFavorites.get",json!({}));
    assert_eq!(catalog["scopes"][&nested],json!(new_pins));
    assert_eq!(catalog["scopes"][&scope],json!([]));
    assert!(bridge.git_favorites_cas_for_directory(&root,"nested/repo",&nested,&nested_snapshot.branches,&[]).is_err());
    classic.ok("gitFavorites.compareAndSet",json!({"scopeKey":nested,"expected":new_pins,"value":[]}));
    assert_eq!(bridge.git_favorites_for_directory(&root,"nested/repo").unwrap().branches,Vec::<String>::new());
    assert!(nested_repo.is_empty().unwrap());
    // Remove only fixture directories before checking parent Git cleanliness.
    drop(nested_repo);
    std::fs::remove_dir_all(root.join("nested")).unwrap();
    std::fs::remove_dir_all(root.join("ordinary")).unwrap();
    println!("PASS actual scoped CLI/Classic CAS, directory normalization, wrong-scope and traversal rejection");
    assert_eq!(repo.head().unwrap().target(),Some(original));
    assert!(repo.statuses(None).unwrap().is_empty());
    println!("PASS stale CAS rejection, empty tombstone, independent nested scope, and unchanged Git HEAD/worktree");
}
