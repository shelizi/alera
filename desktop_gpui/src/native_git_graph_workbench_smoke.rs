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
include!("native_terminal_engine_smoke.rs");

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
fn measured_graph_row_height(view:&Workbench,sidebar:bool)->Option<f32>{
    let cache=view.git_graph_render_cache.as_ref()?;
    let more=!sidebar && (view.git_graph_more_available() || view.git_graph_loading_older());
    let count=cache.projection.len()+usize::from(more);
    if count==0{return None;}
    let state=if sidebar{view.git_sidebar_commit_scroll.0.borrow()}else{view.git_center_graph_scroll.0.borrow()};
    let height=f32::from(state.last_item_size?.contents.height)/count as f32;
    let expected=if sidebar{44.}else{28.};
    ((height-expected).abs()<0.1 && state.base_handle.bounds().size.height>px(0.)).then_some(height)
}

/// Read the actual virtual-list's logical top commit and fractional offset,
/// never the selected commit or the last requested scroll ordinal.
fn graph_reading_probe(view:&Workbench,sidebar:bool)->Option<(String,f32,usize)>{
    let cache=view.git_graph_render_cache.as_ref()?;
    let height=measured_graph_row_height(view,sidebar)?;
    let state=if sidebar{view.git_sidebar_commit_scroll.0.borrow()}else{view.git_center_graph_scroll.0.borrow()};
    if height<=0. || state.base_handle.bounds().size.height<=px(0.) || state.deferred_scroll_to_item.is_some(){return None;}
    let top=-f32::from(state.base_handle.offset().y);
    if top<0.{return None;}
    let position=(top/height).floor() as usize;
    let GraphViewportEntry::Commit(index)=cache.projection.entry(position)?else{return None;};
    Some((cache.prepared.rows.get(index)?.commit.oid.clone(),top-position as f32*height,position))
}

fn set_graph_reading_offset(view:&Workbench,sidebar:bool,position:usize,fraction:f32)->bool{
    let Some(height)=measured_graph_row_height(view,sidebar)else{return false;};
    let mut state=if sidebar{view.git_sidebar_commit_scroll.0.borrow_mut()}else{view.git_center_graph_scroll.0.borrow_mut()};
    let top=position as f32*height+fraction;
    if height<=0. || state.base_handle.max_offset().y<px(top){return false;}
    state.deferred_scroll_to_item=None;
    state.base_handle.set_offset(gpui::point(px(0.),px(-top)));
    true
}

struct GraphScrollFixture {
    center:(String,f32,usize),
    sidebar:(String,f32,usize),
    head:git2::Oid,
    index:Vec<u8>,
}

impl GraphScrollFixture {
    fn verify_reading(&self,view:&Workbench,shift:usize)->Result<(),String>{
        let center=graph_reading_probe(view,false).ok_or("center reading position absent")?;
        let sidebar=graph_reading_probe(view,true).ok_or("sidebar reading position absent")?;
        let matches=|actual:&(String,f32,usize),expected:&(String,f32,usize)|
            actual.0==expected.0 && (actual.1-expected.1).abs()<0.5 && actual.2==expected.2+shift;
        require(matches(&center,&self.center) && matches(&sidebar,&self.sidebar),
            &format!("reading anchor mismatch: center={center:?} sidebar={sidebar:?} expected center={:?} sidebar={:?} shift={shift}",self.center,self.sidebar))
    }

    fn verify_untouched(&self,root:&Path)->Result<(),String>{
        let repo=git2::Repository::open(root.join("scroll-anchor")).map_err(|e|e.to_string())?;
        require(repo.head().ok().and_then(|head|head.target())==Some(self.head),"scroll fixture HEAD changed")?;
        require(std::fs::read(repo.path().join("index")).map_err(|e|e.to_string())?==self.index,"scroll fixture index changed")?;
        require(std::fs::read(root.join("scroll-anchor/scroll.txt")).map_err(|e|e.to_string())?==b"scroll dirty sentinel\n","scroll fixture dirty worktree changed")
    }
}

// Exercise the production Workbench, not just the standalone NativeEditor.
// This mode uses the existing isolated debug fixture and never contacts Host.
const EDITOR_SMOKE_NEEDLE: &str = "alera_native_smoke_needle";
const EDITOR_SMOKE_LINE: usize = 701;

const FOLD_SMOKE_SOURCE: &str = "fn paint_probe() {\n    let message = \"alera_fold_needle\";\n    // visible syntax comment\n    println!(\"{}\", message);\n}\n";
const FOLD_SMOKE_TOKEN: &str = "alera_fold_needle";

#[cfg(feature = "terminal-visual-smoke")]
fn verify_kit_syntax_pixels(window: &Window, state: &gpui_kit::component::input::EditorState) -> Result<(), String> {
    let image = window.render_to_image().map_err(|error| format!("syntax DirectX readback: {error:#}"))?;
    let palette = alera_gpui_desktop::editor_syntax_theme::palette_for_name("GitHub Dark");
    let scale = window.scale_factor();
    for (token, category) in [("fn", "keyword"), ("\"alera_fold_needle\"", "string"), ("// visible syntax comment", "comment")] {
        let start = FOLD_SMOKE_SOURCE.find(token).unwrap();
        let bounds = state.range_to_bounds(&(start..start + token.len())).ok_or_else(|| format!("no visible bounds for {token}"))?;
        let expected = palette.color(category).ok_or_else(|| format!("no Classic color for {category}"))?;
        let rgb = [((expected >> 16) & 255) as i32, ((expected >> 8) & 255) as i32, (expected & 255) as i32];
        let x0 = (f32::from(bounds.left()) * scale).floor().max(0.) as u32;
        let y0 = (f32::from(bounds.top()) * scale).floor().max(0.) as u32;
        let x1 = (f32::from(bounds.right()) * scale).ceil().max(0.) as u32;
        let y1 = (f32::from(bounds.bottom()) * scale).ceil().max(0.) as u32;
        let mut hits = 0;
        for y in y0..y1.min(image.height()) {
            for x in x0..x1.min(image.width()) {
                let pixel = image.get_pixel(x, y).0;
                if (0..3).all(|c| (pixel[c] as i32 - rgb[c]).abs() <= 28) { hits += 1; }
            }
        }
        require(hits >= 3, &format!("no expected {category} pixels for {token}: hits={hits} bounds={bounds:?} expected=#{expected:06x}"))?;
        println!("EDITOR_SYNTAX_PIXEL_PASS {category} expected=#{expected:06x} pixels={hits}");
    }
    Ok(())
}

fn editor_smoke_text() -> String {
    let mut text = "// preceding fixture row\r\n".repeat(EDITOR_SMOKE_LINE - 1);
    text.push_str(&format!("甲乙 {EDITOR_SMOKE_NEEDLE}\r\n"));
    text.push_str(&"// trailing fixture row\r\n".repeat(100));
    text
}

fn editor_smoke_pass(message: &str) {
    println!("EDITOR_WORKBENCH_PASS {message}");
}

/// Read back the actual D3D scene, never the user's desktop. Only the
/// explicitly enabled debug fixture may emit these synthetic screenshots.
#[cfg(feature = "terminal-visual-smoke")]
fn editor_visual_capture(window: &Window, stage: &str) -> Result<(), String> {
    let image = window.render_to_image().map_err(|error| format!("DirectX readback: {error:#}"))?;
    let (width, height) = image.dimensions();
    require(width >= 640 && height >= 400, "invalid editor framebuffer dimensions")?;
    let mut colors = std::collections::HashSet::new();
    for pixel in image.pixels() {
        if colors.len() < 256 { colors.insert(pixel.0); }
    }
    require(colors.len() >= 64, "editor framebuffer is blank or lacks rendered text")?;
    if let Some(dir) = std::env::var_os("ALERA_EDITOR_CAPTURE_DIR") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        image.save(dir.join(format!("{stage}.png"))).map_err(|error| error.to_string())?;
    }
    println!("EDITOR_VISUAL_PASS {stage} framebuffer={width}x{height} colors>={}", colors.len());
    Ok(())
}

fn advance_editor_workbench(
    step: usize, fixture: &Fixture, entity: &Entity<Workbench>,
    window: &mut Window, cx: &mut App,
) -> Result<bool, String> {
    use gpui::EntityInputHandler;
    let view = entity.read(cx);
    let file = view.model.root().join("editor-smoke.rs");
    let other = view.model.root().join("editor-other.txt");
    let raw = editor_smoke_text();
    let edited = raw.replacen(EDITOR_SMOKE_NEEDLE, &format!("X{EDITOR_SMOKE_NEEDLE}"), 1);
    let reloaded = format!("{edited}// external reload\r\n");
    let editor = view.focused_editor();
    match step {
        0 => {
            require(view.runtime_bridge.is_none() && view.session_store.is_none()
                && view.native_settings_store.is_none(), "editor fixture not isolated")?;
            crate::editor_ui::verify_kit_grammar_styles()?;
            std::fs::write(&file, &raw).map_err(|e| e.to_string())?;
            std::fs::write(&other, "second\n").map_err(|e| e.to_string())?;
            std::fs::write(view.model.root().join("external.docx"), "unsupported fixture").map_err(|e| e.to_string())?;
            // Preserve the old system-open fallback test even on machines
            // that have an Office preview handler registered.
            #[cfg(windows)]
            std::fs::write(view.model.root().join("external.docx:Zone.Identifier"), "[ZoneTransfer]\nZoneId=3\n").map_err(|e| e.to_string())?;
            entity.update(cx, |view, cx| view.click_explorer_file(&file, false, window, cx));
        }
        1 => {
            let Some(editor) = editor else { return Ok(false); };
            let editor = editor.read(cx);
            require(editor.document().path() == Some(file.as_path()), "Explorer opened wrong file")?;
            if editor.smoke_kit_state().is_none() || !editor.focus_handle(cx).is_focused(window) { return Ok(false); }
            require(!view.explorer_preview_active && editor.tab_count() == 1, "Explorer created preview or duplicate")?;
            editor_smoke_pass("Explorer single click opens editable Kit");
            key("ctrl-shift-f", window, cx);
        }
        2 => {
            require(view.right_sidebar_view == RightSidebarView::Search, "shared Find in Files shortcut did not open Search")?;
            let input = view.content_query.clone().ok_or("search input absent")?;
            require(input.update(cx, |input, cx| input.set_query(EDITOR_SMOKE_NEEDLE, cx)), "search query refused")?;
            window.focus(&input.read(cx).focus_handle(cx), cx);
            editor_smoke_pass("shared Ctrl+Shift+F opens Search panel");
        }
        3 => key("ctrl-enter", window, cx),
        4 => {
            if view.content_loading { return Ok(false); }
            require(view.content_searched_query == EDITOR_SMOKE_NEEDLE, "search shortcut did not run")?;
            require(view.content_error.is_none() && view.content_matches.len() == 1, "search result count or error")?;
            let hit = &view.content_matches[0];
            require(hit.hit.line == EDITOR_SMOKE_LINE && hit.hit.column == 4, "Unicode disk search position differs")?;
            let bounds = view.content_results_scroll.0.borrow().base_handle.bounds();
            if bounds.size.height < px(GROUPED_CONTENT_ROW_HEIGHT * 2.) || bounds.size.width < px(80.) { return Ok(false); }
            editor_smoke_pass("worker returns exact Unicode search result");
            // The first virtual row is the file group, the second its match.
            click(gpui::point(bounds.left() + bounds.size.width / 2.,
                bounds.top() + px(GROUPED_CONTENT_ROW_HEIGHT * 1.5)), window, cx);
        }
        5 => {
            let Some(editor) = editor else { return Ok(false); };
            let editor = editor.read(cx);
            let Some(state) = editor.smoke_kit_state() else { return Ok(false); };
            let raw_offset = raw.find(EDITOR_SMOKE_NEEDLE).unwrap();
            let widget_offset = raw[..raw_offset].replace("\r\n", "\n").len();
            if editor.document().selection() != (raw_offset..raw_offset)
                || state.read(cx).selected_range() != (widget_offset..widget_offset)
                || !state.read(cx).visible_row_range().is_some_and(|rows| rows.contains(&(EDITOR_SMOKE_LINE - 1)))
                || !editor.focus_handle(cx).is_focused(window) { return Ok(false); }
            require(editor.tab_count() == 1, "search opened duplicate writable buffer")?;
            editor_smoke_pass("painted grouped search hit reveals line 701 in existing CRLF Kit document");
            #[cfg(feature = "terminal-visual-smoke")]
            editor_visual_capture(window, "01-search-hit")?;
            key("shift-f12", window, cx);
        }
        6 => {
            if view.references_loading { return Ok(false); }
            require(view.references_symbol.as_deref() == Some(EDITOR_SMOKE_NEEDLE)
                && view.references_error.is_none() && view.references_matches.len() == 1,
                "shared Find References shortcut did not use Kit caret")?;
            editor_smoke_pass("shared Shift+F12 finds exact symbol from Kit caret");
            let editor = editor.ok_or("editor missing")?;
            let state = editor.read(cx).smoke_kit_state().ok_or("Kit missing")?;
            window.focus(&state.read(cx).focus_handle(cx), cx);
            state.update(cx, |state, cx| EntityInputHandler::replace_text_in_range(state, None, "X", window, cx));
        }
        7 => {
            let editor = editor.ok_or("editor missing")?;
            require(editor.read(cx).document().content() == edited
                && editor.read(cx).document().is_dirty()
                && std::fs::read_to_string(&file).map_err(|e| e.to_string())? == raw,
                "native edit did not remain in the exact unsaved buffer")?;
            editor_smoke_pass("native edit changes only unsaved document");
            #[cfg(feature = "terminal-visual-smoke")]
            editor_visual_capture(window, "02-dirty-editor")?;
            key("ctrl-s", window, cx);
        }
        8 => {
            let editor = editor.ok_or("editor missing")?;
            require(!editor.read(cx).document().is_dirty()
                && std::fs::read_to_string(&file).map_err(|e| e.to_string())? == edited,
                "shared Ctrl+S did not save CRLF bytes")?;
            editor_smoke_pass("shared Ctrl+S writes exact CRLF bytes");
            std::fs::write(&file, &reloaded).map_err(|e| e.to_string())?;
            key("f5", window, cx);
        }
        9 => {
            let editor = editor.ok_or("editor missing")?;
            let editor = editor.read(cx);
            require(editor.document().content() == reloaded, "shared F5 did not reload document")?;
            require(editor.smoke_kit_state().is_some_and(|state|
                state.read(cx).value().as_ref() == reloaded.replace("\r\n", "\n")),
                "reloaded Kit buffer differs from document")?;
            editor_smoke_pass("shared F5 reload synchronizes visible Kit");
            entity.update(cx, |view, cx| view.click_explorer_file(&other, false, window, cx));
        }
        10 => {
            let editor = editor.ok_or("editor missing")?;
            let editor = editor.read(cx);
            require(editor.document().path() == Some(other.as_path()) && editor.tab_count() == 2, "second file not opened")?;
            if !editor.focus_handle(cx).is_focused(window) || editor.smoke_kit_state().is_none() { return Ok(false); }
            editor_smoke_pass("second file becomes focused native tab");
            key("ctrl-tab", window, cx);
        }
        11 => {
            let editor = editor.ok_or("editor missing")?;
            let editor = editor.read(cx);
            require(editor.document().path() == Some(file.as_path()), "shared Ctrl+Tab selected wrong file")?;
            if !editor.focus_handle(cx).is_focused(window) || editor.smoke_kit_state().is_none() { return Ok(false); }
            editor_smoke_pass("shared Ctrl+Tab switches exact file and focus");
            key("ctrl-tab", window, cx);
        }
        12 => {
            let editor = editor.ok_or("editor missing")?;
            let editor = editor.read(cx);
            require(editor.document().path() == Some(other.as_path()), "second Ctrl+Tab selected wrong file")?;
            let Some(state) = editor.smoke_kit_state() else { return Ok(false); };
            if !editor.focus_handle(cx).is_focused(window) { return Ok(false); }
            state.update(cx, |state, cx| EntityInputHandler::replace_and_mark_text_in_range(state, None, "ㄋ", None, window, cx));
        }
        13 => {
            let editor = editor.ok_or("editor missing")?;
            require(!editor.read(cx).can_receive_tab(cx), "composition did not block handoff")?;
            let state = editor.read(cx).smoke_kit_state().ok_or("Kit missing during marked text")?;
            let (range, candidate, input_bounds, caret) = state.update(cx, |state, cx| {
                let range = EntityInputHandler::marked_text_range(state, window, cx);
                let input_bounds = state.input_bounds();
                let text_bounds = state.text_bounds();
                let caret = state.cursor_layout();
                // ElementInputHandler receives the painted text bounds, not
                // the unshifted scrollbar viewport, during platform paint.
                let candidate = range.clone().zip(text_bounds).and_then(|(range, bounds)|
                    EntityInputHandler::bounds_for_range(state, range, bounds, window, cx));
                (range, candidate, input_bounds, caret)
            });
            let candidate = candidate.ok_or("Kit returned no native IME candidate rectangle")?;
            require(range.is_some_and(|r| !r.is_empty()), "native IME marked range is empty")?;
            let (caret, line_height) = caret.ok_or("Kit returned no painted caret")?;
            let viewport = window.viewport_size();
            require(candidate.size.height > px(0.) && candidate.size.height <= line_height * 2.
                && candidate.left() >= input_bounds.left() && candidate.right() <= input_bounds.right()
                && candidate.top() >= input_bounds.top() && candidate.bottom() <= input_bounds.bottom()
                && candidate.right() <= viewport.width && candidate.bottom() <= viewport.height
                && (f32::from(candidate.bottom() - caret.bottom())).abs() <= f32::from(line_height) * 2.,
                &format!("IME candidate geometry outside painted caret: candidate={candidate:?} caret={caret:?} input={input_bounds:?}"))?;
            editor_smoke_pass("native IME candidate rectangle is anchored to visible caret");
            println!("EDITOR_IME_GEOMETRY candidate={candidate:?} caret={caret:?}");
            #[cfg(feature = "terminal-visual-smoke")]
            editor_visual_capture(window, "03-ime-preedit")?;
            key("ctrl-tab", window, cx);
        }
        14 => {
            let editor = editor.ok_or("editor missing")?;
            let editor = editor.read(cx);
            let active = editor.active_tab_instance().ok_or("active instance missing")?;
            require(editor.document().path() == Some(other.as_path())
                && view.mixed_panes.active_in(PaneSlot::Primary) == Some(&WorkbenchTabIdentity::Editor {
                    editor_epoch: view.editor_epoch, instance: active,
                }), "blocked IME changed mixed tab identity")?;
            editor_smoke_pass("IME blocks mixed-tab selection before owner changes");
            let state = editor.smoke_kit_state().ok_or("Kit missing")?;
            state.update(cx, |state, cx| EntityInputHandler::replace_text_in_range(state, None, "你", window, cx));
        }
        15 => {
            let editor = editor.ok_or("editor missing")?;
            require(editor.read(cx).document().content() == "second\n你", "IME commit lost after blocked tab switch")?;
            editor_smoke_pass("committed IME text survives blocked tab navigation");
            #[cfg(feature = "terminal-visual-smoke")]
            editor_visual_capture(window, "04-ime-committed")?;
            key("ctrl-tab", window, cx);
        }
        16 => {
            let editor = editor.ok_or("editor missing")?;
            require(editor.read(cx).document().path() == Some(file.as_path()), "tab still blocked after IME commit")?;
            editor_smoke_pass("mixed-tab navigation resumes after IME commit");
            let external = view.model.root().join("external.docx");
            entity.update(cx, |view, cx| view.click_explorer_file(&external, false, window, cx));
        }
        17 => {
            let editor = editor.ok_or("editor missing")?;
            require(editor.read(cx).tab_count() == 2 && editor.read(cx).document().path() == Some(file.as_path())
                && window.has_active_dialog(cx), "unsupported document opened inside editor or missing external-app dialog")?;
            require(std::fs::read_to_string(&other).map_err(|e| e.to_string())? == "second\n", "unsaved other buffer wrote to disk")?;
            fixture.verify_untouched()?;
            editor_smoke_pass("unsupported DOCX offers system app without launching or adding editor tab");
            #[cfg(feature = "terminal-visual-smoke")]
            {
                let scale = window.scale_factor();
                let viewport = window.viewport_size();
                let expected_width = 440. * scale;
                let painted = window.painted_quads().into_iter().find(|quad| {
                    let b = quad.bounds;
                    (b.size.width.0 - expected_width).abs() <= 3.
                        && b.size.height.0 >= 60. * scale
                        && b.origin.x.0 >= 0. && b.origin.y.0 >= 0.
                        && b.origin.x.0 + b.size.width.0 <= f32::from(viewport.width) * scale + 1.
                        && b.origin.y.0 + b.size.height.0 <= f32::from(viewport.height) * scale + 1.
                        && (b.origin.x.0 + b.size.width.0 / 2. - f32::from(viewport.width) * scale / 2.).abs() <= 4.
                });
                // Save the real pixels even when the geometry assertion fails,
                // so a missing or clipped dialog can be diagnosed.
                editor_visual_capture(window, "05-external-app-dialog")?;
                require(painted.is_some(), "external application alert surface not painted at expected bounds")?;
                println!("EDITOR_VISUAL_PASS external alert has visible centered 440px surface");
            }
            editor_smoke_pass("isolated Git HEAD, index and original fixture files unchanged");
            window.close_dialog(cx);
        }
        18 => {
            let fold_file = view.model.root().join("fold-smoke.rs");
            std::fs::write(&fold_file, FOLD_SMOKE_SOURCE).map_err(|error| error.to_string())?;
            entity.update(cx, |view, cx| view.click_explorer_file(&fold_file, false, window, cx));
            let editor = entity.read(cx).focused_editor().ok_or("fold editor missing")?;
            editor.update(cx, |editor, cx| editor.set_syntax_theme("GitHub Dark", cx));
        }
        19 => {
            let editor = editor.ok_or("fold editor missing")?;
            let editor = editor.read(cx);
            let Some(state) = editor.smoke_kit_state() else { return Ok(false); };
            let state = state.read(cx);
            if !state.display_map().is_fold_candidate(0) { return Ok(false); }
            require(state.language_name().as_ref() == "rust", "Rust document is not using Rust grammar")?;
            let Some(bounds) = state.range_to_bounds(&(0..2)) else { return Ok(false); };
            #[cfg(feature = "terminal-visual-smoke")]
            {
                editor_visual_capture(window, "06-syntax-highlight")?;
                verify_kit_syntax_pixels(window, state)?;
            }
            // The Kit gutter places its 14px chevron 6px before the text,
            // with the center 15px left of the first character.
            let position = gpui::point(bounds.left() - px(15.), bounds.top() + bounds.size.height / 2.);
            window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                position, modifiers: gpui::Modifiers::default(), pressed_button: None,
            }), cx);
        }
        20 => {
            // Hover-only chevrons install their pointer handler during paint.
            // Give the real native frame a chance to paint it before clicking.
            let editor = editor.ok_or("fold editor missing")?;
            let state = editor.read(cx).smoke_kit_state().ok_or("Kit missing")?;
            let bounds = state.read(cx).range_to_bounds(&(0..2)).ok_or("fold bounds missing")?;
            #[cfg(feature = "terminal-visual-smoke")]
            editor_visual_capture(window, "06b-fold-hover")?;
            click(gpui::point(bounds.left() - px(15.), bounds.top() + bounds.size.height / 2.), window, cx);
        }
        21 => {
            let editor = editor.ok_or("fold editor missing")?;
            let state = editor.read(cx).smoke_kit_state().ok_or("Kit missing")?;
            require(state.read(cx).display_map().is_folded_at(0), "clicking actual fold gutter did not collapse Rust function")?;
            require(editor.read(cx).document().content() == FOLD_SMOKE_SOURCE && !editor.read(cx).document().is_dirty(),
                "fold changed source document")?;
            editor_smoke_pass("real Kit gutter click folds Rust function without changing source");
            #[cfg(feature = "terminal-visual-smoke")]
            editor_visual_capture(window, "07-folded")?;
            let fold_file = view.model.root().join("fold-smoke.rs");
            let offset = FOLD_SMOKE_SOURCE.find(FOLD_SMOKE_TOKEN).unwrap();
            let line_start = FOLD_SMOKE_SOURCE[..offset].rfind('\n').unwrap() + 1;
            let column = FOLD_SMOKE_SOURCE[line_start..offset].chars().count() + 1;
            editor.update(cx, |editor, cx| editor.navigate_to_content_hit_in_window(&fold_file, 2, column, window, cx))
                .map_err(|error| error.to_string())?;
        }
        22 => {
            let editor = editor.ok_or("fold editor missing")?;
            let editor = editor.read(cx);
            let state = editor.smoke_kit_state().ok_or("Kit missing")?;
            let state = state.read(cx);
            let offset = FOLD_SMOKE_SOURCE.find(FOLD_SMOKE_TOKEN).unwrap();
            require(!state.display_map().is_folded_at(0) && state.selected_range() == (offset..offset)
                && editor.document().selection() == (offset..offset)
                && state.range_to_bounds(&(offset..offset + FOLD_SMOKE_TOKEN.len())).is_some(),
                "navigation into collapsed block did not reveal exact source position")?;
            editor_smoke_pass("search navigation unfolds covering block and preserves exact source caret");
            #[cfg(feature = "terminal-visual-smoke")]
            editor_visual_capture(window, "08-unfolded-search")?;
            fixture.verify_untouched()?;
        }
        _ => return Err("unexpected editor workbench smoke step".into()),
    }
    Ok(true)
}

