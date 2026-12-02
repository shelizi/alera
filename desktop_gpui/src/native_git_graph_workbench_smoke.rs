//! Opt-in debug-only acceptance of the real Workbench, with an owned Git
//! fixture and no user session/settings/Host startup. The regular widgets,
//! file-row listeners, workers, viewport and keyboard dispatch are used.
use super::*;
use alera_gpui_desktop::git_compare_search::CompareFindLane;
use gpui_kit::base::ScrollbarHandle;
use native_git_compare_viewport::{CompareViewport, CompareViewportKey, CompareViewportOwner};

use crate::native_components::review_action;

// Actual painted badge bounds from the shared production renderer. These
// probes are only present in the isolated debug smoke build.
thread_local! {
    static SIDEBAR_BADGES:std::cell::RefCell<std::collections::HashMap<(String,String),gpui::Bounds<gpui::Pixels>>>=Default::default();
    static SIDEBAR_COMMITS:std::cell::RefCell<std::collections::HashSet<usize>>=Default::default();
    static FAVORITE_STARS:std::cell::RefCell<std::collections::HashMap<(bool,String,String),(gpui::Bounds<gpui::Pixels>,bool,bool)>>=Default::default();
    static GRAPH_SUBJECTS:std::cell::RefCell<std::collections::HashMap<String,gpui::Bounds<gpui::Pixels>>>=Default::default();
    static GRAPH_OVERFLOW:std::cell::RefCell<std::collections::HashMap<String,(gpui::Bounds<gpui::Pixels>,usize)>>=Default::default();
}
pub(super) fn clear_sidebar_badges(){SIDEBAR_BADGES.with(|badges|badges.borrow_mut().clear());SIDEBAR_COMMITS.with(|rows|rows.borrow_mut().clear());FAVORITE_STARS.with(|stars|stars.borrow_mut().clear());GRAPH_SUBJECTS.with(|rows|rows.borrow_mut().clear());GRAPH_OVERFLOW.with(|rows|rows.borrow_mut().clear());}
pub(super) fn record_sidebar_commit(index:usize){SIDEBAR_COMMITS.with(|rows|{rows.borrow_mut().insert(index);});}
fn sidebar_constructed_rows()->usize{SIDEBAR_COMMITS.with(|rows|rows.borrow().len())}
pub(super) fn record_sidebar_badge(oid:String,label:String,bounds:gpui::Bounds<gpui::Pixels>){
    SIDEBAR_BADGES.with(|badges|badges.borrow_mut().insert((oid,label),bounds));
}
fn sidebar_badge(oid:&str,label:&str)->Option<gpui::Bounds<gpui::Pixels>>{
    SIDEBAR_BADGES.with(|badges|badges.borrow().get(&(oid.to_owned(),label.to_owned())).copied())
}
pub(super) fn probe_favorite_star(sidebar:bool,oid:String,label:String,selected:bool,enabled:bool,button:Button)->gpui::AnyElement{
    div().relative().flex_shrink_0().child(button)
        .child(gpui::canvas(|bounds,_,_|bounds,move |bounds,_,_,_|{
            FAVORITE_STARS.with(|stars|stars.borrow_mut().insert((sidebar,oid.clone(),label.clone()),(bounds,selected,enabled)));
        }).absolute().top_0().left_0().w_full().h_full()).into_any_element()
}
fn favorite_star(sidebar:bool,oid:&str,label:&str)->Option<(gpui::Bounds<gpui::Pixels>,bool,bool)>{
    FAVORITE_STARS.with(|stars|stars.borrow().get(&(sidebar,oid.to_owned(),label.to_owned())).copied())
}
fn click_favorite_star(sidebar:bool,oid:&str,selected:bool,enabled:bool,window:&mut Window,cx:&mut App)->Result<bool,String>{
    let Some((bounds,actual,ready))=favorite_star(sidebar,oid,"fixture-base")else{return Ok(false);};
    if actual!=selected || ready!=enabled{return Ok(false);}
    let viewport=window.viewport_size();
    require(bounds.size.width>=px(12.)&&bounds.size.height>=px(12.)&&bounds.left()>=px(0.)&&bounds.top()>=px(0.)&&bounds.right()<=viewport.width&&bounds.bottom()<=viewport.height,"favorite star has clipped hit target")?;
    click(gpui::point(bounds.left()+bounds.size.width/2.,bounds.top()+bounds.size.height/2.),window,cx);
    Ok(true)
}

pub(super) fn record_graph_subject(oid:String,bounds:gpui::Bounds<gpui::Pixels>){
    GRAPH_SUBJECTS.with(|rows|rows.borrow_mut().insert(oid,bounds));
}
pub(super) fn probe_graph_overflow(oid:String,hidden:usize,button:impl IntoElement)->gpui::AnyElement{
    div().relative().flex_shrink_0().child(button).child(gpui::canvas(|bounds,_,_|bounds,move |bounds,_,_,_|{
        GRAPH_OVERFLOW.with(|rows|rows.borrow_mut().insert(oid.clone(),(bounds,hidden)));
    }).absolute().top_0().left_0().w_full().h_full()).into_any_element()
}
fn graph_subject(oid:&str)->Option<gpui::Bounds<gpui::Pixels>>{GRAPH_SUBJECTS.with(|rows|rows.borrow().get(oid).copied())}
fn graph_overflow(oid:&str)->Option<(gpui::Bounds<gpui::Pixels>,usize)>{GRAPH_OVERFLOW.with(|rows|rows.borrow().get(oid).copied())}

fn right_click(position:gpui::Point<gpui::Pixels>,window:&mut Window,cx:&mut App){
    let modifiers=gpui::Modifiers::default();
    window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent{position,modifiers,pressed_button:None}),cx);
    window.dispatch_event(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent{button:gpui::MouseButton::Right,position,modifiers,click_count:1,first_mouse:false}),cx);
    window.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent{button:gpui::MouseButton::Right,position,modifiers,click_count:1}),cx);
}


fn click_review(id:&str,enabled:bool,window:&mut Window,cx:&mut App)->Result<bool,String>{
    let Some((bounds,ready))=review_action(id) else{return Ok(false);};
    if ready!=enabled {return Ok(false);}
    require(window.has_active_dialog(cx),"review action visible without dialog")?;
    require(bounds.size.width>px(20.) && bounds.size.height>px(16.),"review action has empty hit target")?;
    let viewport=window.viewport_size();
    require(bounds.left()>=px(0.) && bounds.top()>=px(0.) && bounds.right()<=viewport.width && bounds.bottom()<=viewport.height,"review action clipped outside native viewport")?;
    click(gpui::point(bounds.left()+bounds.size.width/2.,bounds.top()+bounds.size.height/2.),window,cx);
    Ok(true)
}

fn fixture_repo(fixture:&Fixture)->Result<git2::Repository,String>{git2::Repository::open(&fixture.root).map_err(|e|e.to_string())}

fn clean_fixture_files(fixture:&Fixture)->Result<(),String>{
    let repo=fixture_repo(fixture)?;
    let head=repo.head().and_then(|head|head.peel_to_commit()).map_err(|e|e.to_string())?;
    let tree=head.tree().map_err(|e|e.to_string())?;
    for file in ["a-large.txt","b-small.txt"] {
        let blob=tree.get_path(Path::new(file)).and_then(|entry|repo.find_blob(entry.id())).map_err(|e|e.to_string())?;
        std::fs::write(fixture.root.join(file),blob.content()).map_err(|e|e.to_string())?;
    }
    Ok(())
}

fn restore_fixture_sentinels(fixture:&Fixture)->Result<(),String>{
    for file in ["a-large.txt","b-small.txt"] {
        std::fs::write(fixture.root.join(file),"dirty worktree sentinel\n").map_err(|e|e.to_string())?;
    }
    fixture.verify_untouched()
}

pub(super) struct Fixture {
    pub root: PathBuf,
    pub target: String,
    base: String,
    index: Vec<u8>,
}

impl Fixture {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().join(format!("alera-graph-smoke-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root)?;
        // The guard is created before Git operations, so failures also clean up.
        let mut fixture = Self {
            root,
            target: String::new(),
            base: String::new(),
            index: Vec::new(),
        };
        let repo = git2::Repository::init(&fixture.root)?;
        repo.config()?.set_bool("core.autocrlf", false)?;
        let sig = git2::Signature::now("Alera smoke", "smoke@example.invalid")?;
        let before: String = (1..=12_000)
            .map(|line| match line {
                520 => "prefix needle\n".to_owned(),
                4500 => "let needle = 1;\n".to_owned(),
                11000 => "tail marker\n".to_owned(),
                _ => format!("record {line:05} unchanged source line\n"),
            })
            .collect();
        let after = before.replace("let needle = 1;", "let NEEDLE = 2;");
        let commit = |large: &str,
                      small: &str,
                      message: &str,
                      parent: Option<git2::Oid>|
         -> Result<git2::Oid, Box<dyn std::error::Error>> {
            std::fs::write(fixture.root.join("a-large.txt"), large)?;
            std::fs::write(fixture.root.join("b-small.txt"), small)?;
            let mut index = repo.index()?;
            index.add_path(Path::new("a-large.txt"))?;
            index.add_path(Path::new("b-small.txt"))?;
            index.write()?;
            let tree = repo.find_tree(index.write_tree()?)?;
            let parent = parent.map(|oid| repo.find_commit(oid)).transpose()?;
            let parents: Vec<_> = parent.iter().collect();
            Ok(repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &parents)?)
        };
        let base = commit(&before, "old small\n", "fixture base", None)?;
        fixture.base = base.to_string();
        repo.branch("fixture-base", &repo.find_commit(base)?, false)?;
        let target = commit(&after, "small unique\n", "fixture target", Some(base))?;
        fixture.target = target.to_string();
        fixture.index = std::fs::read(repo.path().join("index"))?;
        std::fs::write(
            fixture.root.join("a-large.txt"),
            "dirty worktree sentinel\n",
        )?;
        std::fs::write(
            fixture.root.join("b-small.txt"),
            "dirty worktree sentinel\n",
        )?;
        Ok(fixture)
    }

