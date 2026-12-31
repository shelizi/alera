//! Classic parity scenario steps, isolated from the core Graph fixture.
use super::*;

fn scoped_repo(fixture:&Fixture)->Result<git2::Repository,String>{
    git2::Repository::open(fixture.root.join("scoped-parity")).map_err(|e|e.to_string())
}

/// Choose a repository like the Source Control selector does. The watcher is
/// dropped, because its own refreshes would blur the request counts below.
fn select_scope(view:&mut Workbench,scope:Option<&str>,cx:&mut Context<Workbench>){
    view.select_git_repository(scope.map(PathBuf::from),false,cx);
    view.git_watch_service=None;
}

/// The comparison or single commit file in the front tab, once it is loaded.
fn front_range(view:&Workbench)->Option<native_branch_range_ui::BranchRangeSmokeState>{
    range_state(view,view.active_branch_range_tab?)
}

/// A pinned branch comparison starts at the merge base like in Classic, so an
/// ancestor of the current branch has no changed files.
fn ancestor_comparison(view:&Workbench,reference:&str,oid:&str)->Result<bool,String>{
    let Some(snapshot)=view.active_branch_range_tab.and_then(|instance|view.git_branch_range_tabs.iter().find(|tab|tab.instance==instance))
        .and_then(|tab|tab.smoke_inventory())else{return Ok(false);};
    require(snapshot.basis==ComparisonBasis::MergeBase && snapshot.target_oid==oid && snapshot.merge_base_oid==oid && snapshot.target_branch==reference && snapshot.files.is_empty(),
        &format!("branch comparison resolved the wrong repository or ref: {snapshot:?}"))?;
    Ok(true)
}

fn close_front_range(view:&mut Workbench,cx:&mut Context<Workbench>){
    if let Some(instance)=view.active_branch_range_tab{view.close_mixed_tab(&WorkbenchTabIdentity::GitBranchCompare(instance),cx);}
}

/// Press an arrow key several times, then confirm the menu entry.
/// The menu can open under the pointer, and a stray system mouse move then
/// selects the entry below it. Leave the menu first so the arrow keys always
/// count from the start.
fn choose_menu_entry(arrow:&'static str,count:usize,window:&mut Window,cx:&mut App){
    window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent{
        position:gpui::point(px(2.),px(2.)),modifiers:gpui::Modifiers::default(),pressed_button:None,
    }),cx);
    for _ in 0..count{key(arrow,window,cx);}
    key("enter",window,cx);
}

fn click_center(bounds:gpui::Bounds<gpui::Pixels>,window:&mut Window,cx:&mut App){
    click(gpui::point(bounds.left()+bounds.size.width/2.,bounds.top()+bounds.size.height/2.),window,cx);
}

/// A panel row that is fully inside the Commits list, so a click reaches it.
fn sidebar_target(view:&Workbench,key:&str)->Option<gpui::Bounds<gpui::Pixels>>{
    let clip=view.git_sidebar_history.scroll.bounds();
    graph_subject(key).filter(|bounds|bounds.size.width>px(4.) && bounds.size.height>px(4.)
        && bounds.top()>=clip.top() && bounds.bottom()<=clip.bottom()+px(1.))
}

/// Finish a rename started from a badge menu: the exact branch has the new
/// name at its old commit. The old name returns for the following steps.
fn undo_badge_rename(fixture:&Fixture)->Result<bool,String>{
    let repo=fixture_repo(fixture)?;
    let Ok(oid)=repo.refname_to_id("refs/heads/fixture-basex")else{return Ok(false);};
    if repo.find_reference("refs/heads/fixture-base").is_ok(){return Ok(false);}
    require(oid.to_string()==fixture.base,"renamed branch points to another commit")?;
    repo.find_branch("fixture-basex",git2::BranchType::Local).and_then(|mut branch|branch.rename("fixture-base",false).map(|_|())).map_err(|e|e.to_string())?;
    Ok(true)
}