fn click_replace_control(scope: &str, control: &str, window: &mut Window, cx: &mut App) -> Result<bool, String> {
    let Some(bounds) = native_git_compare_viewport::smoke_toolbar_bounds(scope, control) else { return Ok(false); };
    if bounds.size.width < px(10.) || bounds.size.height < px(10.)
        || bounds.left() < px(0.) || bounds.top() < px(0.)
        || bounds.right() > window.viewport_size().width || bounds.bottom() > window.viewport_size().height
    { return Ok(false); }
    click(gpui::point(bounds.left() + bounds.size.width / 2., bounds.top() + bounds.size.height / 2.), window, cx);
    Ok(true)
}

#[cfg(feature = "terminal-visual-smoke")]
fn verify_search_highlight_pixels(window: &Window, bounds: gpui::Bounds<gpui::Pixels>) -> Result<(), String> {
    let image = window.render_to_image().map_err(|error| format!("search DirectX readback: {error:#}"))?;
    let scale = window.scale_factor();
    let color = alera_gpui_desktop::visual_tokens::ACCENT;
    let expected = [((color >> 16) & 255) as i32, ((color >> 8) & 255) as i32, (color & 255) as i32];
    let x0 = (f32::from(bounds.left()) * scale).max(0.) as u32;
    let x1 = (f32::from(bounds.right()) * scale).max(0.) as u32;
    let y0 = (f32::from(bounds.top() + px(3. * GROUPED_CONTENT_ROW_HEIGHT)) * scale).max(0.) as u32;
    let y1 = (f32::from(bounds.top() + px(4. * GROUPED_CONTENT_ROW_HEIGHT)) * scale).max(0.) as u32;
    let mut longest = 0usize;
    for y in y0..y1.min(image.height()) {
        let mut run = 0;
        for x in x0..x1.min(image.width()) {
            let pixel = image.get_pixel(x, y).0;
            if (0..3).all(|c| (pixel[c] as i32 - expected[c]).abs() <= 8) {
                run += 1;
                longest = longest.max(run);
            } else { run = 0; }
        }
    }
    require(longest >= (20. * scale) as usize, &format!("search match highlight was not painted: longest accent run={longest}"))?;
    println!("SEARCH_WORKBENCH_PASS actual highlight pixels longest_run={longest}");
    editor_visual_capture(window, "search-highlight")?;
    Ok(())
}

// Separate real-workbench scenario for debounced search and virtual tree
// interaction. It writes only new files in the disposable Git fixture.
fn advance_search_workbench(
    step: usize, fixture: &Fixture, entity: &Entity<Workbench>,
    window: &mut Window, cx: &mut App,
) -> Result<bool, String> {
    const NEEDLE: &str = "alera_search_parity_fixture";
    let view = entity.read(cx);
    let root = view.model.root().to_path_buf();
    let sub = root.join("search-parity");
    let target = sub.join("deep/a.rs");
    let query_ready = !view.content_loading && view.content_searched_query == NEEDLE;
    let paths = || view.content_matches.iter().map(|hit|
        hit.hit.path.to_string_lossy().replace('\\', "/")).collect::<std::collections::BTreeSet<_>>();
    let expected = |names: &[&str]| names.iter().map(|name|
        format!("search-parity/{name}")).collect::<std::collections::BTreeSet<_>>();
    let click_row = |row: usize, window: &mut Window, cx: &mut App| -> bool {
        let bounds = entity.read(cx).content_results_scroll.0.borrow().base_handle.bounds();
        let y = px(GROUPED_CONTENT_ROW_HEIGHT * (row as f32 + 0.5));
        if bounds.size.height <= y || bounds.size.width < px(80.) { return false; }
        click(gpui::point(bounds.left() + bounds.size.width / 2., bounds.top() + y), window, cx);
        true
    };
    match step {
        0 => {
            require(view.runtime_bridge.is_none() && view.session_store.is_none()
                && view.native_settings_store.is_none(), "search fixture not isolated")?;
            std::fs::create_dir_all(sub.join("deep")).map_err(|e| e.to_string())?;
            std::fs::write(sub.join(".gitignore"), "ignored.rs\n").map_err(|e| e.to_string())?;
            for file in ["deep/a.rs", "deep/omit.rs", "ignored.rs", "plain.txt"] {
                std::fs::write(sub.join(file), format!("prefix {NEEDLE}\n")).map_err(|e| e.to_string())?;
            }
            entity.update(cx, |view, cx| view.open_content_search_panel(window, cx));
            let input = entity.read(cx).content_query.clone().ok_or("search input absent")?;
            // No explicit search invocation and no Enter key.
            require(input.update(cx, |input, cx| input.set_query(NEEDLE, cx)), "query refused")?;
        }
        1 => {
            if !query_ready { return Ok(false); }
            require(view.content_error.is_none() && paths() == expected(&["deep/a.rs", "deep/omit.rs", "plain.txt"]),
                "debounced default search must obey .gitignore")?;
            println!("SEARCH_WORKBENCH_PASS automatic query and gitignore");
            let include = view.content_include_input.clone();
            let exclude = view.content_exclude_input.clone();
            entity.update(cx, |view, cx| { view.content_details_visible = true; cx.notify(); });
            include.update(cx, |input, cx| input.set_query("*.rs", cx));
            exclude.update(cx, |input, cx| input.set_query("**/omit.rs", cx));
        }
        2 => {
            if !query_ready || view.content_input_snapshot.1 != "*.rs"
                || view.content_input_snapshot.2 != "**/omit.rs" { return Ok(false); }
            require(view.content_error.is_none() && paths() == expected(&["deep/a.rs"]),
                "live include/exclude filters yielded wrong paths")?;
            println!("SEARCH_WORKBENCH_PASS debounced include/exclude");
            entity.update(cx, |view, cx| { view.content_view_as_tree = true; cx.notify(); });
        }
        3 => {
            let rows = content_display_rows(&view.content_matches, &view.content_collapsed_files,
                &view.content_collapsed_dirs, view.content_view_as_tree, false);
            require(rows.len() == 4, "expected two directories, file and match")?;
            #[cfg(feature = "terminal-visual-smoke")]
            {
                let bounds = view.content_results_scroll.0.borrow().base_handle.bounds();
                if bounds.size.height < px(4. * GROUPED_CONTENT_ROW_HEIGHT) { return Ok(false); }
                verify_search_highlight_pixels(window, bounds)?;
            }
            if !click_row(0, window, cx) { return Ok(false); }
        }
        4 => {
            let key = (root.clone(), PathBuf::from("search-parity"));
            require(view.content_collapsed_dirs.contains(&key), "painted directory did not collapse")?;
            let rows = content_display_rows(&view.content_matches, &view.content_collapsed_files,
                &view.content_collapsed_dirs, true, false);
            require(rows.len() == 1, "collapsed directory still shows descendants")?;
            if !click_row(0, window, cx) { return Ok(false); }
        }
        5 => {
            require(view.content_collapsed_dirs.is_empty(), "painted directory did not expand")?;
            println!("SEARCH_WORKBENCH_PASS painted directory collapse/expand");
            if !click_row(3, window, cx) { return Ok(false); }
        }
        6 => {
            let Some(editor) = view.focused_editor() else { return Ok(false); };
            let editor = editor.read(cx);
            if editor.document().path() != Some(target.as_path()) { return Ok(false); }
            require(editor.document().selection() == (7..7), "wrong match caret")?;
            println!("SEARCH_WORKBENCH_PASS painted nested match opens exact file");
            entity.update(cx, |view, cx| {
                view.content_include_ignored = true;
                view.refresh_content_search_options(cx);
            });
        }
        7 => {
            if !query_ready { return Ok(false); }
            require(view.content_error.is_none() && paths() == expected(&["deep/a.rs", "ignored.rs"]),
                "ignored file toggle yielded wrong paths")?;
            println!("SEARCH_WORKBENCH_PASS include ignored retains path filters");
            let input = view.content_query.clone().ok_or("query missing")?;
            input.update(cx, |input, cx| input.set_query("no_such_search_parity_word", cx));
            input.update(cx, |input, cx| input.set_query(NEEDLE, cx));
        }
        8 => {
            if !query_ready { return Ok(false); }
            require(view.content_error.is_none() && paths() == expected(&["deep/a.rs", "ignored.rs"]),
                "stale search overwrote current results")?;
            println!("SEARCH_WORKBENCH_PASS latest query wins");
            fixture.verify_untouched()?;
        }
        9 => {
            let target = sub.join("replace-check.rs");
            let excluded = sub.join("replace-skip.rs");
            let original = "alera_12 ALERA_34 alera_5x\r\n";
            std::fs::write(&target, original).map_err(|e| e.to_string())?;
            std::fs::write(&excluded, original).map_err(|e| e.to_string())?;
            let query = view.content_query.clone().ok_or("query absent")?;
            let include = view.content_include_input.clone();
            let exclude = view.content_exclude_input.clone();
            query.update(cx, |input, cx| input.set_query(r"(?P<kind>alera)_(\d+)", cx));
            include.update(cx, |input, cx| input.set_query("**/replace-*.rs", cx));
            exclude.update(cx, |input, cx| input.set_query("**/replace-skip.rs", cx));
            entity.update(cx, |view, cx| {
                view.content_search_options = ContentSearchOptions::classic();
                view.open_workspace_replace(window, cx);
            });
            let input = entity.read(cx).smoke_replace_input().ok_or("replace panel not opened")?;
            input.update(cx, |input, cx| input.set_query("replaced$2", cx));
        }
        10 => {
            for control in ["word", "regex", "preserve"] {
                if !click_replace_control("workspace-replace-modes", control, window, cx)? { return Ok(false); }
            }
        }
        11 => {
            require(view.content_search_options.whole_word && view.content_search_options.regex
                && !view.content_search_options.case_sensitive, "actual match-mode buttons did not toggle")?;
            if !click_replace_control("workspace-replace-actions", "preview", window, cx)? { return Ok(false); }
        }
        12 => {
            let Some(plan) = view.smoke_replace_preview() else { return Ok(false); };
            require(plan.match_options().preserve_case && plan.total_matches == 2
                && plan.files.len() == 1 && plan.files[0].relative == Path::new("search-parity/replace-check.rs"),
                "regex/word/case/path preview mismatch")?;
            require(plan.files[0].matches[1].after.contains("REPLACED34"), "uppercase replacement preview incorrect")?;
            require(std::fs::read_to_string(sub.join("replace-check.rs")).map_err(|e|e.to_string())?
                == "alera_12 ALERA_34 alera_5x\r\n", "preview wrote source")?;
            println!("SEARCH_WORKBENCH_PASS actual advanced replace mode buttons and scoped regex preview");
            if !click_replace_control("workspace-replace-modes", "preserve", window, cx)? { return Ok(false); }
        }
        13 => {
            require(view.smoke_replace_preview().is_none(), "mode change retained stale preview")?;
            if !click_replace_control("workspace-replace-actions", "all", window, cx)? { return Ok(false); }
            require(!window.has_active_dialog(cx), "stale preview opened write confirmation")?;
            println!("SEARCH_WORKBENCH_PASS changed matching mode retires stale preview");
            if !click_replace_control("workspace-replace-modes", "preserve", window, cx)? { return Ok(false); }
        }
        14 => {
            if !click_replace_control("workspace-replace-actions", "preview", window, cx)? { return Ok(false); }
        }
        15 => {
            let Some(plan) = view.smoke_replace_preview() else { return Ok(false); };
            require(plan.match_options().preserve_case, "preserve-case preview not restored")?;
            if !click_replace_control("workspace-replace-actions", "all", window, cx)? { return Ok(false); }
        }
        16 => {
            if !window.has_active_dialog(cx) { return Ok(false); }
            key("escape", window, cx);
        }
        17 => {
            require(!window.has_active_dialog(cx), "cancel did not dismiss replace confirmation")?;
            require(std::fs::read_to_string(sub.join("replace-check.rs")).map_err(|e| e.to_string())?
                == "alera_12 ALERA_34 alera_5x\r\n", "cancel changed source")?;
            println!("SEARCH_WORKBENCH_PASS real confirmation cancel preserves source");
            if !click_replace_control("workspace-replace-actions", "all", window, cx)? { return Ok(false); }
        }
        18 => {
            if !window.has_active_dialog(cx) { return Ok(false); }
            key("enter", window, cx);
        }
        19 => {
            let actual = std::fs::read_to_string(sub.join("replace-check.rs")).map_err(|e| e.to_string())?;
            if actual == "alera_12 ALERA_34 alera_5x\r\n" || view.workspace_replace_applying() { return Ok(false); }
            require(actual == "replaced12 REPLACED34 alera_5x\r\n", "confirmed advanced replacement wrote wrong source")?;
            require(std::fs::read_to_string(sub.join("replace-skip.rs")).map_err(|e|e.to_string())?
                == "alera_12 ALERA_34 alera_5x\r\n", "excluded file was written")?;
            require(!window.has_active_dialog(cx), "confirmed replace dialog did not close")?;
            fixture.verify_untouched()?;
            println!("SEARCH_WORKBENCH_PASS confirmed scoped regex replacement and exact excluded-file protection");
        }
        _ => return Err("unexpected search workbench step".into()),
    }
    Ok(true)
}