    fn verify_untouched(&self) -> Result<(), String> {
        let repo = git2::Repository::open(&self.root).map_err(|e| e.to_string())?;
        require(
            repo.head()
                .ok()
                .and_then(|head| head.target())
                .map(|oid| oid.to_string())
                .as_deref()
                == Some(&self.target),
            "HEAD changed",
        )?;
        require(
            std::fs::read(repo.path().join("index")).map_err(|e| e.to_string())? == self.index,
            "Git index changed",
        )?;
        for file in ["a-large.txt", "b-small.txt"] {
            require(
                std::fs::read_to_string(self.root.join(file)).map_err(|e| e.to_string())?
                    == "dirty worktree sentinel\n",
                "working file changed",
            )?;
        }
        Ok(())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn require(ok: bool, message: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

fn click(position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut App) {
    click_with_modifiers(position,gpui::Modifiers::default(),window,cx);
}

fn click_with_modifiers(position:gpui::Point<gpui::Pixels>,modifiers:gpui::Modifiers,window:&mut Window,cx:&mut App){
    window.dispatch_event(
        gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
            position,
            modifiers,
            pressed_button: None,
        }),
        cx,
    );
    window.dispatch_event(
        gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
            button: gpui::MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    window.dispatch_event(
        gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
            button: gpui::MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
        }),
        cx,
    );
}

fn key(chord: &'static str, window: &mut Window, cx: &mut App) {
    window.dispatch_keystroke(gpui::Keystroke::parse(chord).unwrap(), cx);
}

fn viewport(view: &Workbench, full: bool, split: bool) -> Option<CompareViewport> {
    view.git_compare_viewports
        .get(&CompareViewportKey {
            owner: CompareViewportOwner::Graph(view.git_diff_request),
            full,
            split,
        })
        .cloned()
}

fn find(view: &Workbench) -> Option<native_git_compare_find_ui::CompareFindUi> {
    view.git_compare_find
        .get(&CompareViewportOwner::Graph(view.git_diff_request))
        .cloned()
}

fn ready(view: &Workbench, index: usize) -> bool {
    view.git_graph_compare_center
        && !view.git_diff_loading
        && !view.git_branch_compare_loading
        && view.git_graph_compare_selected == Some(index)
}

fn page(view: &Workbench) -> Option<usize> {
    view.git_graph_compare_patch.full_page.map(|info| info.page)
}

/// Find the actual rendered virtual-list position, not the real commit index.
fn tracking_viewport_position(view:&Workbench,kind:Option<GitGraphBoundaryKind>,commit:&str)->Option<usize>{
    if view.git_loading || view.git_history_loading{return None;}
    let history=view.git_history.as_ref()?;
    let graph=view.git_graph_render_cache.as_ref()?;
    if graph.history_request!=view.git_history_request{return None;}
    let boundaries=history.tracking_boundaries(&view.git_history_options,"");
    if boundaries.len()!=2{return None;}
    let projection=GraphViewportProjection::new(Arc::new((0..graph.prepared.rows.len()).collect()),&graph.prepared,boundaries);
    let position=projection.viewport(0..projection.len()).position(|entry|match entry{
        GraphViewportEntry::Boundary{boundary,..}=>Some(boundary.kind)==kind,
        GraphViewportEntry::Commit(index)=>kind.is_none() && graph.prepared.rows[index].commit.oid==commit,
    });
    position
}


// A real authenticated Classic-protocol peer of the isolated Native UI.
// This module is compiled only by the opt-in debug Workbench smoke.
struct FavoritePeer {
    reader:std::io::BufReader<std::net::TcpStream>,
    writer:std::net::TcpStream,
    next_id:u64,
    events:usize,
}
impl FavoritePeer{
    fn request(&mut self,kind:&str,payload:serde_json::Value)->Result<serde_json::Value,String>{
        use std::io::{BufRead,Write};
        self.next_id+=1;
        let id=self.next_id;
        serde_json::to_writer(&mut self.writer,&serde_json::json!({"id":id,"type":kind,"payload":payload})).map_err(|e|e.to_string())?;
        self.writer.write_all(b"\n").map_err(|e|e.to_string())?;
        self.writer.flush().map_err(|e|e.to_string())?;
        loop{
            let mut line=String::new();
            if self.reader.read_line(&mut line).map_err(|e|e.to_string())?==0{return Err("isolated Host disconnected".into());}
            let reply:serde_json::Value=serde_json::from_str(&line).map_err(|e|e.to_string())?;
            if reply["event"]=="gitFavoritesChanged"{self.events+=1;}
            if reply["id"]==id{
                if reply["ok"]!=true{return Err(format!("isolated Classic request {kind} failed: {reply}"));}
                return Ok(reply["payload"].clone());
            }
        }
    }

    fn pins(&mut self,scope:&str)->Result<Vec<String>,String>{
        let snapshot=self.request("gitFavorites.get",serde_json::json!({}))?;
        serde_json::from_value(snapshot["scopes"][scope].clone()).map_err(|e|e.to_string())
    }

