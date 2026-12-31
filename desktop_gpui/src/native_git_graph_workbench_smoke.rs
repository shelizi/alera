//! Opt-in debug-only acceptance of the real Workbench, with an owned Git
//! fixture and no user session/settings/Host startup. The regular widgets,
//! file-row listeners, workers, viewport and keyboard dispatch are used.
use super::*;
use alera_gpui_desktop::git_compare_search::CompareFindLane;
use gpui_kit::base::ScrollbarHandle;
use native_git_compare_viewport::{CompareViewport, CompareViewportKey, CompareViewportOwner};

use crate::native_components::review_action;
include!("native_ghostty_legacy_preview_smoke.rs");
include!("native_ghostty_ime_smoke.rs");
include!("native_terminal_search_smoke.rs");
include!("native_terminal_driver_smoke.rs");
include!("native_terminal_engine_smoke.rs");
include!("native_terminal_perf_smoke.rs");
include!("native_terminal_latency_smoke.rs");

#[path = "native_git_graph_smoke_editor.rs"]
mod native_git_graph_smoke_editor;
#[path = "native_git_graph_smoke_transcript.rs"]
mod native_git_graph_smoke_transcript;
use native_git_graph_smoke_editor::{advance_editor_workbench, advance_search_workbench, click_replace_control};
use native_git_graph_smoke_transcript::advance_transcript_workbench;
#[path = "native_git_graph_smoke_graph.rs"]
mod native_git_graph_smoke_graph;
#[path = "native_git_graph_smoke_parity.rs"]
mod native_git_graph_smoke_parity;

// Actual painted badge bounds from the shared production renderer. These
// probes are only present in the isolated debug smoke build.
thread_local! {
    static SIDEBAR_BADGES:std::cell::RefCell<std::collections::HashMap<(String,String),gpui::Bounds<gpui::Pixels>>>=Default::default();
    static SIDEBAR_COMMITS:std::cell::RefCell<std::collections::HashSet<usize>>=Default::default();
    static FAVORITE_STARS:std::cell::RefCell<std::collections::HashMap<(bool,String,String),(gpui::Bounds<gpui::Pixels>,bool,bool)>>=Default::default();
    static GRAPH_SUBJECTS:std::cell::RefCell<std::collections::HashMap<String,gpui::Bounds<gpui::Pixels>>>=Default::default();
    static GRAPH_OVERFLOW:std::cell::RefCell<std::collections::HashMap<String,(gpui::Bounds<gpui::Pixels>,usize)>>=Default::default();
    static HEAD_STRIPES:std::cell::RefCell<std::collections::HashMap<(bool,String),[gpui::Bounds<gpui::Pixels>;4]>>=Default::default();
    static GRAPH_DATES:std::cell::RefCell<std::collections::HashMap<String,gpui::Bounds<gpui::Pixels>>>=Default::default();
}
pub(super) fn clear_sidebar_badges(){SIDEBAR_BADGES.with(|badges|badges.borrow_mut().clear());SIDEBAR_COMMITS.with(|rows|rows.borrow_mut().clear());FAVORITE_STARS.with(|stars|stars.borrow_mut().clear());GRAPH_SUBJECTS.with(|rows|rows.borrow_mut().clear());GRAPH_OVERFLOW.with(|rows|rows.borrow_mut().clear());HEAD_STRIPES.with(|rows|rows.borrow_mut().clear());GRAPH_DATES.with(|rows|rows.borrow_mut().clear());}
pub(super) fn record_sidebar_commit(index:usize){SIDEBAR_COMMITS.with(|rows|{rows.borrow_mut().insert(index);});}
fn sidebar_constructed_rows()->usize{SIDEBAR_COMMITS.with(|rows|rows.borrow().len())}
/// Commit rows of the center Graph painted in the last frame.
fn center_constructed_rows()->usize{
    GRAPH_SUBJECTS.with(|rows|rows.borrow().keys().filter(|key|key.len()==40 && key.bytes().all(|byte|byte.is_ascii_hexdigit())).count())
}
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