// Local synthetic Terminal sessions: no CLI or Host, no Agent process.
// Exercise real painted paging controls and tab ownership in Workbench.
fn advance_transcript_workbench(
    step: usize, fixture: &Fixture, entity: &Entity<Workbench>,
    window: &mut Window, cx: &mut App,
) -> Result<bool, String> {
    const FIRST: &str = "transcript-smoke-first";
    const SECOND: &str = "transcript-smoke-second";
    let view = entity.read(cx);
    let page = |handle: &str| view.terminals.tabs.iter()
        .find(|tab| tab.handle == handle).map(|tab| tab.transcript_page());
    match step {
        0 => {
            require(view.runtime_bridge.is_none() && view.session_store.is_none()
                && view.native_settings_store.is_none(), "transcript fixture not isolated")?;
            let session = |handle: &str| TerminalSession {
                handle: handle.into(), workspace_id: "transcript-fixture".into(),
                tab_id: format!("tab-{handle}"), running: true,
                agent_type: Some("codex".into()), agent_state: None, interrupted: false,
                agent_state_started_at: None, agent_updated_at: None,
                agent_context: None, builtin_mcp_status: None,
            };
            let old = format!("OLD_AGENT_ANCHOR\r\n{}", "甲🙂 ordinary transcript row\r\n".repeat(2500));
            let second = format!("SECOND_AGENT_OLD\r\n{}SECOND_AGENT_LATEST\r\n", "乙🙂 SECOND transcript row\r\n".repeat(2500));
            entity.update(cx, |view, cx| {
                view.terminals.update_sessions(vec![session(FIRST), session(SECOND)]);
                view.select_terminal(FIRST.into(), cx);
                assert!(view.terminals.apply_stream_snapshot(FIRST, "transcript-fixture",
                    &format!("tab-{FIRST}"), old.len() as u64, 24, 80, old.as_bytes()));
                view.select_terminal(SECOND.into(), cx);
                assert!(view.terminals.apply_stream_snapshot(SECOND, "transcript-fixture",
                    &format!("tab-{SECOND}"), second.len() as u64, 24, 80, second.as_bytes()));
                view.select_terminal(FIRST.into(), cx);
                view.terminals.view_mode = TerminalViewMode::Transcript;
                view.sync_mixed_tabs(cx);
                cx.notify();
            });
        }
        1 => {
            let p = page(FIRST).ok_or("first transcript absent")?;
            require(p.following_latest && p.retained_bytes > 48 * 1024
                && p.text.len() <= 16 * 1024, "initial transcript not bounded or retained")?;
            if !click_replace_control("primary-transcript", "older", window, cx)? { return Ok(false); }
        }
        2 => {
            let before = page(FIRST).ok_or("first transcript absent")?;
            require(!before.following_latest && before.end < before.retained_bytes,
                "painted Previous page control did not pin earlier text")?;
            entity.update(cx, |view, cx| {
                assert!(view.terminals.apply_stream_output(FIRST, "transcript-fixture",
                    &format!("tab-{FIRST}"), "NEW_OUTPUT_晚來訊息".as_bytes()));
                cx.notify();
            });
            let after = entity.read(cx).terminals.tabs.iter().find(|t| t.handle == FIRST)
                .ok_or("first transcript absent after output")?.transcript_page();
            require(before.text == after.text && before.start == after.start && before.end == after.end,
                "new output moved the pinned page")?;
            println!("TRANSCRIPT_WORKBENCH_PASS actual Previous page and pinned live append");
        }
        3 => {
            let p = page(FIRST).ok_or("first transcript absent")?;
            if p.start > 0 {
                let _ = click_replace_control("primary-transcript", "older", window, cx)?;
                return Ok(false);
            }
            require(p.text.starts_with("OLD_AGENT_ANCHOR"), "could not reach original earlier text")?;
            println!("TRANSCRIPT_WORKBENCH_PASS actual navigation reaches older than 48 KiB");
            let identity = WorkbenchTabIdentity::Host(view.terminals.context_target_at(
                view.terminals.tabs.iter().position(|t| t.handle == SECOND).ok_or("second absent")?
            ).ok_or("second target absent")?);
            entity.update(cx, |view, cx| view.focus_mixed_tab(&identity, window, cx));
        }
        4 => {
            require(view.terminals.active().is_some_and(|t| t.handle == SECOND)
                && page(SECOND).is_some_and(|p| p.following_latest && p.text.contains("SECOND_AGENT_LATEST")),
                "second tab did not retain independent latest state")?;
            let identity = WorkbenchTabIdentity::Host(view.terminals.context_target_at(
                view.terminals.tabs.iter().position(|t| t.handle == FIRST).ok_or("first absent")?
            ).ok_or("first target absent")?);
            entity.update(cx, |view, cx| view.focus_mixed_tab(&identity, window, cx));
        }
        5 => {
            require(view.terminals.active().is_some_and(|t| t.handle == FIRST)
                && page(FIRST).is_some_and(|p| !p.following_latest && p.start == 0 && p.text.starts_with("OLD_AGENT_ANCHOR")),
                "switching tabs lost pinned history")?;
            println!("TRANSCRIPT_WORKBENCH_PASS exact Tab restores pinned page");
            if !click_replace_control("primary-transcript", "newer", window, cx)? { return Ok(false); }
        }
        6 => {
            require(page(FIRST).is_some_and(|p| !p.following_latest && p.start > 0),
                "painted Next page control did not advance")?;
            if !click_replace_control("primary-transcript", "latest", window, cx)? { return Ok(false); }
        }
        7 => {
            require(page(FIRST).is_some_and(|p| p.following_latest && p.text.ends_with("NEW_OUTPUT_晚來訊息")),
                "painted Latest output control did not restore tail")?;
            require(view.terminal_key_queue.is_empty() && view.runtime_bridge.is_none(),
                "local pagination queued unexpected terminal input")?;
            fixture.verify_untouched()?;
            println!("TRANSCRIPT_WORKBENCH_PASS actual Next and Latest controls; no PTY writes");
            entity.update(cx, |view, cx| view.toggle_terminal_split(cx));
        }
        8 => {
            require(view.terminal_panes.secondary_index(&view.terminals)
                .is_some_and(|i| view.terminals.tabs[i].handle == SECOND),
                "legacy split did not bind exact second session")?;
            if !click_replace_control("inner-split-transcript", "older", window, cx)? { return Ok(false); }
        }
        9 => {
            require(page(FIRST).is_some_and(|p| p.following_latest)
                && page(SECOND).is_some_and(|p| !p.following_latest && p.text.contains("SECOND transcript row")),
                "legacy secondary page changed wrong Agent")?;
            if !click_replace_control("primary-transcript", "older", window, cx)? { return Ok(false); }
        }
        10 => {
            require(page(FIRST).is_some_and(|p| !p.following_latest && p.text.contains("ordinary transcript row"))
                && page(SECOND).is_some_and(|p| !p.following_latest && p.text.contains("SECOND transcript row")),
                "legacy pane page ownership not independent")?;
            println!("TRANSCRIPT_WORKBENCH_PASS legacy split independent primary and secondary paging");
            entity.update(cx, |view, cx| view.switch_terminal_split_focus(cx));
        }
        11 => {
            require(view.terminals.active().is_some_and(|t| t.handle == SECOND)
                && view.terminal_panes.secondary_index(&view.terminals)
                    .is_some_and(|i| view.terminals.tabs[i].handle == FIRST)
                && page(FIRST).is_some_and(|p| !p.following_latest)
                && page(SECOND).is_some_and(|p| !p.following_latest),
                "legacy split focus swap lost pinned history")?;
            if !click_replace_control("inner-split-transcript", "latest", window, cx)? { return Ok(false); }
        }
        12 => {
            require(page(FIRST).is_some_and(|p| p.following_latest && p.text.ends_with("NEW_OUTPUT_晚來訊息"))
                && page(SECOND).is_some_and(|p| !p.following_latest),
                "legacy swapped secondary latest action changed wrong Agent")?;
            println!("TRANSCRIPT_WORKBENCH_PASS legacy split focus swap retains exact history owner");
            let first = WorkbenchTabIdentity::Host(view.terminals.context_target_at(
                view.terminals.tabs.iter().position(|t| t.handle == FIRST).ok_or("first absent")?
            ).ok_or("first target absent")?);
            let second = WorkbenchTabIdentity::Host(view.terminals.context_target_at(
                view.terminals.tabs.iter().position(|t| t.handle == SECOND).ok_or("second absent")?
            ).ok_or("second target absent")?);
            entity.update(cx, |view, cx| {
                view.toggle_terminal_split(cx);
                view.focus_mixed_tab(&first, window, cx);
                if !view.mixed_panes.move_to(&second, PaneSlot::Secondary) {
                    return Err("could not place exact second Agent in mixed split".to_string());
                }
                view.focus_mixed_tab(&first, window, cx);
                cx.notify();
                Ok(())
            })?;
        }
        13 => {
            require(view.mixed_panes.has_secondary()
                && view.terminal_index_in_pane(PaneSlot::Primary).is_some_and(|i| view.terminals.tabs[i].handle == FIRST)
                && view.terminal_index_in_pane(PaneSlot::Secondary).is_some_and(|i| view.terminals.tabs[i].handle == SECOND),
                "mixed split did not bind both exact Agent identities")?;
            if !click_replace_control("mixed-secondary-transcript", "latest", window, cx)? { return Ok(false); }
        }
        14 => {
            require(page(FIRST).is_some_and(|p| p.following_latest)
                && page(SECOND).is_some_and(|p| p.following_latest && p.text.contains("SECOND_AGENT_LATEST")),
                "mixed secondary latest restored wrong tab")?;
            if !click_replace_control("mixed-secondary-transcript", "older", window, cx)? { return Ok(false); }
        }
        15 => {
            require(page(FIRST).is_some_and(|p| p.following_latest)
                && page(SECOND).is_some_and(|p| !p.following_latest && p.text.contains("SECOND transcript row")),
                "mixed secondary previous page changed wrong Agent")?;
            println!("TRANSCRIPT_WORKBENCH_PASS mixed split exact secondary Latest and Previous controls");
            let second = WorkbenchTabIdentity::Host(view.terminals.context_target_at(
                view.terminals.tabs.iter().position(|t| t.handle == SECOND).ok_or("second absent")?
            ).ok_or("second target absent")?);
            entity.update(cx, |view, cx| {
                view.mixed_panes.close_secondary();
                view.focus_mixed_tab(&second, window, cx);
                cx.notify();
            });
        }
        16 => {
            require(!view.mixed_panes.has_secondary()
                && view.terminals.active().is_some_and(|t| t.handle == SECOND)
                && page(SECOND).is_some_and(|p| !p.following_latest && p.text.contains("SECOND transcript row")),
                "closing mixed split lost earlier history")?;
            require(view.terminal_key_queue.is_empty() && view.runtime_bridge.is_none(),
                "split paging queued unexpected terminal input")?;
            fixture.verify_untouched()?;
            println!("TRANSCRIPT_WORKBENCH_PASS closing mixed split retains pinned history; no PTY writes");
        }
        _ => return Err("unexpected transcript step".into()),
    }
    Ok(true)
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
                "enabled":true,"transcriptionEngine":"localWhisper","language":"zh-TW","rewriteMode":"cleanUp","timeoutSeconds":60,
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
            show_dictation_preference(entity,"Test AI Dictation",cx);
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
                agent_state_started_at:None,agent_updated_at:None,agent_context:None,builtin_mcp_status:None,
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
            if !click_settings_action("dictation-engine-on-device",entity,window,cx){return Ok(false);}
        }
        2=>{
            if !ready()? {return Ok(false);}
            check("aiDictation.transcriptionEngine",json!("systemOnDevice"))?;
            println!("DICTATION_GUI_PASS actual engine selection and Host readback");
            show_dictation_preference(entity,"Automatic Processing",cx);
        }
        3=>{
            if !ready()? {return Ok(false);}
            if !click_settings_action("dictation-processing-cleanup",entity,window,cx){return Ok(false);}
        }
        4=>{
            if !ready()? {return Ok(false);}
            check("aiDictation.rewriteMode",json!("cleanUp"))?;
            show_dictation_preference(entity,"Enable AI Dictation",cx);
        }
        5=>{
            if !ready()? {return Ok(false);}
            check("aiDictation.enabled",json!(false))?;
            if !click_settings_action("dictation-toggle",entity,window,cx){return Ok(false);}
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
            require(dictation["enabled"]==true && dictation["transcriptionEngine"]=="systemOnDevice"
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
    sidebar_graph:Option<Arc<PreparedGitGraph>>,
    sidebar_indices:Option<Arc<Vec<usize>>>,
    sidebar_projection:Option<Arc<GraphViewportProjection>>,
    sidebar_filter_verified:bool,
    auto_page_request:Option<u64>,
    overflow_probe_stage:usize,
    continuous_pages:Vec<usize>,
    continuous_page_probe:Option<(u64,(String,f32,usize),(String,f32,usize))>,
    auto_page_sidebar_anchor:Option<(String,f32,usize)>,
    sidebar_refs:Option<Arc<GitRefProjection>>,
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
            sidebar_graph:None,
            sidebar_indices:None,
            sidebar_projection:None,
            sidebar_filter_verified:false,
            auto_page_request:None,
            overflow_probe_stage:0,
            continuous_pages:vec![],
            continuous_page_probe:None,
            auto_page_sidebar_anchor:None,
            sidebar_refs:None,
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
        if std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref() == Ok("terminal-engine-settings") {
            match advance_terminal_engine_settings(self.step, fixture, entity, window, cx) {
                Ok(true) => { self.step += 1; self.waited = 0; }
                Ok(false) => { self.waited += 1; if self.waited > 150 { return Err(format!("terminal engine settings step {} timed out", self.step)); } }
                Err(error) => return Err(format!("terminal engine settings step {}: {error}", self.step)),
            }
            return Ok(self.step >= 7);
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
                return Err(format!("step {} timed out: selected={:?} page={:?} history={:?} history_loaded={} history_loading={} graph_cache={} graph_open={} tab_open={} pane={:?} viewport={:?} graph_bounds={:?} preview_loading={} branch_loading={} diff={:?}",
                    self.step, view.git_graph_compare_selected, page(view), view.git_history_error,
                    view.git_history.is_some(), view.git_history_loading, view.git_graph_render_cache.is_some(),
                    view.git_graph_center_open, view.git_history_tab_open, view.mixed_panes.active_in(PaneSlot::Primary),
                    window.viewport_size(), view.git_center_graph_scroll.0.borrow().base_handle.bounds(),
                    view.git_diff_loading, view.git_branch_compare_loading,
                    view.git_diff.as_deref().map(|s| s.chars().take(160).collect::<String>())));
            }
        }
        Ok(self.step >= if self.parity_suite{if std::env::var_os("ALERA_GPUI_GRAPH_SMOKE_CAPTURE_WAIT").is_some(){193}else{192}}else{118})
    }

    fn advance(
        &mut self,
        fixture: &Fixture,
        entity: &Entity<Workbench>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<bool, String> {
        if self.parity_suite && self.step>=19{return self.advance_parity(fixture,entity,window,cx);}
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
                entity.update(cx, |view, cx| view.open_center_git_graph(cx));
            }
            20 => {
                if view.git_history_loading {
                    return Ok(false);
                }
                let Some(head) = current_range_head(view) else {
                    return Ok(false);
                };
                entity.update(cx, |view, cx| {
                    assert!(view.open_branch_range_tab(
                        "refs/heads/fixture-base".into(),
                        head,
                        None,
                        cx
                    ));
                    self.range_first = view.active_branch_range_tab.unwrap();
                });
            }
            21 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(_) = range_viewport(view, state.owner, false, false) else {
                    return Ok(false);
                };
                require(
                    state.selected == 0
                        && state.snapshot.source_oid == fixture.base
                        && state.snapshot.target_oid == fixture.target
                        && state.snapshot.files.len() == 2,
                    "range snapshot incorrect",
                )?;
                require(
                    !state.full
                        && !state.split
                        && state.patch.full_deferred()
                        && state.text.contains("NEEDLE")
                        && !state.text.contains("dirty worktree"),
                    "initial range projection incorrect",
                )?;
                entity.update(cx, |view, cx| {
                    view.set_branch_range_mode(
                        self.range_first,
                        state.ticket,
                        &state.patch,
                        None,
                        Some(true),
                        cx,
                    )
                });
            }
            22 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if range_viewport(view, state.owner, false, true).is_none() {
                    return Ok(false);
                }
                entity.update(cx, |view, cx| {
                    view.set_branch_range_mode(
                        self.range_first,
                        state.ticket,
                        &state.patch,
                        Some(true),
                        None,
                        cx,
                    )
                });
            }
            23 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if state.patch.full_page.map(|p| p.page) != Some(0) {
                    return Ok(false);
                }
                let Some(vp) = range_viewport(view, state.owner, true, true) else {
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
            24 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(find) = range_find(view, state.owner) else {
                    return Ok(false);
                };
                if !find.is_visible() || !find.input.focus_handle(cx).is_focused(window) {
                    return Ok(false);
                }
                for letter in ["n", "e", "e", "d", "l", "e"] {
                    key(letter, window, cx);
                }
            }
            25 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if state.patch.full_page.map(|p| p.page) != Some(1) {
                    return Ok(false);
                }
                let (Some(vp), Some(find)) = (
                    range_viewport(view, state.owner, true, true),
                    range_find(view, state.owner),
                ) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("1/3".into(), true) {
                    return Ok(false);
                }
                require(
                    vp.search_ranges(7, CompareFindLane::Left) == vec![(7..13, true)]
                        && vp.search_ranges(7, CompareFindLane::Right) == vec![(7..13, true)],
                    "range context highlight incorrect",
                )?;
                entity.update(cx, |view, cx| {
                    view.set_branch_range_mode(
                        self.range_first,
                        state.ticket,
                        &state.patch,
                        None,
                        Some(false),
                        cx,
                    )
                });
            }
            26 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let (Some(vp), Some(find)) = (
                    range_viewport(view, state.owner, true, false),
                    range_find(view, state.owner),
                ) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("1/3".into(), true) {
                    return Ok(false);
                }
                require(
                    find.input.focus_handle(cx).is_focused(window),
                    "range mode switch lost search focus",
                )?;
                key("enter", window, cx);
            }
            27 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if state.patch.full_page.map(|p| p.page) != Some(8) {
                    return Ok(false);
                }
                let (Some(vp), Some(find)) = (
                    range_viewport(view, state.owner, true, false),
                    range_find(view, state.owner),
                ) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("2/3".into(), true) {
                    return Ok(false);
                }
                println!(
                    "PASS pinned Branch Range all four layouts and native cross-page Ctrl+F/Enter"
                );
                self.range_cached_patch = Some(state.patch.clone());
                let head = current_range_head(view).ok_or("missing current branch")?;
                entity.update(cx, |view, cx| {
                    assert!(view.open_branch_range_tab(
                        "refs/heads/fixture-base".into(),
                        head,
                        None,
                        cx
                    ));
                    self.range_second = view.active_branch_range_tab.unwrap();
                });
            }
            28 => {
                let Some(first) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(second) = range_state(view, self.range_second) else {
                    return Ok(false);
                };
                let Some(vp) = range_viewport(view, second.owner, false, false) else {
                    return Ok(false);
                };
                let Some(find) = range_find(view, second.owner) else {
                    return Ok(false);
                };
                require(
                    first.owner != second.owner
                        && first.full
                        && !first.split
                        && !second.full
                        && !second.split
                        && !find.is_visible()
                        && vp.search_count() == (0, 0),
                    "range tabs shared mode or search state",
                )?;
                require(
                    Arc::ptr_eq(&first.patch, self.range_cached_patch.as_ref().unwrap()),
                    "first tab projection changed",
                )?;
                entity.update(cx, |view, cx| {
                    view.focus_mixed_tab(
                        &WorkbenchTabIdentity::GitBranchCompare(self.range_first),
                        window,
                        cx,
                    )
                });
            }
            29 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let (Some(vp), Some(find)) = (
                    range_viewport(view, state.owner, true, false),
                    range_find(view, state.owner),
                ) else {
                    return Ok(false);
                };
                if !find.is_visible()
                    || find.search_summary(&vp, UiLocale::English) != ("2/3".into(), true)
                {
                    return Ok(false);
                }
                let bounds = state.files_scroll.0.borrow().base_handle.bounds();
                let y = native_compared_file_ui::COMPARED_FILE_ROW_HEIGHT * 1.5;
                if bounds.size.height < px(y) || bounds.size.width < px(80.) {
                    return Ok(false);
                }
                click(
                    gpui::point(bounds.left() + px(50.), bounds.top() + px(y)),
                    window,
                    cx,
                );
            }
            30 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if state.selected != 1 {
                    return Ok(false);
                }
                let (Some(vp), Some(find)) = (
                    range_viewport(view, state.owner, true, false),
                    range_find(view, state.owner),
                ) else {
                    return Ok(false);
                };
                require(
                    state.full
                        && !state.split
                        && state.text.contains("small unique")
                        && !state.text.contains("NEEDLE")
                        && !find.is_visible()
                        && vp.search_count() == (0, 0),
                    "range file selection leaked old search or mode",
                )?;
                let bounds = state.files_scroll.0.borrow().base_handle.bounds();
                click(
                    gpui::point(
                        bounds.left() + px(50.),
                        bounds.top() + px(native_compared_file_ui::COMPARED_FILE_ROW_HEIGHT * 0.5),
                    ),
                    window,
                    cx,
                );
            }
            31 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if state.selected != 0 {
                    return Ok(false);
                }
                let Some(vp) = range_viewport(view, state.owner, true, false) else {
                    return Ok(false);
                };
                require(
                    Arc::ptr_eq(&state.patch, self.range_cached_patch.as_ref().unwrap())
                        && state.patch.full_page.map(|p| p.page) == Some(8)
                        && vp.search_count() == (0, 0),
                    "range cache did not preserve page or retire old search",
                )?;
                println!("PASS independent pinned tabs, native file clicks, retained mode and cached page");
                self.range_cached_patch = None;
                require(
                    state
                        .patch
                        .full_index
                        .as_ref()
                        .is_some_and(|index| index.change_count() == 4),
                    "expected four global blocks",
                )?;
                let bounds = vp.horizontal.viewport_bounds();
                click(
                    gpui::point(bounds.left() + px(65.), bounds.top() + px(32.)),
                    window,
                    cx,
                );
                key("f7", window, cx);
            }
            32 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(vp) = range_viewport(view, state.owner, true, false) else {
                    return Ok(false);
                };
                if state.patch.full_page.map(|p| p.page) != Some(8) || vp.selected.get() != Some(1)
                {
                    return Ok(false);
                }
                key("f7", window, cx);
            }
            33 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(vp) = range_viewport(view, state.owner, true, false) else {
                    return Ok(false);
                };
                if state.patch.full_page.map(|p| p.page) != Some(19) {
                    return Ok(false);
                }
                require(
                    vp.selected.get() == Some(0) && vp.focus.is_focused(window),
                    "range cross-page selection/focus lost",
                )?;
                key("shift-f7", window, cx);
            }
            34 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(vp) = range_viewport(view, state.owner, true, false) else {
                    return Ok(false);
                };
                if state.patch.full_page.map(|p| p.page) != Some(8) {
                    return Ok(false);
                }
                require(
                    vp.selected.get() == Some(1) && vp.focus.is_focused(window),
                    "previous page did not select last block",
                )?;
                entity.update(cx, |view, cx| {
                    view.set_branch_range_mode(
                        self.range_first,
                        state.ticket,
                        &state.patch,
                        None,
                        Some(true),
                        cx,
                    )
                });
            }
            35 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(vp) = range_viewport(view, state.owner, true, true) else {
                    return Ok(false);
                };
                require(
                    vp.selected.get() == Some(1) && vp.focus.is_focused(window),
                    "range layout switch lost selected block or focus",
                )?;
                key("shift-f7", window, cx);
            }
            36 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(vp) = range_viewport(view, state.owner, true, true) else {
                    return Ok(false);
                };
                if vp.selected.get() != Some(0) {
                    return Ok(false);
                }
                key("shift-f7", window, cx);
            }
            37 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if state.patch.full_page.map(|p| p.page) != Some(3) {
                    return Ok(false);
                }
                let Some(vp) = range_viewport(view, state.owner, true, true) else {
                    return Ok(false);
                };
                require(
                    vp.focus.is_focused(window) && vp.selected.get() == Some(0),
                    "range reverse cross-page focus lost",
                )?;
                println!("PASS pinned Branch Range native F7/Shift+F7 across empty pages, last block and layout switch");
                entity.update(cx, |view, cx| {
                    view.request_branch_range_page(
                        self.range_first,
                        state.ticket,
                        &state.patch,
                        0,
                        false,
                        cx,
                    );
                    view.close_mixed_tab(
                        &WorkbenchTabIdentity::GitBranchCompare(self.range_first),
                        cx,
                    );
                    view.close_mixed_tab(
                        &WorkbenchTabIdentity::GitBranchCompare(self.range_second),
                        cx,
                    );
                });
            }
            38 => {
                if self.waited < 8 {
                    return Ok(false);
                }
                require(
                    view.git_branch_range_tabs.is_empty()
                        && view
                            .git_compare_find
                            .keys()
                            .all(|key| !matches!(key, CompareViewportOwner::BranchRange(_, _)))
                        && view.git_compare_viewports.keys().all(|key| {
                            !matches!(key.owner, CompareViewportOwner::BranchRange(_, _))
                        }),
                    "closed range retained state or late preview",
                )?;
                fixture.verify_untouched()?;
                println!("PASS closed pinned range tabs retired preview/find/viewport state; Git unchanged");
            }
            39 => {
                window.resize(size(px(900.), px(680.)));
                entity.update(cx, |view, cx| {
                    view.open_center_git_graph(cx);
                    view.git_graph_compare_full = true;
                    view.git_graph_compare_split = true;
                    view.preview_git_graph_commit(fixture.target.clone(), cx);
                });
            }
            40 => {
                if !ready(view, 0) || page(view) != Some(0) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                let bounds = vp.horizontal.viewport_bounds();
                if bounds.size.width < px(150.) || bounds.size.height < px(96.) {
                    if self.waited == 8 {
                        println!(
                            "compact Graph full-file waiting for usable bounds: {:?}",
                            bounds.size
                        );
                    }
                    return Ok(false);
                }
                println!(
                    "PASS compact Graph at {:?}: full split viewport {:?}",
                    window.viewport_size(),
                    bounds.size
                );
                require(
                    vp.changes.is_empty(),
                    "initial page unexpectedly has changes",
                )?;
                click(
                    gpui::point(bounds.left() + px(65.), bounds.top() + px(32.)),
                    window,
                    cx,
                );
                key("f7", window, cx);
            }
            41 => {
                if page(view) != Some(3) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                require(
                    vp.focus.is_focused(window) && vp.selected.get() == Some(0),
                    "Graph first cross-page focus lost",
                )?;
                key("f7", window, cx);
            }
            42 => {
                if page(view) != Some(8) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                require(
                    vp.focus.is_focused(window) && vp.selected.get() == Some(0),
                    "Graph second page selection incorrect",
                )?;
                key("f7", window, cx);
            }
            43 => {
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                if page(view) != Some(8) || vp.selected.get() != Some(1) {
                    return Ok(false);
                }
                key("f7", window, cx);
            }
            44 => {
                if page(view) != Some(19) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                require(
                    vp.focus.is_focused(window) && vp.selected.get() == Some(0),
                    "Graph final block focus lost",
                )?;
                key("f7", window, cx);
                key("shift-f7", window, cx);
            }
            45 => {
                if page(view) != Some(8) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                require(
                    vp.selected.get() == Some(1) && vp.focus.is_focused(window),
                    "Graph reverse page did not select last block",
                )?;
                entity.update(cx, |view, cx| {
                    view.git_graph_compare_split = false;
                    cx.notify();
                });
            }
            46 => {
                let Some(vp) = viewport(view, true, false) else {
                    return Ok(false);
                };
                require(
                    vp.selected.get() == Some(1) && vp.focus.is_focused(window),
                    "Graph layout switch lost navigation",
                )?;
                key("shift-f7", window, cx);
            }
            47 => {
                let Some(vp) = viewport(view, true, false) else {
                    return Ok(false);
                };
                if vp.selected.get() != Some(0) {
                    return Ok(false);
                }
                key("shift-f7", window, cx);
            }
            48 => {
                if page(view) != Some(3) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, false) else {
                    return Ok(false);
                };
                require(
                    vp.focus.is_focused(window) && vp.selected.get() == Some(0),
                    "Graph first block reverse navigation lost focus",
                )?;
                key("shift-f7", window, cx);
            }
            49 => {
                require(
                    page(view) == Some(3),
                    "previous difference wrapped past beginning",
                )?;
                if self.waited < 4 {
                    return Ok(false);
                }
                println!("PASS Graph native F7/Shift+F7 whole-file navigation, exact reverse selection, layout/focus and bounded ends");
                let Some(vp) = viewport(view, true, false) else {
                    return Ok(false);
                };
                require(
                    vp.horizontal.viewport_bounds().size.height >= px(96.),
                    "compact unified viewport too short",
                )?;
                key("ctrl-f", window, cx);
            }
            50 => {
                let Some(find) = find(view) else {
                    return Ok(false);
                };
                if !find.is_visible() || !find.input.focus_handle(cx).is_focused(window) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, false) else {
                    return Ok(false);
                };
                let bounds = vp.horizontal.viewport_bounds();
                require(
                    bounds.size.width >= px(150.) && bounds.size.height >= px(72.),
                    &format!("compact Graph search viewport too small: {:?}", bounds.size),
                )?;
                println!("PASS compact Graph with find visible: {:?}", bounds.size);
                for letter in ["n", "e", "e", "d", "l", "e"] {
                    key(letter, window, cx);
                }
            }
            51 => {
                if page(view) != Some(1) {
                    return Ok(false);
                }
                let (Some(vp), Some(find)) = (viewport(view, true, false), find(view)) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("1/3".into(), true) {
                    return Ok(false);
                }
                require(
                    find.input.focus_handle(cx).is_focused(window),
                    "compact find lost focus",
                )?;
                key("enter", window, cx);
            }
            52 => {
                if page(view) != Some(8) {
                    return Ok(false);
                }
                let (Some(vp), Some(find)) = (viewport(view, true, false), find(view)) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("2/3".into(), true) {
                    return Ok(false);
                }
                key("escape", window, cx);
            }
            53 => {
                if find(view).is_some_and(|find| find.is_visible()) {
                    return Ok(false);
                }
                entity.update(cx, |view, cx| {
                    view.git_graph_compare_full = false;
                    view.git_graph_compare_split = false;
                    cx.notify();
                });
            }
            54 => {
                let Some(vp) = viewport(view, false, false) else {
                    return Ok(false);
                };
                require(
                    vp.horizontal.viewport_bounds().size.height >= px(96.),
                    "compact differences viewport too short",
                )?;
                println!("PASS compact Graph Ctrl+F/Enter/Escape and differences layout");
                fixture.verify_untouched()?;
            }
            55 => {
                if !ready(view, 0) || view.git_graph_compare_full || view.git_graph_compare_split {
                    return Ok(false);
                }
                click_toolbar("graph-mode", "content", window, cx)?;
            }
            56 => {
                if !view.git_graph_compare_full || page(view) != Some(8) {
                    return Ok(false);
                }
                let Some(_) = viewport(view, true, false) else {
                    return Ok(false);
                };
                click_toolbar("graph-mode", "layout", window, cx)?;
            }
            57 => {
                if !view.git_graph_compare_split || viewport(view, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar("graph-page", "next", window, cx)?;
            }
            58 => {
                if page(view) != Some(9) || viewport(view, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar("graph-page", "prev", window, cx)?;
            }
            59 => {
                if page(view) != Some(8) || viewport(view, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar("graph-page", "menu", window, cx)?;
            }
            60 => {
                // All five advanced actions are enabled on page nine.
                // Select the second (Last page) through Kit's native menu.
                key("down", window, cx);
                key("down", window, cx);
                key("enter", window, cx);
            }
            61 => {
                if page(view) != Some(23) || viewport(view, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar("graph-page", "next", window, cx)?;
            }
            62 => {
                if self.waited < 4 {
                    return Ok(false);
                }
                require(
                    page(view) == Some(23),
                    "disabled last-page next button changed selection",
                )?;
                click_toolbar("graph-page", "menu", window, cx)?;
            }
            63 => {
                key("down", window, cx); // First page (Last page is disabled).
                key("enter", window, cx);
            }
            64 => {
                if page(view) != Some(0) || viewport(view, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar("graph-page", "prev", window, cx)?;
            }
            65 => {
                if self.waited < 4 {
                    return Ok(false);
                }
                require(
                    page(view) == Some(0),
                    "disabled first-page previous button changed selection",
                )?;
                click_toolbar("graph-page", "menu", window, cx)?;
            }
            66 => {
                key("down", window, cx); // Last page, skips disabled first page.
                key("down", window, cx); // First change page.
                key("enter", window, cx);
            }
            67 => {
                if page(view) != Some(3) || viewport(view, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("{}-nav", graph_scope(view, true, true)),
                    "next",
                    window,
                    cx,
                )?;
            }
            68 => {
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                if vp.selected.get() != Some(0) {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("{}-nav", graph_scope(view, true, true)),
                    "next",
                    window,
                    cx,
                )?;
            }
            69 => {
                if page(view) != Some(8) || viewport(view, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("{}-nav", graph_scope(view, true, true)),
                    "find",
                    window,
                    cx,
                )?;
            }
            70 => {
                let Some(find) = find(view) else {
                    return Ok(false);
                };
                if !find.is_visible() || !find.input.focus_handle(cx).is_focused(window) {
                    return Ok(false);
                }
                let scope = format!("{}-find", graph_scope(view, true, true));
                let input = native_git_compare_viewport::smoke_toolbar_bounds(&scope, "input")
                    .ok_or("missing find input geometry")?;
                require(
                    input.size.width >= px(80.),
                    &format!("find input too narrow: {:?}", input.size),
                )?;
                println!("PASS compact native find input width {:?}", input.size);
                require(
                    find.input.read(cx).query() == "needle",
                    "reopened find lost its query",
                )?;
            }
            71 => {
                let (Some(vp), Some(find)) = (viewport(view, true, true), find(view)) else {
                    return Ok(false);
                };
                if page(view) != Some(1)
                    || find.search_summary(&vp, UiLocale::English) != ("1/3".into(), true)
                {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("{}-find", graph_scope(view, true, true)),
                    "case",
                    window,
                    cx,
                )?;
            }
            72 => {
                let (Some(vp), Some(find)) = (viewport(view, true, true), find(view)) else {
                    return Ok(false);
                };
                if find.search_summary(&vp, UiLocale::English) != ("1/2".into(), true) {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("{}-find", graph_scope(view, true, true)),
                    "next",
                    window,
                    cx,
                )?;
            }
            73 => {
                let (Some(vp), Some(find)) = (viewport(view, true, true), find(view)) else {
                    return Ok(false);
                };
                if page(view) != Some(8)
                    || find.search_summary(&vp, UiLocale::English) != ("2/2".into(), true)
                {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("{}-find", graph_scope(view, true, true)),
                    "prev",
                    window,
                    cx,
                )?;
            }
            74 => {
                if page(view) != Some(1) || viewport(view, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("{}-find", graph_scope(view, true, true)),
                    "close",
                    window,
                    cx,
                )?;
            }
            75 => {
                if find(view).is_some_and(|find| find.is_visible()) {
                    return Ok(false);
                }
                // A page containing only unchanged rows intentionally has
                // no folds. Jump to the first changed block before testing.
                if page(view) == Some(1) {
                    if !view
                        .git_graph_preview_queue
                        .manual_page_pending(view.git_diff_request)
                    {
                        click_toolbar(
                            &format!("{}-nav", graph_scope(view, true, true)),
                            "next",
                            window,
                            cx,
                        )?;
                    }
                    return Ok(false);
                }
                if page(view) != Some(3) {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                require(vp.has_folds(), "missing folds on changed page")?;
                let was_expanded = vp.all_expanded();
                click_toolbar(
                    &format!("{}-nav", graph_scope(view, true, true)),
                    "fold",
                    window,
                    cx,
                )?;
                self.fold_was_expanded = was_expanded;
            }
            76 => {
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                require(
                    vp.all_expanded() != self.fold_was_expanded,
                    "fold button did not toggle",
                )?;
                println!("PASS compact Graph measured native mode/page/nav/find/case/fold buttons and dropdown keyboard selection");
                let head = current_range_head(view).ok_or("missing current branch")?;
                entity.update(cx, |view, cx| {
                    assert!(view.open_branch_range_tab(
                        "refs/heads/fixture-base".into(),
                        head,
                        None,
                        cx
                    ));
                    self.range_first = view.active_branch_range_tab.unwrap();
                    assert!(view
                        .mixed_panes
                        .split_with(&WorkbenchTabIdentity::GitBranchCompare(self.range_first)));
                    view.mixed_panes.set_axis(PaneAxis::Vertical);
                    cx.notify();
                });
            }
            77 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let (Some(graph), Some(range)) = (
                    viewport(view, true, true),
                    range_viewport(view, state.owner, false, false),
                ) else {
                    return Ok(false);
                };
                let gb = graph.horizontal.viewport_bounds();
                let rb = range.horizontal.viewport_bounds();
                if self.waited < 4 {
                    return Ok(false);
                }
                println!(
                    "stacked 900x680 measured Graph={:?}, Range={:?}",
                    gb.size, rb.size
                );
                require(
                    gb.size.height >= px(72.) && rb.size.height >= px(72.),
                    &format!(
                        "stacked pane viewport starvation: Graph {:?}, Range {:?}",
                        gb.size, rb.size
                    ),
                )?;
                click_toolbar(
                    &format!("range-{}-mode", self.range_first),
                    "content",
                    window,
                    cx,
                )?;
            }
            78 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if !state.full
                    || state.patch.full_page.map(|p| p.page) != Some(0)
                    || range_viewport(view, state.owner, true, false).is_none()
                {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("range-{}-mode", self.range_first),
                    "layout",
                    window,
                    cx,
                )?;
            }
            79 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if !state.split || range_viewport(view, state.owner, true, true).is_none() {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("range-{}-page", self.range_first),
                    "menu",
                    window,
                    cx,
                )?;
            }
            80 => {
                key("down", window, cx);
                key("down", window, cx);
                key("enter", window, cx);
            }
            81 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if state.patch.full_page.map(|p| p.page) != Some(3) {
                    return Ok(false);
                }
                let Some(vp) = range_viewport(view, state.owner, true, true) else {
                    return Ok(false);
                };
                let bounds = vp.horizontal.viewport_bounds();
                require(
                    bounds.size.height >= px(72.),
                    &format!("stacked range full split viewport {:?}", bounds.size),
                )?;
                require(page(view) == Some(3), "range page menu changed Graph")?;
                println!("PASS stacked pinned Range native mode/page popup, viewport {:?}; Graph unchanged", bounds.size);
                click_toolbar("graph-header", "switch", window, cx)?;
            }
            82 => {
                if !view.git_graph_compact_history_only {
                    return Ok(false);
                }
                let bounds = view.git_center_graph_scroll.0.borrow().base_handle.bounds();
                require(
                    bounds.size.height >= px(48.),
                    &format!("short-pane history inaccessible: {:?}", bounds.size),
                )?;
                click_toolbar("graph-header", "switch", window, cx)?;
            }
            83 => {
                if view.git_graph_compact_history_only {
                    return Ok(false);
                }
                let Some(vp) = viewport(view, true, true) else {
                    return Ok(false);
                };
                require(
                    page(view) == Some(3) && vp.horizontal.viewport_bounds().size.height >= px(72.),
                    "short-pane Graph switch lost current comparison",
                )?;
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                require(
                    state.patch.full_page.map(|p| p.page) == Some(3),
                    "Graph switch changed Range",
                )?;
                println!("PASS stacked Graph native history/compare toggle preserves independent snapshots and pages");
                entity.update(cx, |view, cx| {
                    view.mixed_panes.set_axis(PaneAxis::Horizontal);
                    cx.notify();
                });
            }
            84 => {
                if !view.mixed_panes.has_secondary()
                    || view.mixed_panes.axis() != PaneAxis::Horizontal
                {
                    return Ok(false);
                }
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let (Some(graph), Some(range)) = (
                    viewport(view, true, true),
                    range_viewport(view, state.owner, true, true),
                ) else {
                    return Ok(false);
                };
                if self.waited < 3 {
                    return Ok(false);
                }
                let gb = graph.horizontal.viewport_bounds().size;
                let rb = range.horizontal.viewport_bounds().size;
                let gl = graph.horizontal.visible_code_width();
                let rl = range.horizontal.visible_code_width();
                require(gb.width >= px(150.) && rb.width >= px(150.) && gl >= px(32.) && rl >= px(32.)
                    && gb.height >= px(96.) && rb.height >= px(96.),
                    &format!("horizontal split too narrow: Graph {gb:?} lane {gl:?}, Range {rb:?} lane {rl:?}"))?;
                println!("PASS horizontal 900x680 split Graph {gb:?} lane {gl:?}, Range {rb:?} lane {rl:?}");
                click_toolbar("graph-mode", "picker", window, cx)?;
            }
            85 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if !picker.input.read(cx).focus_handle(cx).is_focused(window)
                    || picker.smoke_selection() != (Some(0), 2)
                {
                    return Ok(false);
                }
                // No pointer click on the input: autofocus must work.
                require(
                    picker.input.read(cx).query().is_empty(),
                    "new picker query not empty",
                )?;
                key("up", window, cx);
                key("down", window, cx);
            }
            86 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if picker.smoke_selection() != (Some(1), 2) {
                    return Ok(false);
                }
                key("down", window, cx); // bounded at last result
                require(
                    picker.smoke_selection() == (Some(1), 2),
                    "picker navigation wrapped",
                )?;
                key("enter", window, cx);
            }

            87 => {
                if self.waited < 5 {
                    return Ok(false);
                }
                if !ready(view, 1) {
                    return Ok(false);
                }
                require(
                    view.git_diff.as_ref().is_some_and(|diff| {
                        diff.contains("small unique") && !diff.contains("dirty worktree")
                    }),
                    "filtered Graph picker chose wrong file",
                )?;
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                require(
                    state.selected == 0 && state.patch.full_page.map(|p| p.page) == Some(3),
                    "Graph picker changed Range",
                )?;
                click_toolbar("graph-mode", "picker", window, cx)?;
            }
            88 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if !picker.input.read(cx).focus_handle(cx).is_focused(window)
                    || picker.smoke_selection() != (Some(1), 2)
                {
                    return Ok(false);
                }
                require(
                    picker.input.read(cx).query().is_empty(),
                    "reopened picker retained old query",
                )?;
                for letter in ["l", "a", "r", "g", "e"] {
                    key(letter, window, cx);
                }
            }
            89 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if picker.input.read(cx).query() != "large"
                    || picker.smoke_selection() != (Some(0), 1)
                {
                    return Ok(false);
                }
                key("enter", window, cx);
            }

            90 => {
                if self.waited < 5 {
                    return Ok(false);
                }
                if !ready(view, 0) || page(view) != Some(3) || window.has_active_dialog(cx) {
                    return Ok(false);
                }
                click_toolbar(
                    &format!("range-{}-mode", self.range_first),
                    "picker",
                    window,
                    cx,
                )?;
            }
            91 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if !picker.input.read(cx).focus_handle(cx).is_focused(window)
                    || picker.smoke_selection() != (Some(0), 2)
                {
                    return Ok(false);
                }
                for letter in ["s", "m", "a", "l", "l"] {
                    key(letter, window, cx);
                }
            }
            92 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if picker.input.read(cx).query() != "small"
                    || picker.smoke_selection() != (Some(1), 1)
                {
                    return Ok(false);
                }
                if self.waited < 4 {
                    return Ok(false);
                }
                let bounds = native_git_compare_viewport::smoke_toolbar_bounds(
                    "committed-file-picker-viewport",
                    "list",
                )
                .ok_or("missing range picker")?;
                require(
                    bounds.size.height >= px(56.) && bounds.size.width >= px(200.),
                    "modal file list too small",
                )?;
                click(
                    gpui::point(bounds.left() + px(80.), bounds.top() + px(14.)),
                    window,
                    cx,
                );
            }

            93 => {
                if self.waited < 5 {
                    return Ok(false);
                }
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                if state.selected != 1 {
                    return Ok(false);
                }
                require(
                    state.text.contains("small unique") && page(view) == Some(3) && ready(view, 0),
                    "Range picker affected Graph",
                )?;
                println!(
                    "PASS narrow Graph and Range filtered modal file selection and cached page"
                );
                click_toolbar(
                    &format!("{}-nav", graph_scope(view, true, true)),
                    "find",
                    window,
                    cx,
                )?;
            }
            94 => {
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
            95 => {
                let (Some(vp), Some(find)) = (viewport(view, true, true), find(view)) else {
                    return Ok(false);
                };
                if page(view) != Some(1)
                    || find.search_summary(&vp, UiLocale::English) != ("1/3".into(), true)
                {
                    return Ok(false);
                }
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let scope = CompareViewportKey {
                    owner: state.owner,
                    full: true,
                    split: true,
                }
                .scope();
                click_toolbar(&format!("{scope}-nav"), "find", window, cx)?;
            }
            96 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let Some(find) = range_find(view, state.owner) else {
                    return Ok(false);
                };
                if !find.is_visible() || !find.input.focus_handle(cx).is_focused(window) {
                    return Ok(false);
                }
                for letter in ["u", "n", "i", "q", "u", "e"] {
                    key(letter, window, cx);
                }
            }
            97 => {
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                let (Some(rv), Some(rf), Some(gv), Some(gf)) = (
                    range_viewport(view, state.owner, true, true),
                    range_find(view, state.owner),
                    viewport(view, true, true),
                    find(view),
                ) else {
                    return Ok(false);
                };
                if rf.search_summary(&rv, UiLocale::English) != ("1/1".into(), true) {
                    return Ok(false);
                }
                require(
                    gf.is_visible()
                        && gf.search_summary(&gv, UiLocale::English) == ("1/3".into(), true)
                        && gf.input.read(cx).query() == "needle"
                        && rf.input.read(cx).query() == "unique",
                    "parallel find state leaked",
                )?;
                let gs = graph_scope(view, true, true);
                let rs = CompareViewportKey {
                    owner: state.owner,
                    full: true,
                    split: true,
                }
                .scope();
                for scope in [gs, rs] {
                    let bounds = native_git_compare_viewport::smoke_toolbar_bounds(
                        &format!("{scope}-find"),
                        "input",
                    )
                    .ok_or("missing narrow find")?;
                    require(
                        bounds.size.width >= px(80.),
                        &format!("narrow search width {:?}", bounds.size),
                    )?;
                    println!("PASS parallel find input {scope} {:?}", bounds.size);
                }
                println!("PASS simultaneous independent find controllers in horizontal split");
                click_toolbar("graph-mode", "picker", window, cx)?;
            }
            98 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if !picker.input.read(cx).focus_handle(cx).is_focused(window)
                    || picker.smoke_selection() != (Some(0), 2)
                {
                    return Ok(false);
                }
                let Some(state) = picker.input.read(cx).smoke_single_state() else {
                    return Ok(false);
                };
                state.update(cx, |state, cx| {
                    gpui::EntityInputHandler::replace_and_mark_text_in_range(
                        state,
                        Some(0..0),
                        "\u{4e2d}",
                        None,
                        window,
                        cx,
                    )
                });
            }
            99 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Err("IME picker unexpectedly closed".into());
                };
                if !picker.input.read(cx).composing() {
                    return Ok(false);
                }
                require(
                    picker.input.read(cx).query().is_empty(),
                    "preedit leaked into committed picker query",
                )?;
                key("down", window, cx);
                key("enter", window, cx);
                require(
                    picker.smoke_selection() == (Some(0), 2),
                    "IME navigation changed file selection",
                )?;
            }
            100 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Err("IME Enter closed picker".into());
                };
                require(
                    ready(view, 0) && page(view) == Some(1),
                    "IME Enter selected a file",
                )?;
                let state = picker
                    .input
                    .read(cx)
                    .smoke_single_state()
                    .ok_or("missing native input")?;
                state.update(cx, |state, cx| {
                    gpui::EntityInputHandler::replace_and_mark_text_in_range(
                        state, None, "", None, window, cx,
                    )
                });
            }
            101 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Err("IME cancel closed picker".into());
                };
                if picker.input.read(cx).composing() {
                    return Ok(false);
                }
                key("ctrl-a", window, cx);
                key("backspace", window, cx);
                for letter in ["m", "i", "s", "s", "i", "n", "g"] {
                    key(letter, window, cx);
                }
            }
            102 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Err("empty search closed picker".into());
                };
                if picker.input.read(cx).query() != "missing"
                    || picker.smoke_selection() != (None, 0)
                {
                    return Ok(false);
                }
                key("down", window, cx);
                key("enter", window, cx);
                require(
                    picker.smoke_selection() == (None, 0),
                    "empty search manufactured a selection",
                )?;
            }
            103 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Err("no-match Enter closed picker".into());
                };
                require(
                    picker.smoke_selection() == (None, 0)
                        && ready(view, 0)
                        && page(view) == Some(1),
                    "no-match Enter changed Graph",
                )?;
                key("escape", window, cx);
            }
            104 => {
                if self.waited < 5 {
                    return Ok(false);
                }
                if view.git_committed_file_picker.is_some() {
                    return Ok(false);
                }
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                require(
                    ready(view, 0) && page(view) == Some(1) && state.selected == 1,
                    "picker cancellation changed file or page",
                )?;
                require(
                    find(view).is_some_and(|find| {
                        find.is_visible() && find.input.read(cx).query() == "needle"
                    }) && range_find(view, state.owner).is_some_and(|find| {
                        find.is_visible() && find.input.read(cx).query() == "unique"
                    }),
                    "picker cancellation changed independent find queries",
                )?;
                println!("PASS native committed picker autofocus, bounded Up/Down, Enter, filtered click, IME preedit and empty-result Escape");
                click_toolbar("graph-mode", "picker", window, cx)?;
            }
            105 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if !picker.input.read(cx).focus_handle(cx).is_focused(window)
                    || picker.smoke_selection() != (Some(0), 2)
                {
                    return Ok(false);
                }
                self.stale_picker = Some(picker.clone());
                for letter in ["s", "m", "a", "l", "l"] {
                    key(letter, window, cx);
                }
            }
            106 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Err("picker closed before resize".into());
                };
                if picker.input.read(cx).query() != "small"
                    || picker.smoke_selection() != (Some(1), 1)
                {
                    return Ok(false);
                }
                window.resize(size(px(1400.), px(900.)));
            }
            107 => {
                if window.viewport_size().width < px(1300.) || self.waited < 3 {
                    return Ok(false);
                }
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Err("resize closed picker".into());
                };
                require(
                    picker.input.read(cx).focus_handle(cx).is_focused(window)
                        && picker.smoke_selection() == (Some(1), 1)
                        && picker.input.read(cx).query() == "small",
                    "resize lost picker focus or filter",
                )?;
                require(
                    ready(view, 0) && page(view) == Some(1),
                    "resize changed Graph page",
                )?;
                let bounds = native_compared_file_ui::smoke_picker_original_bounds(1)
                    .ok_or("missing original button bounds")?;
                require(
                    bounds.size.width >= px(16.)
                        && bounds.size.height >= px(16.)
                        && bounds.right() <= window.viewport_size().width
                        && bounds.bottom() <= window.viewport_size().height,
                    "original button out of window",
                )?;
                click(
                    gpui::point(
                        bounds.left() + bounds.size.width / 2.,
                        bounds.top() + bounds.size.height / 2.,
                    ),
                    window,
                    cx,
                );
            }
            108 => {
                if !view.git_original_active || view.git_committed_file_picker.is_some() {
                    return Ok(false);
                }
                let Some(original) = view.git_original_tabs.active() else {
                    return Ok(false);
                };
                let Some(bounds) = native_git_compare_viewport::smoke_toolbar_bounds(
                    "git-original-readonly-view",
                    "content",
                ) else {
                    return Ok(false);
                };
                require(
                    bounds.size.width >= px(150.) && bounds.size.height >= px(96.),
                    "original tab not rendered",
                )?;
                let repo = git2::Repository::open(&fixture.root).map_err(|e| e.to_string())?;
                let tree = repo
                    .find_commit(git2::Oid::from_str(&fixture.base).map_err(|e| e.to_string())?)
                    .and_then(|c| c.tree())
                    .map_err(|e| e.to_string())?;
                let expected = tree
                    .get_path(Path::new("b-small.txt"))
                    .map_err(|e| e.to_string())?
                    .id()
                    .to_string();
                require(
                    original.snapshot.relative == Path::new("b-small.txt")
                        && original.snapshot.content == "old small\n"
                        && original.snapshot.blob_oid == expected,
                    "Graph original differs from immutable source blob",
                )?;
                require(
                    ready(view, 0) && page(view) == Some(1),
                    "original action also selected diff row",
                )?;
                let instance = original.instance;
                println!("PASS actual Graph original button and visible read-only source blob, resize retained picker focus");
                entity.update(cx, |view, cx| view.close_git_original_tab(instance, cx));
                window.resize(size(px(900.), px(680.)));
            }
            109 => {
                if view.git_original_active
                    || window.viewport_size().width > px(910.)
                    || self.waited < 5
                {
                    return Ok(false);
                }
                require(
                    ready(view, 0)
                        && page(view) == Some(1)
                        && find(view).is_some_and(|f| {
                            f.is_visible() && f.input.read(cx).query() == "needle"
                        }),
                    "closing original lost Graph state",
                )?;
                click_toolbar(
                    &format!("range-{}-mode", self.range_first),
                    "picker",
                    window,
                    cx,
                )?;
            }
            110 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if !picker.input.read(cx).focus_handle(cx).is_focused(window)
                    || picker.smoke_selection() != (Some(1), 2)
                {
                    return Ok(false);
                }
                let old = self.stale_picker.clone().ok_or("missing retired picker")?;
                let request = view.git_original_request;
                entity.update(cx, |view, cx| {
                    view.choose_committed_picker_file(
                        &old,
                        "small",
                        1,
                        native_compared_file_ui::ComparedFileAction::Preview,
                        window,
                        cx,
                    );
                    view.choose_committed_picker_file(
                        &old,
                        "small",
                        1,
                        native_compared_file_ui::ComparedFileAction::Original,
                        window,
                        cx,
                    );
                });
                let view = entity.read(cx);
                require(
                    view.git_committed_file_picker
                        .as_ref()
                        .is_some_and(|active| std::rc::Rc::ptr_eq(active, &picker))
                        && view.git_original_request == request
                        && ready(view, 0)
                        && page(view) == Some(1),
                    "retired picker action affected a new modal",
                )?;
                for letter in ["s", "m", "a", "l", "l"] {
                    key(letter, window, cx);
                }
            }
            111 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if picker.input.read(cx).query() != "small"
                    || picker.smoke_selection() != (Some(1), 1)
                    || self.waited < 4
                {
                    return Ok(false);
                }
                let bounds = native_compared_file_ui::smoke_picker_original_bounds(1)
                    .ok_or("missing Range original button")?;
                click(
                    gpui::point(
                        bounds.left() + bounds.size.width / 2.,
                        bounds.top() + bounds.size.height / 2.,
                    ),
                    window,
                    cx,
                );
            }
            112 => {
                if !view.git_original_active || view.git_committed_file_picker.is_some() {
                    return Ok(false);
                }
                let Some(original) = view.git_original_tabs.active() else {
                    return Ok(false);
                };
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                require(
                    original.snapshot.relative == Path::new("b-small.txt")
                        && original.snapshot.content == "old small\n"
                        && original
                            .snapshot
                            .revision_label
                            .as_deref()
                            .is_some_and(|s| s.starts_with("MERGE BASE")),
                    "Range original is not merge-base blob",
                )?;
                require(
                    state.selected == 1 && ready(view, 0) && page(view) == Some(1),
                    "Range original changed diff selection",
                )?;
                require(view.mixed_panes.has_secondary(), "original closed split")?;
                let instance = original.instance;
                println!(
                    "PASS Range original source blob and retired Graph picker callback rejection"
                );
                entity.update(cx, |view, cx| view.close_git_original_tab(instance, cx));
            }
            113 => {
                if view.git_original_active || self.waited < 4 {
                    return Ok(false);
                }
                let Some(state) = range_state(view, self.range_first) else {
                    return Ok(false);
                };
                require(
                    ready(view, 0)
                        && page(view) == Some(1)
                        && range_find(view, state.owner).is_some_and(|f| {
                            f.is_visible() && f.input.read(cx).query() == "unique"
                        }),
                    "closing original lost comparison state",
                )?;
                click_toolbar(
                    &format!("range-{}-mode", self.range_first),
                    "picker",
                    window,
                    cx,
                )?;
            }
            114 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Ok(false);
                };
                if !picker.input.read(cx).focus_handle(cx).is_focused(window)
                    || picker.smoke_selection() != (Some(1), 2)
                {
                    return Ok(false);
                }
                let request = view.git_original_request;
                entity.update(cx, |view, cx| {
                    view.close_mixed_tab(
                        &WorkbenchTabIdentity::GitBranchCompare(self.range_first),
                        cx,
                    );
                    view.choose_committed_picker_file(
                        &picker,
                        "",
                        1,
                        native_compared_file_ui::ComparedFileAction::Original,
                        window,
                        cx,
                    );
                    view.choose_committed_picker_file(
                        &picker,
                        "",
                        1,
                        native_compared_file_ui::ComparedFileAction::Preview,
                        window,
                        cx,
                    );
                });
                let view = entity.read(cx);
                require(
                    view.git_original_request == request
                        && range_state(view, self.range_first).is_none()
                        && ready(view, 0)
                        && page(view) == Some(1),
                    "stale snapshot action escaped validation",
                )?;
            }
            115 => {
                let Some(picker) = view.git_committed_file_picker.clone() else {
                    return Err("invalid picker was lost before dismissal".into());
                };
                if !picker.input.read(cx).focus_handle(cx).is_focused(window) {
                    return Ok(false);
                }
                key("enter", window, cx);
                key("escape", window, cx);
            }
            116 => {
                if view.git_committed_file_picker.is_some() {
                    return Ok(false);
                }
                require(
                    ready(view, 0) && page(view) == Some(1) && !view.git_original_active,
                    "invalidated picker affected surviving Graph",
                )?;
                println!(
                    "PASS source invalidation, stale actions and Escape; monitor scale factor {}",
                    window.scale_factor()
                );
                entity.update(cx, |view, cx| {
                    view.unsplit_mixed_panes(cx);
                    cx.notify();
                });
            }
            117 => {
                if view.mixed_panes.has_secondary() {
                    return Ok(false);
                }
                fixture.verify_untouched()?;
            }
            _ => return Err("invalid smoke step".into()),
        }
        Ok(true)
    }
    // Run separately to keep the comparison suite's fixture clean and avoid
    // carrying the parity suite's temporary refs or Host into other tests.
    fn advance_parity(&mut self,fixture:&Fixture,entity:&Entity<Workbench>,window:&mut Window,cx:&mut App)->Result<bool,String>{
        let view=entity.read(cx);
        match self.step {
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
                self.auto_page_request=Some(view.git_history_request);
                let count=view.git_graph_render_cache.as_ref().ok_or("auto page graph missing")?.projection.len();
                entity.update(cx,|view,cx|{
                    view.git_center_graph_scroll.scroll_to_item_strict(count.saturating_sub(1),gpui::ScrollStrategy::Bottom);
                    cx.notify();
                });
            }
            62 => {
                let request=self.auto_page_request.ok_or("auto page request baseline missing")?;
                require(view.git_graph_range_anchor.as_ref().is_some_and(|anchor|anchor.oid==fixture.target),"page expansion discarded exact anchor")?;
                if view.git_history_request==request || view.git_history_loading{return Ok(false);}
                require(view.git_history_request==request.wrapping_add(1),"center auto page dispatched duplicate requests")?;
                println!("PASS native center scrolling automatically loads older history once and preserves exact range anchor");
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
                let plain=GraphRefTarget::from_label(view,"fixture-base",&fixture.base).ok_or("plain branch label lookup failed")?;
                let full=GraphRefTarget::from_label(view,"refs/heads/fixture-base",&fixture.base).ok_or("full branch label lookup failed")?;
                require(plain.current_in(view) && full.current_in(view),"native exact ref lookup lost current snapshot identity")?;
                require(GraphRefTarget::from_label(view,"refs/heads/fixture-base","incorrect-oid").is_none(),"ref lookup accepted wrong commit")?;
                require(GraphRefTarget::from_label(view,"refs/remotes/fixture-base",&fixture.base).is_none(),"local ref resolved as remote")?;
                fixture.verify_untouched()?;
                println!("PASS native indexed Ref badge lookup resolves exact plain/full branch labels and rejects stale SHA or incorrect ref category");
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
                let indices=cache.matching.indices();
                if self.sidebar_graph.is_none(){
                    require(indices.len()==603,"sidebar unexpectedly capped loaded history")?;
                    let constructed=sidebar_constructed_rows();
                    if constructed==0{return Ok(false);}
                    require(constructed<=12,&format!("sidebar eagerly constructed {constructed} rows"))?;
                    self.sidebar_graph=Some(cache.prepared.clone());
                    self.sidebar_indices=Some(indices.clone());
                    self.sidebar_projection=Some(cache.projection.clone());
                    println!("PASS sidebar initial viewport: {constructed} unique constructed commit rows / {} loaded",indices.len());
                    let graph=cache.prepared.clone();
                    let projection=cache.projection.clone();
                    entity.update(cx,|view,cx|{
                        view.git_graph_search_input.update(cx,|input,cx|input.set_query("message:virtual sidebar",cx));
                        require(view.prepared_git_graph_for_filter("message:virtual sidebar",false,cx).0.is_none()
                            && view.git_graph_local_filter_pending(),"603-row local filter did not go to background")?;
                        require(view.graph_viewport_interaction(&graph,&projection).is_none(),"obsolete viewport still interactive during filtering")?;
                        view.git_graph_search_input.update(cx,|input,cx|input.set_query("message:virtual sidebar fixture 599",cx));
                        require(view.prepared_git_graph_for_filter("message:virtual sidebar fixture 599",false,cx).0.is_none()
                            && view.git_graph_local_filter_pending(),"new local filter did not supersede background scan")?;
                        require(view.prepared_git_graph_for_filter("message:virtual sidebar fixture 599",false,cx).0.is_none(),"pending query published before completion")?;
                        Ok::<_,String>(())
                    })?;
                    return Ok(false);
                }
                if !self.sidebar_filter_verified{
                    if view.git_graph_local_filter_pending(){return Ok(false);}
                    let query=GitGraphSearch::parse("message:virtual sidebar fixture 599");
                    let expected=cache.prepared.matching_indices(&query,false);
                    require(expected.len()==1 && indices.as_ref()==&expected,"superseded local filter installed wrong results")?;
                    require(self.sidebar_graph.as_ref().is_some_and(|old|Arc::ptr_eq(old,&cache.prepared)),"local filter rebuilt topology")?;
                    require(cache.matching.examined()==603,"latest background filter did not examine complete candidate source")?;
                    let all=self.sidebar_indices.as_ref().unwrap().clone();
                    let base=self.sidebar_projection.as_ref().unwrap().clone();
                    self.sidebar_refs=Some(entity.update(cx,|view,cx|{
                        view.git_graph_search_input.update(cx,|input,cx|input.clear(cx));
                        let (_,restored,projection)=view.prepared_git_graph_for_filter("",false,cx);
                        require(Arc::ptr_eq(&restored,&all) && projection.as_ref().is_some_and(|p|Arc::ptr_eq(p,&base)) && !view.git_graph_local_filter_pending(),
                            "clearing large local filter did not restore exact shared allocations")?;
                        let tab=view.git_graph_ref_tab;
                        let refs=view.sidebar_git_ref_projection(tab,"").ok_or("sidebar refs absent")?;
                        let same=view.sidebar_git_ref_projection(tab,"").ok_or("sidebar refs absent on repaint")?;
                        require(Arc::ptr_eq(&refs,&same),"identical ref filter rebuilt projection")?;
                        let filtered=view.sidebar_git_ref_projection(GitGraphRefTab::All,"branch:smoke-virtual-sidebar").ok_or("filtered refs absent")?;
                        require(!Arc::ptr_eq(&refs,&filtered) && filtered.branch_indices().len()==1,
                            "ref query did not rebuild exact matching indices")?;
                        let restored=view.sidebar_git_ref_projection(tab,"").ok_or("cleared refs absent")?;
                        require(restored.branch_indices()==refs.branch_indices() && restored.tag_indices()==refs.tag_indices(),"cleared ref query lost rows")?;
                        Ok::<_,String>(restored)
                    })?);
                    self.sidebar_filter_verified=true;
                    println!("PASS native 603-row background local filter cancels superseded query, installs one exact match, rejects old viewport, and clears by shared pointer");
                    fixture.verify_untouched()?;
                    return Ok(false);
                }
                require(indices.len()==603 && self.sidebar_indices.as_ref().is_some_and(|old|Arc::ptr_eq(old,indices)),"cleared local filter lost original history")?;
                entity.update(cx,|view,cx|{
                    view.git_sidebar_commit_scroll.scroll_to_item_strict(604,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
            }
            72 => {
                let Some(cache)=view.git_graph_render_cache.as_ref()else{return Ok(false);};
                let indices=cache.matching.indices();
                require(self.sidebar_graph.as_ref().is_some_and(|graph|Arc::ptr_eq(graph,&cache.prepared)),"sidebar scroll rebuilt shared topology")?;
                require(self.sidebar_indices.as_ref().is_some_and(|old|Arc::ptr_eq(old,indices)),"sidebar scroll rebuilt shared filter indices")?;
                require(self.sidebar_projection.as_ref().is_some_and(|old|Arc::ptr_eq(old,&cache.projection)),"sidebar scroll rebuilt viewport projection")?;
                require(self.sidebar_refs.as_ref().zip(view.git_sidebar_ref_projection.as_ref()).is_some_and(|(old,current)|Arc::ptr_eq(old,current)),
                    "sidebar scroll or repaint rebuilt matching ref indices")?;
                let handle=view.git_sidebar_commit_scroll.0.borrow();
                let clip=handle.base_handle.bounds();
                drop(handle);
                let Some(bounds)=sidebar_badge(&fixture.base,"fixture-base")else{return Ok(false);};
                let pos=gpui::point(bounds.left()+px(5.),bounds.top()+bounds.size.height/2.);
                if pos.y<clip.top() || pos.y>=clip.bottom() || pos.x<clip.left() || pos.x>=clip.right(){return Ok(false);}
                let constructed=sidebar_constructed_rows();
                require(constructed<=12,&format!("sidebar scroll eagerly built {constructed} rows"))?;
                println!("PASS sidebar oldest visible commit beyond 512: {constructed} unique constructed rows / {} loaded; shared cache retained",indices.len());
                println!("PASS native sidebar ref filtering and clearing preserves exact rows; repaint and scroll retain matching ref indices");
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
                for index in 0..120 {
                    repo.reference(&format!("refs/tags/very-long-release-reference-for-responsive-graph-{index:03}"),oid,false,"isolated fixture").map_err(|e|e.to_string())?;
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
                require(subject.size.width>=px(100.)&&subject.right()<=viewport.right()+px(1.),&format!("subject lost preferred compact width: {subject:?}, viewport {viewport:?}"))?;
                require(hidden>=18,"long reference list was not folded into overflow")?;
                require(overflow.size.width>=px(40.)&&overflow.left()>=viewport.left()&&overflow.right()<=subject.left()+px(1.),"Ref overflow overlaps subject or clipped")?;
                require(compare.size.width>=px(35.) && compare.size.height>=px(31.) && compare.left()>=viewport.left()&&compare.right()<=viewport.right()+px(1.),"compact Compare button clipped or smaller than Classic target")?;
                let Some(title)=native_git_compare_viewport::smoke_toolbar_bounds("graph-header","title")else{return Ok(false);};
                require(compare.top()>=title.bottom()+px(8.),&format!("compact Compare must remain in its own control row: {compare:?}, title={title:?}"))?;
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
                native_git_ref_menu_ui::reset_overflow_builds();
                click(gpui::point(overflow.left()+overflow.size.width/2.,overflow.top()+overflow.size.height/2.),window,cx);
            }
            91 => {
                let (pages,actions)=native_git_ref_menu_ui::overflow_builds();
                match self.overflow_probe_stage {
                    0 => {
                        require((pages,actions)==(0,0),"opening overflow eagerly built leaf or action menus")?;
                        key("down",window,cx);
                        self.overflow_probe_stage=1;
                        return Ok(false);
                    }
                    1 => {
                        if pages==0{return Ok(false);}
                        require((pages,actions)==(1,0),"selecting first page eagerly built other leaves or actions")?;
                        key("enter",window,cx);
                        self.overflow_probe_stage=2;
                        return Ok(false);
                    }
                    2 => {
                        if actions==0{return Ok(false);}
                        require((pages,actions)==(1,1),"entering lazy leaf constructed multiple action menus")?;
                        key("enter",window,cx);
                        self.overflow_probe_stage=3;
                        return Ok(false);
                    }
                    _ => {}
                }
                // Escape closes the Kit dropdown, not the underlying history.
                key("escape",window,cx);
                println!("PASS native overflow keyboard navigation builds 0 leaf/0 action menus initially, then exactly 1 leaf and 1 action for selected refs");
                require(!entity.read(cx).git_graph_compare_center,"Ref overflow propagated to commit click")?;
                fixture.verify_untouched()?;
                println!("PASS responsive Compare Modal and real Ref overflow hit target; Git unchanged");
            }
            92 => {
                entity.update(cx,|view,cx|{
                    view.unsplit_mixed_panes(cx);
                    view.right_sidebar_visible=false;
                    view.close_center_branch_compare(cx);
                    view.open_center_git_graph(cx);
                    view.git_center_graph_scroll.scroll_to_item(0,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
                window.resize(size(px(1600.),px(1000.)));
            }
            93 => {
                if view.git_history_loading{return Ok(false);}
                let clip=view.git_center_graph_scroll.0.borrow().base_handle.bounds();
                let Some([stripe,top,right,bottom])=head_outline(false,&fixture.target)else{return Ok(false);};
                let Some(header)=graph_date("header")else{return Ok(false);};
                let Some(date)=graph_date(&fixture.target)else{return Ok(false);};
                let Some(subject)=graph_subject(&fixture.target)else{return Ok(false);};
                let Some(header_column)=graph_subject("column:header")else{return Ok(false);};
                let Some(head_column)=graph_subject(&format!("column:{}",fixture.target))else{return Ok(false);};
                let Some(base_column)=graph_subject(&format!("column:{}",fixture.base))else{return Ok(false);};
                let Some(current_ref)=view.git_history.as_ref().and_then(|history|history.branches.iter().find(|branch|branch.current && !branch.remote))else{return Ok(false);};
                let label=if current_ref.name.starts_with("refs/"){format!("refs/heads/{}",current_ref.name)}else{current_ref.name.clone()};
                let Some(badge)=graph_subject(&format!("badge:{}:{label}",fixture.target))else{return Ok(false);};
                let Some((star,_,_))=favorite_star(false,&fixture.target,&label)else{return Ok(false);};
                require(badge.size.height>=px(23.) && badge.size.height<=px(27.),&format!("current branch pill outer box is not 24px: {badge:?}"))?;
                require(star.size.width>=px(19.) && star.size.height>=px(19.) && star.left()>=badge.left()-px(1.) && star.right()<=badge.right()+px(1.) && star.top()>=badge.top()-px(1.) && star.bottom()<=badge.bottom()+px(1.),&format!("favorite target clipped: star={star:?}, pill={badge:?}"))?;
                require(badge.left()>=head_column.left()-px(1.) && badge.right()<=head_column.right()+px(1.),"current branch pill escapes commit column")?;
                require(clip.size.width>=px(1100.),"wide Graph fixture did not expose integrated toolbar")?;
                let Some((compare,true))=review_action("graph-toolbar-compare")else{return Ok(false);};
                let Some(title)=native_git_compare_viewport::smoke_toolbar_bounds("graph-header","title")else{return Ok(false);};
                let Some(refresh)=native_git_compare_viewport::smoke_toolbar_bounds("graph-header","refresh")else{return Ok(false);};
                let Some(close)=native_git_compare_viewport::smoke_toolbar_bounds("graph-header","close")else{return Ok(false);};
                let center_y=|bounds:gpui::Bounds<gpui::Pixels>|bounds.top()+bounds.size.height/2.;
                require((f32::from(center_y(title)-center_y(compare))).abs()<=1.6 && (f32::from(center_y(refresh)-center_y(compare))).abs()<=1.6,&format!("wide Graph toolbar not aligned: title={title:?}, compare={compare:?}, refresh={refresh:?}"))?;
                require(title.right()<=compare.left()+px(1.) && compare.right()<=refresh.left()+px(1.) && refresh.right()<=close.left()+px(1.),"wide title/Compare/Refresh/Close targets overlap")?;
                require(refresh.size.width>=px(29.) && refresh.size.height>=px(29.) && close.size.width>=px(29.),"header action below Classic 30px target")?;
                println!("PASS native wide Graph integrated title/Compare/Refresh/Close, Compare {}x{}px, refresh {}x{}px",f32::from(compare.size.width),f32::from(compare.size.height),f32::from(refresh.size.width),f32::from(refresh.size.height));
                require((f32::from(header_column.left()-head_column.left())).abs()<=1.6 && (f32::from(head_column.left()-base_column.left())).abs()<=1.6,"Graph header/HEAD/normal commit columns are misaligned")?;
                require((f32::from(header_column.right()-head_column.right())).abs()<=1.6,"Graph commit-column trailing edges are misaligned")?;
                require((f32::from(stripe.size.width)-3.).abs()<=1. && (f32::from(stripe.size.height)-28.).abs()<=1.,"HEAD stripe changed row height or width")?;
                require(head_outline(false,&fixture.base).is_none(),"non-HEAD commit has HEAD outline")?;
                require(top.size.width>px(600.) && (f32::from(top.size.height)-1.).abs()<=0.5 && (f32::from(right.size.width)-1.).abs()<=0.5,"HEAD outline does not span native row")?;
                require((f32::from(top.left()-stripe.right())).abs()<=0.5 && (f32::from(bottom.bottom()-stripe.bottom())).abs()<=0.5 && (f32::from(right.right()-top.right())).abs()<=0.5,"HEAD outline edges are disconnected")?;
                require((f32::from(header.right()-date.right())).abs()<=1.6,"date value and header trailing edges are misaligned")?;
                let row_center=stripe.top()+stripe.size.height/2.;
                require((f32::from(subject.top()+subject.size.height/2.-row_center)).abs()<=1.6 && (f32::from(date.top()+date.size.height/2.-row_center)).abs()<=1.6,&format!("text line centers misaligned: subject={subject:?}, date={date:?}, row={stripe:?}"))?;
                require((f32::from(subject.size.height)-16.).abs()<=1.6 && (f32::from(date.size.height)-14.).abs()<=1.6,&format!("explicit text line heights not applied: subject={subject:?}, date={date:?}"))?;
                println!("PASS native text line heights {} / {}px, both centered in 28px commit row",f32::from(subject.size.height),f32::from(date.size.height));
                fixture.verify_untouched()?;
                println!("PASS native HEAD accent {}x{}px, current Ref pill {}x{}px, favorite hit target {}x{}px, full outline, commit-column and date alignment at {}px Graph width; Git unchanged",f32::from(stripe.size.width),f32::from(stripe.size.height),f32::from(badge.size.width),f32::from(badge.size.height),f32::from(star.size.width),f32::from(star.size.height),f32::from(clip.size.width));
            }
            94 => {
                if view.git_history_loading{return Ok(false);}
                let Some(row)=view.git_history.as_ref().and_then(|history|history.branches.iter().find(|branch|branch.current&&!branch.remote))else{return Ok(false);};
                let label=if row.name.starts_with("refs/"){format!("refs/heads/{}",row.name)}else{row.name.clone()};
                let Some(badge)=graph_subject(&format!("badge:{}:{label}",fixture.target))else{return Ok(false);};
                right_click(gpui::point(badge.right()-px(6.),badge.top()+badge.size.height/2.),window,cx);
            }
            95 => {
                // Show history, Compare with Branch, Pull Current Branch.
                // The Host has been stopped, so the favorite action is disabled.
                key("down",window,cx);
                key("down",window,cx);
                key("down",window,cx);
                key("enter",window,cx);
            }
            96 => {
                require(window.has_active_dialog(cx),"current branch Ref menu did not open Pull confirmation")?;
                if !review_action("ref-current-pull-confirm").is_some_and(|(_,enabled)|enabled){return Ok(false);}
                entity.update(cx,|view,cx|view.refresh_git_history(cx));
            }
            97 => {
                if !click_review("ref-current-pull-confirm",false,window,cx)?{return Ok(false);}
                require(window.has_active_dialog(cx),"stale current-branch Pull closed its review")?;
                if !click_review("ref-cancel",true,window,cx)?{return Ok(false);}
            }
            98 => {
                require(!window.has_active_dialog(cx),"cancel current branch Pull did not dismiss modal")?;
                require(!entity.read(cx).git_action_busy,"cancel or stale current Pull dispatched a Git action")?;
                fixture.verify_untouched()?;
                println!("PASS actual current branch Ref menu opens Pull confirmation, stale review disabled, cancel leaves Git unchanged");
            }
            99 => {
                if view.git_history_loading {return Ok(false);}
                let head=current_range_head(view).ok_or("missing current branch")?;
                entity.update(cx,|view,cx|{
                    assert!(view.open_branch_range_tab("refs/heads/fixture-base".into(),head,None,cx));
                    self.range_first=view.active_branch_range_tab.unwrap();
                });
            }
            100 => {
                let Some(state)=range_state(view,self.range_first)else{return Ok(false);};
                let Some(tab)=view.git_branch_range_tabs.iter().find(|tab|tab.instance==self.range_first)else{return Ok(false);};
                if tab.smoke_file_filter().smoke_indices()!=vec![0,1]{return Ok(false);}
                require(state.selected==0 && state.snapshot.files.iter().all(|file|file.status=="M"),"unexpected filter fixture")?;
                self.range_cached_patch=Some(state.patch.clone());
                click_toolbar(&format!("range-files-filter-{}",self.range_first),"status",window,cx)?;
            }
            101 => {
                key("down",window,cx);key("down",window,cx);key("enter",window,cx);
            }
            102 => {
                use native_compared_file_ui::ComparedFileStatus as S;
                let Some(tab)=view.git_branch_range_tabs.iter().find(|tab|tab.instance==self.range_first)else{return Ok(false);};
                let filter=tab.smoke_file_filter();
                if filter.status.get()!=S::Added || !filter.smoke_indices().is_empty(){return Ok(false);}
                let Some(state)=range_state(view,self.range_first)else{return Ok(false);};
                require(state.selected==0 && self.range_cached_patch.as_ref().is_some_and(|patch|Arc::ptr_eq(patch,&state.patch)),"filtering changed the selected patch")?;
                click_toolbar(&format!("range-files-filter-{}",self.range_first),"status",window,cx)?;
            }
            103 => {
                key("down",window,cx);key("down",window,cx);key("down",window,cx);key("enter",window,cx);
            }
            104 => {
                use native_compared_file_ui::ComparedFileStatus as S;
                let Some(tab)=view.git_branch_range_tabs.iter().find(|tab|tab.instance==self.range_first)else{return Ok(false);};
                let filter=tab.smoke_file_filter();
                if filter.status.get()!=S::Modified || filter.smoke_indices()!=vec![0,1]{return Ok(false);}
                click_toolbar(&format!("range-files-filter-{}",self.range_first),"search",window,cx)?;
                for letter in ["s","m","a","l","l"]{key(letter,window,cx);}
            }
            105 => {
                let Some(tab)=view.git_branch_range_tabs.iter().find(|tab|tab.instance==self.range_first)else{return Ok(false);};
                let filter=tab.smoke_file_filter();
                if filter.input.read(cx).query()!="small" || filter.smoke_indices()!=vec![1]{return Ok(false);}
                let Some(state)=range_state(view,self.range_first)else{return Ok(false);};
                require(state.selected==0,"query changed the selected patch")?;
                let bounds=state.files_scroll.0.borrow().base_handle.bounds();
                if bounds.size.height<px(28.){return Ok(false);}
                click(gpui::point(bounds.left()+px(30.),bounds.top()+px(14.)),window,cx);
            }
            106 => {
                let Some(state)=range_state(view,self.range_first)else{return Ok(false);};
                if state.selected!=1{return Ok(false);}
                require(state.snapshot.files[state.selected].display_path().contains("b-small"),"filtered row selected wrong snapshot index")?;
                fixture.verify_untouched()?;
                println!("PASS actual pinned Branch Compare status and filename filter, empty result keeps patch, filtered row opens exact file");
                entity.update(cx,|view,cx|{
                    view.close_mixed_tab(&WorkbenchTabIdentity::GitBranchCompare(self.range_first),cx);
                    view.open_center_git_graph(cx);
                    view.compare_git_graph_center_branch("fixture-base".into(),CompareDirection::CurrentToSelected,view.workspace_generation,cx);
                });
            }
            107 => {
                if !ready(view,0) || view.git_history_loading{return Ok(false);}
                click_toolbar("graph-mode","picker",window,cx)?;
            }
            108 => {
                let Some(picker)=view.git_committed_file_picker.clone()else{return Ok(false);};
                if picker.smoke_selection()!=(Some(0),2){return Ok(false);}
                click_toolbar("committed-file-picker","status",window,cx)?;
            }
            109 => {
                key("down",window,cx);key("down",window,cx);key("enter",window,cx);
            }
            110 => {
                let Some(picker)=view.git_committed_file_picker.clone()else{return Ok(false);};
                if picker.smoke_selection()!=(None,0){return Ok(false);}
                click_toolbar("committed-file-picker","status",window,cx)?;
            }
            111 => {
                key("down",window,cx);key("down",window,cx);key("down",window,cx);key("enter",window,cx);
            }
            112 => {
                let Some(picker)=view.git_committed_file_picker.clone()else{return Ok(false);};
                if picker.smoke_selection()!=(Some(0),2){return Ok(false);}
                click_toolbar("committed-file-picker","search",window,cx)?;
                for letter in ["s","m","a","l","l"]{key(letter,window,cx);}
            }
            113 => {
                let Some(picker)=view.git_committed_file_picker.clone()else{return Ok(false);};
                if picker.smoke_selection()!=(Some(1),1){return Ok(false);}
                // The current comparison is unchanged until an explicit selection.
                require(ready(view,0),"modal filter changed the selected file")?;
                key("escape",window,cx);
                fixture.verify_untouched()?;
                println!("PASS actual wide Graph file picker status plus search, no matches and Escape preserve current patch and Git");
            }
            114 => {
                require(!window.has_active_dialog(cx),"file picker did not close")?;
                entity.update(cx,|view,cx|{
                    view.close_center_git_graph(cx);
                    view.right_sidebar_visible=true;
                    view.right_sidebar_view=RightSidebarView::Git;
                    view.git_history_sidebar_open=true;
                    view.git_history_open=true;
                    view.git_history_options.selected_ref=None;
                    view.git_history_options.all_branches=true;
                    view.git_history_options.max_commits=96;
                    view.git_graph_search_input.update(cx,|input,cx|input.clear(cx));
                    view.refresh_git_history(cx);
                    view.git_sidebar_commit_scroll.scroll_to_item_strict(0,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
                window.resize(size(px(1600.),px(1200.)));
            }
            115 => {
                if view.git_history_loading || view.git_loading{return Ok(false);}
                let Some([stripe,_,_,_])=head_outline(true,&fixture.target)else{return Ok(false);};
                let clip=view.git_sidebar_commit_scroll.0.borrow().base_handle.bounds();
                if stripe.top()<clip.top() || stripe.bottom()>clip.bottom()+px(1.){return Ok(false);}
                click(gpui::point(clip.left()+clip.size.width/2.,stripe.top()+px(9.)),window,cx);
            }
            116 => {
                let inspector=&view.git_sidebar_commit_inspector;
                let Some(entry)=inspector.entry(&fixture.target)else{return Ok(false);};
                let Some(result)=entry.result.as_ref()else{return Ok(false);};
                let snapshot=result.as_ref().map_err(|error|format!("sidebar target inventory failed: {error}"))?;
                require(snapshot.comparison.target_oid==fixture.target && snapshot.comparison.files.len()==2,"sidebar inspector inventory is not exact target commit")?;
                use alera_gpui_desktop::git_branch_compare::CommitFileLineStats;
                require(snapshot.stats.as_slice()==[Some(CommitFileLineStats{additions:4,deletions:4}),Some(CommitFileLineStats{additions:1,deletions:1})],"sidebar line statistics differ from actual committed changes")?;
                require(!view.git_history_tab_open && !view.git_graph_compare_center,"expanding sidebar commit unexpectedly opened center graph")?;
                let base=graph_subject(&format!("sidebar-subject:{}",fixture.base));
                let clip=view.git_sidebar_commit_scroll.0.borrow().base_handle.bounds();
                if let Some(base)=base.filter(|bounds|bounds.size.width>px(4.) && bounds.size.height>px(4.) && bounds.top()>=clip.top() && bounds.bottom()<=clip.bottom()+px(1.)){
                    click(gpui::point(base.left()+base.size.width/2.,base.top()+base.size.height/2.),window,cx);
                } else {
                    if self.waited%20==0{println!("SIDEBAR_MULTI base={base:?}, clip={clip:?}");}
                    entity.update(cx,|view,cx|{
                        view.git_sidebar_commit_scroll.scroll_to_item_strict(4,gpui::ScrollStrategy::Top);
                        cx.notify();
                    });
                    return Ok(false);
                }
            }
            117 => {
                let inspector=&view.git_sidebar_commit_inspector;
                let Some(entry)=inspector.entry(&fixture.base)else{return Ok(false);};
                let Some(result)=entry.result.as_ref()else{return Ok(false);};
                let snapshot=result.as_ref().map_err(|error|format!("sidebar base inventory failed: {error}"))?;
                require(inspector.expanded(&fixture.target),"opening second commit collapsed first")?;
                self.sidebar_cached_comparison=inspector.entry(&fixture.target).and_then(|entry|entry.result.as_ref()?.as_ref().ok()).map(|snapshot|snapshot.comparison.clone());
                require(self.sidebar_cached_comparison.is_some(),"target snapshot not ready before collapse")?;
                require(snapshot.comparison.target_oid==fixture.base && snapshot.stats.len()==2,"root commit inventory or stats missing")?;
                require(snapshot.stats.iter().all(|stat|stat.is_some_and(|stat|stat.additions>0 && stat.deletions==0)),"root statistics did not use empty parent")?;
                let clip=view.git_sidebar_commit_scroll.0.borrow().base_handle.bounds();
                let target=graph_subject(&format!("sidebar-subject:{}",fixture.target));
                if let Some(target)=target.filter(|bounds|bounds.size.width>px(4.) && bounds.size.height>px(4.) && bounds.top()>=clip.top() && bounds.bottom()<=clip.bottom()+px(1.)){
                    click(gpui::point(target.left()+target.size.width/2.,target.top()+target.size.height/2.),window,cx);
                }else{
                    entity.update(cx,|view,cx|{
                        view.git_sidebar_commit_scroll.scroll_to_item_strict(0,gpui::ScrollStrategy::Top);
                        cx.notify();
                    });
                    return Ok(false);
                }
            }
            118 => {
                let inspector=&view.git_sidebar_commit_inspector;
                require(!inspector.expanded(&fixture.target) && inspector.expanded(&fixture.base),"collapsing one commit also collapsed the other")?;
                let Some(target)=graph_subject(&format!("sidebar-subject:{}",fixture.target))else{return Ok(false);};
                click(gpui::point(target.left()+target.size.width/2.,target.top()+target.size.height/2.),window,cx);
            }
            119 => {
                let inspector=&view.git_sidebar_commit_inspector;
                let Some(entry)=inspector.entry(&fixture.target)else{return Ok(false);};
                let Some(Ok(snapshot))=entry.result.as_ref()else{return Ok(false);};
                require(inspector.expanded(&fixture.base),"reopening first commit dropped second")?;
                require(self.sidebar_cached_comparison.as_ref().is_some_and(|previous|Arc::ptr_eq(previous,&snapshot.comparison)),"reopening re-discovered immutable commit instead of reusing snapshot")?;
                require(snapshot.comparison.files[1].display_path().contains("b-small"),"sidebar second file mismatch")?;
                println!("PASS native sidebar collapse/reopen reuses the exact committed inventory and line statistics");
                let bounds=entry.scroll.0.borrow().base_handle.bounds();
                let row_height=px(native_compared_file_ui::COMPARED_FILE_ROW_HEIGHT);
                if bounds.size.height+px(1.)<row_height*2.{return Ok(false);}
                click(gpui::point(bounds.left()+px(40.),bounds.top()+row_height*1.5),window,cx);
            }
            120 => {
                if !ready(view,1){return Ok(false);}
                let snapshot=view.git_branch_comparison.as_ref().ok_or("sidebar comparison missing")?;
                require(snapshot.target_oid==fixture.target && snapshot.files[1].display_path().contains("b-small"),"sidebar file opened wrong commit or index")?;
                require(view.git_sidebar_commit_inspector.expanded(&fixture.base),"explicit file navigation discarded other expanded commit")?;
                fixture.verify_untouched()?;
                println!("PASS native multiple sidebar commit expansions, independent collapse and exact line statistics; second-file navigation leaves Git unchanged");
            }
            121 => {
                let Some(entry)=view.git_sidebar_commit_inspector.entry(&fixture.target)else{return Ok(false);};
                let Some(Ok(snapshot))=entry.result.as_ref()else{return Ok(false);};
                require(snapshot.comparison.target_oid==fixture.target && ready(view,1),"sidebar inspection replaced active comparison")?;
                let Some(button)=graph_subject(&format!("sidebar-open-all:{}",fixture.target))else{return Ok(false);};
                click(gpui::point(button.left()+button.size.width/2.,button.top()+button.size.height/2.),window,cx);
            }
            122 => {
                if !ready(view,0){return Ok(false);}
                require(view.git_branch_comparison.as_ref().is_some_and(|snapshot|snapshot.target_oid==fixture.target),"Open All Changes picked wrong snapshot")?;
                require(view.git_sidebar_commit_inspector.expanded(&fixture.base),"Open All Changes lost independent commit expansion")?;
                fixture.verify_untouched()?;
                println!("PASS native sidebar Open All Changes reuses exact snapshot and preserves other expanded commit");
            }
            123 => {
                require(view.git_sidebar_commit_inspector.expanded(&fixture.target) && view.git_sidebar_commit_inspector.expanded(&fixture.base),"expanded panels missing before history refresh")?;
                entity.update(cx,|view,cx|view.refresh_git_history(cx));
            }
            124 => {
                if view.git_history_loading{return Ok(false);}
                let inspector=&view.git_sidebar_commit_inspector;
                let Some(entry)=inspector.entry(&fixture.target)else{return Err("history refresh discarded target expansion".into());};
                let Some(Ok(snapshot))=entry.result.as_ref()else{return Err("history refresh discarded ready inventory".into());};
                require(entry.key.history_request==view.git_history_request && inspector.expanded(&fixture.base),"history refresh did not retain both visible commit expansions")?;
                require(self.sidebar_cached_comparison.as_ref().is_some_and(|previous|Arc::ptr_eq(previous,&snapshot.comparison)),"history refresh recomputed immutable inventory")?;
                require(ready(view,0),"history refresh discarded active committed comparison")?;
                fixture.verify_untouched()?;
                self.sidebar_cached_comparison=None;
                println!("PASS native same-repository history refresh preserves expanded commits and cached inventory without Git writes");
            }
            125 => {
                // A second real repository with the same branch name as the
                // parent but distinct objects, paths, index and dirty content.
                let nested=fixture.root.join("scoped-parity");
                std::fs::create_dir_all(&nested).map_err(|e|e.to_string())?;
                let repo=git2::Repository::init(&nested).map_err(|e|e.to_string())?;
                repo.config().map_err(|e|e.to_string())?.set_bool("core.autocrlf",false).map_err(|e|e.to_string())?;
                let sig=git2::Signature::now("Alera scoped smoke","smoke@example.invalid").map_err(|e|e.to_string())?;
                let make_tree=|bytes:&[u8]|->Result<git2::Tree<'_>,String>{
                    let mut builder=repo.treebuilder(None).map_err(|e|e.to_string())?;
                    builder.insert("nested-only.txt",repo.blob(bytes).map_err(|e|e.to_string())?,0o100644).map_err(|e|e.to_string())?;
                    repo.find_tree(builder.write().map_err(|e|e.to_string())?).map_err(|e|e.to_string())
                };
                let before=make_tree(b"old nested\n")?;
                let base=repo.commit(Some("HEAD"),&sig,&sig,"scoped base",&before,&[]).map_err(|e|e.to_string())?;
                let parent=repo.find_commit(base).map_err(|e|e.to_string())?;
                repo.branch("fixture-base",&parent,false).map_err(|e|e.to_string())?;
                let after=make_tree(b"new nested\n")?;
                repo.commit(Some("HEAD"),&sig,&sig,"scoped target",&after,&[&parent]).map_err(|e|e.to_string())?;
                let mut index=repo.index().map_err(|e|e.to_string())?;
                index.read_tree(&after).map_err(|e|e.to_string())?;
                index.write().map_err(|e|e.to_string())?;
                std::fs::write(nested.join("nested-only.txt"),b"dirty nested sentinel\n").map_err(|e|e.to_string())?;
                repo.remote("origin","https://example.invalid/never-fetch.git").map_err(|e|e.to_string())?;
                repo.reference("refs/remotes/origin/fixture-base",base,false,"scoped smoke").map_err(|e|e.to_string())?;
                entity.update(cx,|view,cx|{
                    view.close_center_git_graph(cx);
                    view.right_sidebar_visible=true;
                    view.right_sidebar_view=RightSidebarView::Git;
                    view.git_history_sidebar_open=true;
                    view.git_history_open=true;
                    view.git_history_options.git_diff_root=Some("scoped-parity".into());
                    view.git_history_options.file_path=None;
                    view.git_history_options.selected_ref=Some("refs/heads/fixture-base".into());
                    view.git_history_options.all_branches=true;
                    view.git_history_options.favorites_only=false;
                    view.refresh_git_history(cx);
                    view.git_sidebar_commit_scroll.scroll_to_item_strict(0,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
            }
            126 => {
                if view.git_history_loading{return Ok(false);}
                let repo=git2::Repository::open(fixture.root.join("scoped-parity")).map_err(|e|e.to_string())?;
                let base=repo.refname_to_id("refs/heads/fixture-base").map_err(|e|e.to_string())?.to_string();
                require(view.git_history.as_ref().is_some_and(|h|h.repository_relative_root==Some(Some("scoped-parity".into())) && h.commits.iter().any(|c|c.oid==base)),"scoped history did not resolve nested repository")?;
                let Some(badge)=sidebar_badge(&base,"fixture-base")else{return Ok(false);};
                let clip=view.git_sidebar_commit_scroll.0.borrow().base_handle.bounds();
                let pos=gpui::point(badge.left()+px(5.),badge.top()+badge.size.height/2.);
                if pos.y<clip.top() || pos.y>=clip.bottom(){return Ok(false);}
                right_click(pos,window,cx);
            }
            127 => {
                // Offline favorite entry is disabled; enabled actions are
                // Show history, Compare with Branch, Compare Files with Current Branch.
                key("down",window,cx);key("down",window,cx);key("down",window,cx);key("enter",window,cx);
            }
            128 => {
                if !ready(view,0){return Ok(false);}
                let nested=dunce::canonicalize(fixture.root.join("scoped-parity")).map_err(|e|e.to_string())?;
                let repo=git2::Repository::open(&nested).map_err(|e|e.to_string())?;
                let base=repo.refname_to_id("refs/heads/fixture-base").map_err(|e|e.to_string())?.to_string();
                let head=repo.head().map_err(|e|e.to_string())?.target().ok_or("nested HEAD absent")?.to_string();
                let snapshot=view.git_branch_comparison.as_ref().ok_or("nested local comparison missing")?;
                require(view.git_branch_comparison_root.as_ref()==Some(&nested),"nested local comparison used parent repository")?;
                require(snapshot.basis==alera_gpui_desktop::git_branch_compare::ComparisonBasis::BranchTips && snapshot.source_oid==head && snapshot.target_oid==base && snapshot.files.len()==1 && snapshot.files[0].display_path()=="nested-only.txt","nested local comparison selected wrong tips or files")?;
                require(view.git_history_tab_open,"sidebar comparison did not open Graph")?;
                fixture.verify_untouched()?;
                println!("PASS actual nested Ref context menu compares same-named branch only within scoped repository");
                entity.update(cx,|view,cx|view.compare_git_graph_center_branch("fixture-base".into(),CompareDirection::SelectedToCurrent,view.workspace_generation,cx));
            }
            129 => {
                if !ready(view,0){return Ok(false);}
                let nested=dunce::canonicalize(fixture.root.join("scoped-parity")).map_err(|e|e.to_string())?;
                let repo=git2::Repository::open(&nested).map_err(|e|e.to_string())?;
                let base=repo.refname_to_id("refs/heads/fixture-base").map_err(|e|e.to_string())?.to_string();
                let head=repo.head().map_err(|e|e.to_string())?.target().ok_or("nested HEAD absent")?.to_string();
                let snapshot=view.git_branch_comparison.as_ref().ok_or("nested reverse comparison missing")?;
                require(view.git_branch_comparison_root.as_ref()==Some(&nested) && snapshot.source_oid==base && snapshot.target_oid==head,"reverse comparison changed repository or tips")?;
                let Some(row)=view.git_history.as_ref().and_then(|history|history.branches.iter().find(|row|row.remote && row.name=="origin/fixture-base"))else{return Ok(false);};
                let target=GraphRefTarget::branch(view,row);
                entity.update(cx,|view,cx|view.compare_graph_ref_with_current(&target,cx));
            }
            130 => {
                if !ready(view,0){return Ok(false);}
                let nested=dunce::canonicalize(fixture.root.join("scoped-parity")).map_err(|e|e.to_string())?;
                let repo=git2::Repository::open(&nested).map_err(|e|e.to_string())?;
                let base=repo.refname_to_id("refs/remotes/origin/fixture-base").map_err(|e|e.to_string())?.to_string();
                let snapshot=view.git_branch_comparison.as_ref().ok_or("nested remote comparison missing")?;
                require(view.git_branch_comparison_root.as_ref()==Some(&nested) && snapshot.target_oid==base && snapshot.selected_branch=="refs/remotes/origin/fixture-base","remote comparison resolved wrong repository or ref")?;
                fixture.verify_untouched()?;
                println!("PASS nested reverse and exact remote-tracking Ref comparisons, without fetch");
                entity.update(cx,|view,cx|{
                    view.close_center_git_graph(cx);
                    view.git_history_options.selected_ref=None;
                    view.refresh_git_history(cx);
                    view.git_sidebar_commit_scroll.scroll_to_item_strict(0,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
            }
            131 => {
                if view.git_history_loading{return Ok(false);}
                let repo=git2::Repository::open(fixture.root.join("scoped-parity")).map_err(|e|e.to_string())?;
                let head=repo.head().map_err(|e|e.to_string())?.target().ok_or("nested HEAD absent")?.to_string();
                let Some(subject)=graph_subject(&format!("sidebar-subject:{head}"))else{return Ok(false);};
                let clip=view.git_sidebar_commit_scroll.0.borrow().base_handle.bounds();
                if subject.top()<clip.top() || subject.bottom()>clip.bottom()+px(1.){return Ok(false);}
                right_click(gpui::point(subject.left()+subject.size.width/2.,subject.top()+subject.size.height/2.),window,cx);
            }
            132 => {key("down",window,cx);key("enter",window,cx);}
            133 => {
                if !ready(view,0){return Ok(false);}
                let nested=dunce::canonicalize(fixture.root.join("scoped-parity")).map_err(|e|e.to_string())?;
                let repo=git2::Repository::open(&nested).map_err(|e|e.to_string())?;
                let head=repo.head().map_err(|e|e.to_string())?.target().ok_or("nested HEAD absent")?.to_string();
                let snapshot=view.git_branch_comparison.as_ref().ok_or("nested commit preview missing")?;
                require(view.git_branch_comparison_root.as_ref()==Some(&nested) && snapshot.target_oid==head && snapshot.basis==alera_gpui_desktop::git_branch_compare::ComparisonBasis::CommitParent && snapshot.files[0].display_path()=="nested-only.txt","sidebar commit context preview used wrong scope or inventory")?;
                require(view.git_history_tab_open,"scoped commit preview did not open shared navigator")?;
                println!("PASS actual nested sidebar commit context menu opens exact immutable file navigator");
                entity.update(cx,|view,cx|{
                    view.compare_git_graph_center_branch("fixture-base".into(),CompareDirection::CurrentToSelected,view.workspace_generation,cx);
                    view.git_history_options.git_diff_root=None;
                    view.git_history_options.selected_ref=None;
                    view.refresh_git_history(cx);
                    cx.notify();
                });
            }
            134 => {
                if view.git_history_loading || !view.git_comparison_discovery.is_idle(){return Ok(false);}
                require(!view.git_graph_compare_center && view.git_branch_comparison.is_none() && view.git_branch_comparison_root.is_none(),"old scoped comparison survived repository switch")?;
                require(view.git_history.as_ref().is_some_and(|h|h.repository_relative_root==Some(None)),"scope switch did not restore parent history")?;
                let nested=fixture.root.join("scoped-parity");
                let repo=git2::Repository::open(&nested).map_err(|e|e.to_string())?;
                let head=repo.head().map_err(|e|e.to_string())?.peel_to_commit().map_err(|e|e.to_string())?;
                require(head.summary().ok().flatten()==Some("scoped target"),"nested HEAD changed")?;
                let tree=head.tree().map_err(|e|e.to_string())?;
                let blob=tree.get_name("nested-only.txt").ok_or("nested committed file absent")?.id();
                require(repo.index().map_err(|e|e.to_string())?.get_path(Path::new("nested-only.txt"),0).is_some_and(|entry|entry.id==blob),"nested index changed")?;
                require(std::fs::read(nested.join("nested-only.txt")).map_err(|e|e.to_string())?==b"dirty nested sentinel\n","nested worktree bytes changed")?;
                fixture.verify_untouched()?;
                println!("PASS scope switch retires in-flight comparison; both repositories' HEAD, index and dirty files unchanged");
            }
            135 => {
                entity.update(cx,|view,cx|{
                    view.close_center_git_graph(cx);
                    view.git_history_options.git_diff_root=Some("scoped-parity".into());
                    view.git_history_options.selected_ref=None;
                    view.git_history_options.all_branches=true;
                    view.git_history_sidebar_open=true;
                    view.git_history_open=true;
                    view.refresh_git_history(cx);
                    view.git_sidebar_commit_scroll.scroll_to_item_strict(0,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
            }
            136 => {
                if view.git_history_loading{return Ok(false);}
                let repo=git2::Repository::open(fixture.root.join("scoped-parity")).map_err(|e|e.to_string())?;
                let head=repo.head().map_err(|e|e.to_string())?.target().ok_or("nested HEAD absent")?.to_string();
                let Some(subject)=graph_subject(&format!("sidebar-subject:{head}"))else{return Ok(false);};
                let clip=view.git_sidebar_commit_scroll.0.borrow().base_handle.bounds();
                if subject.top()<clip.top() || subject.bottom()>clip.bottom()+px(1.){return Ok(false);}
                right_click(gpui::point(subject.left()+subject.size.width/2.,subject.top()+subject.size.height/2.),window,cx);
            }
            137 => {
                // Actual scoped commit menu: Preview, Create Branch.
                key("down",window,cx);key("down",window,cx);key("enter",window,cx);
            }
            138 => {
                require(window.has_active_dialog(cx),"scoped Create Branch menu did not open review")?;
                if !review_action("named-confirm").is_some_and(|(_,enabled)|!enabled){return Ok(false);}
                let Some(bounds)=graph_subject("graph-named-input")else{return Ok(false);};
                click(gpui::point(bounds.left()+bounds.size.width/2.,bounds.top()+bounds.size.height/2.),window,cx);
            }
            139 => {
                if self.waited==0{
                    for letter in ["s","c","o","p","e","d","b","r","a","n","c","h"]{key(letter,window,cx);}
                    return Ok(false);
                }
                if !click_review("named-confirm",true,window,cx)?{return Ok(false);}
            }
            140 => {
                if view.git_action_busy || view.git_history_loading{return Ok(false);}
                let repo=git2::Repository::open(fixture.root.join("scoped-parity")).map_err(|e|e.to_string())?;
                let head=repo.head().map_err(|e|e.to_string())?.target().ok_or("nested HEAD absent")?;
                require(repo.refname_to_id("refs/heads/scopedbranch").ok()==Some(head),&format!("scoped branch creation failed: {}",view.git_action_status))?;
                require(fixture_repo(fixture)?.find_reference("refs/heads/scopedbranch").is_err(),"scoped branch leaked to root")?;
                let Some(subject)=graph_subject(&format!("sidebar-subject:{head}"))else{return Ok(false);};
                let clip=view.git_sidebar_commit_scroll.0.borrow().base_handle.bounds();
                require(!window.has_active_dialog(cx),"scoped branch review did not close")?;
                fixture.verify_untouched()?;
                println!("PASS actual nested commit Create Branch menu and named Modal write only reviewed repository");
                if subject.top()<clip.top() || subject.bottom()>clip.bottom()+px(1.){return Ok(false);}
                right_click(gpui::point(subject.left()+subject.size.width/2.,subject.top()+subject.size.height/2.),window,cx);
            }
            141 => {
                key("down",window,cx);key("down",window,cx);key("down",window,cx);key("enter",window,cx);
            }
            142 => {
                require(window.has_active_dialog(cx),"scoped lightweight tag menu did not open review")?;
                if !review_action("named-confirm").is_some_and(|(_,enabled)|!enabled){return Ok(false);}
                let Some(bounds)=graph_subject("graph-named-input")else{return Ok(false);};
                click(gpui::point(bounds.left()+bounds.size.width/2.,bounds.top()+bounds.size.height/2.),window,cx);
            }
            143 => {
                if self.waited==0{
                    for letter in ["s","c","o","p","e","d","t","a","g"]{key(letter,window,cx);}
                    return Ok(false);
                }
                if !click_review("named-confirm",true,window,cx)?{return Ok(false);}
            }
            144 => {
                if view.git_action_busy || view.git_history_loading{return Ok(false);}
                let nested=fixture.root.join("scoped-parity");
                let repo=git2::Repository::open(&nested).map_err(|e|e.to_string())?;
                let head=repo.head().map_err(|e|e.to_string())?.peel_to_commit().map_err(|e|e.to_string())?;
                require(repo.refname_to_id("refs/tags/scopedtag").ok()==Some(head.id()),&format!("scoped tag creation failed: {}",view.git_action_status))?;
                require(fixture_repo(fixture)?.find_reference("refs/tags/scopedtag").is_err(),"scoped tag leaked to root")?;
                require(head.summary().ok().flatten()==Some("scoped target"),"nested HEAD changed by named operation")?;
                let tree=head.tree().map_err(|e|e.to_string())?;
                let blob=tree.get_name("nested-only.txt").ok_or("nested committed file absent")?.id();
                require(repo.index().map_err(|e|e.to_string())?.get_path(Path::new("nested-only.txt"),0).is_some_and(|entry|entry.id==blob),"nested index changed")?;
                require(std::fs::read(nested.join("nested-only.txt")).map_err(|e|e.to_string())?==b"dirty nested sentinel\n","nested working file changed")?;
                fixture.verify_untouched()?;
                println!("PASS actual nested lightweight Tag menu; both HEADs, indexes and dirty files unchanged");
                let oid=head.id().to_string();
                entity.update(cx,|view,cx|{
                    let target=GraphCommitTarget::commit(view,oid,"Scoped stale review".into());
                    view.open_graph_named_dialog(target,GitGraphNamedOperation::Branch,window,cx);
                });
            }
            145 => {
                if !review_action("named-confirm").is_some_and(|(_,enabled)|!enabled){return Ok(false);}
                let Some(bounds)=graph_subject("graph-named-input")else{return Ok(false);};
                click(gpui::point(bounds.left()+bounds.size.width/2.,bounds.top()+bounds.size.height/2.),window,cx);
            }
            146 => {
                if self.waited==0{
                    for letter in ["s","t","a","l","e","s","c","o","p","e"]{key(letter,window,cx);}
                    return Ok(false);
                }
                if !review_action("named-confirm").is_some_and(|(_,enabled)|enabled){return Ok(false);}
                entity.update(cx,|view,cx|{
                    view.git_history_options.git_diff_root=None;
                    view.refresh_git_history(cx);
                    cx.notify();
                });
            }
            147 => {
                if view.git_history_loading{return Ok(false);}
                if !click_review("named-confirm",false,window,cx)?{return Ok(false);}
                require(window.has_active_dialog(cx),"stale scoped review submitted")?;
                require(!entity.read(cx).git_action_busy,"stale scoped review started Git writer")?;
                let repo=git2::Repository::open(fixture.root.join("scoped-parity")).map_err(|e|e.to_string())?;
                require(repo.find_reference("refs/heads/stalescope").is_err() && fixture_repo(fixture)?.find_reference("refs/heads/stalescope").is_err(),"stale review wrote a branch")?;
                key("escape",window,cx);
                fixture.verify_untouched()?;
                println!("PASS stale scoped named review disabled after switching Repository");
            }
            148 => {
                // A genuine octopus merge, not a synthetic graph row.
                let nested=fixture.root.join("dense-lanes");
                std::fs::create_dir_all(&nested).map_err(|e|e.to_string())?;
                let repo=git2::Repository::init(&nested).map_err(|e|e.to_string())?;
                let sig=git2::Signature::now("Dense Graph Fixture","fixture@example.invalid").map_err(|e|e.to_string())?;
                let blob=repo.blob(b"dense graph\n").map_err(|e|e.to_string())?;
                let mut builder=repo.treebuilder(None).map_err(|e|e.to_string())?;
                builder.insert("dense.txt",blob,0o100644).map_err(|e|e.to_string())?;
                let tree=repo.find_tree(builder.write().map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
                let base_id=repo.commit(Some("HEAD"),&sig,&sig,"dense root",&tree,&[]).map_err(|e|e.to_string())?;
                let base=repo.find_commit(base_id).map_err(|e|e.to_string())?;
                let mut parents=Vec::new();
                for index in 0..32 {
                    let message=format!("dense branch {index:02}");
                    let oid=repo.commit(None,&sig,&sig,&message,&tree,&[&base]).map_err(|e|e.to_string())?;
                    let parent=repo.find_commit(oid).map_err(|e|e.to_string())?;
                    repo.branch(&format!("dense-{index:02}"),&parent,false).map_err(|e|e.to_string())?;
                    parents.push(parent);
                }
                let refs=parents.iter().collect::<Vec<_>>();
                let merge=repo.commit(None,&sig,&sig,"dense octopus merge",&tree,&refs).map_err(|e|e.to_string())?;
                let head_ref=repo.head().map_err(|e|e.to_string())?.name().map_err(|e|e.to_string())?.to_owned();
                repo.reference(&head_ref,merge,true,"fixture octopus merge").map_err(|e|e.to_string())?;
                let mut index=repo.index().map_err(|e|e.to_string())?;
                index.read_tree(&tree).map_err(|e|e.to_string())?;
                index.write().map_err(|e|e.to_string())?;
                std::fs::write(nested.join("dense.txt"),b"dense dirty sentinel\n").map_err(|e|e.to_string())?;
                entity.update(cx,|view,cx|{
                    view.close_center_git_graph(cx);
                    view.git_history_options.git_diff_root=Some("dense-lanes".into());
                    view.git_history_options.selected_ref=None;
                    view.git_history_options.file_path=None;
                    view.git_history_options.all_branches=true;
                    view.git_history_options.favorites_only=false;
                    view.git_history_options.merged_visibility=alera_gpui_desktop::git_history::GitMergedBranchVisibility::ShowAll;
                    view.git_history_options.max_commits=96;
                    view.git_history_sidebar_open=true;
                    view.git_history_open=true;
                    view.open_center_git_graph(cx);
                    view.refresh_git_history(cx);
                    view.git_center_graph_scroll.scroll_to_item_strict(0,gpui::ScrollStrategy::Top);
                    view.git_sidebar_commit_scroll.scroll_to_item_strict(0,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
                window.resize(size(px(1600.),px(1100.)));
            }
            149 => {
                if view.git_history_loading{return Ok(false);}
                let repo=git2::Repository::open(fixture.root.join("dense-lanes")).map_err(|e|e.to_string())?;
                let oid=repo.head().map_err(|e|e.to_string())?.target().ok_or("dense HEAD absent")?.to_string();
                let Some(cache)=view.git_graph_render_cache.as_ref()else{return Ok(false);};
                let graph=&cache.prepared;
                require(graph.lane_count==32 && graph.topology_error.is_none(),&format!("dense topology missing: lanes={}, error={:?}",graph.lane_count,graph.topology_error))?;
                require(cache.built_on!=std::thread::current().id() && cache.history_request==view.git_history_request && cache.workspace_generation==view.workspace_generation,"dense graph topology not prepared on background worker for current snapshot")?;
                let row=graph.rows.iter().find(|row|row.commit.oid==oid).ok_or("dense merge not present")?;
                let topology=row.topology.as_ref().ok_or("dense merge topology absent")?;
                require(topology.edges.len()==32 && topology.lane_colors_after.len()==32 && topology.node_line.is_empty() && topology.connector_line.is_empty(),"dense merge omitted parent rails or retained unused text")?;
                let Some(subject)=graph_subject(&oid)else{return Ok(false);};
                require(subject.size.width>px(32.),"wide graph lost commit subject")?;
                println!("PASS native 32-parent octopus Graph preserves all lanes and commit subject");
                window.resize(size(px(1100.),px(800.)));
            }
            150 => {
                let repo=git2::Repository::open(fixture.root.join("dense-lanes")).map_err(|e|e.to_string())?;
                let oid=repo.head().map_err(|e|e.to_string())?.target().ok_or("dense HEAD absent")?.to_string();
                let Some(cache)=view.git_graph_render_cache.as_ref()else{return Ok(false);};
                require(cache.prepared.lane_count==32 && cache.prepared.topology_error.is_none(),"narrow dense graph lost lanes")?;
                let Some(subject)=graph_subject(&oid)else{return Ok(false);};
                let Some(sidebar)=graph_subject(&format!("sidebar-subject:{oid}"))else{return Ok(false);};
                require(subject.size.width>px(24.) && sidebar.size.width>px(16.),"dense graph consumed commit subject")?;
                fixture.verify_untouched()?;
                require(std::fs::read(fixture.root.join("dense-lanes/dense.txt")).map_err(|e|e.to_string())?==b"dense dirty sentinel\n","dense Graph changed worktree bytes")?;
                println!("PASS narrow central Graph and sidebar render 32 exact lanes with readable commit columns");
                entity.update(cx,|view,cx|{
                    view.close_center_git_graph(cx);
                    view.git_history_options.git_diff_root=None;
                    view.refresh_git_history(cx);
                    cx.notify();
                });
            }
            151 => {
                if view.git_history_loading{return Ok(false);}
                require(view.git_history.as_ref().is_some_and(|history|history.repository_relative_root==Some(None)),"dense test scope did not return to root")?;
                fixture.verify_untouched()?;
            }
            152 => {
                let hidden=entity.update(cx,|view,cx|{
                    view.git_history_options.git_diff_root=Some("dense-lanes".into());
                    view.git_history_options.search_query=None;
                    view.refresh_git_history(cx);
                    let old_hidden=view.prepared_git_graph_for_filter("",false,cx).0.is_none();
                    view.git_history_options.git_diff_root=Some("scoped-parity".into());
                    view.refresh_git_history(cx);
                    view.git_history_options.git_diff_root=Some("dense-lanes".into());
                    view.git_history_options.search_query=Some("message:dense".into());
                    view.refresh_git_history(cx);
                    let sparse_hidden=view.prepared_git_graph_for_filter("",true,cx).0.is_none();
                    old_hidden && sparse_hidden
                });
                require(hidden,"history loading exposed stale or foreground-rebuilt rows")?;
            }
            153 => {
                if view.git_history_loading{return Ok(false);}
                let history=view.git_history.as_ref().ok_or("latest sparse history absent")?;
                let cache=view.git_graph_render_cache.as_ref().ok_or("latest sparse projection absent")?;
                require(history.repository_relative_root==Some(Some("dense-lanes".into())),"superseded repository history installed")?;
                require(cache.sparse_search && cache.history_request==view.git_history_request && cache.built_on!=std::thread::current().id(),"superseded graph cache installed or built on UI thread")?;
                require(!cache.prepared.rows.is_empty() && cache.prepared.rows.iter().all(|row|row.topology.is_none() && row.commit.subject.contains("dense")),"latest sparse projection mismatched requested history")?;
                println!("PASS native request burst atomically installs latest sparse history and background projection; stale rows hidden while loading");
                entity.update(cx,|view,cx|{
                    view.git_history_options.search_query=None;
                    view.refresh_git_history(cx);
                    cx.notify();
                });
            }
            154 => {
                if view.git_history_loading{return Ok(false);}
                let cache=view.git_graph_render_cache.as_ref().ok_or("normal projection absent after sparse search")?;
                require(!cache.sparse_search && cache.prepared.lane_count==32 && cache.built_on!=std::thread::current().id() && cache.history_request==view.git_history_request,"return from sparse history did not restore exact background-built topology")?;
                let prepared=cache.prepared.clone();
                let reused=entity.update(cx,|view,cx|{
                    let (a,all,base)=view.prepared_git_graph_for_filter("",false,cx);
                    let (_,subset,filtered)=view.prepared_git_graph_for_filter("message:branch",false,cx);
                    let (_,narrowed,projection)=view.prepared_git_graph_for_filter("message:branch 0",false,cx);
                    let examined=view.git_graph_render_cache.as_ref().unwrap().matching.examined();
                    let (b,eq_indices,eq_projection)=view.prepared_git_graph_for_filter(" MESSAGE:BRANCH  0 ",false,cx);
                    let (_,restored,restored_projection)=view.prepared_git_graph_for_filter("",false,cx);
                    let same=|left:&Option<Arc<GraphViewportProjection>>,right:&Option<Arc<GraphViewportProjection>>|
                        left.as_ref().zip(right.as_ref()).is_some_and(|(l,r)|Arc::ptr_eq(l,r));
                    // "0" is a substring, not a prefix: 00..09, 10, 20, 30.
                    // Compare exact original predicate results as well as count.
                    let query=GitGraphSearch::parse("message:branch 0");
                    let expected=prepared.rows.iter().enumerate()
                        .filter_map(|(i,row)|query.commit(&row.commit).then_some(i)).collect::<Vec<_>>();
                    let shared=a.as_ref().is_some_and(|graph|Arc::ptr_eq(graph,&prepared))
                        && b.as_ref().is_some_and(|graph|Arc::ptr_eq(graph,&prepared));
                    let equivalent=Arc::ptr_eq(&narrowed,&eq_indices) && same(&projection,&eq_projection);
                    let reset=!same(&base,&filtered) && Arc::ptr_eq(&all,&restored) && same(&base,&restored_projection);
                    println!("GRAPH_INCREMENTAL_PROBE all={} subset={} examined={examined} narrowed={} expected={} shared={shared} equivalent={equivalent} reset={reset}",
                        all.len(),subset.len(),narrowed.len(),expected.len());
                    shared && subset.len()==32 && examined==subset.len() && narrowed.len()==13
                        && narrowed.as_ref()==&expected && equivalent && reset
                });
                require(reused,"local filtering failed exact incremental match or shared viewport reuse")?;
                println!("PASS native incremental filter examines only 32 candidates, equivalent query and clearing reuse exact viewport allocations");
                println!("PASS native sparse exit restores all 32 lanes; local filters reuse the exact background topology");
                entity.update(cx,|view,cx|{
                    view.git_history_options.git_diff_root=None;
                    view.refresh_git_history(cx);
                    cx.notify();
                });
            }
            155 => {
                if view.git_history_loading{return Ok(false);}
                require(view.git_history.as_ref().is_some_and(|history|history.repository_relative_root==Some(None)),"worker scope restoration failed")?;
                fixture.verify_untouched()?;
            }
            156 => {
                let cache=view.git_graph_render_cache.as_ref().ok_or("root projection missing before refresh")?;
                let graph=cache.prepared.clone();
                let projection=cache.projection.clone();
                require(view.graph_viewport_interaction(&graph,&projection)==Some(true),"installed graph not interactive before refresh")?;
                let expected_request=cache.history_request;
                let expected_indices=cache.matching.indices().clone();
                let retained=entity.update(cx,|view,cx|{
                    view.refresh_git_history(cx);
                    let (display,indices,projected)=view.prepared_git_graph_for_filter("",false,cx);
                    let cache=view.git_graph_render_cache.as_ref().ok_or("same perspective dropped previous cache")?;
                    require(view.git_history_loading && view.retains_git_graph_while_loading(),"same perspective refresh not retaining rows")?;
                    require(view.installed_graph_request()==expected_request && view.git_history_request!=expected_request,"refresh restamped installed snapshot")?;
                    require(display.as_ref().is_some_and(|g|Arc::ptr_eq(g,&graph))
                        && projected.as_ref().is_some_and(|p|Arc::ptr_eq(p,&projection))
                        && Arc::ptr_eq(&indices,&expected_indices),"refresh rebuilt or replaced previous projection")?;
                    require(view.graph_viewport_interaction(&graph,&projection)==Some(false),"retained graph still interactive")?;
                    let commit=cache.prepared.rows.first().ok_or("retained graph empty")?;
                    let commit_target=native_git_commit_ops_ui::GraphCommitTarget::commit(view,commit.commit.oid.clone(),commit.commit.subject.clone());
                    let branch=view.git_history.as_ref().and_then(|history|history.branches.iter().find(|row|row.current)).ok_or("retained branch absent")?;
                    let ref_target=native_git_ref_menu_ui::GraphRefTarget::branch(view,branch);
                    require(!commit_target.current_in(view) && !ref_target.current_in(view),"retained menu target can act during refresh")?;
                    Ok::<_,String>((graph.clone(),projection.clone(),commit_target,ref_target))
                })?;
                self.retained_refresh=Some(retained);
                println!("PASS same-perspective refresh retains exact graph and projection read-only; installed action ticket unchanged");
            }
            157 => {
                if view.git_history_loading{return Ok(false);}
                let (old_graph,old_projection,commit_target,ref_target)=self.retained_refresh.take().ok_or("retained refresh proof missing")?;
                let cache=view.git_graph_render_cache.as_ref().ok_or("refreshed graph absent")?;
                require(view.graph_viewport_interaction(&old_graph,&old_projection).is_none(),"retired viewport still accepts render callbacks")?;
                require(!commit_target.current_in(view) && !ref_target.current_in(view),"stale target revived after refresh")?;
                require(view.graph_viewport_interaction(&cache.prepared,&cache.projection)==Some(true),"new graph not interactive")?;
                fixture.verify_untouched()?;
                println!("PASS fresh snapshot restores interaction; stale viewport and action targets remain retired");
                let cleared=entity.update(cx,|view,cx|{
                    view.git_history_options.selected_ref=Some("refs/heads/fixture-base".into());
                    view.refresh_git_history(cx);
                    let display=view.prepared_git_graph_for_filter("",false,cx);
                    !view.retains_git_graph_while_loading() && display.0.is_none() && view.git_graph_render_cache.is_none()
                });
                require(cleared,"changed branch perspective retained old rows")?;
            }
            158 => {
                if view.git_history_loading{return Ok(false);}
                require(view.git_history.as_ref().is_some_and(|history|history.commits.len()==1 && history.commits[0].oid==fixture.base),"changed perspective returned wrong history")?;
                println!("PASS changing branch perspective clears old snapshot before installing exact new history");
                entity.update(cx,|view,cx|{
                    view.git_history_options.selected_ref=None;
                    view.refresh_git_history(cx);
                });
            }
            159 => {
                if view.git_history_loading{return Ok(false);}
                fixture.verify_untouched()?;
            }
            160 => {
                let nested=fixture.root.join("scroll-anchor");
                let repo=git2::Repository::init(&nested).map_err(|e|e.to_string())?;
                std::fs::write(nested.join("scroll.txt"),b"scroll fixture base\n").map_err(|e|e.to_string())?;
                let mut index=repo.index().map_err(|e|e.to_string())?;
                index.add_path(Path::new("scroll.txt")).map_err(|e|e.to_string())?;
                index.write().map_err(|e|e.to_string())?;
                let tree=repo.find_tree(index.write_tree().map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
                let sig=git2::Signature::now("Scroll Fixture","scroll@example.invalid").map_err(|e|e.to_string())?;
                let mut parent=None;
                for index in 0..160 {
                    let parents=parent.map(|oid|repo.find_commit(oid)).transpose().map_err(|e|e.to_string())?;
                    let refs=parents.iter().collect::<Vec<_>>();
                    parent=Some(repo.commit(Some("HEAD"),&sig,&sig,&format!("scroll commit {index:03}"),&tree,&refs).map_err(|e|e.to_string())?);
                }
                std::fs::write(nested.join("scroll.txt"),b"scroll dirty sentinel\n").map_err(|e|e.to_string())?;
                entity.update(cx,|view,cx|{
                    view.git_history_options.git_diff_root=Some("scroll-anchor".into());
                    view.git_history_options.selected_ref=None;
                    view.git_history_options.search_query=None;
                    view.git_history_options.file_path=None;
                    view.git_history_options.all_branches=true;
                    view.git_history_options.favorites_only=false;
                    view.git_history_options.merged_visibility=GitMergedBranchVisibility::ShowAll;
                    view.git_history_options.max_commits=96;
                    view.git_history_sidebar_open=true;
                    view.git_history_open=true;
                    view.open_center_git_graph(cx);
                    view.refresh_git_history(cx);
                    cx.notify();
                });
                window.resize(size(px(1600.),px(1100.)));
            }
            161 => {
                if view.git_history_loading{return Ok(false);}
                let history=view.git_history.as_ref().ok_or("scroll fixture history missing")?;
                require(history.repository_relative_root==Some(Some("scroll-anchor".into())) && history.commits.len()==96 && history.truncated,"scroll fixture page not loaded")?;
                let ready=entity.update(cx,|view,cx|{
                    let ready=set_graph_reading_offset(view,false,13,7.) && set_graph_reading_offset(view,true,37,11.);
                    cx.notify();
                    ready
                });
                if !ready{return Ok(false);}
            }
            162 => {
                let Some(center)=graph_reading_probe(view,false)else{return Ok(false);};
                let Some(sidebar)=graph_reading_probe(view,true)else{return Ok(false);};
                require(center.2==13 && (center.1-7.).abs()<0.5 && sidebar.2==37 && (sidebar.1-11.).abs()<0.5,
                    &format!("initial scroll offsets not applied: center={center:?} sidebar={sidebar:?}"))?;
                let repo=git2::Repository::open(fixture.root.join("scroll-anchor")).map_err(|e|e.to_string())?;
                let index=std::fs::read(repo.path().join("index")).map_err(|e|e.to_string())?;
                let mut head=repo.head().map_err(|e|e.to_string())?.target().ok_or("fixture head missing")?;
                let sig=git2::Signature::now("Scroll Fixture","scroll@example.invalid").map_err(|e|e.to_string())?;
                for added in 0..3{
                    let parent=repo.find_commit(head).map_err(|e|e.to_string())?;
                    let tree=parent.tree().map_err(|e|e.to_string())?;
                    head=repo.commit(Some("HEAD"),&sig,&sig,&format!("scroll new {added}"),&tree,&[&parent]).map_err(|e|e.to_string())?;
                }
                self.scroll_fixture=Some(GraphScrollFixture{center,sidebar,head,index});
                entity.update(cx,|view,cx|{
                    view.refresh_git_history(cx);
                    cx.notify();
                });
            }
            163 => {
                if view.git_history_loading{return Ok(false);}
                if measured_graph_row_height(view,false).is_none() || measured_graph_row_height(view,true).is_none(){return Ok(false);}
                let probe=self.scroll_fixture.as_ref().ok_or("scroll anchor fixture absent")?;
                let history=view.git_history.as_ref().ok_or("new history missing")?;
                require(history.commits.first().is_some_and(|row|row.oid==probe.head.to_string()),"new commits did not reach history page")?;
                probe.verify_reading(view,3)?;
                probe.verify_untouched(&fixture.root)?;
                println!("PASS actual 3 new Git commits preserve independent center 13->16 and sidebar 37->40 OID anchors, including 7px/11px offsets");
                let count=view.git_graph_render_cache.as_ref().ok_or("sidebar auto page missing")?.projection.len();
                let position=count.saturating_sub(6);
                self.auto_page_request=Some(view.git_history_request);
                let ready=entity.update(cx,|view,cx|{
                    let ready=set_graph_reading_offset(view,true,position,11.);
                    cx.notify();
                    ready
                });
                if !ready{return Ok(false);}
                let sidebar=graph_reading_probe(entity.read(cx),true).ok_or("sidebar auto page anchor missing")?;
                self.auto_page_sidebar_anchor=Some(sidebar);
            }
            164 => {
                let request=self.auto_page_request.ok_or("sidebar auto page baseline missing")?;
                if view.git_history_loading || view.git_history_request==request{return Ok(false);}
                require(view.git_history_request==request.wrapping_add(1),"sidebar auto page dispatched duplicate requests")?;
                if measured_graph_row_height(view,false).is_none() || measured_graph_row_height(view,true).is_none(){return Ok(false);}
                let probe=self.scroll_fixture.as_ref().ok_or("scroll anchor fixture absent")?;
                require(view.git_history.as_ref().is_some_and(|history|history.commits.len()==163 && !history.truncated && history.revision_order_reused),"older history page did not grow to 163 using cached revision order")?;
                let center=graph_reading_probe(view,false).ok_or("center reading anchor absent after sidebar auto page")?;
                let sidebar=graph_reading_probe(view,true).ok_or("sidebar reading anchor absent after auto page")?;
                let expected=self.auto_page_sidebar_anchor.as_ref().ok_or("sidebar requested reading anchor absent")?;
                require(center.0==probe.center.0 && (center.1-probe.center.1).abs()<0.5 && center.2==probe.center.2+3,
                    "sidebar auto page moved the independent central reading anchor")?;
                require(sidebar.0==expected.0 && (sidebar.1-expected.1).abs()<0.5 && sidebar.2==expected.2,
                    &format!("sidebar auto page moved its reading anchor: {sidebar:?} expected={expected:?}"))?;
                probe.verify_untouched(&fixture.root)?;
                let ready=entity.update(cx,|view,cx|{
                    let ready=set_graph_reading_offset(view,false,120,7.) && set_graph_reading_offset(view,true,140,11.);
                    cx.notify();
                    ready
                });
                if !ready{return Ok(false);}
                println!("PASS native sidebar auto page reuses revision order, expands 96->163 commits once without moving either reading anchor");
            }
            165 => {
                let Some(center)=graph_reading_probe(view,false)else{return Ok(false);};
                let Some(sidebar)=graph_reading_probe(view,true)else{return Ok(false);};
                require(center.2==120 && sidebar.2==140,"could not read older history before page shrink")?;
                entity.update(cx,|view,cx|{
                    view.git_history_options.max_commits=96;
                    view.refresh_git_history(cx);
                    cx.notify();
                });
            }
            166 => {
                if view.git_history_loading{return Ok(false);}
                if measured_graph_row_height(view,false).is_none() || measured_graph_row_height(view,true).is_none(){return Ok(false);}
                let history=view.git_history.as_ref().ok_or("short history missing")?;
                require(history.commits.len()==96 && history.truncated,"short page not applied")?;
                let count=view.git_graph_render_cache.as_ref().ok_or("short projection missing")?.projection.len();
                for (sidebar,handle) in [(false,&view.git_center_graph_scroll),(true,&view.git_sidebar_commit_scroll)] {
                    let state=handle.0.borrow();
                    let offset=f32::from(state.base_handle.offset().y);
                    let height=if sidebar{44.}else{28.};
                    let viewport=f32::from(state.base_handle.bounds().size.height);
                    let max=(((count+usize::from(!sidebar && history.truncated)) as f32)*height-viewport).max(0.);
                    require(offset<=0.5 && -offset<=max+0.5,&format!("short viewport outside bounds: sidebar={sidebar} offset={offset} max={max}"))?;
                }
                println!("PASS native shortened history clamps both viewport offsets to valid rows");
                entity.update(cx,|view,cx|{
                    view.git_history_options.git_diff_root=None;
                    view.git_history_options.max_commits=96;
                    view.refresh_git_history(cx);
                    cx.notify();
                });
            }
            167 => {
                if view.git_history_loading{return Ok(false);}
                require(view.git_history.as_ref().is_some_and(|history|history.repository_relative_root==Some(None)),"scroll fixture scope did not return to root")?;
                let probe=self.scroll_fixture.as_ref().ok_or("scroll anchor fixture absent")?;
                probe.verify_untouched(&fixture.root)?;
                fixture.verify_untouched()?;
            }
            168 => {
                entity.update(cx,|view,cx|{
                    view.git_history_options.git_diff_root=Some("dense-lanes".into());
                    view.git_history_options.selected_ref=None;
                    view.git_history_options.search_query=None;
                    view.git_history_options.max_commits=96;
                    view.git_history_sidebar_open=true;
                    view.git_history_open=true;
                    view.open_center_git_graph(cx);
                    view.refresh_git_history(cx);
                    cx.notify();
                });
                window.resize(size(px(1100.),px(800.)));
            }
            169 => {
                if view.git_history_loading{return Ok(false);}
                let cache=view.git_graph_render_cache.as_ref().ok_or("dense navigation snapshot missing")?;
                require(cache.prepared.lane_count==32 && view.git_graph_rail_navigation.is_fit(),"dense navigation not initially fitted")?;
                let Some(subject)=graph_subject("column:header")else{return Ok(false);};
                let Some(button)=graph_subject("rail:in")else{return Ok(false);};
                let bounds=view.git_center_graph_scroll.0.borrow().base_handle.bounds();
                let fit=native_git_graph_rows_ui::GraphRowGeometry::new(f32::from(bounds.size.width),32,false).rail;
                if !view.git_graph_rail_navigation.can_zoom_in(32,fit){return Err("dense fixture too wide to zoom".into());}
                let offset=view.git_center_graph_scroll.0.borrow().base_handle.offset().y;
                self.rail_navigation_probe=Some((cache.prepared.clone(),cache.history_request,subject,offset,fit));
                click(gpui::point(button.left()+button.size.width/2.,button.top()+button.size.height/2.),window,cx);
            }
            170 => {
                let (graph,request,subject,offset,fit)=self.rail_navigation_probe.as_ref().ok_or("rail baseline absent")?;
                let cache=view.git_graph_render_cache.as_ref().ok_or("rail cache absent")?;
                require(Arc::ptr_eq(graph,&cache.prepared) && *request==view.git_history_request && !view.git_history_loading,"zoom rebuilt history or topology")?;
                let nav=view.git_graph_rail_navigation;
                if nav.is_fit(){return Ok(false);}
                if nav.can_zoom_in(32,*fit){
                    let Some(button)=graph_subject("rail:in")else{return Ok(false);};
                    click(gpui::point(button.left()+button.size.width/2.,button.top()+button.size.height/2.),window,cx);
                    return Ok(false);
                }
                let rail=nav.viewport(32,*fit);
                require(rail.pitch==16. && rail.width==fit.width && rail.offset==0.,"zoom changed fixed rail width")?;
                let Some(current)=graph_subject("column:header")else{return Ok(false);};
                require((f32::from(current.left()-subject.left())).abs()<0.5 &&
                    (f32::from(current.size.width-subject.size.width)).abs()<0.5 &&
                    view.git_center_graph_scroll.0.borrow().base_handle.offset().y==*offset,"zoom changed subject or vertical reading position")?;
                require(nav.can_pan(32,*fit,true),"dense zoom cannot pan")?;
                let Some(button)=graph_subject("rail:right")else{return Ok(false);};
                click(gpui::point(button.left()+button.size.width/2.,button.top()+button.size.height/2.),window,cx);
            }
            171 => {
                let (graph,request,subject,offset,fit)=self.rail_navigation_probe.as_ref().ok_or("rail baseline absent")?;
                let cache=view.git_graph_render_cache.as_ref().ok_or("panned cache absent")?;
                let nav=view.git_graph_rail_navigation;
                let rail=nav.viewport(32,*fit);
                if rail.offset<=0.{return Ok(false);}
                require(Arc::ptr_eq(graph,&cache.prepared) && *request==view.git_history_request && !view.git_history_loading,"pan rebuilt history")?;
                let Some(current)=graph_subject("column:header")else{return Ok(false);};
                require((f32::from(current.left()-subject.left())).abs()<0.5 &&
                    (f32::from(current.size.width-subject.size.width)).abs()<0.5 &&
                    view.git_center_graph_scroll.0.borrow().base_handle.offset().y==*offset,"pan changed commit column or vertical reading position")?;
                if nav.can_pan(32,*fit,true){
                    let Some(button)=graph_subject("rail:right")else{return Ok(false);};
                    click(gpui::point(button.left()+button.size.width/2.,button.top()+button.size.height/2.),window,cx);
                    return Ok(false);
                }
                require(rail.visible_range(32).1==32,"rightmost lane not reachable")?;
                println!("PASS actual dense zoom and pan buttons reach lane 32 at 16px pitch, unchanged topology/request/commit column/vertical offset");
                let Some(button)=graph_subject("rail:left")else{return Ok(false);};
                click(gpui::point(button.left()+button.size.width/2.,button.top()+button.size.height/2.),window,cx);
            }
            172 => {
                let (_,_,_,_,fit)=self.rail_navigation_probe.as_ref().ok_or("rail baseline absent")?;
                if view.git_graph_rail_navigation.can_pan(32,*fit,false){
                    let Some(button)=graph_subject("rail:left")else{return Ok(false);};
                    click(gpui::point(button.left()+button.size.width/2.,button.top()+button.size.height/2.),window,cx);
                    return Ok(false);
                }
                let Some(button)=graph_subject("rail:out")else{return Ok(false);};
                click(gpui::point(button.left()+button.size.width/2.,button.top()+button.size.height/2.),window,cx);
            }
            173 => {
                let (_,_,_,_,fit)=self.rail_navigation_probe.as_ref().ok_or("rail baseline absent")?;
                require(view.git_graph_rail_navigation.viewport(32,*fit).pitch<16.,"zoom out did not reduce rail pitch")?;
                if view.git_graph_rail_navigation.is_fit(){
                    let Some(button)=graph_subject("rail:in")else{return Ok(false);};
                    click(gpui::point(button.left()+button.size.width/2.,button.top()+button.size.height/2.),window,cx);
                    return Ok(false);
                }
                let Some(button)=graph_subject("rail:fit")else{return Ok(false);};
                click(gpui::point(button.left()+button.size.width/2.,button.top()+button.size.height/2.),window,cx);
            }
            174 => {
                let (graph,request,_,_,fit)=self.rail_navigation_probe.as_ref().ok_or("rail baseline absent")?;
                let cache=view.git_graph_render_cache.as_ref().ok_or("fit cache absent")?;
                require(view.git_graph_rail_navigation.is_fit() && view.git_graph_rail_navigation.viewport(32,*fit)==*fit,"Fit did not reset the viewport")?;
                require(Arc::ptr_eq(graph,&cache.prepared) && *request==view.git_history_request,"Fit rebuilt history")?;
                require(std::fs::read(fixture.root.join("dense-lanes/dense.txt")).map_err(|e|e.to_string())?==b"dense dirty sentinel\n","rail controls modified working tree")?;
                println!("PASS actual left pan, zoom out and Fit restore all 32 lanes without Git changes");
                entity.update(cx,|view,cx|{
                    view.git_history_options.git_diff_root=None;
                    view.refresh_git_history(cx);
                    cx.notify();
                });
            }
            175 => {
                if view.git_history_loading{return Ok(false);}
                require(view.git_history.as_ref().is_some_and(|history|history.repository_relative_root==Some(None)),"dense navigation scope did not restore")?;
                fixture.verify_untouched()?;
            }
            176 => {
                entity.update(cx,|view,cx|{
                    view.git_history_options.git_diff_root=Some("scoped-parity".into());
                    view.git_history_options.selected_ref=None;
                    view.git_history_options.search_query=None;
                    view.git_history_options.all_branches=true;
                    view.git_history_options.favorites_only=false;
                    view.git_history_open=true;
                    view.open_center_git_graph(cx);
                    view.refresh_git_history(cx);
                });
            }
            177 => {
                if view.git_history_loading{return Ok(false);}
                let repo=git2::Repository::open(fixture.root.join("scoped-parity")).map_err(|e|e.to_string())?;
                let base=repo.refname_to_id("refs/heads/fixture-base").map_err(|e|e.to_string())?;
                require(view.git_history.as_ref().is_some_and(|h|h.repository_relative_root==Some(Some("scoped-parity".into())) && h.commits.iter().any(|row|row.oid==base.to_string())),"scoped checkout history missing")?;
                entity.update(cx,|view,cx|{
                    let target=GraphCommitTarget::commit(view,base.to_string(),"Scoped base".into());
                    view.open_graph_commit_review(target,GitGraphCommitOperation::Checkout,window,cx);
                });
            }
            178 => {
                if self.waited<6 || !click_review("commit-confirm",false,window,cx)?{return Ok(false);}
            }
            179 => {
                require(window.has_active_dialog(cx),"dirty scoped checkout confirmed")?;
                let nested=fixture.root.join("scoped-parity");
                let repo=git2::Repository::open(&nested).map_err(|e|e.to_string())?;
                require(repo.head().map_err(|e|e.to_string())?.peel_to_commit().map_err(|e|e.to_string())?.summary().ok().flatten()==Some("scoped target"),"dirty scoped review changed HEAD")?;
                require(std::fs::read(nested.join("nested-only.txt")).map_err(|e|e.to_string())?==b"dirty nested sentinel\n","dirty scoped review changed worktree")?;
                fixture.verify_untouched()?;
                key("escape",window,cx);
                println!("PASS nested checkout refuses dirty worktree without affecting parent repository");
            }
            180 => {
                require(!window.has_active_dialog(cx),"dirty review did not close")?;
                let nested=fixture.root.join("scoped-parity");
                let repo=git2::Repository::open(&nested).map_err(|e|e.to_string())?;
                let base=repo.refname_to_id("refs/heads/fixture-base").map_err(|e|e.to_string())?;
                std::fs::write(nested.join("nested-only.txt"),b"new nested\n").map_err(|e|e.to_string())?;
                entity.update(cx,|view,cx|{
                    let target=GraphCommitTarget::commit(view,base.to_string(),"Scoped base".into());
                    view.open_graph_commit_review(target,GitGraphCommitOperation::Checkout,window,cx);
                });
            }
            181 => {
                if !review_action("commit-confirm").is_some_and(|(_,enabled)|enabled){return Ok(false);}
                entity.update(cx,|view,cx|{
                    view.git_history_options.git_diff_root=None;
                    view.refresh_git_history(cx);
                });
            }
            182 => {
                if view.git_history_loading || !click_review("commit-confirm",false,window,cx)?{return Ok(false);}
                require(window.has_active_dialog(cx),"stale scoped review submitted")?;
                let nested=fixture.root.join("scoped-parity");
                let repo=git2::Repository::open(&nested).map_err(|e|e.to_string())?;
                require(repo.head().map_err(|e|e.to_string())?.peel_to_commit().map_err(|e|e.to_string())?.summary().ok().flatten()==Some("scoped target"),"stale scoped review changed HEAD")?;
                require(std::fs::read(nested.join("nested-only.txt")).map_err(|e|e.to_string())?==b"new nested\n","stale scoped review changed files")?;
                fixture.verify_untouched()?;
                key("escape",window,cx);
                println!("PASS changing repository disables an already-approved nested checkout review");
            }
            183 => {
                require(!window.has_active_dialog(cx),"stale review did not close")?;
                entity.update(cx,|view,cx|{
                    view.git_history_options.git_diff_root=Some("scoped-parity".into());
                    view.refresh_git_history(cx);
                });
            }
            184 => {
                if view.git_history_loading{return Ok(false);}
                let repo=git2::Repository::open(fixture.root.join("scoped-parity")).map_err(|e|e.to_string())?;
                let base=repo.refname_to_id("refs/heads/fixture-base").map_err(|e|e.to_string())?;
                entity.update(cx,|view,cx|{
                    let target=GraphCommitTarget::commit(view,base.to_string(),"Scoped base".into());
                    view.open_graph_commit_review(target,GitGraphCommitOperation::Checkout,window,cx);
                });
            }
            185 => {
                if !click_review("commit-confirm",true,window,cx)?{return Ok(false);}
            }
            186 => {
                if view.git_action_busy || view.git_history_loading{return Ok(false);}
                let action_status=view.git_action_status.clone();
                require(!window.has_active_dialog(cx),"confirmed scoped review did not close")?;
                let nested=fixture.root.join("scoped-parity");
                let repo=git2::Repository::open(&nested).map_err(|e|e.to_string())?;
                let base=repo.refname_to_id("refs/heads/fixture-base").map_err(|e|e.to_string())?;
                let target=repo.find_reference("refs/tags/scopedtag").map_err(|e|e.to_string())?.peel_to_commit().map_err(|e|e.to_string())?.id();
                require(repo.head_detached().map_err(|e|e.to_string())? && repo.head().map_err(|e|e.to_string())?.target()==Some(base),
                    &format!("scoped checkout failed: {action_status}"))?;
                require(repo.refname_to_id(&format!("refs/alera/native-checkout-backup/{target}")).ok()==Some(target),"scoped recovery ref missing")?;
                require(repo.index().and_then(|mut index|index.write_tree()).map_err(|e|e.to_string())?==repo.find_commit(base).map_err(|e|e.to_string())?.tree_id(),"scoped index not checked out to reviewed tree")?;
                require(std::fs::read(nested.join("nested-only.txt")).map_err(|e|e.to_string())?==b"old nested\n","scoped checkout did not materialize reviewed file")?;
                require(fixture_repo(fixture)?.find_reference(&format!("refs/alera/native-checkout-backup/{target}")).is_err(),"nested recovery ref leaked into parent")?;
                fixture.verify_untouched()?;
                println!("PASS actual nested checkout confirmation changes only nested HEAD, index and tracked file, with local recovery ref");
            }
            187 => {
                // Reuse the isolated scroll fixture, adding real commits only
                // after its original independent-anchor checks have finished.
                let probe=self.scroll_fixture.as_mut().ok_or("scroll fixture absent")?;
                probe.verify_untouched(&fixture.root)?;
                let repo=git2::Repository::open(fixture.root.join("scroll-anchor")).map_err(|e|e.to_string())?;
                let sig=git2::Signature::now("Scroll Fixture","scroll@example.invalid").map_err(|e|e.to_string())?;
                for index in 0..230 {
                    let parent=repo.find_commit(probe.head).map_err(|e|e.to_string())?;
                    let tree=parent.tree().map_err(|e|e.to_string())?;
                    probe.head=repo.commit(Some("HEAD"),&sig,&sig,&format!("continuous scroll {index:03}"),&tree,&[&parent]).map_err(|e|e.to_string())?;
                }
                probe.verify_untouched(&fixture.root)?;
                entity.update(cx,|view,cx|{
                    view.git_graph_search_input.update(cx,|input,cx|input.clear(cx));
                    view.git_history_options.git_diff_root=Some("scroll-anchor".into());
                    view.git_history_options.selected_ref=None;
                    view.git_history_options.search_query=None;
                    view.git_history_options.file_path=None;
                    view.git_history_options.all_branches=true;
                    view.git_history_options.favorites_only=false;
                    view.git_history_options.merged_visibility=GitMergedBranchVisibility::ShowAll;
                    view.git_history_options.max_commits=96;
                    view.git_history_sidebar_open=true;
                    view.git_history_open=true;
                    view.open_center_git_graph(cx);
                    view.refresh_git_history(cx);
                    view.git_center_graph_scroll.scroll_to_item_strict(0,gpui::ScrollStrategy::Top);
                    view.git_sidebar_commit_scroll.scroll_to_item_strict(0,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
                window.resize(size(px(1600.),px(1100.)));
            }
            188 => {
                if view.git_history_loading {
                    if view.git_graph_loading_older(){
                        require(!view.git_graph_more_available(),"page in flight still exposes an enabled manual load")?;
                    }
                    return Ok(false);
                }
                if measured_graph_row_height(view,false).is_none() || measured_graph_row_height(view,true).is_none(){return Ok(false);}
                let history=view.git_history.as_ref().ok_or("continuous history missing")?;
                let count=history.commits.len();
                require(history.repository_relative_root==Some(Some("scroll-anchor".into())),"continuous auto page lost repository scope")?;
                if let Some((request,center,sidebar))=self.continuous_page_probe.as_ref(){
                    if view.git_history_request==*request{return Ok(false);}
                    require(view.git_history_request==request.wrapping_add(1),"continuous auto page dispatched duplicate requests")?;
                    let actual_center=graph_reading_probe(view,false).ok_or("continuous center anchor missing")?;
                    let actual_sidebar=graph_reading_probe(view,true).ok_or("continuous sidebar anchor missing")?;
                    let same=|actual:&(String,f32,usize),expected:&(String,f32,usize)|actual.0==expected.0 && (actual.1-expected.1).abs()<0.5 && actual.2==expected.2;
                    require(same(&actual_center,center) && same(&actual_sidebar,sidebar),&format!("continuous auto page moved anchors: {actual_center:?}/{actual_sidebar:?} vs {center:?}/{sidebar:?}"))?;
                    require(history.revision_order_reused,"continuous auto page discarded revision-order cache")?;
                    let previous=*self.continuous_pages.last().ok_or("continuous page count missing")?;
                    let expected=alera_gpui_desktop::git_history::next_history_limit(previous).unwrap_or(MAX_HISTORY_PAGE).min(393);
                    require(count==expected,&format!("continuous auto page expected {expected}, got {count}"))?;
                    self.continuous_pages.push(count);
                    self.continuous_page_probe=None;
                    return Ok(false);
                }
                if self.continuous_pages.is_empty(){
                    require(count==96 && history.truncated,"continuous initial page was not bounded to 96")?;
                    self.continuous_pages.push(count);
                    return Ok(false);
                }
                require(self.continuous_pages.last()==Some(&count),"passive repaint loaded an unexpected page")?;
                if !history.truncated{
                    require(self.continuous_pages==[96,192,288,393] && !view.git_graph_more_available(),"continuous page sequence or terminal footer incorrect")?;
                    self.scroll_fixture.as_ref().ok_or("scroll fixture absent")?.verify_untouched(&fixture.root)?;
                    return Ok(true);
                }
                let sidebar=self.continuous_pages.len()%2==0;
                let cache=view.git_graph_render_cache.as_ref().ok_or("continuous projection missing")?;
                let rows=cache.projection.len();
                let (height,viewport)=if sidebar {
                    (44.,f32::from(view.git_sidebar_commit_scroll.0.borrow().base_handle.bounds().size.height))
                }else{
                    (28.,f32::from(view.git_center_graph_scroll.0.borrow().base_handle.bounds().size.height))
                };
                let position=rows.saturating_sub((viewport/height).ceil() as usize+2);
                let request=view.git_history_request;
                let ready=entity.update(cx,|view,cx|{
                    let ready=set_graph_reading_offset(view,sidebar,position,7.);
                    cx.notify();
                    ready
                });
                if !ready{return Ok(false);}
                let view=entity.read(cx);
                let center=graph_reading_probe(view,false).ok_or("continuous center request anchor absent")?;
                let sidebar=graph_reading_probe(view,true).ok_or("continuous sidebar request anchor absent")?;
                self.continuous_page_probe=Some((request,center,sidebar));
                return Ok(false);
            }
            189 => {
                self.auto_page_request=Some(view.git_history_request);
                let count=view.git_graph_render_cache.as_ref().ok_or("terminal page missing")?.projection.len();
                entity.update(cx,|view,cx|{
                    view.git_center_graph_scroll.scroll_to_item_strict(count.saturating_sub(1),gpui::ScrollStrategy::Bottom);
                    view.git_sidebar_commit_scroll.scroll_to_item_strict(count.saturating_sub(1),gpui::ScrollStrategy::Bottom);
                    cx.notify();
                });
            }
            190 => {
                if self.waited<4{return Ok(false);}
                require(self.auto_page_request==Some(view.git_history_request) && !view.git_history_loading && !view.git_graph_more_available(),"scrolling completed history requested another page")?;
                println!("PASS continuous native auto pages 96->192->288->393: one request per page, alternating center/sidebar, exact reading anchors, no terminal request");
                entity.update(cx,|view,cx|{
                    view.git_history_options.git_diff_root=Some("scoped-parity".into());
                    view.git_history_options.max_commits=96;
                    view.refresh_git_history(cx);
                    cx.notify();
                });
            }
            191 => {
                if view.git_history_loading{return Ok(false);}
                require(view.git_history.as_ref().is_some_and(|history|history.repository_relative_root==Some(Some("scoped-parity".into()))),"continuous paging scope failed to restore")?;
                fixture.verify_untouched()?;
            }
            192 => {
                // Opt-in, bounded capture dwell in the isolated fixture only.
                // Let the UI keep painting so app-only PrintWindow can run.
                if self.waited==0 {println!("GRAPH_CAPTURE_READY");}
                return Ok(self.waited>=60);
            }
            _ => return Err("invalid parity smoke step".into()),
        }
        Ok(true)
    }
}