    fn replace(&mut self,scope:&str,expected:&[&str],next:&[&str])->Result<(),String>{
        self.request("gitFavorites.compareAndSet",serde_json::json!({"scopeKey":scope,"expected":expected,"value":next})).map(|_|())
    }
}
struct FavoriteHost {
    process:std::process::Child,
    runtime:PathBuf,
    peer:Option<FavoritePeer>,
    bridge:RuntimeCliBridge,
    root_scope:String,
    nested_scope:String,
    nested_oid:String,
}
impl Drop for FavoriteHost{
    fn drop(&mut self){
        self.peer.take();
        let _=self.process.kill();
        let _=self.process.wait();
        let _=std::fs::remove_dir_all(&self.runtime);
    }
}
impl FavoriteHost{
    fn start(executable:&Path,fixture:&Fixture)->Result<Self,String>{
        use std::process::{Command,Stdio};
        require(executable.is_absolute() && executable.is_file(),"explicit ALERA_TEST_CLI_PATH must be an existing absolute executable")?;
        let runtime=std::env::temp_dir().join(format!("alera-graph-favorites-host-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir(&runtime).map_err(|e|e.to_string())?;
        let control=runtime.join("runtime-host.json");
        let token=uuid::Uuid::new_v4().to_string();
        let mut command=Command::new(executable);
        #[cfg(windows)]{
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        command.arg("runtime-host").arg("--runtime-dir").arg(&runtime)
            .arg("--control-file").arg(&control).arg("--token").arg(&token)
            .arg("--empty-shutdown-delay-seconds").arg("60")
            .arg("--detached-session-shutdown-delay-seconds").arg("60")
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let process=match command.spawn(){
            Ok(process)=>process,
            Err(error)=>{let _=std::fs::remove_dir_all(&runtime);return Err(error.to_string());}
        };
        let bridge=RuntimeCliBridge::new(executable,&runtime);
        let mut host=Self{process,runtime,peer:None,bridge,root_scope:serde_json::json!(["fixture-project",null]).to_string(),
            nested_scope:serde_json::json!(["fixture-project","nested/repo"]).to_string(),nested_oid:String::new()};
        let deadline=Instant::now()+Duration::from_secs(15);
        let port=loop{
            if let Ok(bytes)=std::fs::read(&control){
                if let Ok(value)=serde_json::from_slice::<serde_json::Value>(&bytes){
                    if let Some(port)=value["port"].as_u64(){break u16::try_from(port).map_err(|e|e.to_string())?;}
                }
            }
            require(host.process.try_wait().map_err(|e|e.to_string())?.is_none(),"isolated Host exited before startup")?;
            require(Instant::now()<deadline,"isolated Host startup timeout")?;
            std::thread::sleep(Duration::from_millis(50));
        };
        let writer=std::net::TcpStream::connect(("127.0.0.1",port)).map_err(|e|e.to_string())?;
        writer.set_read_timeout(Some(Duration::from_secs(5))).map_err(|e|e.to_string())?;
        let mut peer=FavoritePeer{reader:std::io::BufReader::new(writer.try_clone().map_err(|e|e.to_string())?),writer,next_id:0,events:0};
        peer.request("hello",serde_json::json!({"protocolVersion":4,"token":token,"clientKind":"app"}))?;
        let root=dunce::canonicalize(&fixture.root).map_err(|e|e.to_string())?;
        peer.request("project.upsert",serde_json::json!({"id":"fixture-project","name":"Fixture","repoPath":root,"createdAt":"2026-12-02T00:00:00Z","updatedAt":"2026-12-02T00:00:00Z","kind":"gitRepository"}))?;
        peer.request("gitFavorites.seedClassic",serde_json::json!({"scopes":{host.root_scope.clone():[],host.nested_scope.clone():[]}}))?;
        let nested=root.join("nested").join("repo");
        std::fs::create_dir_all(&nested).map_err(|e|e.to_string())?;
        let repo=git2::Repository::init(&nested).map_err(|e|e.to_string())?;
        let sig=git2::Signature::now("Fixture","fixture@example.invalid").map_err(|e|e.to_string())?;
        let tree=repo.find_tree(repo.treebuilder(None).and_then(|tree|tree.write()).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
        let oid=repo.commit(Some("HEAD"),&sig,&sig,"nested fixture",&tree,&[]).map_err(|e|e.to_string())?;
        repo.branch("fixture-base",&repo.find_commit(oid).map_err(|e|e.to_string())?,false).map_err(|e|e.to_string())?;
        host.nested_oid=oid.to_string();
        host.peer=Some(peer);
        Ok(host)
    }

    fn root_pins(&mut self)->Result<Vec<String>,String>{self.peer.as_mut().ok_or("isolated peer absent")?.pins(&self.root_scope)}
    fn nested_pins(&mut self)->Result<Vec<String>,String>{self.peer.as_mut().ok_or("isolated peer absent")?.pins(&self.nested_scope)}
    fn replace_root(&mut self,expected:&[&str],next:&[&str])->Result<(),String>{
        self.peer.as_mut().ok_or("isolated peer absent")?.replace(&self.root_scope,expected,next)
    }
    fn replace_nested(&mut self,expected:&[&str],next:&[&str])->Result<(),String>{
        self.peer.as_mut().ok_or("isolated peer absent")?.replace(&self.nested_scope,expected,next)
    }
}

pub(super) struct Scenario {
    step: usize,
    waited: usize,
    burst_dispatched: usize,
    sidebar_graph:Option<Arc<PreparedGitGraph>>,
    sidebar_indices:Option<Arc<Vec<usize>>>,
    favorite_host:Option<FavoriteHost>,
    favorite_history_request:u64,
    live_favorites:Option<PathBuf>,
}

impl Scenario {
    pub fn new() -> Self {
        Self {
            step: 0,
            waited: 0,
            burst_dispatched: 0,
            sidebar_graph:None,
            sidebar_indices:None,
            favorite_host:None,
            favorite_history_request:0,
            live_favorites:std::env::var_os("ALERA_TEST_CLI_PATH").map(PathBuf::from),
        }
    }

    pub fn tick(
        &mut self,
        fixture: &Fixture,
        entity: &Entity<Workbench>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<bool, String> {
        if self.step==75 && self.live_favorites.is_none(){self.step=87;}
        let advanced = self
            .advance(fixture, entity, window, cx)
            .map_err(|error| format!("step {}: {error}", self.step))?;
        if advanced {
            self.step += 1;
            self.waited = 0;
        } else {
            self.waited += 1;
            if self.waited > 140 {
                let view = entity.read(cx);
                return Err(format!("step {} timed out: selected={:?} page={:?} history={:?} history_loaded={} history_loading={} graph_cache={} graph_open={} tab_open={} pane={:?} viewport={:?} graph_bounds={:?} preview_loading={} branch_loading={} diff={:?}",
                    self.step, view.git_graph_compare_selected, page(view), view.git_history_error,
                    view.git_history.is_some(), view.git_history_loading, view.git_graph_render_cache.is_some(),
                    view.git_graph_center_open, view.git_history_tab_open, view.mixed_panes.active_in(PaneSlot::Primary),
                    window.viewport_size(), view.git_center_graph_scroll.0.borrow().base_handle.bounds(),
                    view.git_diff_loading, view.git_branch_compare_loading,
                    view.git_diff.as_deref().map(|s| s.chars().take(160).collect::<String>())));
            }
        }
        Ok(self.step >= 92)
    }

    fn advance(
        &mut self,
        fixture: &Fixture,
        entity: &Entity<Workbench>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<bool, String> {
        let view = entity.read(cx);
        match self.step {
            0 => {
                require(
                    view.runtime_bridge.is_none()
                        && view.session_store.is_none()
                        && view.native_settings_store.is_none(),
                    "fixture was not isolated",
                )?;
                entity.update(cx, |view, cx| view.open_center_git_graph(cx));
            }
            1 => {
                if view.git_history_loading || view.git_history.is_none() {
                    return Ok(false);
                }
                let Some(cache) = &view.git_graph_render_cache else {
                    return Ok(false);
                };
                require(
                    cache
                        .prepared
                        .rows
                        .first()
                        .is_some_and(|row| row.commit.oid == fixture.target),
                    "expected target at top of Graph",
                )?;
                let bounds = view.git_center_graph_scroll.0.borrow().base_handle.bounds();
                if bounds.size.height < px(28.) || bounds.size.width < px(100.) {
                    return Ok(false);
                }
                click(
                    gpui::point(bounds.left() + px(70.), bounds.top() + px(14.)),
                    window,
                    cx,
                );
            }
            2 => {
                if !ready(view, 0) {
                    return Ok(false);
                }
                let comparison = view
                    .git_branch_comparison
                    .as_ref()
                    .ok_or("missing commit comparison")?;
                require(
                    comparison.target_oid == fixture.target && comparison.files.len() == 2,
                    "commit comparison snapshot wrong",
                )?;
                require(
                    view.git_diff.as_ref().is_some_and(|text| {
                        text.contains("NEEDLE")
                            && !text.contains("small unique")
                            && !text.contains("dirty worktree")
                    }),
                    "selected patch not isolated",
                )?;
                require(
                    view.git_graph_compare_patch.full_deferred(),
                    "full projection was not lazy",
                )?;
                if viewport(view, false, false).is_none() {
                    return Ok(false);
                }
                println!("PASS real Workbench Graph row click, automatic first-file selection and lazy patch");
                entity.update(cx, |view, cx| {
                    view.git_graph_compare_full = true;
                    view.git_graph_compare_split = true;
                    view.ensure_graph_full_preview(cx);
                    cx.notify();
                });
            }
            3 => {
                if page(view) != Some(0) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                let bounds = vp.horizontal.viewport_bounds();
                if bounds.size.height < px(50.) || bounds.size.width < px(80.) {
                    return Ok(false);
                }
                click(
                    gpui::point(bounds.left() + px(65.), bounds.top() + px(32.)),
                    window,
                    cx,
                );
                key("ctrl-f", window, cx);
            }
            4 => {
                let Some(find) = find(view) else {
                    return Ok(false);
                };
                if !find.is_visible() || !find.input.focus_handle(cx).is_focused(window) {
                    return Ok(false);
                }
                for letter in ["n", "e", "e", "d", "l", "e"] {
                    key(letter, window, cx);
                }
            }
            5 => {
                if page(view) != Some(1) {
                    return Ok(false);
                }
                let (Some(vp), Some(find)) = (viewport(view, true, true), find(view)) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("1/3".into(), true)
                    || vp.search_count() != (1, 1)
                {
                    return Ok(false);
                }
                require(
                    vp.search_ranges(7, CompareFindLane::Left) == vec![(7..13, true)],
                    "incorrect left hit",
                )?;
                require(
                    vp.search_ranges(7, CompareFindLane::Right) == vec![(7..13, true)],
                    "incorrect right hit",
                )?;
                require(
                    find.input.focus_handle(cx).is_focused(window),
                    "search focus lost on real automatic page load",
                )?;
                println!(
                    "PASS real Workbench cross-page Ctrl+F and precise shared context highlight"
                );
                key("enter", window, cx);
            }
            6 => {
                if page(view) != Some(8) {
                    return Ok(false);
                }
                let (Some(vp), Some(find)) = (viewport(view, true, true), find(view)) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("2/3".into(), true)
                    || vp.search_count() != (1, 2)
                {
                    return Ok(false);
                }
                key("enter", window, cx);
            }
            7 => {
                let (Some(vp), Some(find)) = (viewport(view, true, true), find(view)) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("3/3".into(), true)
                    || vp.search_count() != (2, 2)
                {
                    return Ok(false);
                }
                entity.update(cx, |view, cx| {
                    view.git_graph_compare_split = false;
                    cx.notify();
                });
            }
            8 => {
                let (Some(vp), Some(find)) = (viewport(view, true, false), find(view)) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("3/3".into(), true)
                    || vp.search_count() != (2, 2)
                {
                    return Ok(false);
                }
                require(
                    find.input.focus_handle(cx).is_focused(window),
                    "layout toggle lost focus",
                )?;
                key("shift-enter", window, cx);
            }
            9 => {
                let Some(vp) = viewport(view, true, false) else {
                    return Ok(false);
                };
                if vp.search_count() != (1, 2) {
                    return Ok(false);
                }
                key("shift-enter", window, cx);
            }
            10 => {
                if page(view) != Some(1) {
                    return Ok(false);
                }
                let (Some(vp), Some(find)) = (viewport(view, true, false), find(view)) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("1/3".into(), true) {
                    return Ok(false);
                }
                println!("PASS real Workbench Enter/Shift+Enter and unified layout ordinal");
                let bounds = view
                    .git_graph_compare_files_scroll
                    .0
                    .borrow()
                    .base_handle
                    .bounds();
                let y = native_compared_file_ui::COMPARED_FILE_ROW_HEIGHT * 1.5;
                require(bounds.size.height > px(y), "second file not visible")?;
                click(
                    gpui::point(bounds.left() + px(50.), bounds.top() + px(y)),
                    window,
                    cx,
                );
            }
            11 => {
                if !ready(view, 1) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, false) else {
                    return Ok(false);
                };
                require(
                    view.git_diff.as_ref().is_some_and(|text| {
                        text.contains("small unique") && !text.contains("NEEDLE")
                    }),
                    "wrong second file patch",
                )?;
                require(
                    vp.search_count() == (0, 0) && find(view).is_some_and(|f| !f.is_visible()),
                    "search leaked across file switch",
                )?;
                let bounds = view
                    .git_graph_compare_files_scroll
                    .0
                    .borrow()
                    .base_handle
                    .bounds();
                click(
                    gpui::point(
                        bounds.left() + px(50.),
                        bounds.top() + px(native_compared_file_ui::COMPARED_FILE_ROW_HEIGHT * 0.5),
                    ),
                    window,
                    cx,
                );
            }
            12 => {
                if !ready(view, 0) || page(view) != Some(1) {
                    return Ok(false);
                }
                require(
                    find(view).is_some_and(|f| !f.is_visible()),
                    "cached file restored stale search",
                )?;
                window.resize(size(px(900.), px(680.)));
                entity.update(cx, |view, cx| {
                    view.git_graph_compare_full = false;
                    cx.notify();
                });
            }
            13 => {
                let Some(vp) = viewport(view, false, false) else {
                    return Ok(false);
                };
                require(
                    vp.horizontal.viewport_bounds().size.width > px(80.),
                    "narrow diff viewport collapsed",
                )?;
                entity.update(cx, |view, cx| {
                    view.git_graph_compare_split = true;
                    cx.notify();
                });
            }
            14 => {
                let Some(vp) = viewport(view, false, true) else {
                    return Ok(false);
                };
                require(
                    vp.horizontal.viewport_bounds().size.width > px(80.),
                    "narrow split patch collapsed",
                )?;
                println!("PASS real Workbench native file clicks, cached page, narrow layout and all four modes");
                entity.update(cx, |view, cx| {
                    view.close_center_branch_compare(cx);
                    view.compare_git_graph_center_branch(
                        "fixture-base".into(),
                        CompareDirection::SelectedToCurrent,
                        view.workspace_generation,
                        cx,
                    );
                });
            }
            15 => {
                if !ready(view, 0) {
                    return Ok(false);
                }
                let comparison = view
                    .git_branch_comparison
                    .as_ref()
                    .ok_or("branch comparison absent")?;
                require(
                    comparison.basis
                        == alera_gpui_desktop::git_branch_compare::ComparisonBasis::BranchTips
                        && comparison.target_oid == fixture.target
                        && comparison.files.len() == 2,
                    "branch comparison did not share correct immutable source",
                )?;
                require(
                    view.git_diff.as_ref().is_some_and(|text| {
                        text.contains("NEEDLE") && !text.contains("dirty worktree")
                    }),
                    "branch patch wrong",
                )?;
                println!("PASS real Workbench branch-tip comparison reuses committed navigator");
                require(
                    view.git_comparison_discovery.is_idle(),
                    "branch discovery slot not retired",
                )?;
                self.burst_dispatched = view.git_comparison_discovery.dispatched();
                entity.update(cx, |view, cx| {
                    // A single UI turn deliberately queues alternating real
                    // commits faster than any completion can apply.
                    for index in 0..128 {
                        let oid = if index % 2 == 0 {
                            &fixture.base
                        } else {
                            &fixture.target
                        };
                        view.preview_git_graph_commit(oid.clone(), cx);
                    }
                    // Repeated clicks on the same pending selection must not
                    // retire its ticket or allocate another pending job.
                    let ticket = view.git_diff_request;
                    for _ in 0..32 {
                        view.preview_git_graph_commit(fixture.target.clone(), cx);
                    }
                    assert_eq!(view.git_diff_request, ticket);
                    assert_eq!(
                        view.git_comparison_discovery.dispatched(),
                        self.burst_dispatched + 1
                    );
                });
            }
            16 => {
                if !ready(view, 0) || !view.git_comparison_discovery.is_idle() {
                    return Ok(false);
                }
                let snapshot = view
                    .git_branch_comparison
                    .as_ref()
                    .ok_or("missing final snapshot")?;
                require(
                    snapshot.target_oid == fixture.target
                        && snapshot.basis == ComparisonBasis::CommitParent,
                    "obsolete discovery replaced latest commit",
                )?;
                require(
                    view.git_comparison_discovery.dispatched() == self.burst_dispatched + 2,
                    "comparison discovery did not coalesce burst",
                )?;
                require(
                    view.git_diff
                        .as_ref()
                        .is_some_and(|text| text.contains("NEEDLE")),
                    "latest selected-file patch missing",
                )?;
                println!("PASS real Workbench 128 alternating selections + 32 duplicates: only 2 discovery workers");
                self.burst_dispatched = view.git_comparison_discovery.dispatched();
                entity.update(cx, |view, cx| {
                    for index in 0..32 {
                        let oid = if index % 2 == 0 {
                            &fixture.base
                        } else {
                            &fixture.target
                        };
                        view.preview_git_graph_commit(oid.clone(), cx);
                    }
                    view.close_center_git_graph(cx);
                });
            }
            17 => {
                require(
                    !view.git_history_tab_open
                        && !view.git_graph_compare_center
                        && view.git_branch_comparison.is_none(),
                    "closed comparison reappeared",
                )?;
                require(
                    view.git_compare_find
                        .keys()
                        .all(|key| !matches!(key, CompareViewportOwner::Graph(_))),
                    "closed Graph retained find owner",
                )?;
                // Ensure background results have time to arrive before the final check.
            }
            18 => {
                require(
                    !view.git_history_tab_open
                        && !view.git_graph_compare_center
                        && view.git_branch_comparison.is_none(),
                    "late worker reopened closed Graph",
                )?;
                if self.waited < 8 || !view.git_comparison_discovery.is_idle() {
                    return Ok(false);
                }
                require(
                    view.git_comparison_discovery.dispatched() == self.burst_dispatched + 1,
                    "close started pending discovery",
                )?;
                fixture.verify_untouched()?;
                println!("PASS real Workbench close during request burst; HEAD, Git index and dirty files unchanged");
            }
            19 => {
                // Only the isolated fixture receives a locally known divergent
                // tracking ref; no remote network operation is performed.
                let repo=git2::Repository::open(&fixture.root).map_err(|e|e.to_string())?;
                let base=repo.find_commit(git2::Oid::from_str(&fixture.base).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
                let tree=base.tree().map_err(|e|e.to_string())?;
                let signature=git2::Signature::now("Alera smoke","smoke@example.invalid").map_err(|e|e.to_string())?;
                let upstream=repo.commit(None,&signature,&signature,"fixture divergent upstream",&tree,&[&base]).map_err(|e|e.to_string())?;
                repo.remote("origin","https://example.invalid/never-fetch.git").map_err(|e|e.to_string())?;
                repo.reference("refs/remotes/origin/fixture-tracked",upstream,false,"smoke").map_err(|e|e.to_string())?;
                let branch=repo.head().map_err(|e|e.to_string())?.shorthand().map_err(|e|e.to_string())?.to_owned();
                repo.find_branch(&branch,git2::BranchType::Local).map_err(|e|e.to_string())?.set_upstream(Some("origin/fixture-tracked")).map_err(|e|e.to_string())?;
                entity.update(cx,|view,cx|{
                    view.right_sidebar_visible=false;
                    view.right_sidebar_view=RightSidebarView::Explorer;
                    view.git_history_options=GitHistoryOptions{all_branches:true,..Default::default()};
                    view.open_center_git_graph(cx);
                    view.refresh_git_history(cx);
                    view.git_center_graph_scroll.scroll_to_item(0,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
            }
            20 | 22 => {
                let kind=if self.step==20{GitGraphBoundaryKind::Outgoing}else{GitGraphBoundaryKind::Incoming};
                let Some(index)=tracking_viewport_position(view,Some(kind),&fixture.target) else{return Ok(false);};
                let bounds=view.git_center_graph_scroll.0.borrow().base_handle.bounds();
                let y=px(index as f32*28.+14.);
                if bounds.size.height<=y || bounds.size.width<px(120.){return Ok(false);}
                click(gpui::point(bounds.left()+px(100.),bounds.top()+y),window,cx);
            }
            21 | 23 => {
                require(view.right_sidebar_visible && matches!(view.right_sidebar_view,RightSidebarView::Git),"tracking row did not open Source Control")?;
                require(!view.git_graph_compare_center && view.git_branch_comparison.is_none(),"tracking row incorrectly opened commit comparison")?;
                if self.step==21 {
                    entity.update(cx,|view,cx|{
                        view.right_sidebar_visible=false;
                        view.right_sidebar_view=RightSidebarView::Explorer;
                        cx.notify();
                    });
                }
            }
            24 => {
                let Some(index)=tracking_viewport_position(view,None,&fixture.target) else{return Ok(false);};
                let bounds=view.git_center_graph_scroll.0.borrow().base_handle.bounds();
                let y=px(index as f32*28.+14.);
                if bounds.size.height<=y || bounds.size.width<px(120.){return Ok(false);}
                let Some(subject)=graph_subject(&fixture.target)else{return Ok(false);};
                let pos=gpui::point(subject.left()+subject.size.width/2.,subject.top()+subject.size.height/2.);
                if subject.size.width<px(24.) || pos.y<bounds.top() || pos.y>=bounds.bottom(){return Ok(false);}
                click(pos,window,cx);
            }
            25 => {
                if !ready(view,0){return Ok(false);}
                require(view.git_branch_comparison.as_ref().is_some_and(|comparison|comparison.target_oid==fixture.target),"tracking boundary offset selected the wrong real commit")?;
                fixture.verify_untouched()?;
                println!("PASS real Workbench incoming/outgoing boundaries open Source Control; real commit remains selectable and dirty files/index/HEAD unchanged");
            }
            26 => {
                entity.update(cx,|view,cx|{
                    view.close_center_branch_compare(cx);
                    let target=GraphCommitTarget::commit(view,fixture.target.clone(),"Fixture reviewed target".into());
                    view.open_graph_named_dialog(target,GitGraphNamedOperation::Branch,window,cx);
                });
            }
            27 => {
                if !click_review("named-confirm",false,window,cx)?{return Ok(false);}
            }
            28 => {
                require(window.has_active_dialog(cx),"disabled named confirm closed dialog")?;
                require(fixture_repo(fixture)?.find_reference("refs/heads/smokebranch").is_err(),"invalid name wrote a ref")?;
                for letter in ["s","m","o","k","e","b","r","a","n","c","h"]{key(letter,window,cx);}
            }
            29 => {
                if !click_review("named-confirm",true,window,cx)?{return Ok(false);}
            }
            30 => {
                if view.git_action_busy || view.git_history_loading{return Ok(false);}
                let repo=fixture_repo(fixture)?;
                let reference=repo.find_reference("refs/heads/smokebranch").map_err(|e|format!("named branch creation failed: {}; status={}",e,view.git_action_status))?;
                require(reference.target().is_some_and(|oid|oid.to_string()==fixture.target),"named modal created branch at wrong commit")?;
                fixture.verify_untouched()?;
                println!("PASS real Workbench named Modal focus, disabled empty name and explicit create branch click");
                let Some(row)=view.git_history.as_ref().and_then(|history|history.branches.iter().find(|row|row.name=="smokebranch"&&!row.remote)) else{return Ok(false);};
                let target=native_git_ref_menu_ui::GraphRefTarget::branch(view,row);
                require(!window.has_active_dialog(cx),"confirmed named dialog stayed open")?;
                entity.update(cx,|view,cx|view.open_graph_ref_mutation_modal(target,alera_gpui_desktop::git_actions::GitGraphRefMutation::DeleteMergedBranch,window,cx));
            }
            31 => {
                if !review_action("ref-confirm").is_some_and(|(_,enabled)|enabled){return Ok(false);}
                entity.update(cx,|view,cx|view.refresh_git_history(cx));
            }
            32 => {
                if !click_review("ref-confirm",false,window,cx)?{return Ok(false);}
            }
            33 => {
                require(window.has_active_dialog(cx),"stale ref confirm closed dialog")?;
                require(fixture_repo(fixture)?.find_reference("refs/heads/smokebranch").is_ok(),"stale ref confirm deleted branch")?;
                if !click_review("ref-cancel",true,window,cx)?{return Ok(false);}
            }
            34 => {
                if view.git_history_loading{return Ok(false);}
                let Some(row)=view.git_history.as_ref().and_then(|history|history.branches.iter().find(|row|row.name=="smokebranch"&&!row.remote)) else{return Ok(false);};
                let target=native_git_ref_menu_ui::GraphRefTarget::branch(view,row);
                require(!window.has_active_dialog(cx),"ref cancel did not close dialog")?;
                entity.update(cx,|view,cx|view.open_graph_ref_mutation_modal(target,alera_gpui_desktop::git_actions::GitGraphRefMutation::DeleteMergedBranch,window,cx));
            }
            35 => {
                if !click_review("ref-confirm",true,window,cx)?{return Ok(false);}
            }
            36 => {
                if view.git_action_busy || view.git_history_loading{return Ok(false);}
                require(fixture_repo(fixture)?.find_reference("refs/heads/smokebranch").is_err(),"confirmed merged branch delete did not run")?;
                fixture.verify_untouched()?;
                println!("PASS real Workbench stale ref Modal disabled, cancel preserved branch, fresh confirmation deleted exact ref");
                entity.update(cx,|view,cx|view.open_graph_working_review(GitGraphWorkingOperation::DiscardUnstaged,window,cx));
            }
            37 => {
                if !review_action("working-confirm").is_some_and(|(_,enabled)|enabled){return Ok(false);}
                std::fs::write(fixture.root.join("b-small.txt"),"changed after review\n").map_err(|e|e.to_string())?;
                if !click_review("working-confirm",true,window,cx)?{return Ok(false);}
            }
            38 => {
                if view.git_action_busy{return Ok(false);}
                require(view.git_action_status.contains("stale"),&format!("working review did not refuse stale bytes: {}",view.git_action_status))?;
                require(std::fs::read_to_string(fixture.root.join("a-large.txt")).map_err(|e|e.to_string())?=="dirty worktree sentinel\n","stale review discarded first file")?;
                require(std::fs::read_to_string(fixture.root.join("b-small.txt")).map_err(|e|e.to_string())?=="changed after review\n","stale review overwrote later edit")?;
                restore_fixture_sentinels(fixture)?;
                println!("PASS real Workbench async working-tree Modal confirmed stale bytes; backend refused without changing either file");
                if view.git_history_loading{return Ok(false);}
                entity.update(cx,|view,cx|{
                    let target=GraphCommitTarget::commit(view,fixture.base.clone(),"Fixture base".into());
                    view.open_graph_commit_review(target,GitGraphCommitOperation::Checkout,window,cx);
                });
            }
            39 => {
                // Let the asynchronous dirty-tree preview finish. Its actual
                // rendered confirmation must stay disabled.
                if self.waited<6 || !click_review("commit-confirm",false,window,cx)?{return Ok(false);}
            }
            40 => {
                require(window.has_active_dialog(cx),"dirty review submitted disabled confirm")?;
                fixture.verify_untouched()?;
                key("escape",window,cx);
            }
            41 => {
                require(!window.has_active_dialog(cx),"ESC did not cancel commit review")?;
                clean_fixture_files(fixture)?;
                entity.update(cx,|view,cx|{
                    let target=GraphCommitTarget::commit(view,fixture.base.clone(),"Fixture base".into());
                    view.open_graph_commit_review(target,GitGraphCommitOperation::Checkout,window,cx);
                });
            }
            42 => {
                if !review_action("commit-confirm").is_some_and(|(_,enabled)|enabled){return Ok(false);}
                if !click_review("commit-cancel",true,window,cx)?{return Ok(false);}
            }
            43 => {
                require(!window.has_active_dialog(cx),"clean commit review did not cancel")?;
                restore_fixture_sentinels(fixture)?;
                println!("PASS real Workbench commit review refuses dirty checkout, enables clean review, ESC and Cancel do not move HEAD");
                let mut tabs=EditorTabs::new(None);
                tabs.open_file(&fixture.root,&fixture.root.join("b-small.txt")).map_err(|e|e.to_string())?;
                entity.update(cx,|view,cx|{
                    view.right_sidebar_visible=false;
                    view.install_editor(tabs,cx);
                    view.sync_mixed_tabs(cx);
                    let graph=WorkbenchTabIdentity::GitHistory;
                    view.mixed_tab_context=Some(graph);
                    view.apply_mixed_tab_context(MixedContextAction::SecondPane,window,cx);
                    cx.notify();
                });
                window.resize(size(px(1100.),px(720.)));
            }
            44 => {
                if !view.mixed_panes.has_secondary(){return Ok(false);}
                require(matches!(view.mixed_panes.active_in(PaneSlot::Primary),Some(WorkbenchTabIdentity::Editor{..})),"primary editor not preserved on Graph split")?;
                require(view.mixed_panes.active_in(PaneSlot::Secondary)==Some(&WorkbenchTabIdentity::GitHistory),"Graph did not move to secondary pane")?;
                let bounds=view.git_center_graph_scroll.0.borrow().base_handle.bounds();
                if bounds.size.width<px(180.) || bounds.size.height<px(56.) || bounds.size.width>px(620.){return Ok(false);}
                require(bounds.left()>px(200.),"Graph not rendered in secondary viewport")?;
                let Some(index)=tracking_viewport_position(view,None,&fixture.target) else{return Ok(false);};
                let y=px(index as f32*28.+14.);
                if bounds.size.height<=y{return Ok(false);}
                let Some(subject)=graph_subject(&fixture.target)else{return Ok(false);};
                let pos=gpui::point(subject.left()+subject.size.width/2.,subject.top()+subject.size.height/2.);
                if subject.size.width<px(24.) || pos.y<bounds.top() || pos.y>=bounds.bottom(){return Ok(false);}
                click(pos,window,cx);
            }
            45 => {
                if !ready(view,0){return Ok(false);}
                require(view.mixed_panes.active_in(PaneSlot::Secondary)==Some(&WorkbenchTabIdentity::GitHistory),"secondary Graph lost its tab")?;
                require(matches!(view.mixed_panes.active_in(PaneSlot::Primary),Some(WorkbenchTabIdentity::Editor{..})),"secondary Graph displaced primary editor")?;
                require(view.git_branch_comparison.as_ref().is_some_and(|comparison|comparison.target_oid==fixture.target),"secondary Graph selected incorrect commit")?;
                fixture.verify_untouched()?;
                println!("PASS real Workbench narrow secondary Graph with primary editor, exact committed navigation and original file bytes");
            }
            46 => {
                entity.update(cx,|view,cx|{
                    view.close_center_branch_compare(cx);
                    view.mixed_tab_context=Some(WorkbenchTabIdentity::GitHistory);
                    view.apply_mixed_tab_context(MixedContextAction::FirstPane,window,cx);
                    view.unsplit_mixed_panes(cx);
                    view.git_center_graph_scroll.scroll_to_item(0,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
                window.resize(size(px(1200.),px(800.)));
            }
            47 | 49 | 51 | 53 | 55 | 57 => {
                // Use real row clicks on the actual Graph viewport, including
                // the tracking markers that shift the commit coordinates.
                let oid=if self.step==51 || self.step==55 {&fixture.target}else{&fixture.base};
                let Some(index)=tracking_viewport_position(view,None,oid)else{return Ok(false);};
                let bounds=view.git_center_graph_scroll.0.borrow().base_handle.bounds();
                let y=px(index as f32*28.+14.);
                if bounds.size.height<=y || bounds.size.width<px(160.){return Ok(false);}
                // Click the lane side instead of the favorite star or +N.
                let pos=gpui::point(bounds.left()+px(15.),bounds.top()+y);
                let mut modifiers=gpui::Modifiers::default();
                if self.step!=55{
                    if cfg!(target_os="macos"){modifiers.platform=true;}else{modifiers.control=true;}
                }
                click_with_modifiers(pos,modifiers,window,cx);
            }
            48 | 50 => {
                require(view.current_graph_range_anchor(cx).is_some_and(|anchor|anchor.oid==fixture.base),"Ctrl click did not preserve exact base anchor")?;
                require(!view.git_graph_compare_center,"first/repeated Ctrl click opened comparison")?;
            }
            52 => {
                if !ready(view,0){return Ok(false);}
                require(view.git_graph_range_anchor.is_none(),"second Ctrl click retained anchor")?;
                let snapshot=view.git_branch_comparison.as_ref().ok_or("missing range comparison")?;
                require(snapshot.basis==ComparisonBasis::CommitRange && snapshot.source_oid==fixture.base && snapshot.target_oid==fixture.target,"range used wrong comparison basis or exact commits")?;
                require(snapshot.files.len()==2,"range lost committed files")?;
                require(view.git_diff.as_ref().is_some_and(|diff|diff.contains("NEEDLE")&&!diff.contains("dirty worktree sentinel")),"range patch used live working file or wrong committed content")?;
                fixture.verify_untouched()?;
                println!("PASS real Workbench Ctrl/Cmd two-commit range; repeat base is harmless; exact committed navigator shared");
                entity.update(cx,|view,cx|view.close_center_branch_compare(cx));
            }
            54 => {
                require(view.current_graph_range_anchor(cx).is_some_and(|anchor|anchor.oid==fixture.base),"new range anchor missing")?;
            }
            56 => {
                if !ready(view,0){return Ok(false);}
                require(view.git_graph_range_anchor.is_none(),"ordinary click did not clear range anchor")?;
                require(view.git_branch_comparison.as_ref().is_some_and(|comparison|comparison.basis==ComparisonBasis::CommitParent && comparison.target_oid==fixture.target),"ordinary click did not restore single commit comparison")?;
                entity.update(cx,|view,cx|view.close_center_branch_compare(cx));
            }
            58 => {
                require(view.current_graph_range_anchor(cx).is_some_and(|anchor|anchor.oid==fixture.base),"refresh test base anchor missing")?;
                entity.update(cx,|view,cx|{view.refresh_git_history(cx);});
                require(entity.read(cx).git_graph_range_anchor.is_none(),"history refresh retained stale range anchor")?;
                fixture.verify_untouched()?;
                println!("PASS real Workbench ordinary click and history refresh clear range anchor; HEAD/index/dirty files unchanged");
            }
            59 => {
                if view.git_history_loading{return Ok(false);}
                // Add an old, separate history line to the isolated fixture.
                // Keep the checked-out HEAD and index exactly as before.
                let repo=fixture_repo(fixture)?;
                let mut parent=git2::Oid::from_str(&fixture.base).map_err(|e|e.to_string())?;
                let tree=repo.find_commit(parent).and_then(|commit|commit.tree()).map_err(|e|e.to_string())?;
                for index in 0..112 {
                    let sig=git2::Signature::new("Alera smoke","smoke@example.invalid",&git2::Time::new(1_700_000_000+index,0)).map_err(|e|e.to_string())?;
                    let commit=repo.find_commit(parent).map_err(|e|e.to_string())?;
                    parent=repo.commit(None,&sig,&sig,&format!("old page fixture {index}"),&tree,&[&commit]).map_err(|e|e.to_string())?;
                }
                repo.reference("refs/heads/smoke-old-pages",parent,false,"isolated test").map_err(|e|e.to_string())?;
                entity.update(cx,|view,cx|{
                    view.git_history_options.max_commits=96;
                    view.refresh_git_history(cx);
                    view.git_center_graph_scroll.scroll_to_item(0,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
            }
            60 => {
                if view.git_history_loading{return Ok(false);}
                let Some(history)=view.git_history.as_ref()else{return Ok(false);};
                require(history.truncated && history.commits.len()==96,"fixture did not produce a real truncated 96-commit page")?;
                require(history.commits.iter().any(|row|row.oid==fixture.target),"fixture target absent from first page")?;
                require(!history.commits.iter().any(|row|row.oid==fixture.base),"fixture old base already on first page")?;
                let Some(index)=tracking_viewport_position(view,None,&fixture.target)else{return Ok(false);};
                let bounds=view.git_center_graph_scroll.0.borrow().base_handle.bounds();
                let y=px(index as f32*28.+14.);
                if bounds.size.height<=y{return Ok(false);}
                let mut modifiers=gpui::Modifiers::default();
                if cfg!(target_os="macos"){modifiers.platform=true;}else{modifiers.control=true;}
                click_with_modifiers(gpui::point(bounds.left()+px(15.),bounds.top()+y),modifiers,window,cx);
            }
            61 => {
                require(view.current_graph_range_anchor(cx).is_some_and(|anchor|anchor.oid==fixture.target),"cross-page base selection missing")?;
                entity.update(cx,|view,cx|view.load_more_git_history(cx));
            }
            62 => {
                require(view.git_graph_range_anchor.as_ref().is_some_and(|anchor|anchor.oid==fixture.target),"page expansion discarded exact anchor")?;
                if view.git_history_loading{return Ok(false);}
                require(view.current_graph_range_anchor(cx).is_some_and(|anchor|anchor.oid==fixture.target && anchor.request==view.git_history_request),"expanded page did not rebind exact anchor")?;
                require(view.git_history.as_ref().is_some_and(|history|history.commits.len()>96 && history.commits.iter().any(|row|row.oid==fixture.base)),"older commit did not load")?;
                let Some(index)=tracking_viewport_position(view,None,&fixture.base)else{return Ok(false);};
                entity.update(cx,|view,cx|{
                    view.git_center_graph_scroll.scroll_to_item(index,gpui::ScrollStrategy::Center);
                    cx.notify();
                });
            }
            63 => {
                // Use the actual viewport scroll offset to click the older row.
                let Some(index)=tracking_viewport_position(view,None,&fixture.base)else{return Ok(false);};
                let handle=view.git_center_graph_scroll.0.borrow();
                let bounds=handle.base_handle.bounds();
                let y=px(index as f32*28.+14.)+handle.base_handle.offset().y;
                drop(handle);
                if y<px(0.) || bounds.size.height<=y{return Ok(false);}
                let mut modifiers=gpui::Modifiers::default();
                if cfg!(target_os="macos"){modifiers.platform=true;}else{modifiers.control=true;}
                click_with_modifiers(gpui::point(bounds.left()+px(15.),bounds.top()+y),modifiers,window,cx);
            }
            64 => {
                if view.git_branch_compare_loading || view.git_diff_loading{return Ok(false);}
                let Some(snapshot)=view.git_branch_comparison.as_ref()else{return Ok(false);};
                require(snapshot.basis==ComparisonBasis::CommitRange && snapshot.source_oid==fixture.base && snapshot.target_oid==fixture.base,"expanded page compared a different commit or wrong direction")?;
                require(snapshot.files.is_empty(),"reverse ancestor range should be empty")?;
                require(view.git_graph_range_anchor.is_none(),"completed cross-page comparison retained anchor")?;
                fixture.verify_untouched()?;
                println!("PASS real Workbench 96-commit page expansion retains exact base and compares a previously unloaded commit");
                entity.update(cx,|view,cx|{
                    view.close_center_branch_compare(cx);
                    view.git_center_graph_scroll.scroll_to_item(0,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
            }
            65 => {
                fixture.verify_untouched()?;
                fixture_repo(fixture)?.find_reference("refs/heads/smoke-old-pages").map_err(|e|e.to_string())?.delete().map_err(|e|e.to_string())?;
                entity.update(cx,|view,cx|{
                    view.right_sidebar_visible=true;
                    view.right_sidebar_view=RightSidebarView::Git;
                    view.git_history_sidebar_open=true;
                    view.git_history_open=true;
                    view.git_history_options.max_commits=96;
                    view.refresh_git_history(cx);
                    cx.notify();
                });
                window.resize(size(px(1440.),px(1000.)));
            }
            66 => {
                if view.git_history_loading || view.git_loading{return Ok(false);}
                if !view.git_history.as_ref().is_some_and(|history|history.commits.len()==3){return Ok(false);}
                entity.update(cx,|view,cx|{
                    view.git_sidebar_commit_scroll.scroll_to_item_strict(4,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
            }
            67 => {
                let handle=view.git_sidebar_commit_scroll.0.borrow();
                let clip=handle.base_handle.bounds();
                let offset=handle.base_handle.offset();
                let max=handle.base_handle.max_offset();
                drop(handle);
                let bounds=sidebar_badge(&fixture.base,"fixture-base");
                if self.waited==0 || self.waited==120 {
                    println!("SIDEBAR_PROBE bounds={bounds:?} clip={clip:?} offset={offset:?} max={max:?} badges={:?}",
                        SIDEBAR_BADGES.with(|badges|badges.borrow().clone()));
                }
                let Some(bounds)=bounds else{return Ok(false);};
                let pos=gpui::point(bounds.left()+px(5.),bounds.top()+bounds.size.height/2.);
                if bounds.size.width<px(12.) || pos.y<clip.top() || pos.y>=clip.bottom() || pos.x<clip.left() || pos.x>=clip.right(){return Ok(false);}
                right_click(pos,window,cx);
            }
            68 => {key("down",window,cx);key("enter",window,cx);}
            69 => {
                if view.git_history_loading{return Ok(false);}
                require(view.git_history_options.selected_ref.as_deref()==Some("refs/heads/fixture-base"),"sidebar badge did not open its exact Ref history action")?;
                require(view.git_history.as_ref().is_some_and(|history|history.commits.len()==1 && history.commits[0].oid==fixture.base),"sidebar ref menu installed wrong history")?;
                require(!view.git_graph_compare_center,"sidebar Ref menu triggered parent commit comparison")?;
                fixture.verify_untouched()?;
                println!("PASS real Workbench sidebar Ref badge right-click and keyboard action selected exact branch history, not commit menu");
            }
            70 => {
                fixture.verify_untouched()?;
                let repo=fixture_repo(fixture)?;
                let mut parent=git2::Oid::from_str(&fixture.base).map_err(|e|e.to_string())?;
                let tree=repo.find_commit(parent).and_then(|commit|commit.tree()).map_err(|e|e.to_string())?;
                for index in 0..600 {
                    let sig=git2::Signature::new("Alera smoke","smoke@example.invalid",&git2::Time::new(1_700_100_000+index,0)).map_err(|e|e.to_string())?;
                    let commit=repo.find_commit(parent).map_err(|e|e.to_string())?;
                    parent=repo.commit(None,&sig,&sig,&format!("virtual sidebar fixture {index}"),&tree,&[&commit]).map_err(|e|e.to_string())?;
                }
                repo.reference("refs/heads/smoke-virtual-sidebar",parent,false,"isolated test").map_err(|e|e.to_string())?;
                entity.update(cx,|view,cx|{
                    view.git_history_options.selected_ref=None;
                    view.git_history_options.all_branches=true;
                    view.git_history_options.max_commits=768;
                    view.refresh_git_history(cx);
                    cx.notify();
                });
            }
            71 => {
                if view.git_history_loading{return Ok(false);}
                let Some(history)=view.git_history.as_ref()else{return Ok(false);};
                require(history.commits.len()==603,"expected 603 actual commits in sidebar fixture")?;
                let Some(cache)=view.git_graph_render_cache.as_ref()else{return Ok(false);};
                let Some((_,indices))=cache.matching.as_ref()else{return Ok(false);};
                require(indices.len()==603,"sidebar unexpectedly capped loaded history")?;
                let constructed=sidebar_constructed_rows();
                if constructed==0{return Ok(false);}
                require(constructed<=12,&format!("sidebar eagerly constructed {constructed} rows"))?;
                self.sidebar_graph=Some(cache.prepared.clone());
                self.sidebar_indices=Some(indices.clone());
                println!("PASS sidebar initial viewport: {constructed} unique constructed commit rows / {} loaded",indices.len());
                entity.update(cx,|view,cx|{
                    view.git_sidebar_commit_scroll.scroll_to_item_strict(604,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
            }
            72 => {
                let Some(cache)=view.git_graph_render_cache.as_ref()else{return Ok(false);};
                let Some((_,indices))=cache.matching.as_ref()else{return Ok(false);};
                require(self.sidebar_graph.as_ref().is_some_and(|graph|Arc::ptr_eq(graph,&cache.prepared)),"sidebar scroll rebuilt shared topology")?;
                require(self.sidebar_indices.as_ref().is_some_and(|old|Arc::ptr_eq(old,indices)),"sidebar scroll rebuilt shared filter indices")?;
                let handle=view.git_sidebar_commit_scroll.0.borrow();
                let clip=handle.base_handle.bounds();
                drop(handle);
                let Some(bounds)=sidebar_badge(&fixture.base,"fixture-base")else{return Ok(false);};
                let pos=gpui::point(bounds.left()+px(5.),bounds.top()+bounds.size.height/2.);
                if pos.y<clip.top() || pos.y>=clip.bottom() || pos.x<clip.left() || pos.x>=clip.right(){return Ok(false);}
                let constructed=sidebar_constructed_rows();
                require(constructed<=12,&format!("sidebar scroll eagerly built {constructed} rows"))?;
                println!("PASS sidebar oldest visible commit beyond 512: {constructed} unique constructed rows / {} loaded; shared cache retained",indices.len());
                right_click(pos,window,cx);
            }
            73 => {key("down",window,cx);key("enter",window,cx);}
            74 => {
                if view.git_history_loading{return Ok(false);}
                require(view.git_history_options.selected_ref.as_deref()==Some("refs/heads/fixture-base"),"virtualized old Ref action used incorrect identity")?;
                require(view.git_history.as_ref().is_some_and(|history|history.commits.len()==1 && history.commits[0].oid==fixture.base),"virtualized Ref history mismatch")?;
                fixture.verify_untouched()?;
                println!("PASS actual sidebar Ref right-click beyond old 512-commit limit; HEAD/index/dirty files unchanged");
            }
            75 => {
                let path=self.live_favorites.as_ref().ok_or("missing explicit CLI")?;
                let host=FavoriteHost::start(path,fixture)?;
                let bridge=host.bridge.clone();
                self.favorite_host=Some(host);
                entity.update(cx,|view,cx|{
                    view.runtime_bridge=Some(bridge);
                    view.refresh_shared_git_favorites(cx);
                });
            }
            76 => {
                if !view.can_edit_graph_git_favorites() || view.git_history_loading{return Ok(false);}
                require(view.git_history_options.graph_favorites().is_empty(),"root initially not empty")?;
                self.favorite_history_request=view.git_history_request;
                return click_favorite_star(false,&fixture.base,false,true,window,cx);
            }
            77 => {
                if !view.can_edit_graph_git_favorites() || !view.git_history_options.graph_favorites().contains(&"fixture-base".to_owned()){return Ok(false);}
                require(view.git_history_request==self.favorite_history_request,"star rebuilt ordinary history")?;
                require(!view.git_graph_compare_center,"star click propagated to commit selection")?;
                let host=self.favorite_host.as_mut().ok_or("missing Host")?;
                require(host.root_pins()?==["fixture-base"],"Classic peer did not observe real GPUI center star")?;
                require(host.nested_pins()?.is_empty(),"root star changed nested scope")?;
                require(host.peer.as_ref().unwrap().events>0,"Classic peer did not receive favorite event")?;
                let Some((_,selected,true))=favorite_star(true,&fixture.base,"fixture-base")else{return Ok(false);};
                require(selected,"sidebar did not update after center star")?;
                host.replace_root(&["fixture-base"],&[])?;
                println!("PASS real central star -> authenticated Classic peer and sidebar star; no history reload");
            }
            78 => {
                if view.git_history_options.graph_favorites().is_empty() && view.can_edit_graph_git_favorites(){
                    require(view.git_history_request==self.favorite_history_request,"Classic cosmetic update reloaded history")?;
                    return click_favorite_star(true,&fixture.base,false,true,window,cx);
                }
                entity.update(cx,|view,cx|view.poll_shared_git_favorites_if_due(cx));
                return Ok(false);
            }
            79 => {
                if !view.can_edit_graph_git_favorites() || view.git_history_options.graph_favorites()!=["fixture-base"]{return Ok(false);}
                let host=self.favorite_host.as_mut().ok_or("missing Host")?;
                require(host.root_pins()?==["fixture-base"],"sidebar star did not persist")?;
                require(host.nested_pins()?.is_empty(),"sidebar root star leaked")?;
                println!("PASS Classic unstar -> Native polling -> real sidebar star -> Classic readback");
                entity.update(cx,|view,cx|{
                    view.git_history_options.git_diff_root=Some("nested/repo".into());
                    view.git_history_options.selected_ref=Some("refs/heads/fixture-base".into());
                    view.git_history_options.favorites_only=false;
                    view.refresh_git_history(cx);
                    cx.notify();
                });
            }
            80 => {
                let host=self.favorite_host.as_ref().ok_or("missing Host")?;
                if !view.can_edit_graph_git_favorites() || view.git_history_loading{return Ok(false);}
                require(view.git_history_options.favorites==["fixture-base"],"root pins disappeared on scoped view")?;
                require(view.git_history_options.graph_favorites().is_empty(),"root pin leaked into identical nested branch")?;
                self.favorite_history_request=view.git_history_request;
                return click_favorite_star(false,&host.nested_oid,false,true,window,cx);
            }
            81 => {
                if !view.can_edit_graph_git_favorites() || view.git_history_options.graph_favorites()!=["fixture-base"]{return Ok(false);}
                let host=self.favorite_host.as_mut().ok_or("missing Host")?;
                require(view.git_history_request==self.favorite_history_request,"nested star rebuilt history")?;
                require(host.nested_pins()?==["fixture-base"],"nested star did not update its Host scope")?;
                require(host.root_pins()?==["fixture-base"],"nested star changed root scope")?;
                host.replace_nested(&["fixture-base"],&[])?;
                println!("PASS real nested star independent of same-named root Ref");
            }
            82 => {
                if view.git_history_options.graph_favorites().is_empty() && view.can_edit_graph_git_favorites(){
                    require(view.git_history_options.favorites==["fixture-base"],"Classic nested unstar changed root pins")?;
                    let host=self.favorite_host.as_ref().ok_or("missing Host")?;
                    let Some((_,false,true))=favorite_star(false,&host.nested_oid,"fixture-base")else{return Ok(false);};
                    entity.update(cx,|view,cx|{
                        view.git_history_options.git_diff_root=None;
                        view.refresh_git_history(cx);
                        cx.notify();
                    });
                }else{
                    entity.update(cx,|view,cx|view.poll_shared_git_favorites_if_due(cx));
                    return Ok(false);
                }
            }
            83 => {
                if !view.can_edit_graph_git_favorites() || view.git_history_loading{return Ok(false);}
                require(view.git_history_options.graph_favorites()==["fixture-base"],"root pins not restored")?;
                let Some((_,true,true))=favorite_star(false,&fixture.base,"fixture-base")else{return Ok(false);};
                let host=self.favorite_host.as_mut().ok_or("missing Host")?;
                host.replace_root(&["fixture-base"],&["classic-newer"])?;
                // Click the actual still-painted stale star before a poll.
                require(click_favorite_star(false,&fixture.base,true,true,window,cx)?,"stale star not clickable")?;
            }
            84 => {
                if view.git_favorites_busy || view.git_history_options.graph_favorites()!=["classic-newer"]{return Ok(false);}
                let host=self.favorite_host.as_mut().ok_or("missing Host")?;
                require(host.root_pins()?==["classic-newer"],"stale star overwrote Classic update")?;
                require(host.nested_pins()?.is_empty(),"nested clear not retained")?;
                println!("PASS actual stale star rejected, newer Classic value restored");
                host.peer.take();
                host.process.kill().map_err(|e|e.to_string())?;
                host.process.wait().map_err(|e|e.to_string())?;
                entity.update(cx,|view,cx|view.refresh_shared_git_favorites(cx));
            }
            85 => {
                if view.git_favorites_busy{return Ok(false);}
                require(!view.can_edit_graph_git_favorites(),"offline Host still permits favorite writes")?;
                require(view.git_history_options.graph_favorites()==["classic-newer"],"offline Host lost cached pins")?;
                return click_favorite_star(false,&fixture.base,false,false,window,cx);
            }
            86 => {
                require(!view.git_favorites_busy && !view.git_graph_compare_center,"disabled star triggered action")?;
                require(view.git_history_options.graph_favorites()==["classic-newer"],"offline star changed cached pins")?;
                fixture.verify_untouched()?;
                self.favorite_host.take();
                std::fs::remove_dir_all(fixture.root.join("nested")).map_err(|e|e.to_string())?;
                println!("PASS offline disabled real star, unchanged HEAD/index/dirty files");
            }
            87 => {
                let repo=fixture_repo(fixture)?;
                repo.find_reference("refs/heads/smoke-virtual-sidebar").map_err(|e|e.to_string())?.delete().map_err(|e|e.to_string())?;
                let oid=git2::Oid::from_str(&fixture.base).map_err(|e|e.to_string())?;
                for index in 0..20 {
                    repo.reference(&format!("refs/tags/very-long-release-reference-for-responsive-graph-{index:02}"),oid,false,"isolated fixture").map_err(|e|e.to_string())?;
                }
                entity.update(cx,|view,cx|{
                    view.git_history_options.selected_ref=None;
                    view.git_history_options.all_branches=true;
                    view.git_history_options.merged_visibility=GitMergedBranchVisibility::ShowAll;
                    view.git_history_options.max_commits=96;
                    view.refresh_git_history(cx);
                    view.git_center_graph_scroll.scroll_to_item(0,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
                window.resize(size(px(1100.),px(820.)));
            }
            88 => {
                if view.git_history_loading{return Ok(false);}
                let viewport=view.git_center_graph_scroll.0.borrow().base_handle.bounds();
                let Some(subject)=graph_subject(&fixture.base)else{return Ok(false);};
                let Some((overflow,hidden))=graph_overflow(&fixture.base)else{return Ok(false);};
                let Some((compare,true))=review_action("graph-toolbar-compare")else{return Ok(false);};
                require(viewport.size.width>=px(180.) && viewport.size.width<px(700.),"responsive fixture not in compact pane")?;
                require(subject.size.width>=px(30.)&&subject.right()<=viewport.right()+px(1.),&format!("subject clipped: {subject:?}, viewport {viewport:?}"))?;
                require(hidden>=18,"long reference list was not folded into overflow")?;
                require(overflow.size.width>=px(40.)&&overflow.left()>=viewport.left()&&overflow.right()<=subject.left()+px(1.),"Ref overflow overlaps subject or clipped")?;
                require(compare.size.width>=px(28.)&&compare.left()>=viewport.left()&&compare.right()<=viewport.right()+px(1.),"compact Compare button clipped")?;
                println!("PASS responsive native pane {}px: subject {}px, +{hidden} overflow {}px, anchored Compare {}px",f32::from(viewport.size.width),f32::from(subject.size.width),f32::from(overflow.size.width),f32::from(compare.size.width));
                click(gpui::point(compare.left()+compare.size.width/2.,compare.top()+compare.size.height/2.),window,cx);
            }
            89 => {
                require(window.has_active_dialog(cx),"actual pinned Compare button did not open branch range dialog")?;
                key("escape",window,cx);
            }
            90 => {
                require(!window.has_active_dialog(cx),"Compare dialog did not dismiss")?;
                let Some((overflow,_))=graph_overflow(&fixture.base)else{return Ok(false);};
                click(gpui::point(overflow.left()+overflow.size.width/2.,overflow.top()+overflow.size.height/2.),window,cx);
            }
            91 => {
                // Escape closes the Kit dropdown, not the underlying history.
                key("escape",window,cx);
                require(!entity.read(cx).git_graph_compare_center,"Ref overflow propagated to commit click")?;
                fixture.verify_untouched()?;
                println!("PASS responsive Compare Modal and real Ref overflow hit target; Git unchanged");
            }
            _ => return Err("invalid smoke step".into()),
        }
        Ok(true)
    }
}