pub(super) fn record_head_outline(sidebar:bool,oid:String,bounds:[gpui::Bounds<gpui::Pixels>;4]){
    HEAD_STRIPES.with(|rows|rows.borrow_mut().insert((sidebar,oid),bounds));
}
pub(super) fn record_graph_date(key:String,bounds:gpui::Bounds<gpui::Pixels>){
    GRAPH_DATES.with(|rows|rows.borrow_mut().insert(key,bounds));
}
fn head_outline(sidebar:bool,oid:&str)->Option<[gpui::Bounds<gpui::Pixels>;4]>{
    HEAD_STRIPES.with(|rows|rows.borrow().get(&(sidebar,oid.to_owned())).copied())
}
fn graph_date(key:&str)->Option<gpui::Bounds<gpui::Pixels>>{GRAPH_DATES.with(|rows|rows.borrow().get(key).copied())}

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
    pub npm_tools: Option<PathBuf>,
    pub external_editor_tools: Option<PathBuf>,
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
            npm_tools: None,
            external_editor_tools: None,
        };
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("language-settings") && std::env::var_os("ALERA_TEST_NODE").is_some() {
            let tools=fixture.root.with_extension("npm-tools");
            std::fs::create_dir(&tools)?;
            fixture.npm_tools=Some(tools.clone());
            let package=tools.join("node_modules/pyright");
            std::fs::create_dir_all(&package)?;
            std::fs::write(package.join("package.json"), r#"{"name":"pyright","bin":{"pyright-langserver":"server.cjs"}}"#)?;
            std::fs::write(package.join("server.cjs"), "throw new Error('settings approval must not launch this fixture');")?;
        }
        if matches!(std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref(), Ok("external-editor-routing" | "external-editor-workspace")) {
            let tools = fixture.root.with_extension("editor-tools");
            std::fs::create_dir(&tools)?;
            fixture.external_editor_tools = Some(tools.clone());
            let source = tools.join("fixture.rs");
            let exe = tools.join(if cfg!(windows) { "fixture.exe" } else { "fixture" });
            std::fs::write(&source, r#"
use std::{env, fs::OpenOptions, io::Write};
fn main() {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let mut log = OpenOptions::new().create(true).append(true).open("external-open-argv.txt").unwrap();
    writeln!(log, "{}", args.join("|")).unwrap();
}
"#)?;
            let result = alera_core::child_process::windowless_command(
                std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
                .arg("--edition=2021").arg(&source).arg("-o").arg(&exe).output()?;
            if !result.status.success() {
                return Err(format!("external editor fixture compile failed: {}", String::from_utf8_lossy(&result.stderr)).into());
            }
        }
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
        let after = before
            .replace("let needle = 1;", "let NEEDLE = 2;")
            .replace(
                "record 02000 unchanged source line",
                "record 02000 revised source line",
            )
            .replace(
                "record 04600 unchanged source line",
                "record 04600 revised source line",
            )
            .replace(
                "record 10000 unchanged source line",
                "record 10000 revised source line",
            );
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
        if let Some(tools)=self.npm_tools.as_ref(){let _=std::fs::remove_dir_all(tools);}
        if let Some(tools)=self.external_editor_tools.as_ref(){let _=std::fs::remove_dir_all(tools);}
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

/// Click the center of a real laid-out control. Refuse tiny or off-window
/// targets instead of guessing screen coordinates or invoking listeners.
fn click_toolbar(
    scope: &str,
    control: &str,
    window: &mut Window,
    cx: &mut App,
) -> Result<(), String> {
    let bounds = native_git_compare_viewport::smoke_toolbar_bounds(scope, control)
        .ok_or_else(|| format!("missing toolbar target {scope}/{control}"))?;
    let size = window.viewport_size();
    require(
        bounds.size.width >= px(20.)
            && bounds.size.height >= px(20.)
            && bounds.left() >= px(0.)
            && bounds.top() >= px(0.)
            && bounds.right() <= size.width
            && bounds.bottom() <= size.height,
        &format!("invalid toolbar target {scope}/{control}: {bounds:?}, window={size:?}"),
    )?;
    click(
        gpui::point(
            bounds.left() + bounds.size.width / 2.,
            bounds.top() + bounds.size.height / 2.,
        ),
        window,
        cx,
    );
    Ok(())
}

fn graph_scope(view: &Workbench, full: bool, split: bool) -> String {
    CompareViewportKey {
        owner: CompareViewportOwner::Graph(view.git_diff_request),
        full,
        split,
    }
    .scope()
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

/// The loaded commit tab in front: a plain commit click opens one of these.
fn commit_tab(
    view: &Workbench,
    oid: &str,
) -> Option<(Arc<alera_gpui_desktop::git_branch_compare::BranchFileComparison>, String)> {
    let instance = view.active_branch_range_tab?;
    let tab = view.git_branch_range_tabs.iter().find(|tab| tab.instance == instance)?;
    tab.smoke_commit().filter(|(snapshot, _)| {
        snapshot.target_oid == oid && snapshot.basis == ComparisonBasis::CommitParent
    })
}

/// Close the front commit tab and return to the Graph.
fn close_commit_tab(view: &mut Workbench, cx: &mut Context<Workbench>) {
    if let Some(instance) = view.active_branch_range_tab {
        view.close_mixed_tab(&WorkbenchTabIdentity::GitBranchCompare(instance), cx);
    }
    view.activate_center_git_graph_tab(cx);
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
    let projection=&graph.projection;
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
        if self.runtime.join("speech-fixture-credential-owned").is_file(){
            // Test Host has its own generated runtime identity. Remove the
            // synthetic keyring entry even if an assertion failed.
            if let Some(peer)=self.peer.as_mut(){let _=peer.request("aiDictation.credentials.clear",serde_json::json!({}));}
        }
        self.peer.take();
        let _=self.process.kill();
        let _=self.process.wait();
        let _=std::fs::remove_dir_all(&self.runtime);
    }
}
impl FavoriteHost{
    fn start(executable:&Path,fixture:&Fixture)->Result<Self,String>{
        use std::process::Stdio;
        require(executable.is_absolute() && executable.is_file(),"explicit ALERA_TEST_CLI_PATH must be an existing absolute executable")?;
        let runtime=std::env::temp_dir().join(format!("alera-graph-favorites-host-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir(&runtime).map_err(|e|e.to_string())?;
        let control=runtime.join("runtime-host.json");
        let token=uuid::Uuid::new_v4().to_string();
        let mut command=alera_core::child_process::windowless_command(executable);
        command.arg("runtime-host").arg("--runtime-dir").arg(&runtime)
            .arg("--control-file").arg(&control).arg("--token").arg(&token)
            .arg("--empty-shutdown-delay-seconds").arg("60")
            .arg("--detached-session-shutdown-delay-seconds").arg("60")
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("ai-assist-settings") {
            // A real Host executes only this synthetic Pi fixture, never an
            // installed subscription CLI or the user's real account.
            let bin=runtime.join("summary-fixture-bin");
            let home=runtime.join("summary-fixture-home");
            std::fs::create_dir_all(&bin).map_err(|e|e.to_string())?;
            std::fs::create_dir_all(&home).map_err(|e|e.to_string())?;
            #[cfg(windows)]
            let script=bin.join("pi.cmd");
            #[cfg(not(windows))]
            let script=bin.join("pi");
            #[cfg(windows)]
            let source=concat!(
                "@echo off\r\n",
                "if not \"%~1\"==\"--print\" exit /b 5\r\n",
                "if not \"%~2\"==\"--no-session\" exit /b 5\r\n",
                "if not \"%~3\"==\"--no-tools\" exit /b 5\r\n",
                "if not \"%~4\"==\"--no-extensions\" exit /b 5\r\n",
                "if not \"%~5\"==\"--no-skills\" exit /b 5\r\n",
                "if not \"%~6\"==\"--no-context-files\" exit /b 5\r\n",
                "if not \"%~7\"==\"--mode\" exit /b 5\r\n",
                "if not \"%~8\"==\"text\" exit /b 5\r\n",
                "shift\r\nshift\r\nshift\r\nshift\r\nshift\r\nshift\r\nshift\r\nshift\r\n",
                "if not \"%~1\"==\"--model\" exit /b 5\r\n",
                "if not \"%~2\"==\"fixture/agentWorkReport\" exit /b 5\r\n",
                "if not \"%~3\"==\"--thinking\" exit /b 5\r\n",
                "if not \"%~4\"==\"low\" exit /b 5\r\n",
                "if not \"%~5\"==\"\" exit /b 5\r\n",
                "echo invoked>>\"%ALERA_SUMMARY_FIXTURE_LOG%\"\r\n",
                "if exist \"%ALERA_SUMMARY_FIXTURE_LOG%.fail\" (echo WRONG_MARKER& exit /b 0)\r\n",
                "echo ALERA_MODEL_TEST_OK\r\n"
            );
            #[cfg(not(windows))]
            let source=concat!(
                "#!/bin/sh\n",
                "[ \"$*\" = '--print --no-session --no-tools --no-extensions --no-skills --no-context-files --mode text --model fixture/agentWorkReport --thinking low' ] || exit 5\n",
                "printf 'invoked\\n' >> \"$ALERA_SUMMARY_FIXTURE_LOG\"\n",
                "if [ -f \"$ALERA_SUMMARY_FIXTURE_LOG.fail\" ]; then echo WRONG_MARKER; else echo ALERA_MODEL_TEST_OK; fi\n"
            );
            std::fs::write(&script,source).map_err(|e|e.to_string())?;
            #[cfg(unix)] {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&script,std::fs::Permissions::from_mode(0o700)).map_err(|e|e.to_string())?;
            }
            // No user package-manager fallback or login-shell hydration.
            // Keep only the fixture and required Windows system executable path.
            let mut paths=vec![bin.clone()];
            #[cfg(windows)]
            if let Some(root)=std::env::var_os("SystemRoot") { paths.push(PathBuf::from(root).join("System32")); }
            let path=std::env::join_paths(paths).map_err(|e|e.to_string())?;
            command.env("PATH",path).env("PATHEXT",".EXE;.CMD;.BAT;.COM")
                .env("HOME",&home).env("USERPROFILE",&home).env("APPDATA",&home).env("LOCALAPPDATA",&home)
                .env("SHELL",home.join("nonexistent-shell"))
                .env("ALERA_SUMMARY_FIXTURE_LOG",bin.join("invocations.log"));
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("speech-processing") {
            let bin=runtime.join("speech-fixture-bin");
            let home=runtime.join("speech-fixture-home");
            std::fs::create_dir_all(&bin).map_err(|e|e.to_string())?;
            std::fs::create_dir_all(&home).map_err(|e|e.to_string())?;
            #[cfg(windows)]
            let script=bin.join("pi.cmd");
            #[cfg(not(windows))]
            let script=bin.join("pi");
            #[cfg(windows)]
            let source=concat!(
                "@echo off\r\n",
                "if not \"%~1\"==\"--print\" exit /b 5\r\n",
                "if not \"%~2\"==\"--no-session\" exit /b 5\r\n",
                "if not \"%~3\"==\"--no-tools\" exit /b 5\r\n",
                "if not \"%~4\"==\"--no-extensions\" exit /b 5\r\n",
                "if not \"%~5\"==\"--no-skills\" exit /b 5\r\n",
                "if not \"%~6\"==\"--no-context-files\" exit /b 5\r\n",
                "if not \"%~7\"==\"--mode\" exit /b 5\r\n",
                "if not \"%~8\"==\"text\" exit /b 5\r\n",
                "shift\r\nshift\r\nshift\r\nshift\r\nshift\r\nshift\r\nshift\r\nshift\r\n",
                "if not \"%~1\"==\"--model\" exit /b 5\r\n",
                "if not \"%~2\"==\"fixture/speech\" exit /b 5\r\n",
                "if not \"%~3\"==\"--thinking\" exit /b 5\r\n",
                "if not \"%~4\"==\"low\" exit /b 5\r\n",
                "if not \"%~5\"==\"\" exit /b 5\r\n",
                "\"%SystemRoot%\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\" -NoProfile -NonInteractive -Command \"$p=[Console]::In.ReadToEnd(); if($p -notmatch 'fixture dictated text' -or $p -notmatch 'Keep fixture IDs'){exit 5}; $mode=if($p -match 'Clean up the transcript'){'cleanUp'}elseif($p -match 'Turn the transcript into a concise'){'summarize'}else{exit 5}; [IO.File]::AppendAllText($env:ALERA_SPEECH_FIXTURE_LOG,$mode+[char]10); if([IO.File]::Exists($env:ALERA_SPEECH_FIXTURE_LOG+'.fail')){exit 6}; if($mode -eq 'cleanUp'){'cleaned fixture transcript'}else{'summarized fixture transcript'}\"\r\n"
            );
            #[cfg(not(windows))]
            let source=concat!(
                "#!/bin/sh\n",
                "[ \"$*\" = '--print --no-session --no-tools --no-extensions --no-skills --no-context-files --mode text --model fixture/speech --thinking low' ] || exit 5\n",
                "prompt=$(cat); case \"$prompt\" in *'Keep fixture IDs'*'fixture dictated text'*) ;; *) exit 5 ;; esac\n",
                "case \"$prompt\" in *'Clean up the transcript'*) mode=cleanUp; text='cleaned fixture transcript';; *'Turn the transcript into a concise'*) mode=summarize; text='summarized fixture transcript';; *) exit 5;; esac\n",
                "printf '%s\\n' \"$mode\" >> \"$ALERA_SPEECH_FIXTURE_LOG\"\n",
                "[ ! -f \"$ALERA_SPEECH_FIXTURE_LOG.fail\" ] || exit 6\n",
                "printf '%s\\n' \"$text\"\n"
            );
            std::fs::write(&script,source).map_err(|e|e.to_string())?;
            #[cfg(unix)]{
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&script,std::fs::Permissions::from_mode(0o700)).map_err(|e|e.to_string())?;
            }
            let mut paths=vec![bin.clone()];
            #[cfg(windows)]
            if let Some(root)=std::env::var_os("SystemRoot"){paths.push(PathBuf::from(root).join("System32"));}
            #[cfg(not(windows))]
            {paths.push(PathBuf::from("/usr/bin"));paths.push(PathBuf::from("/bin"));}
            command.env("PATH",std::env::join_paths(paths).map_err(|e|e.to_string())?)
                .env("PATHEXT",".EXE;.CMD;.BAT;.COM")
                .env("HOME",&home).env("USERPROFILE",&home).env("APPDATA",&home).env("LOCALAPPDATA",&home)
                .env("SHELL",home.join("nonexistent-shell"))
                .env("ALERA_SPEECH_FIXTURE_LOG",runtime.join("speech-fixture.log"));
        }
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

fn range_state(
    view: &Workbench,
    instance: u64,
) -> Option<native_branch_range_ui::BranchRangeSmokeState> {
    view.git_branch_range_tabs
        .iter()
        .find(|tab| tab.instance == instance)?
        .smoke_state()
}

fn range_viewport(
    view: &Workbench,
    owner: CompareViewportOwner,
    full: bool,
    split: bool,
) -> Option<CompareViewport> {
    view.git_compare_viewports
        .get(&CompareViewportKey { owner, full, split })
        .cloned()
}

fn range_find(
    view: &Workbench,
    owner: CompareViewportOwner,
) -> Option<native_git_compare_find_ui::CompareFindUi> {
    view.git_compare_find.get(&owner).cloned()
}

fn current_range_head(view: &Workbench) -> Option<String> {
    let current = view
        .git_history
        .as_ref()?
        .branches
        .iter()
        .find(|branch| branch.current && !branch.remote)?;
    Some(format!("refs/heads/{}", current.name))
}

/// Derive the actual row height from the measured total list content, and
/// reject an old measurement from the previous history page. GPUI's
/// ItemSize::item is the viewport, not a row.
fn measured_graph_row_height(view:&Workbench)->Option<f32>{
    let cache=view.git_graph_render_cache.as_ref()?;
    let more=view.git_graph_more_available() || view.git_graph_loading_older();
    let count=cache.projection.len()+usize::from(more);
    if count==0{return None;}
    let state=view.git_center_graph_scroll.0.borrow();
    let height=f32::from(state.last_item_size?.contents.height)/count as f32;
    ((height-28.).abs()<0.1 && state.base_handle.bounds().size.height>px(0.)).then_some(height)
}

/// Read the actual virtual-list's logical top commit and fractional offset,
/// never the selected commit or the last requested scroll ordinal.
fn graph_reading_probe(view:&Workbench)->Option<(String,f32,usize)>{
    let cache=view.git_graph_render_cache.as_ref()?;
    let height=measured_graph_row_height(view)?;
    let state=view.git_center_graph_scroll.0.borrow();
    if state.deferred_scroll_to_item.is_some(){return None;}
    let top=-f32::from(state.base_handle.offset().y);
    if top<0.{return None;}
    let position=(top/height).floor() as usize;
    let GraphViewportEntry::Commit(index)=cache.projection.entry(position)?else{return None;};
    Some((cache.prepared.rows.get(index)?.commit.oid.clone(),top-position as f32*height,position))
}

fn graph_reading_screen_y(view:&Workbench,position:usize)->Option<f32>{
    let height=measured_graph_row_height(view)?;
    let state=view.git_center_graph_scroll.0.borrow();
    Some(f32::from(state.base_handle.bounds().top())
        + position as f32*height
        + f32::from(state.base_handle.offset().y))
}

fn exercise_retained_git_graph_clicks(
    view:&mut Workbench,
    oid:&str,
    request:u64,
    cx:&mut Context<Workbench>,
)->bool{
    if !view.graph_request_live(request) {return false;}
    let generation=view.workspace_generation;
    let working_opened=view.open_all_changes_from_graph_boundary(generation,request,cx);
    let working_identity=view.mixed_panes.active_in(view.mixed_panes.focused_pane()).cloned();
    let working_clicked=working_opened
        && view.right_sidebar_visible
        && view.right_sidebar_view==RightSidebarView::Git
        && matches!(working_identity.as_ref(),Some(WorkbenchTabIdentity::GitWorkingDiff(_)));
    if let Some(identity @ WorkbenchTabIdentity::GitWorkingDiff(_))=working_identity {
        view.close_mixed_tab(&identity,cx);
    }

    view.select_graph_commit_row(oid.to_owned(),gpui::Modifiers::default(),generation,request,cx);
    let commit_identity=view.mixed_panes.active_in(view.mixed_panes.focused_pane()).cloned();
    let commit_clicked=matches!(commit_identity.as_ref(),Some(WorkbenchTabIdentity::GitBranchCompare(_)))
        && view.git_branch_range_tabs.iter().any(|tab|tab.is_commit());
    if let Some(identity @ WorkbenchTabIdentity::GitBranchCompare(_))=commit_identity {
        view.close_mixed_tab(&identity,cx);
    }
    working_clicked && commit_clicked
}

fn set_graph_reading_offset(view:&Workbench,position:usize,fraction:f32)->bool{
    let Some(height)=measured_graph_row_height(view)else{return false;};
    let mut state=view.git_center_graph_scroll.0.borrow_mut();
    let top=position as f32*height+fraction;
    if state.base_handle.max_offset().y<px(top){return false;}
    state.deferred_scroll_to_item=None;
    state.base_handle.set_offset(gpui::point(px(0.),px(-top)));
    true
}

/// Pixels the Commits panel is scrolled down. It has its own short history,
/// so nothing the center Graph does may move it.
fn sidebar_reading_offset(view:&Workbench)->f32{-f32::from(view.git_sidebar_history.scroll.offset().y)}

struct GraphScrollFixture {
    center:(String,f32,usize),
    screen_y:f32,
    sidebar:f32,
    head:git2::Oid,
    index:Vec<u8>,
    selected_commit:String,
    history:Arc<GitHistorySnapshot>,
    prepared:Arc<PreparedGitGraph>,
    projection:Arc<GraphViewportProjection>,
    no_op_request:u64,
    no_op_verified:bool,
    new_commits_dispatched:bool,
}

impl GraphScrollFixture {
    fn verify_reading(&self,view:&Workbench,shift:usize)->Result<(),String>{
        let center=graph_reading_probe(view).ok_or("center reading position absent")?;
        let screen_y=graph_reading_screen_y(view,center.2).ok_or("center screen position absent")?;
        let sidebar=sidebar_reading_offset(view);
        require(center.0==self.center.0 && (center.1-self.center.1).abs()<0.5 && center.2==self.center.2+shift
            && (screen_y-self.screen_y).abs()<0.5 && (sidebar-self.sidebar).abs()<0.5,
            &format!("reading position moved: center={center:?} screen_y={screen_y} sidebar={sidebar} expected center={:?} screen_y={} sidebar={} shift={shift}",self.center,self.screen_y,self.sidebar))
    }

    fn verify_untouched(&self,root:&Path)->Result<(),String>{
        let repo=git2::Repository::open(root.join("scroll-anchor")).map_err(|e|e.to_string())?;
        require(repo.head().ok().and_then(|head|head.target())==Some(self.head),"scroll fixture HEAD changed")?;
        require(std::fs::read(repo.path().join("index")).map_err(|e|e.to_string())?==self.index,"scroll fixture index changed")?;
        require(std::fs::read(root.join("scroll-anchor/scroll.txt")).map_err(|e|e.to_string())?==b"scroll dirty sentinel\n","scroll fixture dirty worktree changed")
    }
}

// Only the opt-in workbench test creates this loopback server. The real CLI
// fixture command streams exactly four synthetic bytes, through its normal
// range/lease/checksum path. No user model or external network is involved.
fn whisper_smoke_http(root:&Path)->Result<u16,String>{
    use std::io::{BufRead,BufReader,Write};
    let listener=std::net::TcpListener::bind("127.0.0.1:0").map_err(|e|e.to_string())?;
    listener.set_nonblocking(true).map_err(|e|e.to_string())?;
    let port=listener.local_addr().map_err(|e|e.to_string())?.port();
    let root=root.to_owned();
    std::thread::spawn(move||{
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(90);
        let mut count=0;
        while count<3&&std::time::Instant::now()<deadline{
            if root.join("http-stop").exists(){break;}
            let(mut socket,_)=match listener.accept(){
                Ok(pair)=>pair,
                Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>{std::thread::sleep(std::time::Duration::from_millis(10));continue;},
                Err(_)=>break,
            };
            count+=1;
            let _=socket.set_read_timeout(Some(std::time::Duration::from_secs(5)));
            let mut request=String::new();
            {
                let mut reader=BufReader::new(&socket);
                for _ in 0..64{
                    let mut line=String::new();
                    match reader.read_line(&mut line){Ok(n) if n>0=>{},_=>break}
                    request.push_str(&line);
                    if line=="\r\n"{break;}
                }
            }
            let log=request.lines().next().unwrap_or("").to_owned()+" "+request.lines()
                .find(|l|l.to_ascii_lowercase().starts_with("range:")).unwrap_or("");
            if let Ok(mut f)=std::fs::OpenOptions::new().create(true).append(true).open(root.join("http-requests.log")){
                let _=writeln!(f,"{log}");
            }
            if request.starts_with("GET /model/whisper-tiny ")&&!request.to_ascii_lowercase().contains("range:"){
                let _=socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\n\x01\x02");
                // The server deliberately never completes the response
                // body before explicit pause. Do not use a timed socket read:
                // a peer half-close or read timeout could truncate it before
                // the native button is exercised.
                let stop=root.join("http-stop");
                std::thread::spawn(move||{
                    let deadline=std::time::Instant::now()+std::time::Duration::from_secs(80);
                    while !stop.exists()&&std::time::Instant::now()<deadline{
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                    drop(socket);
                });
            }else if request.starts_with("GET /model/whisper-tiny ")&&request.to_ascii_lowercase().contains("range: bytes=2-"){
                let _=socket.write_all(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 2-3/4\r\nContent-Length: 2\r\nConnection: close\r\n\r\n\x03\x04");
            }else if request.starts_with("GET /model/whisper-large-v3-turbo-q5-0 "){
                let _=socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\n\x01\x02\x03\x04");
            }else{
                let _=socket.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        }
    });
    Ok(port)
}

// Exact production Composer + actual bounded CLI stdin, but synthetic
// capture/transcript fixtures only. No real microphone, agent or PTY write.
// Loopback-only provider with exact multipart inspection. Never contact
// actual speech APIs or load the user's real microphone/account.
fn native_remote_speech_fixture(root:&Path)->Result<u16,String>{
    use std::io::{BufRead,BufReader,Read,Write};
    let listener=std::net::TcpListener::bind("127.0.0.1:0").map_err(|e|e.to_string())?;
    listener.set_nonblocking(true).map_err(|e|e.to_string())?;
    let port=listener.local_addr().map_err(|e|e.to_string())?.port();
    let root=root.to_owned();
    std::thread::spawn(move||{
        let deadline=Instant::now()+Duration::from_secs(120);
        while Instant::now()<deadline&&!root.join("remote-speech-stop").exists(){
            let (mut socket,_)=match listener.accept(){
                Ok(pair)=>pair,
                Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>{std::thread::sleep(Duration::from_millis(10));continue;}
                Err(_)=>break,
            };
            // Windows accepts sockets in the mode of the listener.
            let _=socket.set_nonblocking(false);
            let _=socket.set_read_timeout(Some(Duration::from_secs(5)));
            let result=(||->Result<(),String>{
                let mut reader=BufReader::new(&socket);
                let mut request=String::new();
                reader.read_line(&mut request).map_err(|e|e.to_string())?;
                let mut len=None;
                let mut auth=false;
                for _ in 0..64{
                    let mut line=String::new();
                    reader.read_line(&mut line).map_err(|e|e.to_string())?;
                    if line=="\r\n"{break;}
                    if let Some((name,value))=line.split_once(':'){
                        if name.eq_ignore_ascii_case("content-length"){len=value.trim().parse::<usize>().ok();}
                        if name.eq_ignore_ascii_case("authorization"){auth=true;}
                    }
                }
                let len=len.filter(|n|*n<100_000).ok_or("Missing bounded multipart length")?;
                let mut body=vec![0;len];
                reader.read_exact(&mut body).map_err(|e|e.to_string())?;
                drop(reader);
                require(request.starts_with("POST /v1/audio/transcriptions "),"unexpected fixture endpoint")?;
                require(!auth,"isolated tokenless test attempted authentication")?;
                let find=|needle:&[u8]|body.windows(needle.len()).position(|w|w==needle);
                require(find(b"speech-fixture-edited").is_some(),"wrong remote model")?;
                require(find(b"name=\"language\"").is_some()&&find(b"\r\nzh\r\n").is_some(),"language not normalized")?;
                let offset=find(b"RIFF").ok_or("Missing in-memory WAV")?;
                require(body.get(offset+8..offset+12)==Some(b"WAVE".as_slice()),"invalid WAV header")?;
                require(body.get(offset+24..offset+28)==Some(16000u32.to_le_bytes().as_slice()),"unexpected WAV sample rate")?;
                require(body.get(offset+40..offset+44)==Some(6400u32.to_le_bytes().as_slice()),"wrong PCM byte count")?;
                require(body.get(offset+44..offset+6444).is_some_and(|pcm|pcm.chunks_exact(2).all(|s|s==[0,1])),"synthetic PCM changed")?;
                Ok(())
            })();
            let record=if result.is_ok(){"ok".to_owned()}else{format!("error: {}",result.err().unwrap_or_default())};
            if let Ok(mut log)=std::fs::OpenOptions::new().create(true).append(true).open(root.join("remote-speech-requests.log")){
                let _=writeln!(log,"{record}");
            }
            let payload=if record=="ok"{r#"{"text":"remote fixture transcript"}"#}else{r#"{"error":{"message":"invalid fixture"}}"#};
            let status=if record=="ok"{"200 OK"}else{"400 Bad Request"};
            let _=write!(socket,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",payload.len(),payload);
        }
    });
    Ok(port)
}

fn advance_remote_dictation(
    step:usize,host:&mut FavoriteHost,entity:&Entity<Workbench>,window:&mut Window,cx:&mut App,
)->Result<bool,String>{
    use crate::native_local_dictation_ui::DictationStage;
    use crate::native_semantic_navigation_ui::smoke::click_settings_action;
    use serde_json::json;
    use alera_core::native_remote_dictation_contract::RemoteCredentialStatus;
    let view=entity.read(cx);
    let state=&view.remote_dictation;
    let requests=||std::fs::read_to_string(host.runtime.join("remote-speech-requests.log")).unwrap_or_default();
    let click_visible=|id:&str,window:&mut Window,cx:&mut App|->bool{
        let Some((bounds,enabled))=review_action(id)else{return false;};
        let size=window.viewport_size();
        if !enabled||bounds.size.width<px(12.)||bounds.size.height<px(12.)||bounds.left()<px(0.)||bounds.top()<px(0.)
            ||bounds.right()>size.width||bounds.bottom()>size.height{return false;}
        click(gpui::point(bounds.left()+bounds.size.width/2.,bounds.top()+bounds.size.height/2.),window,cx);true
    };
    match step{
        0=>{
            require(view.runtime_bridge.is_none()&&view.session_store.is_none()&&view.native_settings_store.is_none(),"remote dictation fixture not isolated")?;
            let port=native_remote_speech_fixture(&host.runtime)?;
            host.peer.as_mut().ok_or("isolated peer unavailable")?.request("configuration.settings.seed",json!({"settings":{"aiDictation":{
                "enabled":true,"transcriptionEngine":"openAiCompatible","language":"zh-TW","rewriteMode":"off","timeoutSeconds":30,
                "remoteBaseUrl":format!("http://127.0.0.1:{port}/v1"),"remoteModel":"speech-fixture","codexRealtimeModel":null,"providerPolicy":"localPreferred"
            }}}))?;
            entity.update(cx,|view,cx|{
                view.runtime_bridge=Some(host.bridge.clone());
                view.settings_native_profile_migrated=true;
                view.local_dictation.fixture=true;
                cx.notify();
            });
            show_dictation_preference(entity,"Remote Transcription",cx);
            entity.update(cx,|view,cx|view.refresh_shared_desktop_settings(cx));
        }
        1=>{
            if state.busy||view.settings_shared_busy{return Ok(false);}
            let snapshot=state.snapshot.as_ref().ok_or_else(||format!("remote settings unavailable: {}",state.status))?;
            require(snapshot.credential==RemoteCredentialStatus::Missing,"isolated runtime must be tokenless")?;
            require(snapshot.config.model.as_deref()==Some("speech-fixture"),"Classic model not loaded")?;
            let model=state.model.clone();
            if model.read(cx).query()!="speech-fixture-edited"{
                require(model.update(cx,|input,cx|input.set_query("speech-fixture-edited",cx)),"fixture input failed")?;
                return Ok(false);
            }
            if !click_settings_action("remote-dictation-save",entity,window,cx){return Ok(false);}
        }
        2=>{
            if state.busy{return Ok(false);}
            let snapshot=state.snapshot.as_ref().ok_or("saved config absent")?;
            if snapshot.config.model.as_deref()!=Some("speech-fixture-edited"){return Ok(false);}
            let classic=host.peer.as_mut().ok_or("Classic peer absent")?.request("configuration.settings.get",json!({}))?;
            require(classic["aiDictation"]["remoteModel"]=="speech-fixture-edited"&&classic["aiDictation"]["providerPolicy"]=="localPreferred",
                "remote config not shared or unrelated field changed")?;
            require(classic["aiDictation"].get("remoteConsentVersion").is_none(),"consent was persisted")?;
            println!("REMOTE_DICTATION_PASS actual settings Save and Classic readback, no token or consent");
            show_dictation_preference(entity,"Test AI Dictation",cx);
        }
        3=>{
            if !click_settings_action("dictation-test-start",entity,window,cx){return Ok(false);}
        }
        4=>{
            if view.local_dictation.stage()!=Some(DictationStage::Consent){return Ok(false);}
            require(requests().is_empty(),"remote audio sent before consent")?;
            if !click_visible("dictation-test-cancel",window,cx){return Ok(false);}
        }
        5=>{
            if view.local_dictation.stage().is_some(){return Ok(false);}
            require(requests().is_empty(),"cancelled consent uploaded audio")?;
            if !click_settings_action("dictation-test-start",entity,window,cx){return Ok(false);}
        }
        6=>{
            if view.local_dictation.stage()!=Some(DictationStage::Consent){return Ok(false);}
            if !click_settings_action("dictation-allow-remote",entity,window,cx){return Ok(false);}
        }
        7=>{
            if view.local_dictation.stage()==Some(DictationStage::Consent){
                let _=click_settings_action("dictation-allow-remote",entity,window,cx);return Ok(false);
            }
            if view.local_dictation.stage()!=Some(DictationStage::Recording){return Ok(false);}
            require(requests().is_empty(),"remote request before recording stopped")?;
            if !click_visible("dictation-test-stop",window,cx){return Ok(false);}
        }
        8=>{
            if view.local_dictation.stage().is_none(){return Err(format!("remote transcript failed: {:?} {}",view.local_dictation.message(),requests()));}
            if view.local_dictation.stage()!=Some(DictationStage::Review){return Ok(false);}
            require(view.local_dictation.transcript()==Some("remote fixture transcript"),"wrong remote response")?;
            require(requests()=="ok\n","expected exactly one valid loopback multipart request")?;
            require(view.terminal_key_queue.is_empty()&&!view.terminal_key_sending,"remote test emitted terminal input")?;
            println!("REMOTE_DICTATION_PASS per-record consent, exact HTTP endpoint/model/language/PCM, no disk WAV and no PTY writes");
            show_dictation_preference(entity,"Test AI Dictation",cx);
        }
        9=>{
            if !click_settings_action("dictation-test-again",entity,window,cx){return Ok(false);}
        }
        10=>{
            if view.local_dictation.stage()!=Some(DictationStage::Consent){return Ok(false);}
            let Some((bounds,enabled))=review_action("dictation-allow-remote")else{return Ok(false);};
            if !enabled||bounds.size.width<px(12.)||bounds.size.height<px(12.){return Ok(false);}
            let scroll=view.settings_catalog_scroll.clone();
            let viewport=scroll.bounds();
            let center=gpui::point(bounds.left()+bounds.size.width/2.,bounds.top()+bounds.size.height/2.);
            if viewport.size.height<=px(20.){return Ok(false);}
            if center.y<viewport.top()+px(6.)||center.y>=viewport.bottom()-px(6.){
                let offset=scroll.offset();
                scroll.set_offset(gpui::point(offset.x,offset.y+viewport.top()+viewport.size.height/2.-center.y));
                entity.update(cx,|_,cx|cx.notify());return Ok(false);
            }
            if center.x<viewport.left()||center.x>=viewport.right(){return Ok(false);}
            // Only mutate the Classic peer after the exact consent button
            // is actually painted and visible; no mutation during scrolling.
            host.peer.as_mut().ok_or("Classic peer absent")?.request("configuration.settings.update",json!({"settings":{"aiDictation":{"remoteModel":"changed-in-Classic"}}}))?;
            if !click_settings_action("dictation-allow-remote",entity,window,cx){return Err("consent target missing".into());}
        }
        11=>{
            if view.local_dictation.stage().is_some(){return Ok(false);}
            require(view.local_dictation.message().is_some_and(|s|s.contains("changed")),"changed reviewed endpoint/model not rejected")?;
            require(requests()=="ok\n","stale consent caused network upload")?;
            println!("REMOTE_DICTATION_PASS consent must be repeated; changed Classic configuration rejects recording before upload");
            std::fs::write(host.runtime.join("remote-speech-stop"),"").map_err(|e|e.to_string())?;
            entity.update(cx,|view,cx|{
                view.dismiss_native_settings(window,cx);
                view.runtime_bridge=None;
                view.settings_native_profile_migrated=false;
                view.local_dictation.fixture=false;
                cx.notify();
            });
        }
        _=>return Err("unexpected remote dictation smoke step".into()),
    }
    Ok(true)
}

fn advance_speech_processing(
    step:usize,host:&mut FavoriteHost,entity:&Entity<Workbench>,window:&mut Window,cx:&mut App
)->Result<bool,String>{
    use crate::native_local_dictation_ui::DictationStage;
    use crate::native_semantic_navigation_ui::smoke::click_settings_action;
    use alera_core::native_remote_dictation_contract::RemoteCredentialStatus;
    use serde_json::json;
    let view=entity.read(cx);
    let stage=view.local_dictation.stage();
    let state=&view.remote_dictation;
    let log=||std::fs::read_to_string(host.runtime.join("speech-fixture.log")).unwrap_or_default();
    let click_visible=|id:&str,window:&mut Window,cx:&mut App|->bool{
        let Some((bounds,enabled))=review_action(id)else{return false;};
        let size=window.viewport_size();
        if !enabled||bounds.size.width<px(12.)||bounds.size.height<px(12.)||bounds.left()<px(0.)||bounds.top()<px(0.)
            ||bounds.right()>size.width||bounds.bottom()>size.height{return false;}
        click(gpui::point(bounds.left()+bounds.size.width/2.,bounds.top()+bounds.size.height/2.),window,cx);true
    };
    match step{
        0=>{
            require(view.runtime_bridge.is_none()&&view.session_store.is_none()&&view.native_settings_store.is_none(),"speech fixture not isolated")?;
            let peer=host.peer.as_mut().ok_or("isolated peer unavailable")?;
            peer.request("configuration.settings.seed",json!({"settings":{"aiDictation":{
                "enabled":true,"transcriptionEngine":"openAiCompatible","language":"zh-TW","rewriteMode":"cleanUp","timeoutSeconds":60,
                "remoteBaseUrl":"http://127.0.0.1:49153/v1","remoteModel":"speech-fixture"
            }}}))?;
            peer.request("desktopSettings.seedLocal",json!({"values":{"aiDictation.localModelId":"whisper-base"}}))?;
            peer.request("runtimeSettings.update",json!({"aiTextGeneration":{
                "enabled":true,"agent":"pi","autoGenerateAgentTitles":false,"autoSummarizeAgentReports":false,
                "timeoutSeconds":30,"promptSettingsByOperation":{"speechMessage":{"agent":"pi","model":"fixture/speech"}},
                "selectedThinkingByOperation":{"speechMessage":{"fixture/speech":"low"}},
                "instructionsByOperation":{"speechMessage":"Keep fixture IDs"}
            }}))?;
            entity.update(cx,|view,cx|{
                view.runtime_bridge=Some(host.bridge.clone());view.settings_native_profile_migrated=true;view.local_dictation.fixture=true;cx.notify();
            });
            show_dictation_preference(entity,"Remote Transcription",cx);
            entity.update(cx,|view,cx|view.refresh_shared_desktop_settings(cx));
        }
        1=>{
            if state.busy||view.settings_shared_busy{return Ok(false);}
            require(state.snapshot.as_ref().is_some_and(|s|s.credential==RemoteCredentialStatus::Missing),"isolated credential must be missing")?;
            std::fs::write(host.runtime.join("speech-fixture-credential-owned"),"").map_err(|e|e.to_string())?;
            if !click_settings_action("remote-token-open",entity,window,cx){return Ok(false);}
        }
        2=>{
            let Some(input)=state.credential_input.clone()else{return Ok(false);};
            if input.read(cx).value().as_ref()!="synthetic-fixture-token-only"{
                input.update(cx,|input,cx|input.set_value("synthetic-fixture-token-only",window,cx));return Ok(false);
            }
            if !click_settings_action("remote-token-save",entity,window,cx){return Ok(false);}
        }
        3=>{
            if state.busy{return Ok(false);}
            require(state.credential_input.is_none(),"masked input retained after save")?;
            require(state.snapshot.as_ref().is_some_and(|s|s.credential==RemoteCredentialStatus::Matched),"saved credential not matched")?;
            let peer=host.peer.as_mut().ok_or("isolated peer unavailable")?;
            let status=peer.request("aiDictation.credentials.status",json!({"baseUrl":"http://127.0.0.1:49153/v1"}))?;
            require(status["configured"]==true&&status["matchesBaseUrl"]==true,"Classic did not see Native credential")?;
            let other=peer.request("aiDictation.credentials.status",json!({"baseUrl":"http://127.0.0.1:49154/v1"}))?;
            require(other["configured"]==true&&other["matchesBaseUrl"]==false,"token was not origin bound")?;
            let portable=peer.request("configuration.settings.get",json!({}))?;
            require(!portable.to_string().contains("synthetic-fixture-token-only"),"token leaked into configuration")?;
            if !click_settings_action("remote-token-remove",entity,window,cx){return Ok(false);}
        }
        4=>{
            if !click_settings_action("remote-token-confirm-remove",entity,window,cx){return Ok(false);}
        }
        5=>{
            if state.busy{return Ok(false);}
            require(state.snapshot.as_ref().is_some_and(|s|s.credential==RemoteCredentialStatus::Missing),"credential removal failed")?;
            let status=host.peer.as_mut().ok_or("isolated peer unavailable")?.request("aiDictation.credentials.status",json!({"baseUrl":"http://127.0.0.1:49153/v1"}))?;
            require(status["configured"]==false,"Classic credential still configured")?;
            println!("SPEECH_CREDENTIAL_PASS masked Kit save, origin-bound Classic status, no portable token, confirmed removal");
            // The token row belongs to the remote engine only.
            host.peer.as_mut().ok_or("isolated peer unavailable")?.request("desktopSettings.compareAndSet",json!({
                "path":"aiDictation.transcriptionEngine","expectedValue":"openAiCompatible","value":"localWhisper"
            }))?;
            show_dictation_preference(entity,"Test AI Dictation",cx);
            entity.update(cx,|view,cx|view.refresh_shared_desktop_settings(cx));
        }
        6|12=>{
            if view.settings_shared_busy{return Ok(false);}
            if !click_settings_action("dictation-test-start",entity,window,cx){return Ok(false);}
        }
        7|13|16=>{
            if stage!=Some(DictationStage::Consent){return Ok(false);}
            if !click_settings_action("dictation-allow-remote",entity,window,cx){return Ok(false);}
        }
        8|14|17|20=>{
            if stage!=Some(DictationStage::Recording){return Ok(false);}
            if !click_visible("dictation-test-stop",window,cx){return Ok(false);}
        }
        9=>{
            if stage!=Some(DictationStage::Review){return Ok(false);}
            require(view.local_dictation.transcript()==Some("cleaned fixture transcript"),"cleanUp did not return fixture processed transcript")?;
            require(log()=="cleanUp\n","cleanUp did not invoke exact saved adapter once")?;
            if !click_settings_action("dictation-toggle-processed",entity,window,cx){return Ok(false);}
        }
        10=>{
            require(view.local_dictation.transcript()==Some("fixture dictated text"),"original transcript not retained")?;
            if !click_settings_action("dictation-toggle-processed",entity,window,cx){return Ok(false);}
        }
        11=>{
            require(view.local_dictation.transcript()==Some("cleaned fixture transcript"),"processed toggle did not restore output")?;
            println!("SPEECH_PROCESSING_PASS real Host Pi fixture with exact stdin prompt/model, cleanup, raw/processed toggle");
            host.peer.as_mut().ok_or("isolated peer unavailable")?.request("desktopSettings.compareAndSet",json!({
                "path":"aiDictation.rewriteMode","expectedValue":"cleanUp","value":"summarize"
            }))?;
            entity.update(cx,|view,cx|view.refresh_shared_desktop_settings(cx));
        }
        15=>{
            if stage!=Some(DictationStage::Review){return Ok(false);}
            require(view.local_dictation.transcript()==Some("summarized fixture transcript"),"summarize did not use saved mode")?;
            require(log()=="cleanUp\nsummarize\n","summarize invocation missing")?;
            std::fs::write(host.runtime.join("speech-fixture.log.fail"),"").map_err(|e|e.to_string())?;
            if !click_settings_action("dictation-test-again",entity,window,cx){return Ok(false);}
        }
        18=>{
            if stage!=Some(DictationStage::Review){return Ok(false);}
            require(view.local_dictation.transcript()==Some("fixture dictated text"),"processor failure lost raw transcript")?;
            require(log()=="cleanUp\nsummarize\nsummarize\n","failure was not an actual processing invocation")?;
            println!("SPEECH_PROCESSING_PASS summarize, real provider-process failure retains raw");
            if !click_settings_action("dictation-test-again",entity,window,cx){return Ok(false);}
        }
        19=>{
            if stage!=Some(DictationStage::Consent){return Ok(false);}
            if !click_settings_action("dictation-skip-processing",entity,window,cx){return Ok(false);}
        }
        21=>{
            if stage!=Some(DictationStage::Review){return Ok(false);}
            require(view.local_dictation.transcript()==Some("fixture dictated text"),"skip processing lost raw transcript")?;
            require(log()=="cleanUp\nsummarize\nsummarize\n","skip processing invoked the provider")?;
            require(view.terminal_key_queue.is_empty()&&!view.terminal_key_sending,"speech processing emitted terminal input")?;
            println!("SPEECH_PROCESSING_PASS optional per-record skip, zero automatic sends");
            entity.update(cx,|view,cx|{
                view.dismiss_native_settings(window,cx);view.runtime_bridge=None;view.settings_native_profile_migrated=false;view.local_dictation.fixture=false;cx.notify();
            });
        }
        _=>return Err("unexpected speech processing step".into()),
    }
    Ok(true)
}

fn advance_local_dictation(
    step:usize,host:&mut FavoriteHost,entity:&Entity<Workbench>,window:&mut Window,cx:&mut App
)->Result<bool,String>{
    use crate::native_local_dictation_ui::DictationStage;
    use crate::native_terminal_tools_ui::TerminalToolKind;
    use serde_json::json;
    const FIRST:&str="dictation-agent-first";
    const SECOND:&str="dictation-agent-second";
    let view=entity.read(cx);
    let ticket=view.terminal_tool_ticket;
    let input=||view.dictation_composer_input(ticket,cx);
    let click_action=|id:&str,window:&mut Window,cx:&mut App|->bool{
        let Some((bounds,enabled))=review_action(id)else{return false;};
        let size=window.viewport_size();
        if !enabled||bounds.size.width<px(12.)||bounds.size.height<px(12.)
            ||bounds.left()<px(0.)||bounds.top()<px(0.)||bounds.right()>size.width||bounds.bottom()>size.height{return false;}
        click(gpui::point(bounds.left()+bounds.size.width/2.,bounds.top()+bounds.size.height/2.),window,cx);
        true
    };
    match step{
        0=>{
            require(view.runtime_bridge.is_none()&&view.session_store.is_none()&&view.native_settings_store.is_none(),"dictation smoke not isolated")?;
            let peer=host.peer.as_mut().ok_or("isolated Classic peer unavailable")?;
            peer.request("configuration.settings.seed",json!({"settings":{"aiDictation":{
                "enabled":true,"transcriptionEngine":"localWhisper","language":"zh-TW","rewriteMode":"off","timeoutSeconds":60
            }}}))?;
            peer.request("desktopSettings.seedLocal",json!({"values":{"aiDictation.localModelId":"whisper-base"}}))?;
            // This older suite deliberately covers raw transcription and
            // disabled-processor fallback. The separate speech suite owns
            // consent and processing, never an installed real Agent CLI.
            peer.request("runtimeSettings.update",json!({"aiTextGeneration":{
                "enabled":false,"agent":"pi","autoGenerateAgentTitles":false,"autoSummarizeAgentReports":false
            }}))?;
            let session=|handle:&str|TerminalSession{
                handle:handle.into(),workspace_id:"dictation-fixture".into(),
                tab_id:format!("tab-{handle}"),running:true,
                agent_type:Some("codex".into()),agent_state:None,interrupted:false,
                agent_state_started_at:None,agent_updated_at:None,agent_context:None,builtin_mcp_status:None,shell_family:None,display_agent_type:None,
            };
            entity.update(cx,|view,cx|{
                view.terminals.update_sessions(vec![session(FIRST),session(SECOND)]);
                view.select_terminal(FIRST.into(),cx);
                view.select_terminal(SECOND.into(),cx);
                view.select_terminal(FIRST.into(),cx);
                view.sync_mixed_tabs(cx);
                view.local_dictation.fixture=true;
                view.runtime_bridge=Some(host.bridge.clone());
                view.settings_native_profile_migrated=true;
                view.refresh_shared_desktop_settings(cx);
                cx.notify();
            });
        }
        1=>{
            if view.settings_shared_busy{return Ok(false);}
            require(view.settings_extra_values.get("aiDictation.enabled")==Some(&json!(true)),"fixture settings not loaded")?;
            entity.update(cx,|view,cx|view.open_terminal_tool(TerminalToolKind::Composer,window,cx));
        }
        2=>{
            let Some(input)=input()else{return Err("composer did not open on exact first agent".into());};
            if input.read(cx).query()!="original draft"{
                require(input.update(cx,|input,cx|input.set_query("original draft",cx)),"fixture draft set failed")?;
                return Ok(false);
            }
            if !click_action("dictation-start",window,cx){return Ok(false);}
        }
        3=>{
            if view.local_dictation.stage().is_none(){
                if let Some(message)=view.local_dictation.message(){return Err(format!("start refused: {message}"));}
                let _=click_action("dictation-start",window,cx);return Ok(false);
            }
            if view.local_dictation.stage()!=Some(DictationStage::Recording){return Ok(false);}
            require(view.terminal_key_queue.is_empty(),"recording queued unexpected PTY input")?;
            if !click_action("dictation-stop",window,cx){return Ok(false);}
        }
        4=>{
            if view.local_dictation.stage().is_none(){return Err(format!("transcription refused: {:?}",view.local_dictation.message()));}
            if view.local_dictation.stage()!=Some(DictationStage::Review){return Ok(false);}
            require(view.local_dictation.transcript()==Some("fixture dictated text"),"PCM CLI result did not match")?;
            let input=input().ok_or("original draft owner lost")?;
            require(input.read(cx).query()=="original draft","transcription automatically modified draft")?;
            require(input.update(cx,|input,cx|input.set_query("original draft edited",cx)),"concurrent draft edit failed")?;
            println!("DICTATION_COMPOSER_PASS exact CLI PCM framing, explicit stop, preview, no automatic insertion");
        }
        5=>{
            if !click_action("dictation-insert",window,cx){return Ok(false);}
        }
        6=>{
            let input=input().ok_or("original draft absent")?;
            if view.local_dictation.stage()==Some(DictationStage::Review){
                let _=click_action("dictation-insert",window,cx);return Ok(false);
            }
            require(input.read(cx).query()=="original draft edited fixture dictated text","confirmed append overwrote draft or inserted wrong text")?;
            require(view.terminal_key_queue.is_empty()&&!view.terminal_key_sending,"confirmed append sent PTY input")?;
            println!("DICTATION_COMPOSER_PASS explicit insertion preserves concurrently edited draft; zero PTY writes");
            if !click_action("dictation-start",window,cx){return Ok(false);}
        }
        7=>{
            if view.local_dictation.stage()!=Some(DictationStage::Recording){return Ok(false);}
            if !click_action("dictation-cancel",window,cx){return Ok(false);}
        }
        8=>{
            if view.local_dictation.stage().is_some(){return Ok(false);}
            require(input().ok_or("first draft absent")?.read(cx).query()=="original draft edited fixture dictated text","cancel modified draft")?;
            if !click_action("dictation-start",window,cx){return Ok(false);}
        }
        9=>{
            if view.local_dictation.stage()!=Some(DictationStage::Recording){return Ok(false);}
            let target=view.terminals.tabs.iter().position(|tab|tab.handle==SECOND)
                .and_then(|index|view.terminals.context_target_at(index)).ok_or("second exact target missing")?;
            entity.update(cx,|view,cx|view.focus_mixed_tab(&WorkbenchTabIdentity::Host(target),window,cx));
        }
        10=>{
            if view.local_dictation.stage().is_some(){return Ok(false);}
            require(view.terminals.active().is_some_and(|tab|tab.handle==SECOND),"second tab did not activate")?;
            entity.update(cx,|view,cx|view.open_terminal_tool(TerminalToolKind::Composer,window,cx));
        }
        11=>{
            let input=input().ok_or("second draft did not open")?;
            require(input.read(cx).query().is_empty(),"recording leaked into different agent draft")?;
            require(view.terminal_key_queue.is_empty()&&!view.terminal_key_sending,"switch emitted terminal input")?;
            println!("DICTATION_COMPOSER_PASS cancel and tab switch discard recording without cross-agent insertion");
            let target=view.terminals.tabs.iter().position(|tab|tab.handle==FIRST)
                .and_then(|index|view.terminals.context_target_at(index)).ok_or("first exact target missing")?;
            entity.update(cx,|view,cx|{
                view.focus_mixed_tab(&WorkbenchTabIdentity::Host(target),window,cx);
                view.open_terminal_tool(TerminalToolKind::Composer,window,cx);
            });
        }
        12=>{
            let input=input().ok_or("first draft did not restore")?;
            require(input.read(cx).query()=="original draft edited fixture dictated text","switch lost prior confirmed draft")?;
            host.peer.as_mut().ok_or("isolated Classic peer unavailable")?.request("desktopSettings.compareAndSet",json!({
                "path":"aiDictation.enabled","expectedValue":true,"value":false
            }))?;
            // A stale UI button must not open a microphone. Fresh Host
            // settings at preflight decide, even before UI refresh arrives.
            if !click_action("dictation-start",window,cx){return Err("stale UI capability probe target missing".into());}
        }
        13=>{
            if view.local_dictation.stage().is_some(){return Ok(false);}
            require(view.local_dictation.message().is_some_and(|s|s.contains("Enable AI Dictation")),"disabled authoritative preference did not block capture")?;
            require(input().ok_or("first draft absent")?.read(cx).query()=="original draft edited fixture dictated text","disabled setting changed draft")?;
            println!("DICTATION_COMPOSER_PASS fresh Host disabled gate, previous draft intact");
            show_dictation_preference(entity,"Test AI Dictation",cx);
            entity.update(cx,|view,cx|view.refresh_shared_desktop_settings(cx));
        }
        14=>{
            if view.settings_shared_busy{return Ok(false);}
            require(view.settings_extra_values.get("aiDictation.enabled")==Some(&json!(false)),"disabled test preference not loaded")?;
            let Some((_,enabled))=review_action("dictation-test-start")else{return Ok(false);};
            require(!enabled,"disabled dictation test allowed capture")?;
            let peer=host.peer.as_mut().ok_or("isolated Classic peer unavailable")?;
            peer.request("desktopSettings.compareAndSet",json!({"path":"aiDictation.enabled","expectedValue":false,"value":true}))?;
            peer.request("desktopSettings.compareAndSet",json!({"path":"aiDictation.rewriteMode","expectedValue":"off","value":"cleanUp"}))?;
            entity.update(cx,|view,cx|view.refresh_shared_desktop_settings(cx));
        }
        15=>{
            if view.settings_shared_busy{return Ok(false);}
            if !crate::native_semantic_navigation_ui::smoke::click_settings_action("dictation-test-start",entity,window,cx){return Ok(false);}
        }
        16=>{
            if view.local_dictation.stage()!=Some(DictationStage::Recording){return Ok(false);}
            require(view.local_dictation.testing(),"test did not own the shared recorder")?;
            // Move the test row out of the viewport. Stop must still be
            // reachable through the pinned settings transport.
            entity.update(cx,|view,cx|{
                view.settings_catalog_scroll.scroll_to_item(0);
                cx.notify();
            });
        }
        17=>{
            if !click_action("dictation-test-stop",window,cx){return Ok(false);}
        }
        18=>{
            if view.local_dictation.stage().is_none(){return Err(format!("settings test refused: {:?}",view.local_dictation.message()));}
            if view.local_dictation.stage()!=Some(DictationStage::Review){return Ok(false);}
            require(view.local_dictation.testing()&&view.local_dictation.transcript()==Some("fixture dictated text"),"test transcript not retained in Settings")?;
            require(view.terminal_key_queue.is_empty()&&!view.terminal_key_sending,"settings test submitted terminal input")?;
            println!("DICTATION_TEST_PASS disabled gate, pinned stop after scrolling, independent transcript review");
            show_dictation_preference(entity,"Test AI Dictation",cx);
        }
        19=>{
            if !crate::native_semantic_navigation_ui::smoke::click_settings_action("dictation-test-again",entity,window,cx){return Ok(false);}
        }
        20=>{
            if view.local_dictation.stage()!=Some(DictationStage::Recording){return Ok(false);}
            if !click_action("dictation-test-cancel",window,cx){return Ok(false);}
        }
        21=>{
            if view.local_dictation.stage().is_some(){return Ok(false);}
            require(view.local_dictation.transcript().is_none(),"cancelled settings test retained transcript")?;
            if !crate::native_semantic_navigation_ui::smoke::click_settings_action("dictation-test-start",entity,window,cx){return Ok(false);}
        }
        22=>{
            if view.local_dictation.stage()!=Some(DictationStage::Recording){return Ok(false);}
            host.peer.as_mut().ok_or("isolated Classic peer unavailable")?.request("desktopSettings.compareAndSet",json!({
                "path":"aiDictation.rewriteMode","expectedValue":"cleanUp","value":"summarize"
            }))?;
            entity.update(cx,|view,cx|view.refresh_shared_desktop_settings(cx));
        }
        23=>{
            if view.settings_shared_busy||view.local_dictation.stage().is_some(){return Ok(false);}
            require(view.local_dictation.message().is_some_and(|s|s.contains("settings changed")),"changed speech processing did not invalidate active test")?;
            require(view.local_dictation.transcript().is_none(),"stale test transcript retained")?;
            println!("DICTATION_TEST_PASS retest, explicit cancel, exact cleanup-to-summarize invalidation");
            if !crate::native_semantic_navigation_ui::smoke::click_settings_action("dictation-test-start",entity,window,cx){return Ok(false);}
        }
        24=>{
            if view.local_dictation.stage()!=Some(DictationStage::Recording){return Ok(false);}
            entity.update(cx,|view,cx|view.show_native_settings_section("application",cx)).map_err(str::to_owned)?;
        }
        25=>{
            require(!view.local_dictation.testing()&&view.local_dictation.transcript().is_none(),"leaving settings section retained active recording")?;
            if view.settings_shared_busy{return Ok(false);}
            show_dictation_preference(entity,"Test AI Dictation",cx);
        }
        26=>{
            if !crate::native_semantic_navigation_ui::smoke::click_settings_action("dictation-test-start",entity,window,cx){return Ok(false);}
        }
        27=>{
            if view.local_dictation.stage()!=Some(DictationStage::Recording){return Ok(false);}
            if !click_action("dictation-test-stop",window,cx){return Ok(false);}
        }
        28=>{
            if view.local_dictation.stage()!=Some(DictationStage::Review){return Ok(false);}
            require(view.local_dictation.transcript()==Some("fixture dictated text"),"fresh test result absent")?;
            if !crate::native_semantic_navigation_ui::smoke::click_settings_action("dictation-test-clear",entity,window,cx){return Ok(false);}
        }
        29=>{
            require(view.local_dictation.stage().is_none()&&view.local_dictation.transcript().is_none(),"Clear did not discard test result")?;
            if !crate::native_semantic_navigation_ui::smoke::click_settings_action("dictation-test-start",entity,window,cx){return Ok(false);}
        }
        30=>{
            if view.local_dictation.stage()!=Some(DictationStage::Recording){return Ok(false);}
            entity.update(cx,|view,cx|view.dismiss_native_settings(window,cx));
        }
        31=>{
            require(view.settings_section.is_none()&&!view.local_dictation.testing()&&view.local_dictation.transcript().is_none(),"closed settings retained test recording")?;
            let draft=input().ok_or("original Composer did not survive settings test")?;
            require(draft.read(cx).query()=="original draft edited fixture dictated text","settings test changed original Agent draft")?;
            require(view.terminal_key_queue.is_empty()&&!view.terminal_key_sending,"settings test emitted PTY input")?;
            println!("DICTATION_TEST_PASS section switch, clear, close while recording, original Agent draft untouched");
            entity.update(cx,|view,cx|{
                view.runtime_bridge=None;
                view.settings_native_profile_migrated=false;
                view.local_dictation.fixture=false;
                cx.notify();
            });
        }
        _=>return Err("unexpected local dictation step".into()),
    }
    Ok(true)
}

fn advance_whisper_models(
    step:usize,host:&mut FavoriteHost,entity:&Entity<Workbench>,window:&mut Window,cx:&mut App
)->Result<bool,String>{
    use alera_core::whisper_models::{self as whisper,WhisperModel,MODELS,LOCAL_MODEL_PATH};
    use crate::native_semantic_navigation_ui::smoke::click_settings_action;
    use serde_json::json;
    let view=entity.read(cx);
    let root=host.runtime.join("whisper-support");
    let mut catalog=MODELS;
    for model in &mut catalog{*model=WhisperModel{bytes:4,sha256:"9f64a747e1b97f131fabb6b447296c9b6f0201e79fb3c5356e6c77e89b6a806a",..*model};}
    let write_fixture=|model:&WhisperModel,bytes:[u8;4]|->Result<(),String>{
        let path=model.path(&root,true).map_err(|e|e.to_string())?;
        std::fs::write(&path,bytes).map_err(|e|e.to_string())?;
        std::fs::write(whisper::suffixed(&path,".sha256"),model.sha256).map_err(|e|e.to_string())?;
        if cfg!(target_os="macos"){
            let dir=whisper::checked_directory(&root,&["models","ai-dictation",model.id,"1",model.coreml.0],true).map_err(|e|e.to_string())?;
            std::fs::write(dir.join(".archive.sha256"),model.coreml.2).map_err(|e|e.to_string())?;
        }
        Ok(())
    };
    let ready=||!view.settings_shared_busy&&!view.whisper_models.refreshing&&!view.whisper_models.selecting&&view.whisper_models.rows.is_some();
    let check_selection=|expected:&str|->Result<(),String>{
        let snapshot=host.bridge.desktop_settings_snapshot().map_err(|e|e.to_string())?;
        require(snapshot["values"][LOCAL_MODEL_PATH]==expected
            && view.settings_extra_values.get(LOCAL_MODEL_PATH).and_then(serde_json::Value::as_str)==Some(expected),
            "Whisper selection UI and Host readback differ")
    };
    match step{
        0=>{
            require(view.runtime_bridge.is_none()&&view.session_store.is_none()&&view.native_settings_store.is_none(),"Whisper smoke escaped isolation")?;
            write_fixture(&catalog[0],[1,2,3,4])?;
            let base=catalog[1].path(&root,true).map_err(|e|e.to_string())?;
            std::fs::write(whisper::suffixed(&base,".part"),[1,2]).map_err(|e|e.to_string())?;
            write_fixture(&catalog[2],[4,3,2,1])?;
            host.peer.as_mut().ok_or("Classic peer unavailable")?.request("desktopSettings.seedLocal",json!({"values":{(LOCAL_MODEL_PATH):"whisper-base"}}))?;
            entity.update(cx,|view,cx|{
                view.whisper_models.fixture_root=Some(root.clone());
                view.whisper_models.fixture_catalog=Some(catalog);
                view.runtime_bridge=Some(host.bridge.clone());
                view.settings_native_profile_migrated=true;
                view.settings_shared_error=None;
                cx.notify();
            });
            show_dictation_preference(entity,"Local Whisper Models",cx);
            entity.update(cx,|view,cx|view.refresh_shared_desktop_settings(cx));
        }
        1=>{
            if !ready(){return Ok(false);}
            check_selection("whisper-base")?;
            let rows=view.whisper_models.rows.as_ref().unwrap();
            require(rows.len()==4 && rows[0].is_some_and(|s|s.installed)
                && rows[1].is_some_and(|s|!s.installed&&s.received==2)
                && rows[2].is_some_and(|s|s.installed)
                && rows[3].is_some_and(|s|!s.installed&&s.received==0),"Classic inventory mismatch")?;
            if !click_settings_action("whisper-select-tiny",entity,window,cx){return Ok(false);}
        }
        2=>{
            if !ready(){return Ok(false);}
            check_selection("whisper-tiny")?;
            require(view.whisper_models.status.contains("verified and selected"),"SHA verified native selection not acknowledged")?;
            println!("WHISPER_GUI_PASS four model inventory, partial data, verified reuse and actual shared selection");
            if !click_settings_action("whisper-select-small",entity,window,cx){return Ok(false);}
        }
        3=>{
            if !ready(){return Ok(false);}
            check_selection("whisper-tiny")?;
            require(view.whisper_models.status.contains("verification failed"),"tampered model was not refused")?;
            if !cfg!(target_os="macos"){
                let Some((_,enabled))=native_components::review_action("whisper-download-small") else{return Ok(false);};
                require(enabled,"checksum failure did not expose repair")?;
            }
            println!("WHISPER_GUI_PASS tampered same-size model and valid-looking marker rejected; repair available");
            write_fixture(&catalog[1],[1,2,3,4])?;
            host.peer.as_mut().ok_or("Classic peer unavailable")?.request("desktopSettings.compareAndSet",json!({
                "path":LOCAL_MODEL_PATH,"expectedValue":"whisper-tiny","value":"whisper-base"
            }))?;
            entity.update(cx,|view,cx|view.refresh_shared_desktop_settings(cx));
        }
        4=>{
            if !ready(){return Ok(false);}
            check_selection("whisper-base")?;
            if !click_settings_action("whisper-refresh",entity,window,cx){return Ok(false);}
        }
        5=>{
            if !ready(){return Ok(false);}
            require(view.whisper_models.rows.as_ref().unwrap()[1].is_some_and(|s|s.installed),"refreshed Classic file not reused")?;
            if !click_settings_action("whisper-select-base",entity,window,cx){return Ok(false);}
        }
        6=>{
            if !ready(){return Ok(false);}
            check_selection("whisper-base")?;
            require(view.whisper_models.status.contains("verified and selected"),"existing selected model verification failed")?;
            let path=catalog[0].path(&root,false).map_err(|e|e.to_string())?;
            require(std::fs::read(path).map_err(|e|e.to_string())?==[1,2,3,4],"verified existing model mutated")?;
            let config=host.peer.as_mut().ok_or("Classic peer unavailable")?.request("configuration.settings.get",json!({}))?;
            require(config["aiDictation"].get("localModelId").is_none(),"device-local model selection leaked into portable config")?;
            println!("WHISPER_GUI_PASS Classic peer selection and refreshed installed file; model data unchanged and not portable");
            if cfg!(target_os="macos"){return Err("transfer/removal conformance currently requires Windows or Linux".into());}
            let Some((_,selected_remove))=native_components::review_action("whisper-remove-base")else{return Ok(false);};
            require(!selected_remove,"selected model removal enabled")?;
            std::fs::write(catalog[0].path(&root,false).map_err(|e|e.to_string())?.parent().unwrap().join("keep.txt"),"preserve").map_err(|e|e.to_string())?;
            if !click_settings_action("whisper-remove-tiny",entity,window,cx){return Ok(false);}
        }
        7=>{
            if view.whisper_models.remove_confirmation!=Some(0){return Ok(false);}
            if native_components::review_action("whisper-confirm-remove").is_none(){return Ok(false);}
            // A second Classic client changes the selection after review.
            // The GPUI's stale displayed choice cannot authorize deletion.
            host.peer.as_mut().ok_or("Classic peer unavailable")?.request("desktopSettings.compareAndSet",json!({
                "path":LOCAL_MODEL_PATH,"expectedValue":"whisper-base","value":"whisper-tiny"
            }))?;
            if !click_settings_action("whisper-confirm-remove",entity,window,cx){return Err("confirm remove target unavailable".into());}
        }
        8=>{
            if !ready()||view.whisper_models.removing{return Ok(false);}
            require(view.whisper_models.status.contains("Removal refused"),"stale selected model deletion was not refused")?;
            require(catalog[0].path(&root,false).map_err(|e|e.to_string())?.exists(),"stale removal deleted selected file")?;
            check_selection("whisper-tiny")?;
            host.peer.as_mut().ok_or("Classic peer unavailable")?.request("desktopSettings.compareAndSet",json!({
                "path":LOCAL_MODEL_PATH,"expectedValue":"whisper-tiny","value":"whisper-base"
            }))?;
            entity.update(cx,|view,cx|view.refresh_shared_desktop_settings(cx));
        }
        9=>{
            if !ready(){return Ok(false);}
            check_selection("whisper-base")?;
            if !click_settings_action("whisper-remove-tiny",entity,window,cx){return Ok(false);}
        }
        10=>{
            if view.whisper_models.remove_confirmation!=Some(0){return Ok(false);}
            if !click_settings_action("whisper-confirm-remove",entity,window,cx){return Ok(false);}
        }
        11=>{
            if !ready()||view.whisper_models.removing{return Ok(false);}
            let path=catalog[0].path(&root,false).map_err(|e|e.to_string())?;
            require(!path.exists()&&path.parent().unwrap().join("keep.txt").is_file(),"safe removal did not preserve unrelated files")?;
            require(view.whisper_models.status.contains("removed"),"model removal not acknowledged")?;
            println!("WHISPER_GUI_PASS selected/stale removal refused; confirmed unselected model removed; unrelated file retained");
            let port=whisper_smoke_http(&root)?;
            entity.update(cx,|view,cx|{view.whisper_models.fixture_port=Some(port);cx.notify();});
        }
        12=>{
            if !ready(){return Ok(false);}
            if !click_settings_action("whisper-download-tiny",entity,window,cx){return Ok(false);}
        }
        13=>{
            if !view.whisper_models.transfer.as_ref().is_some_and(|job|job.id=="whisper-tiny"){return Ok(false);}
            let path=catalog[0].path(&root,false).map_err(|e|e.to_string())?;
            if whisper::checked_file_len(&whisper::suffixed(&path,".part")).map_err(|e|e.to_string())?!=Some(2){return Ok(false);}
            if !click_settings_action("whisper-download-turbo",entity,window,cx){return Ok(false);}
        }
        14=>{
            if view.whisper_models.queue.front()!=Some(&3){
                require(view.whisper_models.transfer.as_ref().is_some_and(|job|job.id=="whisper-tiny"),
                    &format!("first transfer exited before queue acknowledgement: {} outcomes={:?}",view.whisper_models.status,view.whisper_models.outcomes))?;
                // Virtualized bounds can move when the progress line wraps.
                // Wait for the actual queued state, not only pointer delivery.
                let _=click_settings_action("whisper-download-turbo",entity,window,cx);
                return Ok(false);
            }
            if !click_settings_action("whisper-download-small",entity,window,cx){return Ok(false);}
        }
        15=>{
            if view.whisper_models.queue.iter().copied().collect::<Vec<_>>()==[3]{
                let _=click_settings_action("whisper-download-small",entity,window,cx);
                return Ok(false);
            }
            require(view.whisper_models.queue.iter().copied().collect::<Vec<_>>()==[3,2],"model transfer queue not FIFO")?;
            if !click_settings_action("whisper-download-small",entity,window,cx){return Ok(false);}
        }
        16=>{
            if view.whisper_models.queue.iter().copied().collect::<Vec<_>>()==[3,2]{
                let _=click_settings_action("whisper-download-small",entity,window,cx);
                return Ok(false);
            }
            require(view.whisper_models.queue.iter().copied().collect::<Vec<_>>()==[3],"queued model cancellation did not preserve other queue entry")?;
            if !click_settings_action("whisper-download-tiny",entity,window,cx){return Ok(false);}
        }
        17=>{
            if !ready()||view.whisper_models.transfer.is_some(){return Ok(false);}
            let path=catalog[0].path(&root,false).map_err(|e|e.to_string())?;
            require(view.whisper_models.outcomes.get("whisper-tiny").map(String::as_str)==Some("paused"),
                &format!("CLI did not acknowledge explicit pause: {:?}",view.whisper_models.outcomes))?;
            require(std::fs::read(whisper::suffixed(&path,".part")).map_err(|e|e.to_string())?==[1,2],"pause did not retain exact bytes")?;
            require(!whisper::suffixed(&path,".resume.json").exists()&&!path.exists(),"pause left auto-resume intent or installed incomplete file")?;
            require(catalog[3].verify(&root,false).map_err(|e|e.to_string())?,"queued turbo did not finish after pause")?;
            require(view.whisper_models.queue.is_empty(),"queue not drained")?;
            let small=catalog[2].path(&root,false).map_err(|e|e.to_string())?;
            require(std::fs::read(small).map_err(|e|e.to_string())?==[4,3,2,1],"cancel queued modified model file")?;
            println!("WHISPER_GUI_PASS actual CLI stdin pause retained bytes, next FIFO job finished and canceled queued job did not run");
            if !click_settings_action("whisper-download-tiny",entity,window,cx){return Ok(false);}
        }
        18=>{
            if !ready()||view.whisper_models.transfer.is_some(){return Ok(false);}
            require(catalog[0].verify(&root,false).map_err(|e|e.to_string())?,"resumed model did not verify")?;
            let requests=std::fs::read_to_string(root.join("http-requests.log")).map_err(|e|e.to_string())?;
            let lines=requests.lines().collect::<Vec<_>>();
            require(lines.len()==3&&lines[0].contains("/model/whisper-tiny")&&lines[1].contains("/model/whisper-large-v3-turbo-q5-0")
                &&lines[2].contains("/model/whisper-tiny")&&lines[2].to_ascii_lowercase().contains("range: bytes=2-"),
                "actual HTTP requests did not match FIFO/pause/resume contract")?;
            check_selection("whisper-base")?;
            std::fs::write(root.join("http-stop"),"").map_err(|e|e.to_string())?;
            println!("WHISPER_GUI_PASS actual Resume clicked; HTTP Range bytes=2-; verified installed file; original selection unchanged");
            entity.update(cx,|view,cx|{
                view.dismiss_native_settings(window,cx);
                view.runtime_bridge=None;
                view.settings_native_profile_migrated=false;
                cx.notify();
            });
        }
        19=>require(view.settings_section.is_none()&&view.runtime_bridge.is_none()&&view.session_store.is_none(),"Whisper smoke did not leave isolation")?,
        _=>return Err("unexpected Whisper smoke step".into()),
    }
    Ok(true)
}

fn show_dictation_preference(entity:&Entity<Workbench>,query:&str,cx:&mut App) {
    entity.update(cx,|view,cx| {
        assert!(!view.settings_shared_busy);
        view.settings_shared_busy=true;
        view.show_native_settings_section("aiDictation",cx).unwrap();
        view.settings_menu_search.update(cx,|input,cx|input.set_query(query,cx));
        view.show_native_settings_section("aiDictation",cx).unwrap();
        view.settings_shared_busy=false;
        cx.notify();
    });
}

fn advance_dictation_settings(
    step:usize,host:&mut FavoriteHost,entity:&Entity<Workbench>,window:&mut Window,cx:&mut App
)->Result<bool,String> {
    use crate::native_semantic_navigation_ui::smoke::click_settings_action;
    use serde_json::json;
    let view=entity.read(cx);
    let ready=||->Result<bool,String>{
        if view.settings_shared_busy{return Ok(false);}
        if let Some(error)=view.settings_shared_error.as_ref(){return Err(error.clone());}
        Ok(view.settings_native_profile_migrated)
    };
    let value=|path:&str|view.settings_extra_values.get(path).cloned().unwrap_or(serde_json::Value::Null);
    let check=|path:&str,expected:serde_json::Value|->Result<(),String>{
        let actual=host.bridge.desktop_settings_snapshot().map_err(|e|e.to_string())?;
        require(value(path)==expected && actual["values"][path]==expected,
            &format!("{path} UI/Host readback differs: UI={} Host={}",value(path),actual["values"][path]))
    };
    match step {
        0=>{
            require(view.runtime_bridge.is_none()&&view.session_store.is_none()&&view.native_settings_store.is_none(),"Dictation settings smoke must be isolated")?;
            host.peer.as_mut().ok_or("isolated Classic peer unavailable")?.request("configuration.settings.seed",json!({"settings":{
                "aiDictation":{"enabled":false,"transcriptionEngine":"localWhisper","language":"en-US","rewriteMode":"off","timeoutSeconds":60,
                    "remoteBaseUrl":"https://fixture.invalid/v1","remoteModel":"fixture-transcription","providerPolicy":"localOnly"}
            }}))?;
            entity.update(cx,|view,cx|{
                view.runtime_bridge=Some(host.bridge.clone());
                view.settings_native_profile_migrated=true;
                view.settings_shared_error=None;
                cx.notify();
            });
            show_dictation_preference(entity,"Transcription Engine",cx);
            entity.update(cx,|view,cx|view.refresh_shared_desktop_settings(cx));
        }
        1=>{
            if !ready()? {return Ok(false);}
            check("aiDictation.transcriptionEngine",json!("localWhisper"))?;
            if !crate::native_semantic_navigation_ui::smoke::choose_settings_option("setting-aiDictation.transcriptionEngine",1,entity,window,cx){return Ok(false);}
        }
        2=>{
            if !ready()? {return Ok(false);}
            check("aiDictation.transcriptionEngine",json!("codexSubscription"))?;
            println!("DICTATION_GUI_PASS actual engine selection and Host readback");
            show_dictation_preference(entity,"Automatic Processing",cx);
        }
        3=>{
            if !ready()? {return Ok(false);}
            if !crate::native_semantic_navigation_ui::smoke::choose_settings_option("setting-aiDictation.rewriteMode",1,entity,window,cx){return Ok(false);}
        }
        4=>{
            if !ready()? {return Ok(false);}
            check("aiDictation.rewriteMode",json!("cleanUp"))?;
            show_dictation_preference(entity,"Enable AI Dictation",cx);
        }
        5=>{
            if !ready()? {return Ok(false);}
            check("aiDictation.enabled",json!(false))?;
            if !click_settings_action("aiDictation.enabled",entity,window,cx){return Ok(false);}
        }
        6=>{
            if !ready()? {return Ok(false);}
            check("aiDictation.enabled",json!(true))?;
            println!("DICTATION_GUI_PASS shared enable and processing preference writes; no recording");
            show_dictation_preference(entity,"Language",cx);
        }
        7=>{
            if !ready()? {return Ok(false);}
            check("aiDictation.language",json!("en-US"))?;
            let input=view.settings_dictation_language_input.clone();
            if input.read(cx).query()!="zh-TW" {
                require(input.update(cx,|input,cx|input.set_query("zh-TW",cx)),"locale fixture input failed")?;
                return Ok(false);
            }
            if !click_settings_action("dictation-language-save",entity,window,cx){return Ok(false);}
        }
        8=>{
            if !ready()? {return Ok(false);}
            check("aiDictation.language",json!("zh-TW"))?;
            require(view.settings_dictation_language_base==Some(json!("zh-TW")),"saved locale draft not synchronized")?;
            let input=view.settings_dictation_language_input.clone();
            require(input.update(cx,|input,cx|input.set_query("ja-JP",cx)),"stale locale fixture input failed")?;
            host.peer.as_mut().ok_or("isolated Classic peer unavailable")?.request("desktopSettings.compareAndSet",json!({
                "path":"aiDictation.language","expectedValue":"zh-TW","value":"fr-FR"
            }))?;
            entity.update(cx,|view,cx|view.refresh_shared_desktop_settings(cx));
        }
        9=>{
            if !ready()? {return Ok(false);}
            check("aiDictation.language",json!("fr-FR"))?;
            require(view.settings_dictation_language_input.read(cx).query()=="ja-JP"
                && view.settings_dictation_language_base==Some(json!("zh-TW")),"Classic refresh silently replaced/rebased locale draft")?;
            let Some((_,enabled))=native_components::review_action("dictation-language-save") else{return Ok(false);};
            require(!enabled,"stale locale draft remains writable")?;
            if !click_settings_action("dictation-language-reset",entity,window,cx){return Ok(false);}
        }
        10=>{
            if !ready()? {return Ok(false);}
            require(view.settings_dictation_language_base==Some(json!("fr-FR")),"reset did not rebase locale draft")?;
            let input=view.settings_dictation_language_input.clone();
            if !input.read(cx).query().is_empty() {
                require(input.update(cx,|input,cx|input.set_query("",cx)),"clear locale draft failed")?;
                return Ok(false);
            }
            if !click_settings_action("dictation-language-save",entity,window,cx){return Ok(false);}
        }
        11=>{
            if !ready()? {return Ok(false);}
            check("aiDictation.language",serde_json::Value::Null)?;
            require(view.settings_extra_values.contains_key("aiDictation.language"),"automatic locale missing rather than null")?;
            println!("DICTATION_GUI_PASS native locale save, Classic concurrent change, stale draft preserved, reset and automatic locale");
            show_dictation_preference(entity,"Request Timeout",cx);
            host.peer.as_mut().ok_or("isolated Classic peer unavailable")?.request("desktopSettings.compareAndSet",json!({
                "path":"aiDictation.timeoutSeconds","expectedValue":60,"value":95
            }))?;
            entity.update(cx,|view,cx|view.refresh_shared_desktop_settings(cx));
        }
        12=>{
            if !ready()? {return Ok(false);}
            check("aiDictation.timeoutSeconds",json!(95))?;
            // Exercise the same real CLI CAS used by the existing numeric
            // Kit control, without claiming simulated keyboard typing.
            host.bridge.desktop_settings_compare_and_set("aiDictation.timeoutSeconds",&json!(95),&json!(100)).map_err(|e|e.to_string())?;
            entity.update(cx,|view,cx|view.refresh_shared_desktop_settings(cx));
        }
        13=>{
            if !ready()? {return Ok(false);}
            check("aiDictation.timeoutSeconds",json!(100))?;
            let saved=host.peer.as_mut().ok_or("isolated Classic peer unavailable")?.request("configuration.settings.get",json!({}))?;
            let dictation=&saved["aiDictation"];
            require(dictation["enabled"]==true && dictation["transcriptionEngine"]=="codexSubscription"
                && dictation["rewriteMode"]=="cleanUp" && dictation["language"].is_null() && dictation["timeoutSeconds"]==100
                && dictation["remoteBaseUrl"]=="https://fixture.invalid/v1"
                && dictation["remoteModel"]=="fixture-transcription" && dictation["providerPolicy"]=="localOnly"
                && dictation.get("remoteConsentVersion").is_none() && dictation.get("localModelId").is_none(),"unrelated Classic dictation configuration changed")?;
            println!("DICTATION_GUI_PASS timeout CLI CAS/refresh; Classic portable readback preserves unrelated remote configuration and excludes consent");
            entity.update(cx,|view,cx|{
                view.dismiss_native_settings(window,cx);
                view.runtime_bridge=None;
                view.settings_native_profile_migrated=false;
                cx.notify();
            });
        }
        14=>{
            require(view.settings_section.is_none()&&view.runtime_bridge.is_none()&&view.session_store.is_none(),"dictation smoke did not leave isolation")?;
        }
        _=>return Err("unexpected dictation settings step".into()),
    }
    Ok(true)
}

pub(super) struct Scenario {
    step: usize,
    waited: usize,
    burst_dispatched: usize,
    paged_graph:Option<Arc<PreparedGitGraph>>,
    paged_indices:Option<Arc<Vec<usize>>>,
    paged_projection:Option<Arc<GraphViewportProjection>>,
    paged_filter_verified:bool,
    auto_page_request:Option<u64>,
    overflow_probe_stage:usize,
    continuous_pages:Vec<usize>,
    continuous_page_probe:Option<(u64,(String,f32,usize))>,
    auto_page_anchor:Option<(String,f32,usize)>,
    scroll_fixture:Option<GraphScrollFixture>,
    rail_navigation_probe:Option<(Arc<PreparedGitGraph>,u64,gpui::Bounds<gpui::Pixels>,gpui::Pixels,native_git_graph_ui::GraphRailViewport)>,
    retained_refresh:Option<(Arc<PreparedGitGraph>,Arc<GraphViewportProjection>,native_git_commit_ops_ui::GraphCommitTarget,native_git_ref_menu_ui::GraphRefTarget)>,
    favorite_host:Option<FavoriteHost>,
    favorite_history_request:u64,
    live_favorites:Option<PathBuf>,
    range_first: u64,
    range_second: u64,
    range_cached_patch: Option<Arc<native_git_graph_compare_ui::CenterBranchPatch>>,
    sidebar_cached_comparison: Option<Arc<BranchFileComparison>>,
    fold_was_expanded: bool,
    stale_picker: Option<std::rc::Rc<native_git_graph_compare_ui::CommittedFilePicker>>,
    parity_suite:bool,
    editor_suite:bool,
    search_suite:bool,
    transcript_suite:bool,
    semantic_suite:bool,
    language_settings_suite:bool,
    external_editor_settings_suite:bool,
    powershell_settings_suite:bool,
}

impl Scenario {
    pub fn new() -> Self {
        Self {
            step: 0,
            waited: 0,
            burst_dispatched: 0,
            paged_graph:None,
            paged_indices:None,
            paged_projection:None,
            paged_filter_verified:false,
            auto_page_request:None,
            overflow_probe_stage:0,
            continuous_pages:vec![],
            continuous_page_probe:None,
            auto_page_anchor:None,
            scroll_fixture:None,
            rail_navigation_probe:None,
            retained_refresh:None,
            favorite_host:None,
            favorite_history_request:0,
            live_favorites:std::env::var_os("ALERA_TEST_CLI_PATH").map(PathBuf::from),
            range_first: 0,
            range_second: 0,
            range_cached_patch: None,
            sidebar_cached_comparison: None,
            fold_was_expanded: false,
            stale_picker: None,
            parity_suite:std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").map_or_else(|_|std::env::var_os("ALERA_TEST_CLI_PATH").is_some(),|suite|suite=="parity"),
            editor_suite:std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("editor"),
            search_suite:std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("search"),
            transcript_suite:std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("transcript"),
            semantic_suite:std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("semantic"),
            language_settings_suite:std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("language-settings"),
            external_editor_settings_suite:std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("external-editor-settings"),
            powershell_settings_suite:std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("powershell-settings"),
        }
    }

    pub fn tick(
        &mut self,
        fixture: &Fixture,
        entity: &Entity<Workbench>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<bool, String> {
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("settings-scroll") {
            use crate::native_settings_ui::scroll_smoke as smoke;
            match smoke::advance(self.step,self.waited,entity,window,cx) {
                Ok(true)=>{self.step+=1;self.waited=0;}
                Ok(false)=>{self.waited+=1;if self.waited>100{return Err(format!("settings scroll step {} timed out at {:?}",self.step,window.viewport_size()));}}
                Err(error)=>return Err(format!("settings scroll: {error}")),
            }
            return Ok(self.step>=smoke::steps());
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("terminal-select") {
            use crate::native_terminal_select_smoke as smoke;
            match smoke::advance(self.step,self.waited,entity,window,cx) {
                Ok(true)=>{self.step+=1;self.waited=0;}
                Ok(false)=>{self.waited+=1;if self.waited>100{return Err(format!("terminal select step {} timed out, window active: {}",self.step,window.is_window_active()));}}
                Err(error)=>return Err(format!("terminal select: {error}")),
            }
            return Ok(self.step>=smoke::steps());
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("lead-settings") {
            use crate::native_lead_settings_ui::smoke;
            match smoke::advance(self.step,self.waited,entity,window,cx) {
                Ok(true)=>{self.step+=1;self.waited=0;}
                Ok(false)=>{self.waited+=1;if self.waited>200{return Err(format!("lead settings step {} timed out",self.step));}}
                Err(error)=>return Err(format!("lead settings step {}: {error}",self.step)),
            }
            return Ok(self.step>=smoke::STEPS);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("speech-processing") {
            if self.favorite_host.is_none(){
                let cli=self.live_favorites.as_deref().ok_or("ALERA_TEST_CLI_PATH required for isolated speech processing CLI")?;
                self.favorite_host=Some(FavoriteHost::start(cli,fixture)?);
            }
            let host=self.favorite_host.as_mut().ok_or("isolated speech Host absent")?;
            match advance_speech_processing(self.step,host,entity,window,cx){
                Ok(true)=>{self.step+=1;self.waited=0;}
                Ok(false)=>{self.waited+=1;if self.waited>350{return Err(format!("Speech processing step {} timed out: {:?} {:?} {}",self.step,entity.read(cx).local_dictation.stage(),entity.read(cx).local_dictation.message(),entity.read(cx).remote_dictation.status));}}
                Err(error)=>return Err(format!("Speech processing step {}: {error}",self.step)),
            }
            if self.step>=22{fixture.verify_untouched()?;return Ok(true);}
            return Ok(false);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("remote-dictation") {
            if self.favorite_host.is_none(){
                let cli=self.live_favorites.as_deref().ok_or("ALERA_TEST_CLI_PATH required for isolated remote dictation CLI")?;
                self.favorite_host=Some(FavoriteHost::start(cli,fixture)?);
            }
            let host=self.favorite_host.as_mut().ok_or("isolated remote dictation Host absent")?;
            match advance_remote_dictation(self.step,host,entity,window,cx){
                Ok(true)=>{self.step+=1;self.waited=0;}
                Ok(false)=>{self.waited+=1;if self.waited>350{return Err(format!("Remote dictation step {} timed out: {:?} {:?} {}",self.step,entity.read(cx).local_dictation.stage(),entity.read(cx).local_dictation.message(),entity.read(cx).remote_dictation.status));}}
                Err(error)=>return Err(format!("Remote dictation step {}: {error}",self.step)),
            }
            if self.step>=12{fixture.verify_untouched()?;return Ok(true);}
            return Ok(false);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("local-dictation") {
            if self.favorite_host.is_none(){
                let cli=self.live_favorites.as_deref().ok_or("ALERA_TEST_CLI_PATH required for isolated dictation CLI")?;
                self.favorite_host=Some(FavoriteHost::start(cli,fixture)?);
            }
            let host=self.favorite_host.as_mut().ok_or("isolated dictation Host absent")?;
            match advance_local_dictation(self.step,host,entity,window,cx){
                Ok(true)=>{self.step+=1;self.waited=0;}
                Ok(false)=>{self.waited+=1;if self.waited>350{return Err(format!("Local dictation step {} timed out: {:?} {:?}",self.step,entity.read(cx).local_dictation.stage(),entity.read(cx).local_dictation.message()));}}
                Err(error)=>return Err(format!("Local dictation step {}: {error}",self.step)),
            }
            if self.step>=32{fixture.verify_untouched()?;return Ok(true);}
            return Ok(false);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("whisper-models") {
            if self.favorite_host.is_none() {
                let cli=self.live_favorites.as_deref().ok_or("ALERA_TEST_CLI_PATH required for isolated Whisper Host")?;
                self.favorite_host=Some(FavoriteHost::start(cli,fixture)?);
            }
            let host=self.favorite_host.as_mut().ok_or("isolated Whisper Host absent")?;
            match advance_whisper_models(self.step,host,entity,window,cx) {
                Ok(true)=>{self.step+=1;self.waited=0;}
                Ok(false)=>{self.waited+=1;if self.waited>350{return Err(format!("Whisper settings step {} timed out",self.step));}}
                Err(error)=>return Err(format!("Whisper settings step {}: {error}",self.step)),
            }
            if self.step>=20{fixture.verify_untouched()?;return Ok(true);}
            return Ok(false);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("dictation-settings") {
            if self.favorite_host.is_none() {
                let cli=self.live_favorites.as_deref().ok_or("ALERA_TEST_CLI_PATH required for isolated dictation Host")?;
                self.favorite_host=Some(FavoriteHost::start(cli,fixture)?);
            }
            let host=self.favorite_host.as_mut().ok_or("isolated dictation Host absent")?;
            match advance_dictation_settings(self.step,host,entity,window,cx) {
                Ok(true)=>{self.step+=1;self.waited=0;}
                Ok(false)=>{self.waited+=1;if self.waited>350{return Err(format!("Dictation settings step {} timed out",self.step));}}
                Err(error)=>return Err(format!("Dictation settings step {}: {error}",self.step)),
            }
            if self.step>=15 {fixture.verify_untouched()?;return Ok(true);}
            return Ok(false);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("ai-assist-settings") {
            if self.favorite_host.is_none() {
                let cli=self.live_favorites.as_deref().ok_or("ALERA_TEST_CLI_PATH required for real isolated AI Assist Host")?;
                let mut host=FavoriteHost::start(cli,fixture)?;
                host.peer.as_mut().ok_or("isolated Classic peer unavailable")?.request("runtimeSettings.update",serde_json::json!({
                    "aiTextGeneration":{
                        "enabled":false,"agent":"cursor","autoGenerateAgentTitles":false,"autoSummarizeAgentReports":false,
                        "customCommand":"fixture-private-command",
                        "selectedModelByAgent":{"cursor":"fixture-cursor","codex":"seed-code"},
                        "promptSettingsByOperation":{"readingDiff":{"agent":"cursor","model":"unsafe-fixture"},"agentTitle":{"agent":"pi","model":"title-model"},"agentWorkReport":{"agent":"cursor","model":"unsupported-report"},"speechMessage":{"agent":"custom"},"branchName":{"agent":"claude","model":"unrelated-model"}},
                        "selectedThinkingByOperation":{"agentTitle":{"title-model":"medium"}},
                        "instructionsByOperation":{"agentTitle":"fixture-title","readingDiff":"seed diff","branchName":"fixture-private-unrelated"}
                    },
                    "textActions":{"actions":[{"id":"fixture","name":"Fixture","prompt":"unchanged fixture action"}]}
                }))?;
                self.favorite_host=Some(host);
            }
            let host=self.favorite_host.as_mut().ok_or("isolated AI Assist Host absent")?;
            match crate::native_ai_assist_settings_ui::smoke::advance(self.step,&host.bridge,&host.runtime,entity,window,cx) {
                Ok(true)=>{self.step+=1;self.waited=0;}
                Ok(false)=>{self.waited+=1;if self.waited>350{return Err(format!("AI Assist settings step {} timed out: {}",self.step,crate::native_ai_assist_settings_ui::smoke::diagnostic(entity.read(cx))));}}
                Err(error)=>return Err(format!("AI Assist settings step {}: {error}",self.step)),
            }
            if self.step>=crate::native_ai_assist_settings_ui::smoke::STEPS {
                let saved=host.peer.as_mut().ok_or("isolated Classic peer unavailable")?.request("runtimeSettings.get",serde_json::json!({}))?;
                require(saved["aiTextGeneration"]["customCommand"]=="fixture-private-command"
                    && saved["aiTextGeneration"]["instructionsByOperation"]["branchName"]=="fixture-private-unrelated"
                    && saved["aiTextGeneration"]["promptSettingsByOperation"]["branchName"]["model"]=="unrelated-model"
                    && saved["aiTextGeneration"]["selectedThinkingByOperation"]["agentTitle"]["title-model"]=="medium"
                    && saved["aiTextGeneration"]["instructionsByOperation"]["agentTitle"]=="Synthetic agentTitle prompt 中文"
                    && saved["aiTextGeneration"]["instructionsByOperation"]["agentWorkReport"]=="Synthetic agentWorkReport prompt 中文"
                    && saved["aiTextGeneration"]["instructionsByOperation"]["speechMessage"]=="Synthetic speechMessage prompt 中文"
                    && saved["textActions"]["actions"][0]["prompt"]=="unchanged fixture action",
                    "Native AI Assist changed unrelated Classic settings")?;
                println!("AI_ASSIST_GUI_PASS actual Classic peer confirms new operation settings and unrelated command, branch settings and Text Actions unchanged");
                fixture.verify_untouched()?;
                return Ok(true);
            }
            return Ok(false);
        }
        if self.powershell_settings_suite {
            match crate::native_powershell_ui::smoke::advance(self.step,entity,window,cx) {
                Ok(true)=>{self.step+=1;self.waited=0;}
                Ok(false)=>{self.waited+=1;if self.waited>200{return Err(format!("PowerShell settings step {} timed out: {}",self.step,crate::native_powershell_ui::smoke::diagnostic(entity.read(cx))));}}
                Err(error)=>return Err(format!("PowerShell settings step {}: {error}",self.step)),
            }
            if self.step>=10 {fixture.verify_untouched()?;return Ok(true);}
            return Ok(false);
        }
        if let Some(tools) = fixture.external_editor_tools.as_deref() {
            let workspace_suite = std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("external-editor-workspace");
            let result = if workspace_suite {
                crate::native_external_editor_ui::smoke::advance_workspace(self.step, &fixture.root, tools, entity, window, cx)
            } else {
                crate::native_external_editor_ui::smoke::advance_routing(self.step, tools, entity, window, cx)
            };
            match result {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 240 {
                    return Err(format!("external editor routing step {} timed out: {}", self.step,
                        crate::native_external_editor_ui::smoke::routing_diagnostic(entity.read(cx))));
                }}
                Err(error) => return Err(format!("external editor routing step {}: {error}", self.step)),
            }
            if self.step >= if workspace_suite { 12 } else { 14 } { fixture.verify_untouched()?; return Ok(true); }
            return Ok(false);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("workspace-switch") {
            crate::native_workspace_switch_smoke::run(&fixture.root, entity, cx)?;
            fixture.verify_untouched()?;
            return Ok(true);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("chat-cover") {
            use crate::native_chat_cover_smoke as smoke;
            let done = smoke::advance(self.step, &fixture.root, entity, window, cx).map_err(|error| format!("chat cover step {}: {error}", self.step))?;
            self.waited += 1;
            if done { self.step += 1; self.waited = 0; }
            if self.waited > 100 { return Err(format!("chat cover step {} timed out", self.step)); }
            return Ok(self.step >= smoke::STEPS);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("chat-review") {
            use crate::native_management_agent_ui::chat_review_smoke as smoke;
            let done = smoke::advance(self.step, &fixture.root, entity, window, cx).map_err(|error| format!("chat review step {}: {error}", self.step))?;
            self.waited += 1;
            if done { self.step += 1; self.waited = 0; }
            if self.waited > 100 { return Err(format!("chat review step {} timed out", self.step)); }
            return Ok(self.step >= smoke::STEPS);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("file-links") {
            use crate::native_management_agent_ui::file_links_smoke as smoke;
            let done = smoke::advance(self.step, &fixture.root, entity, window, cx).map_err(|error| format!("file links step {}: {error}", self.step))?;
            self.waited += 1;
            if done { self.step += 1; self.waited = 0; }
            if self.waited > 100 { return Err(format!("file links step {} timed out", self.step)); }
            return Ok(self.step >= smoke::STEPS);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("chat-waiting") {
            use crate::native_management_agent_ui::chat_waiting_smoke as smoke;
            let done = smoke::advance(self.step, &fixture.root, entity, window, cx).map_err(|error| format!("chat waiting step {}: {error}", self.step))?;
            self.waited += 1;
            if done { self.step += 1; self.waited = 0; }
            if self.waited > 100 { return Err(format!("chat waiting step {} timed out", self.step)); }
            return Ok(self.step >= smoke::STEPS);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("dropped-files") {
            use crate::native_dropped_files_smoke as smoke;
            let done = smoke::advance(self.step, &fixture.root, entity, window, cx).map_err(|error| format!("dropped files step {}: {error}", self.step))?;
            self.waited += 1;
            if done { self.step += 1; self.waited = 0; }
            if self.waited > 100 { return Err(format!("dropped files step {} timed out", self.step)); }
            return Ok(self.step >= smoke::STEPS);
        }
        if self.external_editor_settings_suite {
            match crate::native_external_editor_ui::smoke::advance(self.step,entity,window,cx) {
                Ok(true)=>{self.step+=1;self.waited=0;}
                Ok(false)=>{self.waited+=1;if self.waited>150{return Err(format!("external editor settings step {} timed out: {}",self.step,crate::native_external_editor_ui::smoke::diagnostic(entity.read(cx))));}}
                Err(error)=>return Err(format!("external editor settings step {}: {error}",self.step)),
            }
            if self.step>=10 {fixture.verify_untouched()?;return Ok(true);}
            return Ok(false);
        }
        if self.language_settings_suite {
            match crate::native_semantic_navigation_ui::smoke::advance_settings(self.step, fixture.npm_tools.as_deref(), entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 130 { return Err(format!("language settings step {} timed out: {}", self.step, crate::native_semantic_navigation_ui::smoke::settings_diagnostic(entity.read(cx)))); } }
                Err(error) => return Err(format!("language settings step {}: {error}", self.step)),
            }
            if self.step >= if fixture.npm_tools.is_some() {18}else{12} { fixture.verify_untouched()?; return Ok(true); }
            return Ok(false);
        }
        if self.semantic_suite {
            match crate::native_semantic_navigation_ui::smoke::advance(self.step, entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 700 { return Err(format!("semantic workbench step {} timed out: {}", self.step, crate::native_semantic_navigation_ui::smoke::diagnostic(entity.read(cx)))); } }
                Err(error) => return Err(format!("semantic workbench step {}: {error}", self.step)),
            }
            if self.step >= 40 {
                fixture.verify_untouched()?;
                return Ok(true);
            }
            return Ok(false);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("sidebar-folds") {
            use crate::native_sidebar_fold_ui::smoke;
            match smoke::advance(self.step, entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 100 && std::env::var_os("ALERA_GPUI_GRAPH_SMOKE_CAPTURE_WAIT").is_none() { return Err(format!("sidebar folds step {} timed out", self.step)); } }
                Err(error) => return Err(format!("sidebar folds step {}: {error}", self.step)),
            }
            return Ok(self.step >= smoke::STEPS);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("quick-open") {
            use crate::native_quick_open_ui::smoke;
            match smoke::advance(self.step, entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 150 { return Err(format!("quick open step {} timed out", self.step)); } }
                Err(error) => return Err(format!("quick open step {}: {error}", self.step)),
            }
            return Ok(self.step >= smoke::STEPS);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("resource-manager") {
            use crate::native_resource_ui::smoke;
            match smoke::advance(self.step, entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 100 && std::env::var_os("ALERA_GPUI_GRAPH_SMOKE_CAPTURE_WAIT").is_none() { return Err(format!("resource manager step {} timed out", self.step)); } }
                Err(error) => return Err(format!("resource manager step {}: {error}", self.step)),
            }
            return Ok(self.step >= smoke::STEPS);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("status-bar") {
            use crate::native_status_bar::smoke;
            match smoke::advance(self.step, entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 100 { return Err(format!("status bar step {} timed out", self.step)); } }
                Err(error) => return Err(format!("status bar step {}: {error}", self.step)),
            }
            return Ok(self.step >= smoke::STEPS);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("right-sidebar") {
            use crate::native_right_sidebar::smoke;
            match smoke::advance(self.step, entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 100 { return Err(format!("right sidebar step {} timed out", self.step)); } }
                Err(error) => return Err(format!("right sidebar step {}: {error}", self.step)),
            }
            return Ok(self.step >= smoke::STEPS);
        }
        // Shows `section` or `section/search` until the screenshot run ends it.
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("settings-view") {
            if self.step == 0 {
                self.step = 1;
                let wanted = std::env::var("ALERA_GPUI_AUTOMATION_SMOKE_VIEW").unwrap_or_default();
                let (section, query) = wanted.split_once('/').unwrap_or((&wanted, ""));
                let directory = fixture.root.join(".git/settings-view-smoke");
                std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
                entity.update(cx, |view, cx| {
                    view.native_settings_store = Some(alera_gpui_desktop::native_settings::NativeSettingsStore::new(&directory));
                    view.settings_menu_search.update(cx, |input, cx| input.set_query(query, cx));
                    view.show_native_settings_section(section, cx).map(|_| ())
                })?;
            }
            return Ok(false);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("automations") {
            use crate::native_automations_ui::smoke;
            match smoke::advance(self.step, entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 100 && std::env::var_os("ALERA_GPUI_GRAPH_SMOKE_CAPTURE_WAIT").is_none() { return Err(format!("automations step {} timed out", self.step)); } }
                Err(error) => return Err(format!("automations step {}: {error}", self.step)),
            }
            return Ok(self.step >= smoke::STEPS);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("terminal-engine-settings") {
            match advance_terminal_engine_settings(self.step, fixture, entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 150 { return Err(format!("terminal engine settings step {} timed out", self.step)); } }
                Err(error) => return Err(format!("terminal engine settings step {}: {error}", self.step)),
            }
            return Ok(self.step >= 7);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("terminal-perf") {
            match advance_terminal_perf(self.step, fixture, entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 100 { return Err(format!("terminal perf step {} timed out", self.step)); } }
                Err(error) => return Err(format!("terminal perf step {}: {error}", self.step)),
            }
            return Ok(self.step >= PERF_STEPS);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("terminal-latency") {
            if self.favorite_host.is_none() {
                let cli = self.live_favorites.as_deref().ok_or("ALERA_TEST_CLI_PATH required for isolated terminal Host")?;
                self.favorite_host = Some(FavoriteHost::start(cli, fixture)?);
            }
            let host = self.favorite_host.as_mut().ok_or("isolated terminal Host absent")?;
            match advance_terminal_latency(self.step, fixture, host, entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 400 { return Err(format!("terminal latency step {} timed out", self.step)); } }
                Err(error) => return Err(format!("terminal latency step {}: {error}", self.step)),
            }
            return Ok(self.step >= 5);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("mobile-driver-ui") {
            match advance_mobile_driver_ui(self.step, fixture, entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 100 { return Err(format!("mobile driver step {} timed out", self.step)); } }
                Err(error) => return Err(format!("mobile driver step {}: {error}", self.step)),
            }
            return Ok(self.step >= 6);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("terminal-search-ui") {
            match advance_terminal_search_ui(self.step, fixture, entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 100 { return Err(format!("terminal search UI step {} timed out", self.step)); } }
                Err(error) => return Err(format!("terminal search UI step {}: {error}", self.step)),
            }
            return Ok(self.step >= 16);
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("ghostty-ime") {
            #[cfg(feature="ghostty-vt-experiment")]
            {
                match advance_ghostty_ime(self.step,fixture,entity,window,cx){
                    Ok(true)=>{self.step+=1;self.waited=0;}
                    Ok(false)=>{self.waited+=1;if self.waited>100{return Err(format!("Ghostty IME step {} timed out; active={}",self.step,window.is_window_active()));}}
                    Err(error)=>return Err(format!("Ghostty IME step {}: {error}",self.step)),
                }
                return Ok(self.step>=11);
            }
            #[cfg(not(feature="ghostty-vt-experiment"))]
            return Err("IME smoke requires Ghostty feature".into());
        }
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref()==Ok("ghostty-legacy-preview") {
            #[cfg(feature="ghostty-vt-experiment")]
            {
                match advance_ghostty_legacy_preview(self.step,fixture,entity,window,cx){
                    Ok(true)=>{self.step+=1;self.waited=0;}
                    Ok(false)=>{self.waited+=1;if self.waited>100{return Err(format!("legacy Ghostty preview step {} timed out; active={}",self.step,window.is_window_active()));}}
                    Err(error)=>return Err(format!("legacy Ghostty preview step {}: {error}",self.step)),
                }
                return Ok(self.step>=8);
            }
            #[cfg(not(feature="ghostty-vt-experiment"))]
            return Err("legacy preview smoke requires Ghostty feature".into());
        }
        if self.transcript_suite {
            match advance_transcript_workbench(self.step, fixture, entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 100 { return Err(format!("transcript workbench step {} timed out", self.step)); } }
                Err(error) => return Err(format!("transcript workbench step {}: {error}", self.step)),
            }
            return Ok(self.step >= 17);
        }
        if self.search_suite {
            match advance_search_workbench(self.step, fixture, entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 100 { return Err(format!("search workbench step {} timed out", self.step)); } }
                Err(error) => return Err(format!("search workbench step {}: {error}", self.step)),
            }
            return Ok(self.step >= 20);
        }
        if self.editor_suite {
            // The Kit alert entrance starts after the open event. A hidden
            // window must draw several frames before capturing the surface.
            if self.step == 17 && self.waited < 8 {
                self.waited += 1;
                return Ok(false);
            }
            match advance_editor_workbench(self.step, fixture, entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 70 { return Err(format!("editor workbench step {} timed out", self.step)); } }
                Err(error) => return Err(format!("editor workbench step {}: {error}", self.step)),
            }
            return Ok(self.step >= 23);
        }
        if self.parity_suite && self.step==75 && self.live_favorites.is_none(){self.step=87;}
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
                return Err(format!("step {} timed out: selected={:?} page={:?} history={:?} history_loaded={} history_loading={} graph_cache={} graph_open={} tab_open={} pane={:?} viewport={:?} graph_bounds={:?} preview_loading={} branch_loading={} front_tab={:?} diff={:?}",
                    self.step, view.git_graph_compare_selected, page(view), view.git_history_error,
                    view.git_history.is_some(), view.git_history_loading, view.git_graph_render_cache.is_some(),
                    view.git_graph_center_open, view.git_history_tab_open, view.mixed_panes.active_in(PaneSlot::Primary),
                    window.viewport_size(), view.git_center_graph_scroll.0.borrow().base_handle.bounds(),
                    view.git_diff_loading, view.git_branch_compare_loading,
                    view.active_branch_range_tab.and_then(|id| view.git_branch_range_tabs.iter().find(|tab| tab.instance == id)).map(|tab| tab.smoke_status()),
                    view.git_diff.as_deref().map(|s| s.chars().take(160).collect::<String>())));
            }
        }
        Ok(self.step >= if self.parity_suite{if std::env::var_os("ALERA_GPUI_GRAPH_SMOKE_CAPTURE_WAIT").is_some(){193}else{192}}else{118})
    }
}