impl Scenario {
    // Run separately to keep the comparison suite's fixture clean and avoid
    // carrying the parity suite's temporary refs or Host into other tests.
    pub(super) fn advance_parity(&mut self,fixture:&Fixture,entity:&Entity<Workbench>,window:&mut Window,cx:&mut App)->Result<bool,String>{
        let dialog_open=window.has_active_dialog(cx);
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
                // Like Classic, a tracking marker only offers its context menu.
                if self.waited<2{return Ok(false);}
                require(!view.right_sidebar_visible,"tracking row click opened Source Control")?;
                require(!view.git_graph_compare_center && view.git_branch_comparison.is_none() && view.active_branch_range_tab.is_none(),"tracking row incorrectly opened commit comparison")?;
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
                if commit_tab(view,&fixture.target).is_none(){return Ok(false);}
                entity.update(cx,close_commit_tab);
                fixture.verify_untouched()?;
                println!("PASS real Workbench incoming/outgoing boundaries ignore a plain click; real commit remains selectable and dirty files/index/HEAD unchanged");
            }
            26 => {
                entity.update(cx,|view,cx|{
                    view.close_center_branch_compare(cx);
                    let target=GraphCommitTarget::commit(view,view.installed_graph_request(),fixture.target.clone(),"Fixture reviewed target".into());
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
                let target=native_git_ref_menu_ui::GraphRefTarget::branch(view,view.installed_graph_request(),row);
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
                let target=native_git_ref_menu_ui::GraphRefTarget::branch(view,view.installed_graph_request(),row);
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
                    let target=GraphCommitTarget::commit(view,view.installed_graph_request(),fixture.base.clone(),"Fixture base".into());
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
                    let target=GraphCommitTarget::commit(view,view.installed_graph_request(),fixture.base.clone(),"Fixture base".into());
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
                if commit_tab(view,&fixture.target).is_none(){return Ok(false);}
                require(view.mixed_panes.tabs_in(PaneSlot::Secondary).contains(&WorkbenchTabIdentity::GitHistory),"secondary Graph lost its tab")?;
                require(matches!(view.mixed_panes.active_in(PaneSlot::Secondary),Some(WorkbenchTabIdentity::GitBranchCompare(_))),"commit tab did not open beside the secondary Graph")?;
                require(matches!(view.mixed_panes.active_in(PaneSlot::Primary),Some(WorkbenchTabIdentity::Editor{..})),"secondary Graph displaced primary editor")?;
                entity.update(cx,close_commit_tab);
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
                if commit_tab(view,&fixture.target).is_none(){return Ok(false);}
                require(view.git_graph_range_anchor.is_none(),"ordinary click did not clear range anchor")?;
                require(!view.git_graph_compare_center,"ordinary click filled the Graph comparison")?;
                entity.update(cx,close_commit_tab);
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
                    view.git_history_sidebar_open=true;view.refresh_sidebar_git_history(cx);
                    view.git_history_open=true;
                    view.git_history_options.max_commits=96;
                    view.refresh_git_history(cx);
                    cx.notify();
                });
                window.resize(size(px(1440.),px(1000.)));
            }
            66 => {
                if view.git_history_loading || view.git_loading || view.git_sidebar_history.loading{return Ok(false);}
                if !view.git_history.as_ref().is_some_and(|history|history.commits.len()==3){return Ok(false);}
                entity.update(cx,|view,cx|{
                    view.git_sidebar_history.scroll.scroll_to_item(4,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
            }
            67 => {
                let handle=&view.git_sidebar_history.scroll;
                let clip=handle.bounds();
                let offset=handle.offset();
                let max=handle.max_offset();
                let bounds=sidebar_badge(&fixture.base,"fixture-base");
                if self.waited==0 || self.waited==120 {
                    println!("SIDEBAR_PROBE bounds={bounds:?} clip={clip:?} offset={offset:?} max={max:?} badges={:?}",
                        SIDEBAR_BADGES.with(|badges|badges.borrow().clone()));
                }
                let Some(bounds)=bounds else{return Ok(false);};
                let pos=gpui::point(bounds.left()+px(5.),bounds.top()+bounds.size.height/2.);
                if bounds.size.width<px(12.) || pos.y<clip.top() || pos.y>=clip.bottom() || pos.x<clip.left() || pos.x>=clip.right(){return Ok(false);}
                for request in [view.installed_graph_request(),view.git_sidebar_history.installed_request()] {
                    let plain=GraphRefTarget::from_label(view,request,"fixture-base",&fixture.base).ok_or("plain branch label lookup failed")?;
                    let full=GraphRefTarget::from_label(view,request,"refs/heads/fixture-base",&fixture.base).ok_or("full branch label lookup failed")?;
                    require(plain.current_in(view) && full.current_in(view),"native exact ref lookup lost current snapshot identity")?;
                    require(GraphRefTarget::from_label(view,request,"refs/heads/fixture-base","incorrect-oid").is_none(),"ref lookup accepted wrong commit")?;
                    require(GraphRefTarget::from_label(view,request,"refs/remotes/fixture-base",&fixture.base).is_none(),"local ref resolved as remote")?;
                }
                println!("PASS native indexed Ref badge lookup resolves exact plain/full branch labels in both histories and rejects stale SHA or incorrect ref category");
                right_click(pos,window,cx);
            }
            68 => {
                // Switch to Branch, Rename Branch.
                choose_menu_entry("down",2,window,cx);
            }
            69 => {
                // The dialog focuses its field one frame after it opens.
                if self.waited<4{
                    if self.waited==2{key("end",window,cx);key("x",window,cx);}
                    if self.waited==3{key("enter",window,cx);}
                    return Ok(false);
                }
                if view.git_action_busy || !undo_badge_rename(fixture)?{return Ok(false);}
                require(!dialog_open,"accepted branch rename kept its dialog open")?;
                require(!view.git_graph_compare_center && view.active_branch_range_tab.is_none(),"Ref menu propagated to the commit row")?;
                entity.update(cx,|view,cx|view.refresh_git_histories(cx));
                fixture.verify_untouched()?;
                println!("PASS real Workbench sidebar Ref badge right-click and keyboard action renamed exactly that branch; HEAD/index/dirty files unchanged");
            }
            70 => {
                if view.git_history_loading || view.git_sidebar_history.loading{return Ok(false);}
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
                    view.open_center_git_graph(cx);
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
                require(history.commits.len()==603,"expected 603 actual commits in paging fixture")?;
                let Some(cache)=view.git_graph_render_cache.as_ref()else{return Ok(false);};
                let indices=cache.matching.indices();
                if self.paged_graph.is_none(){
                    require(indices.len()==603,"Graph unexpectedly capped loaded history")?;
                    let constructed=center_constructed_rows();
                    if constructed==0{return Ok(false);}
                    let visible=f32::from(view.git_center_graph_scroll.0.borrow().base_handle.bounds().size.height)/28.;
                    require(constructed as f32<=visible+4.,&format!("Graph eagerly constructed {constructed} rows for {visible} visible"))?;
                    self.paged_graph=Some(cache.prepared.clone());
                    self.paged_indices=Some(indices.clone());
                    self.paged_projection=Some(cache.projection.clone());
                    println!("PASS Graph initial viewport: {constructed} unique constructed commit rows / {} loaded",indices.len());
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
                if !self.paged_filter_verified{
                    if view.git_graph_local_filter_pending(){return Ok(false);}
                    let query=GitGraphSearch::parse("message:virtual sidebar fixture 599");
                    let expected=cache.prepared.matching_indices(&query,false);
                    require(expected.len()==1 && indices.as_ref()==&expected,"superseded local filter installed wrong results")?;
                    require(self.paged_graph.as_ref().is_some_and(|old|Arc::ptr_eq(old,&cache.prepared)),"local filter rebuilt topology")?;
                    require(cache.matching.examined()==603,"latest background filter did not examine complete candidate source")?;
                    let all=self.paged_indices.as_ref().unwrap().clone();
                    let base=self.paged_projection.as_ref().unwrap().clone();
                    entity.update(cx,|view,cx|{
                        view.git_graph_search_input.update(cx,|input,cx|input.clear(cx));
                        let (_,restored,projection)=view.prepared_git_graph_for_filter("",false,cx);
                        require(Arc::ptr_eq(&restored,&all) && projection.as_ref().is_some_and(|p|Arc::ptr_eq(p,&base)) && !view.git_graph_local_filter_pending(),
                            "clearing large local filter did not restore exact shared allocations")?;
                        Ok::<_,String>(())
                    })?;
                    self.paged_filter_verified=true;
                    println!("PASS native 603-row background local filter cancels superseded query, installs one exact match, rejects old viewport, and clears by shared pointer");
                    fixture.verify_untouched()?;
                    return Ok(false);
                }
                require(indices.len()==603 && self.paged_indices.as_ref().is_some_and(|old|Arc::ptr_eq(old,indices)),"cleared local filter lost original history")?;
                entity.update(cx,|view,cx|{
                    let last=view.git_graph_render_cache.as_ref().map_or(0,|cache|cache.projection.len().saturating_sub(1));
                    view.git_center_graph_scroll.scroll_to_item_strict(last,gpui::ScrollStrategy::Bottom);
                    cx.notify();
                });
            }
            72 => {
                let Some(cache)=view.git_graph_render_cache.as_ref()else{return Ok(false);};
                let indices=cache.matching.indices();
                require(self.paged_graph.as_ref().is_some_and(|graph|Arc::ptr_eq(graph,&cache.prepared)),"Graph scroll rebuilt topology")?;
                require(self.paged_indices.as_ref().is_some_and(|old|Arc::ptr_eq(old,indices)),"Graph scroll rebuilt filter indices")?;
                require(self.paged_projection.as_ref().is_some_and(|old|Arc::ptr_eq(old,&cache.projection)),"Graph scroll rebuilt viewport projection")?;
                let clip=view.git_center_graph_scroll.0.borrow().base_handle.bounds();
                let Some(bounds)=graph_subject(&format!("badge:{}:fixture-base",fixture.base))else{return Ok(false);};
                let pos=gpui::point(bounds.right()-px(6.),bounds.top()+bounds.size.height/2.);
                if pos.y<clip.top() || pos.y>=clip.bottom() || pos.x<clip.left() || pos.x>=clip.right(){return Ok(false);}
                let constructed=center_constructed_rows();
                require(constructed as f32<=f32::from(clip.size.height)/28.+4.,&format!("Graph scroll eagerly built {constructed} rows"))?;
                require(view.git_sidebar_history.history.as_ref().is_some_and(|history|history.commits.len()==2),"Commits panel followed the Graph instead of the checked-out branch")?;
                println!("PASS Graph oldest visible commit beyond 512: {constructed} unique constructed rows / {} loaded; shared cache retained",indices.len());
                right_click(pos,window,cx);
            }
            73 => {
                // Switch to Branch, Rename Branch.
                choose_menu_entry("down",2,window,cx);
            }
            74 => {
                // The dialog focuses its field one frame after it opens.
                if self.waited<4{
                    // The old name starts out selected, so typing replaces it.
                    if self.waited==2{for letter in ["f","i","x","t","u","r","e","-","b","a","s","e","x"]{key(letter,window,cx);}}
                    if self.waited==3{key("enter",window,cx);}
                    return Ok(false);
                }
                if view.git_action_busy || !undo_badge_rename(fixture)?{return Ok(false);}
                require(!dialog_open,"accepted branch rename kept its dialog open")?;
                require(!view.git_graph_compare_center && view.active_branch_range_tab.is_none(),"Ref menu propagated to the commit row")?;
                entity.update(cx,|view,cx|view.refresh_git_histories(cx));
                fixture.verify_untouched()?;
                println!("PASS actual Graph Ref right-click beyond old 512-commit limit renamed the exact old branch; HEAD/index/dirty files unchanged");
            }
            75 => {
                let path=self.live_favorites.as_ref().ok_or("missing explicit CLI")?;
                let host=FavoriteHost::start(path,fixture)?;
                let bridge=host.bridge.clone();
                self.favorite_host=Some(host);
                entity.update(cx,|view,cx|{
                    view.runtime_bridge=Some(bridge);
                    view.refresh_shared_git_favorites(cx);
                    view.git_history_options.selected_ref=Some("refs/heads/fixture-base".into());
                    view.refresh_git_history(cx);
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
                require(favorite_star(true,&fixture.base,"fixture-base").is_none(),"Commits panel offers a star that Classic only has in the Graph")?;
                host.replace_root(&["fixture-base"],&[])?;
                println!("PASS real central star -> authenticated Classic peer; no history reload");
            }
            78 => {
                if view.git_history_options.graph_favorites().is_empty() && view.can_edit_graph_git_favorites(){
                    require(view.git_history_request==self.favorite_history_request,"Classic cosmetic update reloaded history")?;
                    return click_favorite_star(false,&fixture.base,false,true,window,cx);
                }
                entity.update(cx,|view,cx|view.poll_shared_git_favorites_if_due(cx));
                return Ok(false);
            }
            79 => {
                if !view.can_edit_graph_git_favorites() || view.git_history_options.graph_favorites()!=["fixture-base"]{return Ok(false);}
                let host=self.favorite_host.as_mut().ok_or("missing Host")?;
                require(host.root_pins()?==["fixture-base"],"second star did not persist")?;
                require(host.nested_pins()?.is_empty(),"root star leaked")?;
                println!("PASS Classic unstar -> Native polling -> real central star -> Classic readback");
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
                require(compare.size.width>=px(28.) && compare.size.height>=px(24.) && compare.left()>=viewport.left()&&compare.right()<=viewport.right()+px(1.),&format!("compact Compare button clipped or too small: {compare:?}"))?;
                let Some(title)=native_git_compare_viewport::smoke_toolbar_bounds("graph-header","title")else{return Ok(false);};
                require((f32::from(compare.top()+compare.size.height/2.-title.top()-title.size.height/2.)).abs()<=1.6 && title.right()<=compare.left()+px(1.),&format!("compact Compare left the toolbar row: {compare:?}, title={title:?}"))?;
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
                let Some(date)=graph_date(&fixture.target)else{return Ok(false);};
                let Some(subject)=graph_subject(&fixture.target)else{return Ok(false);};
                let Some(base_date)=graph_date(&fixture.base)else{return Ok(false);};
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
                let center_y=|bounds:gpui::Bounds<gpui::Pixels>|bounds.top()+bounds.size.height/2.;
                require((f32::from(center_y(title)-center_y(compare))).abs()<=1.6 && (f32::from(center_y(refresh)-center_y(compare))).abs()<=1.6,&format!("wide Graph toolbar not aligned: title={title:?}, compare={compare:?}, refresh={refresh:?}"))?;
                require(title.right()<=compare.left()+px(1.) && compare.right()<=refresh.left()+px(1.) && refresh.right()<=clip.right()+px(1.),"wide title/Compare/Refresh targets overlap")?;
                require(refresh.size.width>=px(29.) && refresh.size.height>=px(29.),&format!("refresh target too small: {refresh:?}"))?;
                println!("PASS native wide Graph integrated title/Compare/Refresh, Compare {}x{}px, refresh {}x{}px",f32::from(compare.size.width),f32::from(compare.size.height),f32::from(refresh.size.width),f32::from(refresh.size.height));
                require((f32::from(head_column.left()-base_column.left())).abs()<=1.6,"Graph HEAD/normal commit columns are misaligned")?;
                require((f32::from(base_column.right()-head_column.right())).abs()<=1.6,"Graph commit-column trailing edges are misaligned")?;
                require((f32::from(stripe.size.width)-3.).abs()<=1. && (f32::from(stripe.size.height)-28.).abs()<=1.,"HEAD stripe changed row height or width")?;
                require(head_outline(false,&fixture.base).is_none(),"non-HEAD commit has HEAD outline")?;
                require(top.size.width>px(600.) && (f32::from(top.size.height)-1.).abs()<=0.5 && (f32::from(right.size.width)-1.).abs()<=0.5,"HEAD outline does not span native row")?;
                require((f32::from(top.left()-stripe.right())).abs()<=0.5 && (f32::from(bottom.bottom()-stripe.bottom())).abs()<=0.5 && (f32::from(right.right()-top.right())).abs()<=0.5,"HEAD outline edges are disconnected")?;
                require((f32::from(base_date.right()-date.right())).abs()<=1.6,"date trailing edges are misaligned")?;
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
                // The checked-out branch cannot be switched to or deleted, so Rename is
                // the first enabled entry.
                choose_menu_entry("down",1,window,cx);
            }
            96 => {
                if self.waited<2 || !window.has_active_dialog(cx){return Ok(false);}
                for letter in [".",".","enter"]{key(letter,window,cx);}
            }
            97 => {
                if self.waited<2{return Ok(false);}
                require(dialog_open,"invalid name closed the current branch rename dialog")?;
                require(!view.git_action_busy,"invalid name dispatched a Git action")?;
                key("escape",window,cx);
            }
            98 => {
                require(!dialog_open,"Escape did not dismiss the rename dialog")?;
                require(!view.git_action_busy && current_range_head(view).is_some_and(|name|fixture_repo(fixture).is_ok_and(|repo|repo.find_reference(&name).is_ok())),"cancelled rename changed the current branch")?;
                fixture.verify_untouched()?;
                println!("PASS actual current branch Ref menu skips Switch, opens Rename, keeps an invalid name in the dialog and cancels without Git changes");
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
                    view.git_history_sidebar_open=true;view.refresh_sidebar_git_history(cx);
                    view.git_history_open=true;
                    view.git_history_options.selected_ref=None;
                    view.git_history_options.all_branches=true;
                    view.git_history_options.max_commits=96;
                    view.git_graph_search_input.update(cx,|input,cx|input.clear(cx));
                    view.refresh_git_history(cx);
                    view.git_sidebar_history.scroll.scroll_to_item(0,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
                window.resize(size(px(1600.),px(1200.)));
            }
            115 => {
                if view.git_history_loading || view.git_loading || view.git_sidebar_history.loading{return Ok(false);}
                if head_outline(true,&fixture.target).is_none(){return Ok(false);}
                let Some(target)=sidebar_target(view,&format!("sidebar-subject:{}",fixture.target))else{return Ok(false);};
                click_center(target,window,cx);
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
                let clip=view.git_sidebar_history.scroll.bounds();
                if let Some(base)=base.filter(|bounds|bounds.size.width>px(4.) && bounds.size.height>px(4.) && bounds.top()>=clip.top() && bounds.bottom()<=clip.bottom()+px(1.)){
                    click(gpui::point(base.left()+base.size.width/2.,base.top()+base.size.height/2.),window,cx);
                } else {
                    if self.waited%20==0{println!("SIDEBAR_MULTI base={base:?}, clip={clip:?}");}
                    entity.update(cx,|view,cx|{
                        view.git_sidebar_history.scroll.scroll_to_item(4,gpui::ScrollStrategy::Top);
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
                let clip=view.git_sidebar_history.scroll.bounds();
                let target=graph_subject(&format!("sidebar-subject:{}",fixture.target));
                if let Some(target)=target.filter(|bounds|bounds.size.width>px(4.) && bounds.size.height>px(4.) && bounds.top()>=clip.top() && bounds.bottom()<=clip.bottom()+px(1.)){
                    click(gpui::point(target.left()+target.size.width/2.,target.top()+target.size.height/2.),window,cx);
                }else{
                    entity.update(cx,|view,cx|{
                        view.git_sidebar_history.scroll.scroll_to_item(0,gpui::ScrollStrategy::Top);
                        cx.notify();
                    });
                    return Ok(false);
                }
            }
            118 => {
                let inspector=&view.git_sidebar_commit_inspector;
                require(!inspector.expanded(&fixture.target) && inspector.expanded(&fixture.base),"collapsing one commit also collapsed the other")?;
                let Some(target)=sidebar_target(view,&format!("sidebar-subject:{}",fixture.target))else{return Ok(false);};
                click_center(target,window,cx);
            }
            119 => {
                let inspector=&view.git_sidebar_commit_inspector;
                let Some(entry)=inspector.entry(&fixture.target)else{return Ok(false);};
                let Some(Ok(snapshot))=entry.result.as_ref()else{return Ok(false);};
                require(inspector.expanded(&fixture.base),"reopening first commit dropped second")?;
                require(self.sidebar_cached_comparison.as_ref().is_some_and(|previous|Arc::ptr_eq(previous,&snapshot.comparison)),"reopening re-discovered immutable commit instead of reusing snapshot")?;
                require(snapshot.comparison.files[1].display_path().contains("b-small"),"sidebar second file mismatch")?;
                let Some(file)=sidebar_target(view,&format!("sidebar-file:{}:1",fixture.target))else{return Ok(false);};
                click_center(file,window,cx);
                println!("PASS native sidebar collapse/reopen reuses the exact committed inventory and line statistics");
            }
            120 => {
                let Some(state)=front_range(view)else{return Ok(false);};
                require(state.snapshot.target_oid==fixture.target && state.snapshot.files.len()==1 && state.snapshot.files[0].display_path().contains("b-small"),"sidebar file opened wrong commit or file")?;
                require(state.text.contains("small unique") && !view.git_graph_compare_center,"sidebar file did not open its own commit diff tab")?;
                require(view.git_sidebar_commit_inspector.expanded(&fixture.base),"explicit file navigation discarded other expanded commit")?;
                fixture.verify_untouched()?;
                println!("PASS native multiple sidebar commit expansions, independent collapse and exact line statistics; second-file navigation leaves Git unchanged");
            }
            121 => {
                let Some(button)=sidebar_target(view,&format!("sidebar-open-all:{}",fixture.target))else{return Ok(false);};
                click_center(button,window,cx);
            }
            122 => {
                let Some((snapshot,_))=commit_tab(view,&fixture.target)else{return Ok(false);};
                require(snapshot.files.len()==2,"Open All Changes lost a file of the commit")?;
                require(view.git_sidebar_commit_inspector.expanded(&fixture.base),"Open All Changes lost independent commit expansion")?;
                fixture.verify_untouched()?;
                println!("PASS native sidebar Open All Changes opens every file of the exact commit and preserves other expanded commit");
            }
            123 => {
                require(view.git_sidebar_commit_inspector.expanded(&fixture.target) && view.git_sidebar_commit_inspector.expanded(&fixture.base),"expanded panels missing before history refresh")?;
                entity.update(cx,|view,cx|view.refresh_sidebar_git_history(cx));
            }
            124 => {
                if view.git_sidebar_history.loading{return Ok(false);}
                let inspector=&view.git_sidebar_commit_inspector;
                let Some(entry)=inspector.entry(&fixture.target)else{return Err("history refresh discarded target expansion".into());};
                let Some(Ok(snapshot))=entry.result.as_ref()else{return Err("history refresh discarded ready inventory".into());};
                require(entry.key.history_request==view.git_sidebar_history.installed_request() && inspector.expanded(&fixture.base),"history refresh did not retain both visible commit expansions")?;
                require(self.sidebar_cached_comparison.as_ref().is_some_and(|previous|Arc::ptr_eq(previous,&snapshot.comparison)),"history refresh recomputed immutable inventory")?;
                require(commit_tab(view,&fixture.target).is_some(),"history refresh discarded the open commit tab")?;
                fixture.verify_untouched()?;
                self.sidebar_cached_comparison=None;
                entity.update(cx,|view,cx|{
                    let open=view.git_branch_range_tabs.iter().map(|tab|tab.instance).collect::<Vec<_>>();
                    for instance in open{view.close_mixed_tab(&WorkbenchTabIdentity::GitBranchCompare(instance),cx);}
                });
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
                    select_scope(view,Some("scoped-parity"),cx);
                    view.git_history_options.file_path=None;
                    view.git_history_options.selected_ref=Some("refs/heads/fixture-base".into());
                    view.git_history_options.all_branches=true;
                    view.git_history_options.favorites_only=false;
                    view.refresh_git_history(cx);
                    view.git_sidebar_history.scroll.scroll_to_item(0,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
            }
            126 => {
                if view.git_history_loading || view.git_sidebar_history.loading{return Ok(false);}
                let repo=git2::Repository::open(fixture.root.join("scoped-parity")).map_err(|e|e.to_string())?;
                let base=repo.refname_to_id("refs/heads/fixture-base").map_err(|e|e.to_string())?.to_string();
                require(view.git_history.as_ref().is_some_and(|h|h.repository_relative_root==Some(Some("scoped-parity".into())) && h.commits.iter().any(|c|c.oid==base)),"scoped history did not resolve nested repository")?;
                let Some(badge)=sidebar_badge(&base,"fixture-base")else{return Ok(false);};
                let clip=view.git_sidebar_history.scroll.bounds();
                let pos=gpui::point(badge.left()+px(5.),badge.top()+badge.size.height/2.);
                if pos.y<clip.top() || pos.y>=clip.bottom(){return Ok(false);}
                right_click(pos,window,cx);
            }
            127 => {
                // The last entries are Compare Files with Current Branch, the favorite,
                // which is disabled offline, and Copy Branch Name.
                choose_menu_entry("up",2,window,cx);
            }
            128 => {
                let base=scoped_repo(fixture)?.refname_to_id("refs/heads/fixture-base").map_err(|e|e.to_string())?.to_string();
                if !ancestor_comparison(view,"refs/heads/fixture-base",&base)?{return Ok(false);}
                fixture.verify_untouched()?;
                println!("PASS actual nested Ref context menu compares same-named branch only within scoped repository");
                entity.update(cx,|view,cx|{
                    close_front_range(view,cx);
                    view.open_center_git_graph(cx);
                    view.compare_git_graph_center_branch("fixture-base".into(),CompareDirection::SelectedToCurrent,view.workspace_generation,cx);
                });
            }
            129 => {
                if !ready(view,0){return Ok(false);}
                let nested=dunce::canonicalize(fixture.root.join("scoped-parity")).map_err(|e|e.to_string())?;
                let repo=git2::Repository::open(&nested).map_err(|e|e.to_string())?;
                let base=repo.refname_to_id("refs/heads/fixture-base").map_err(|e|e.to_string())?.to_string();
                let head=repo.head().map_err(|e|e.to_string())?.target().ok_or("nested HEAD absent")?.to_string();
                let snapshot=view.git_branch_comparison.as_ref().ok_or("nested reverse comparison missing")?;
                require(view.git_branch_comparison_root.as_ref()==Some(&nested) && snapshot.source_oid==base && snapshot.target_oid==head && snapshot.files.len()==1 && snapshot.files[0].display_path()=="nested-only.txt","reverse comparison changed repository or tips")?;
                let Some(row)=view.git_history.as_ref().and_then(|history|history.branches.iter().find(|row|row.remote && row.name=="origin/fixture-base"))else{return Ok(false);};
                let target=GraphRefTarget::branch(view,view.installed_graph_request(),row);
                entity.update(cx,|view,cx|view.compare_graph_ref_with_current(&target,cx));
            }
            130 => {
                let base=scoped_repo(fixture)?.refname_to_id("refs/remotes/origin/fixture-base").map_err(|e|e.to_string())?.to_string();
                if !ancestor_comparison(view,"refs/remotes/origin/fixture-base",&base)?{return Ok(false);}
                fixture.verify_untouched()?;
                println!("PASS nested reverse and exact remote-tracking Ref comparisons, without fetch");
                entity.update(cx,|view,cx|{
                    close_front_range(view,cx);
                    view.close_center_git_graph(cx);
                    view.git_history_options.selected_ref=None;
                    view.refresh_git_history(cx);
                    view.git_sidebar_history.scroll.scroll_to_item(0,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
            }
            131 => {
                if view.git_history_loading || view.git_sidebar_history.loading{return Ok(false);}
                let head=scoped_repo(fixture)?.head().map_err(|e|e.to_string())?.target().ok_or("nested HEAD absent")?.to_string();
                let Some(subject)=sidebar_target(view,&format!("sidebar-subject:{head}"))else{return Ok(false);};
                right_click(gpui::point(subject.left()+subject.size.width/2.,subject.top()+subject.size.height/2.),window,cx);
            }
            132 => {
                // Copy Commit Hash, Copy Commit Subject, Add Tag, Create Branch Here,
                // Checkout Commit. A nested repository has no worktree entry.
                if self.waited==0{choose_menu_entry("down",5,window,cx);return Ok(false);}
                if !window.has_active_dialog(cx){return Ok(false);}
                key("escape",window,cx);
            }
            133 => {
                require(!dialog_open && !view.git_action_busy,"cancelled commit checkout did not close cleanly")?;
                let repo=scoped_repo(fixture)?;
                require(!repo.head_detached().map_err(|e|e.to_string())?,"cancelled commit checkout detached HEAD")?;
                println!("PASS actual nested sidebar commit context menu asks before Checkout; cancel leaves the branch checked out");
                entity.update(cx,|view,cx|{
                    view.open_center_git_graph(cx);
                    view.compare_git_graph_center_branch("fixture-base".into(),CompareDirection::CurrentToSelected,view.workspace_generation,cx);
                    select_scope(view,None,cx);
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
                    view.git_history_sidebar_open=true;
                    view.git_history_open=true;
                    select_scope(view,Some("scoped-parity"),cx);
                    view.git_history_options.selected_ref=None;
                    view.git_history_options.all_branches=true;
                    view.refresh_git_history(cx);
                    view.git_sidebar_history.scroll.scroll_to_item(0,gpui::ScrollStrategy::Top);
                    cx.notify();
                });
            }
            136 => {
                if view.git_history_loading || view.git_sidebar_history.loading{return Ok(false);}
                let head=scoped_repo(fixture)?.head().map_err(|e|e.to_string())?.target().ok_or("nested HEAD absent")?.to_string();
                let Some(subject)=sidebar_target(view,&format!("sidebar-subject:{head}"))else{return Ok(false);};
                right_click(gpui::point(subject.left()+subject.size.width/2.,subject.top()+subject.size.height/2.),window,cx);
            }
            137 => {
                // Copy Commit Hash, Copy Commit Subject, Add Tag, Create Branch Here.
                choose_menu_entry("down",4,window,cx);
            }
            138 => {
                if self.waited<2 || !window.has_active_dialog(cx){return Ok(false);}
                for letter in ["s","c","o","p","e","d","b","r","a","n","c","h"]{key(letter,window,cx);}
            }
            139 => {
                key("enter",window,cx);
            }
            140 => {
                // The file watcher refreshes the lists again shortly after the
                // branch is created, and that closes a menu opened before it.
                if self.waited<20{return Ok(false);}
                if view.git_action_busy || view.git_history_loading || view.git_sidebar_history.loading || dialog_open{return Ok(false);}
                let repo=git2::Repository::open(fixture.root.join("scoped-parity")).map_err(|e|e.to_string())?;
                let head=repo.head().map_err(|e|e.to_string())?.target().ok_or("nested HEAD absent")?;
                require(repo.refname_to_id("refs/heads/scopedbranch").ok()==Some(head),&format!("scoped branch creation failed: {}",view.git_action_status))?;
                require(fixture_repo(fixture)?.find_reference("refs/heads/scopedbranch").is_err(),"scoped branch leaked to root")?;
                let Some(subject)=sidebar_target(view,&format!("sidebar-subject:{head}"))else{return Ok(false);};
                fixture.verify_untouched()?;
                println!("PASS actual nested commit Create Branch menu and its name dialog write only reviewed repository");
                right_click(gpui::point(subject.left()+subject.size.width/2.,subject.top()+subject.size.height/2.),window,cx);
            }
            141 => {
                // Copy Commit Hash, Copy Commit Subject, Add Tag.
                choose_menu_entry("down",3,window,cx);
            }
            142 => {
                if self.waited<2 || !window.has_active_dialog(cx){return Ok(false);}
                for letter in ["s","c","o","p","e","d","t","a","g"]{key(letter,window,cx);}
            }
            143 => {
                key("enter",window,cx);
            }
            144 => {
                if view.git_action_busy || view.git_history_loading || view.git_sidebar_history.loading || dialog_open{return Ok(false);}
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
                    let target=GraphCommitTarget::commit(view,view.git_sidebar_history.installed_request(),oid,"Scoped stale review".into());
                    view.prompt_graph_branch(target,window,cx);
                });
            }
            145 => {
                if self.waited<2 || !window.has_active_dialog(cx){return Ok(false);}
                for letter in ["s","t","a","l","e","s","c","o","p","e"]{key(letter,window,cx);}
            }
            146 => {
                require(window.has_active_dialog(cx),"typing closed the branch name dialog")?;
                entity.update(cx,|view,cx|select_scope(view,None,cx));
            }
            147 => {
                if view.git_history_loading || view.git_sidebar_history.loading{return Ok(false);}
                if dialog_open{
                    key("enter",window,cx);
                    return Ok(false);
                }
                require(!view.git_action_busy,"stale scoped name dialog started a Git writer")?;
                let repo=scoped_repo(fixture)?;
                require(repo.find_reference("refs/heads/stalescope").is_err() && fixture_repo(fixture)?.find_reference("refs/heads/stalescope").is_err(),"stale name dialog wrote a branch")?;
                fixture.verify_untouched()?;
                println!("PASS confirming a name dialog after switching Repository writes to neither repository");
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
                    view.git_history_sidebar_open=true;
                    view.git_history_open=true;
                    select_scope(view,Some("dense-lanes"),cx);
                    view.git_history_options.selected_ref=None;
                    view.git_history_options.file_path=None;
                    view.git_history_options.all_branches=true;
                    view.git_history_options.favorites_only=false;
                    view.git_history_options.merged_visibility=alera_gpui_desktop::git_history::GitMergedBranchVisibility::ShowAll;
                    view.git_history_options.max_commits=96;
                    view.open_center_git_graph(cx);
                    view.refresh_git_history(cx);
                    view.git_center_graph_scroll.scroll_to_item_strict(0,gpui::ScrollStrategy::Top);
                    view.git_sidebar_history.scroll.scroll_to_item(0,gpui::ScrollStrategy::Top);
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
                    select_scope(view,None,cx);
                    view.refresh_git_history(cx);
                    cx.notify();
                });
            }
            151 => {
                if view.git_history_loading{return Ok(false);}
                require(view.git_history.as_ref().is_some_and(|history|history.repository_relative_root==Some(None)),"dense test scope did not return to root")?;
                fixture.verify_untouched()?;
                entity.update(cx,|view,cx|view.open_center_git_graph(cx));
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
                    let commit_target=native_git_commit_ops_ui::GraphCommitTarget::commit(view,view.installed_graph_request(),commit.commit.oid.clone(),commit.commit.subject.clone());
                    let branch=view.git_history.as_ref().and_then(|history|history.branches.iter().find(|row|row.current)).ok_or("retained branch absent")?;
                    let ref_target=native_git_ref_menu_ui::GraphRefTarget::branch(view,view.installed_graph_request(),branch);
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
                    view.git_history_sidebar_open=true;
                    view.git_history_open=true;
                    select_scope(view,Some("scroll-anchor"),cx);
                    view.git_history_options.selected_ref=None;
                    view.git_history_options.search_query=None;
                    view.git_history_options.file_path=None;
                    view.git_history_options.all_branches=true;
                    view.git_history_options.favorites_only=false;
                    view.git_history_options.merged_visibility=GitMergedBranchVisibility::ShowAll;
                    view.git_history_options.max_commits=96;
                    view.open_center_git_graph(cx);
                    view.refresh_git_history(cx);
                    cx.notify();
                });
                window.resize(size(px(1600.),px(1100.)));
            }
            161 => {
                if view.git_history_loading || view.git_sidebar_history.loading{return Ok(false);}
                let history=view.git_history.as_ref().ok_or("scroll fixture history missing")?;
                require(history.repository_relative_root==Some(Some("scroll-anchor".into())) && history.commits.len()==96 && history.truncated,"scroll fixture page not loaded")?;
                let panel=view.git_sidebar_history.history.as_ref().ok_or("Commits panel history missing")?;
                require(panel.commits.len()==50 && panel.truncated,"Commits panel did not stop at Classic's 50 commits")?;
                let constructed=sidebar_constructed_rows();
                if constructed==0 || view.git_sidebar_history.scroll.max_offset().y<px(571.){return Ok(false);}
                let visible=f32::from(view.git_sidebar_history.scroll.bounds().size.height)/28.;
                require(constructed as f32<=visible+4.,&format!("Commits panel eagerly constructed {constructed} rows for {visible} visible"))?;
                println!("PASS Commits panel builds {constructed} of its 50 rows");
                let ready=entity.update(cx,|view,cx|{
                    view.git_sidebar_history.scroll.base_handle().set_offset(gpui::point(px(0.),px(-571.)));
                    let ready=set_graph_reading_offset(view,13,7.);
                    cx.notify();
                    ready
                });
                if !ready{return Ok(false);}
            }
            162 => {
                if view.git_loading
                    || !view.git_snapshot.as_ref().is_some_and(|snapshot| !snapshot.visible_rows("").is_empty())
                {
                    return Ok(false);
                }
                let Some(center)=graph_reading_probe(view)else{return Ok(false);};
                let sidebar=sidebar_reading_offset(view);
                require(center.2==13 && (center.1-7.).abs()<0.5 && (sidebar-571.).abs()<0.5,
                    &format!("initial scroll offsets not applied: center={center:?} sidebar={sidebar:?}"))?;
                let screen_y=graph_reading_screen_y(view,center.2).ok_or("center screen position absent")?;
                let history=Arc::clone(view.git_history.as_ref().ok_or("scroll fixture history missing")?);
                let cache=view.git_graph_render_cache.as_ref().ok_or("scroll fixture graph missing")?;
                let prepared=Arc::clone(&cache.prepared);
                let projection=Arc::clone(&cache.projection);
                let no_op_request=view.git_history_request.wrapping_add(1);
                let repo=git2::Repository::open(fixture.root.join("scroll-anchor")).map_err(|e|e.to_string())?;
                let index=std::fs::read(repo.path().join("index")).map_err(|e|e.to_string())?;
                let selected_commit=center.0.clone();
                self.scroll_fixture=Some(GraphScrollFixture{
                    center,screen_y,sidebar,
                    head:repo.head().map_err(|e|e.to_string())?.target().ok_or("fixture head missing")?,
                    index,selected_commit:selected_commit.clone(),history,prepared,projection,no_op_request,
                    no_op_verified:false,new_commits_dispatched:false,
                });
                let click_checks=entity.update(cx,|view,cx|{
                    view.git_graph_selected_commit=Some(selected_commit.clone());
                    view.refresh_git_history_background(cx);
                    let old_request=no_op_request.wrapping_sub(1);
                    view.git_history_background_loading
                        && view.git_history_loading
                        && exercise_retained_git_graph_clicks(view,&selected_commit,old_request,cx)
                });
                require(click_checks,"background refresh ignored the working-boundary or commit-row click")?;
                println!("PASS retained graph accepts commit and Uncommitted Changes clicks while a background refresh is pending");
            }
            163 => {
                let probe=self.scroll_fixture.as_mut().ok_or("scroll anchor fixture absent")?;
                if !probe.new_commits_dispatched {
                    if !probe.no_op_verified {
                        if view.git_history_loading || view.git_history_background_loading
                            || view.git_history_request!=probe.no_op_request
                            || measured_graph_row_height(view).is_none()
                        {return Ok(false);}
                        let history=view.git_history.as_ref().ok_or("identical refresh removed history")?;
                        let cache=view.git_graph_render_cache.as_ref().ok_or("identical refresh removed graph")?;
                        require(Arc::ptr_eq(history,&probe.history)
                            && Arc::ptr_eq(&cache.prepared,&probe.prepared)
                            && Arc::ptr_eq(&cache.projection,&probe.projection),
                            "identical background refresh replaced history or graph data")?;
                        require(cache.history_request==probe.no_op_request.wrapping_sub(1)
                            && view.git_graph_selected_commit.as_deref()==Some(probe.selected_commit.as_str()),
                            "identical background refresh failed to retain current graph actions or selection")?;
                        require(!view.git_history_loading && !view.git_history_background_loading
                            && view.graph_request_live(probe.no_op_request)
                            && view.graph_request_live(probe.no_op_request.wrapping_sub(1)),
                            "identical background refresh left graph actions disabled")?;
                        probe.verify_reading(view,0)?;
                        let selected_commit=probe.selected_commit.clone();
                        let request=probe.no_op_request;
                        let click_checks=entity.update(cx,|view,cx|
                            exercise_retained_git_graph_clicks(view,&selected_commit,request,cx));
                        require(click_checks,"graph clicks stopped working after an identical background refresh")?;
                        probe.no_op_verified=true;
                        println!("PASS identical background refresh ends loading, keeps graph data and screen position, and accepts both graph and working-tree clicks before and after completion");
                    }
                    let repo=git2::Repository::open(fixture.root.join("scroll-anchor")).map_err(|e|e.to_string())?;
                    let sig=git2::Signature::now("Scroll Fixture","scroll@example.invalid").map_err(|e|e.to_string())?;
                    for added in 0..3{
                        let parent=repo.find_commit(probe.head).map_err(|e|e.to_string())?;
                        let tree=parent.tree().map_err(|e|e.to_string())?;
                        probe.head=repo.commit(Some("HEAD"),&sig,&sig,&format!("scroll new {added}"),&tree,&[&parent]).map_err(|e|e.to_string())?;
                    }
                    probe.new_commits_dispatched=true;
                    entity.update(cx,|view,cx|view.refresh_git_histories(cx));
                    return Ok(false);
                }
                if view.git_history_loading || view.git_sidebar_history.loading || measured_graph_row_height(view).is_none(){return Ok(false);}
                for history in [&view.git_history,&view.git_sidebar_history.history] {
                    require(history.as_ref().and_then(|history|history.commits.first()).is_some_and(|row|row.oid==probe.head.to_string()),"new commits did not reach both histories")?;
                }
                require(view.git_graph_selected_commit.as_deref()==Some(probe.selected_commit.as_str()),"new commits discarded the selected commit")?;
                probe.verify_reading(view,3)?;
                probe.verify_untouched(&fixture.root)?;
                println!("PASS actual 3 new Git commits preserve the selected commit and the center 13->16 OID anchor on screen; the Commits panel keeps its scroll position");
                let count=view.git_graph_render_cache.as_ref().ok_or("auto page projection missing")?.projection.len();
                let viewport=f32::from(view.git_center_graph_scroll.0.borrow().base_handle.bounds().size.height);
                let position=count.saturating_sub((viewport/28.).ceil() as usize+2);
                self.auto_page_request=Some(view.git_history_request);
                let ready=entity.update(cx,|view,cx|{
                    let ready=set_graph_reading_offset(view,position,11.);
                    cx.notify();
                    ready
                });
                if !ready{return Ok(false);}
                self.auto_page_anchor=Some(graph_reading_probe(entity.read(cx)).ok_or("auto page anchor missing")?);
            }
            164 => {
                let request=self.auto_page_request.ok_or("auto page baseline missing")?;
                if view.git_history_loading || view.git_history_request==request{return Ok(false);}
                require(view.git_history_request==request.wrapping_add(1),"auto page dispatched duplicate requests")?;
                if measured_graph_row_height(view).is_none(){return Ok(false);}
                let probe=self.scroll_fixture.as_ref().ok_or("scroll anchor fixture absent")?;
                require(view.git_history.as_ref().is_some_and(|history|history.commits.len()==163 && !history.truncated && history.revision_order_reused),"older history page did not grow to 163 using cached revision order")?;
                let center=graph_reading_probe(view).ok_or("center reading anchor absent after auto page")?;
                let expected=self.auto_page_anchor.as_ref().ok_or("requested reading anchor absent")?;
                require(center.0==expected.0 && (center.1-expected.1).abs()<0.5 && center.2==expected.2,
                    &format!("auto page moved its reading anchor: {center:?} expected={expected:?}"))?;
                require((sidebar_reading_offset(view)-probe.sidebar).abs()<0.5 && view.git_sidebar_history.history.as_ref().is_some_and(|history|history.commits.len()==50),
                    "Graph auto page changed the independent Commits panel")?;
                probe.verify_untouched(&fixture.root)?;
                let ready=entity.update(cx,|view,cx|{
                    let ready=set_graph_reading_offset(view,120,7.);
                    cx.notify();
                    ready
                });
                if !ready{return Ok(false);}
                println!("PASS native Graph auto page reuses revision order, expands 96->163 commits once without moving either reading position");
            }
            165 => {
                let Some(center)=graph_reading_probe(view)else{return Ok(false);};
                require(center.2==120,"could not read older history before page shrink")?;
                entity.update(cx,|view,cx|{
                    view.git_history_options.max_commits=96;
                    view.refresh_git_history(cx);
                    cx.notify();
                });
            }
            166 => {
                if view.git_history_loading{return Ok(false);}
                if measured_graph_row_height(view).is_none(){return Ok(false);}
                let history=view.git_history.as_ref().ok_or("short history missing")?;
                require(history.commits.len()==96 && history.truncated,"short page not applied")?;
                let count=view.git_graph_render_cache.as_ref().ok_or("short projection missing")?.projection.len();
                let handle=view.git_center_graph_scroll.0.borrow().base_handle.clone();
                let offset=f32::from(handle.offset().y);
                let max=((count+1) as f32*28.-f32::from(handle.bounds().size.height)).max(0.);
                require(offset<=0.5 && -offset<=max+0.5,&format!("short viewport outside bounds: offset={offset} max={max}"))?;
                println!("PASS native shortened history clamps the viewport offset to valid rows");
                entity.update(cx,|view,cx|{
                    select_scope(view,None,cx);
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
                    select_scope(view,Some("dense-lanes"),cx);
                    view.git_history_options.selected_ref=None;
                    view.git_history_options.search_query=None;
                    view.git_history_options.max_commits=96;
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
                let head=git2::Repository::open(fixture.root.join("dense-lanes")).and_then(|repo|repo.refname_to_id("HEAD")).map_err(|e|e.to_string())?;
                let Some(subject)=graph_subject(&format!("column:{head}"))else{return Ok(false);};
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
                let head=git2::Repository::open(fixture.root.join("dense-lanes")).and_then(|repo|repo.refname_to_id("HEAD")).map_err(|e|e.to_string())?;
                let Some(current)=graph_subject(&format!("column:{head}"))else{return Ok(false);};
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
                let head=git2::Repository::open(fixture.root.join("dense-lanes")).and_then(|repo|repo.refname_to_id("HEAD")).map_err(|e|e.to_string())?;
                let Some(current)=graph_subject(&format!("column:{head}"))else{return Ok(false);};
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
                    select_scope(view,None,cx);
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
                    select_scope(view,Some("scoped-parity"),cx);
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
                    let target=GraphCommitTarget::commit(view,view.installed_graph_request(),base.to_string(),"Scoped base".into());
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
                    let target=GraphCommitTarget::commit(view,view.installed_graph_request(),base.to_string(),"Scoped base".into());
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
                    let target=GraphCommitTarget::commit(view,view.installed_graph_request(),base.to_string(),"Scoped base".into());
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
                    select_scope(view,Some("scroll-anchor"),cx);
                    view.git_history_options.selected_ref=None;
                    view.git_history_options.search_query=None;
                    view.git_history_options.file_path=None;
                    view.git_history_options.all_branches=true;
                    view.git_history_options.favorites_only=false;
                    view.git_history_options.merged_visibility=GitMergedBranchVisibility::ShowAll;
                    view.git_history_options.max_commits=96;
                    view.git_history_open=true;
                    view.open_center_git_graph(cx);
                    view.refresh_git_history(cx);
                    view.git_center_graph_scroll.scroll_to_item_strict(0,gpui::ScrollStrategy::Top);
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
                if measured_graph_row_height(view).is_none(){return Ok(false);}
                let history=view.git_history.as_ref().ok_or("continuous history missing")?;
                let count=history.commits.len();
                require(history.repository_relative_root==Some(Some("scroll-anchor".into())),"continuous auto page lost repository scope")?;
                if let Some((request,center))=self.continuous_page_probe.as_ref(){
                    if view.git_history_request==*request{return Ok(false);}
                    require(view.git_history_request==request.wrapping_add(1),"continuous auto page dispatched duplicate requests")?;
                    let actual=graph_reading_probe(view).ok_or("continuous center anchor missing")?;
                    require(actual.0==center.0 && (actual.1-center.1).abs()<0.5 && actual.2==center.2,&format!("continuous auto page moved its anchor: {actual:?} vs {center:?}"))?;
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
                let rows=view.git_graph_render_cache.as_ref().ok_or("continuous projection missing")?.projection.len();
                let viewport=f32::from(view.git_center_graph_scroll.0.borrow().base_handle.bounds().size.height);
                let position=rows.saturating_sub((viewport/28.).ceil() as usize+2);
                let request=view.git_history_request;
                let ready=entity.update(cx,|view,cx|{
                    let ready=set_graph_reading_offset(view,position,7.);
                    cx.notify();
                    ready
                });
                if !ready{return Ok(false);}
                let center=graph_reading_probe(entity.read(cx)).ok_or("continuous center request anchor absent")?;
                self.continuous_page_probe=Some((request,center));
                return Ok(false);
            }
            189 => {
                self.auto_page_request=Some(view.git_history_request);
                let count=view.git_graph_render_cache.as_ref().ok_or("terminal page missing")?.projection.len();
                entity.update(cx,|view,cx|{
                    view.git_center_graph_scroll.scroll_to_item_strict(count.saturating_sub(1),gpui::ScrollStrategy::Bottom);
                    cx.notify();
                });
            }
            190 => {
                if self.waited<4{return Ok(false);}
                require(self.auto_page_request==Some(view.git_history_request) && !view.git_history_loading && !view.git_graph_more_available(),"scrolling completed history requested another page")?;
                println!("PASS continuous native auto pages 96->192->288->393: one request per page, exact reading anchors, no terminal request");
                entity.update(cx,|view,cx|{
                    select_scope(view,Some("scoped-parity"),cx);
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
