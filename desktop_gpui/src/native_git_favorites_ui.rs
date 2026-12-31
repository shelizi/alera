//! Rust Host-owned Git favorites for GPUI Git Graph.
use super::*;
use alera_gpui_desktop::runtime_bridge::{parse_workspace_git_favorites,WorkspaceGitFavorites};
use alera_gpui_desktop::git_history::{has_local_branch,is_favorite_branch,mark_favorite_branches,toggled_favorite_branches,ScopedGitFavorites};

/// Never rebase a stale UI toggle on top of a different client's edit.
fn review_favorite_write(observed:&WorkspaceGitFavorites,scope:&str,expected:&[String])->std::io::Result<()>{
    if observed.scope_key!=scope || observed.branches!=expected{
        return Err(std::io::Error::other("Git favorites changed in another frontend; refresh and retry"));
    }
    Ok(())
}

impl Workbench {
    /// `key` is a local branch name or a full `refs/remotes/` reference.
    pub(super) fn is_graph_favorite(&self,request:u64,key:&str)->bool{
        is_favorite_branch(self.graph_favorites_for(request),key,|name|
            self.graph_history(request).is_some_and(|history|has_local_branch(&history.branches,name)))
    }

    pub(super) fn can_edit_root_git_favorites(&self)->bool{
        !self.git_favorites_busy && self.git_favorites_scope.is_some() && self.runtime_bridge.is_some()
    }

    pub(super) fn can_edit_graph_git_favorites(&self)->bool{
        if self.git_history_options.git_diff_root.is_none(){return self.can_edit_root_git_favorites();}
        !self.git_favorites_busy && self.runtime_bridge.is_some()
            && !self.git_history_loading
            && self.git_history_options.active_scoped_favorites().is_some_and(|scope|scope.confirmed
                && self.git_history.as_ref().is_some_and(|history|history.repository_relative_root.as_ref()==Some(&scope.relative_root)))
    }

    fn update_graph_favorite_flags(&mut self,previous:&[String],cx:&mut Context<Self>){
        let favorites=self.git_history_options.graph_favorites().to_vec();
        if favorites!=previous{
            // Only a favorites-rooted walk must be reloaded. Cosmetic
            // updates retain both viewport and the pending comparison base.
            if self.git_history_options.favorites_only || self.git_history_loading{
                if self.git_history_open{self.refresh_git_history(cx);}
            }else if let Some(history)=self.git_history.as_mut(){
                let history=Arc::make_mut(history);
                mark_favorite_branches(&mut history.branches,&favorites);
                history.branches.sort_by(|a,b|b.current.cmp(&a.current).then(b.favorite.cmp(&a.favorite)).then_with(||a.name.cmp(&b.name)));
            }
        }
        cx.notify();
    }

    /// Install only a reply still addressed to the active workspace and
    /// directory. The actual history snapshot independently confirms the
    /// Git repository before any scoped star can be clicked.
    fn install_favorite_reply(&mut self,directory:Option<&str>,snapshot:WorkspaceGitFavorites){
        if directory.is_none(){
            self.git_favorites_scope=Some(snapshot.scope_key.clone());
            self.git_history_options.favorites=snapshot.branches.clone();
            if let Some(scoped)=self.git_history_options.scoped_favorites.as_mut(){
                if scoped.scope_key==snapshot.scope_key{
                    scoped.branches=snapshot.branches;
                }
            }
        }else if self.git_history_options.git_diff_root.as_deref()==directory{
            if self.git_favorites_scope.as_ref()==Some(&snapshot.scope_key){
                self.git_history_options.favorites=snapshot.branches.clone();
            }
            // If a directory was replaced while the Host read was in flight,
            // do not decorate the previously loaded repository with new pins.
            if !self.git_history_loading && self.git_history.as_ref().is_some_and(|history|
                history.repository_relative_root.as_ref()!=Some(&snapshot.relative_root)){
                self.git_history_options.scoped_favorites=None;
                return;
            }
            self.git_history_options.scoped_favorites=Some(ScopedGitFavorites{
                directory:directory.unwrap().to_owned(),relative_root:snapshot.relative_root,
                scope_key:snapshot.scope_key,branches:snapshot.branches,confirmed:true,
            });
        }
    }

    fn invalidate_favorite_reply(&mut self,directory:Option<&str>){
        if directory.is_none(){self.git_favorites_scope=None;}
        else if let Some(scoped)=self.git_history_options.scoped_favorites.as_mut(){
            if Some(scoped.directory.as_str())==directory{scoped.confirmed=false;}
        }
    }

    pub(super) fn poll_shared_git_favorites_if_due(&mut self,cx:&mut Context<Self>){
        let seconds=if self.git_history_open || self.git_branch_picker_mode.is_some(){2}else{15};
        if self.git_favorites_last_refresh.elapsed()>=Duration::from_secs(seconds){
            self.refresh_shared_git_favorites(cx);
        }
    }

    pub(super) fn refresh_shared_git_favorites(&mut self,cx:&mut Context<Self>){
        if self.git_favorites_busy{return;}
        self.git_favorites_last_refresh=Instant::now();
        let directory=if self.git_history_open{self.git_history_options.git_diff_root.clone()}else{None};
        self.git_favorites_last_directory=directory.clone();
        // The opt-in Workbench fixture must never discover a real user's
        // Host when the isolated test bridge is absent.
        if self.runtime_bridge.is_none(){
            #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
            if std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1"){return;}
            self.runtime_bridge=RuntimeCliBridge::discover().ok();
        }
        let Some(bridge)=self.runtime_bridge.clone()else{
            self.invalidate_favorite_reply(None);
            self.invalidate_favorite_reply(directory.as_deref());
            cx.notify();return;
        };
        let store=self.session_store.clone();
        let root=self.model.root().to_path_buf();
        let selected=self.git_scope();
        let generation=self.workspace_generation;
        self.git_favorites_busy=true;
        self.git_favorites_request=self.git_favorites_request.wrapping_add(1);
        let request=self.git_favorites_request;
        cx.spawn(async move |view,cx|{
            let query_root=root.clone();
            let query_directory=directory.clone();
            let (root_result,scoped_result)=cx.background_spawn(async move{
                let root_result=(||{
                    if let Some(directory)=&selected{return bridge.git_favorites_for_directory(&query_root,directory);}
                    let snapshot=match store{
                        Some(store) if store.has_legacy_git_favorites(&query_root)?=>{
                            let legacy=store.load_git_favorites(&query_root)?;
                            bridge.git_favorites_seed_native(&query_root,&legacy)
                        }
                        _=>bridge.git_favorites_for_workspace(&query_root),
                    }?;
                    parse_workspace_git_favorites(&snapshot)
                })();
                // A folder project may have no root Git repository. Its
                // scoped request is independent of root discovery failure.
                let scoped_result=query_directory.as_deref().map(|dir|bridge.git_favorites_for_directory(&query_root,dir));
                (root_result,scoped_result)
            }).await;
            view.update(cx,|view,cx|{
                if view.workspace_generation!=generation || view.git_favorites_request!=request || view.model.root()!=root.as_path(){return;}
                view.git_favorites_busy=false;
                let previous=view.git_history_options.graph_favorites().to_vec();
                let root_error=match root_result{
                    Ok(snapshot)=>{view.install_favorite_reply(None,snapshot);None}
                    Err(error)=>{view.invalidate_favorite_reply(None);Some(error)}
                };
                let scoped_current=view.git_history_options.git_diff_root==directory;
                if scoped_current{
                    match scoped_result{
                        Some(Ok(snapshot))=>view.install_favorite_reply(directory.as_deref(),snapshot),
                        Some(Err(error))=>{
                            view.invalidate_favorite_reply(directory.as_deref());
                            view.model.set_quiet_status(format!("Scoped Git favorites unavailable: {error}"));
                        }
                        None=>if let Some(error)=root_error{
                            view.model.set_quiet_status(format!("Git favorites not synchronized: {error}"));
                        }
                    }
                }
                view.update_graph_favorite_flags(&previous,cx);
                if view.git_history_open && view.git_history_options.git_diff_root!=view.git_favorites_last_directory{
                    view.refresh_shared_git_favorites(cx);
                }
            }).ok();
        }).detach();
    }

    pub(super) fn persist_shared_git_favorite(&mut self,branch:String,cx:&mut Context<Self>){
        if !self.can_edit_graph_git_favorites(){
            self.model.set_status("Git favorites scope not synchronized; refresh and retry");
            cx.notify();return;
        }
        let directory=self.git_history_options.git_diff_root.clone();
        self.persist_git_favorite_in_scope(branch,directory,cx);
    }

    /// Source Control's local branch picker always refers to the root.
    pub(super) fn persist_root_git_favorite(&mut self,branch:String,cx:&mut Context<Self>){
        if !self.can_edit_root_git_favorites(){
            self.model.set_status("Root Git favorites not synchronized; refresh and retry");
            cx.notify();return;
        }
        self.persist_git_favorite_in_scope(branch,None,cx);
    }

    fn persist_git_favorite_in_scope(&mut self,branch:String,directory:Option<String>,cx:&mut Context<Self>){
        if directory.is_none() && branch.starts_with("refs/remotes/") && !self.git_metadata_queue.ready() {
            self.model.set_status("Refresh the local branch inventory before saving this favorite");
            cx.notify();return;
        }
        let Some(bridge)=self.runtime_bridge.clone()else{return;};
        let observed=if let Some(dir)=directory.as_deref(){
            self.git_history_options.active_scoped_favorites().filter(|scope|scope.directory==dir)
                .map(|scope|(scope.scope_key.clone(),scope.branches.clone()))
        }else{
            self.git_favorites_scope.clone().map(|scope|(scope,self.git_history_options.favorites.clone()))
        };
        let Some((scope,expected))=observed else{return;};
        let ambiguous=branch.starts_with("refs/remotes/") && if directory.is_some(){
            self.git_history.as_ref().is_some_and(|history|history.branches.iter().any(|row|!row.remote && row.name==branch))
        }else{self.git_local_branches.contains(&branch)};
        if ambiguous{
            self.model.set_status("Ambiguous local/remote favorite name; cannot safely save");
            cx.notify();return;
        }
        let next=toggled_favorite_branches(&expected,&branch,|name|if directory.is_some(){
            self.git_history.as_ref().is_some_and(|history|has_local_branch(&history.branches,name))
        }else{self.git_local_branches.iter().any(|local|local==name)});
        if next.len()>80{
            self.model.set_status("Shared favorites support at most 80 branches");
            cx.notify();return;
        }
        let root=self.model.root().to_path_buf();
        let selected=self.git_scope();
        let generation=self.workspace_generation;
        self.git_favorites_busy=true;
        self.git_favorites_last_refresh=Instant::now();
        self.git_favorites_request=self.git_favorites_request.wrapping_add(1);
        let request=self.git_favorites_request;
        cx.spawn(async move |view,cx|{
            let query_root=root.clone();
            let query_directory=directory.clone().or(selected);
            let result=cx.background_spawn(async move{
                let saved=if let Some(dir)=query_directory.as_deref(){
                    let current=bridge.git_favorites_for_directory(&query_root,dir)?;
                    review_favorite_write(&current,&scope,&expected)?;
                    bridge.git_favorites_cas_for_directory(&query_root,dir,&scope,&expected,&next)?
                }else{
                    let current=parse_workspace_git_favorites(&bridge.git_favorites_for_workspace(&query_root)?)?;
                    review_favorite_write(&current,&scope,&expected)?;
                    parse_workspace_git_favorites(&bridge.git_favorites_compare_and_set(&query_root,&expected,&next)?)?
                };
                review_favorite_write(&saved,&scope,&next)?;
                Ok::<_,std::io::Error>(saved)
            }).await;
            view.update(cx,|view,cx|{
                if view.workspace_generation!=generation || view.git_favorites_request!=request || view.model.root()!=root.as_path(){return;}
                view.git_favorites_busy=false;
                let previous=view.git_history_options.graph_favorites().to_vec();
                match result{
                    Ok(snapshot)=>{
                        view.install_favorite_reply(directory.as_deref(),snapshot);
                        view.update_graph_favorite_flags(&previous,cx);
                        view.model.set_status("Git favorites saved in Rust Runtime Host");
                    }
                    Err(error)=>{
                        view.invalidate_favorite_reply(directory.as_deref());
                        view.model.set_status(format!("Git favorites conflict or Host offline; refreshing: {error}"));
                        view.refresh_shared_git_favorites(cx);
                    }
                }
                if view.git_history_open && view.git_history_options.git_diff_root!=view.git_favorites_last_directory{
                    view.refresh_shared_git_favorites(cx);
                }
                cx.notify();
            }).ok();
        }).detach();
    }
}


fn renamed_favorite_keys(current: &[String], old: &str, new: &str) -> Vec<String> {
    if old == new || !current.iter().any(|name|name == old) {return current.to_vec();}
    // Keep existing new-name pin and every unrelated local/remote pin.
    // Local keys are short names, remote keys have an explicit namespace.
    let new_present=current.iter().any(|name|name==new);
    current.iter().filter_map(|name|{
        if name==old {if new_present {None} else {Some(new.to_owned())}} else {Some(name.clone())}
    }).collect()
}

/// Migrate only the pin that exists in the freshly read Host scope. Never
/// retry a failed CAS: a concurrent Classic star/unstar must not be undone.
fn rename_favorite_snapshot(
    old: &str, new: &str,
    read: impl FnOnce()->Result<Vec<String>,String>,
    write: impl FnOnce(&[String],&[String])->Result<Vec<String>,String>,
) -> Result<(Vec<String>,bool),String> {
    let current=read()?;
    // The persisted legacy short-name namespace cannot disambiguate such a
    // local branch from a fully-qualified remote key. Fail without writing.
    if old.starts_with("refs/remotes/") || new.starts_with("refs/remotes/") {
        return Err("Ambiguous favorite key namespace; update the star manually".into());
    }
    let next=renamed_favorite_keys(&current,old,new);
    if current==next {return Ok((current,false));}
    let saved=write(&current,&next)?;
    if saved!=next {return Err("Host favorite readback differs; refresh before editing".into());}
    Ok((saved,true))
}

pub(super) fn migrate_renamed_git_favorite(
    root: &std::path::Path, bridge: Option<RuntimeCliBridge>,
    store: Option<PreviewSessionStore>, old: &str, new: &str,
) -> Result<(Vec<String>,bool),String> {
    let bridge=bridge.or_else(||RuntimeCliBridge::discover().ok()).ok_or("Rust Host unavailable")?;
    let decode=|snapshot:serde_json::Value|parse_workspace_git_favorites(&snapshot).map(|value|value.branches).map_err(|error|error.to_string());
    rename_favorite_snapshot(old,new,||{
        let snapshot=match store {
            Some(store) if store.has_legacy_git_favorites(root).map_err(|e|e.to_string())?=>{
                let legacy=store.load_git_favorites(root).map_err(|e|e.to_string())?;
                bridge.git_favorites_seed_native(root,&legacy)
            }
            _=>bridge.git_favorites_for_workspace(root),
        }.map_err(|e|e.to_string())?;
        decode(snapshot)
    },|expected,next|{
        decode(bridge.git_favorites_compare_and_set(root,expected,next).map_err(|e|e.to_string())?)
    })
}

#[cfg(test)]
mod rename_tests {
    use super::*;
    #[test]
    fn review_write_rejects_other_scope_and_changed_classic_selection(){
        let observed=WorkspaceGitFavorites{scope_key:"[\"p\",null]".into(),relative_root:None,branches:vec!["main".into()]};
        assert!(review_favorite_write(&observed,"[\"p\",null]",&["main".into()]).is_ok());
        assert!(review_favorite_write(&observed,"[\"other\",null]",&["main".into()]).is_err());
        assert!(review_favorite_write(&observed,"[\"p\",null]",&[]).is_err());
    }
    #[test]
    fn rename_keeps_unrelated_remote_pins_and_deduplicates_new_name() {
        let current=vec!["old".into(),"refs/remotes/origin/old".into(),"other".into()];
        assert_eq!(renamed_favorite_keys(&current,"old","new"),vec!["new","refs/remotes/origin/old","other"]);
        let current=vec!["old".into(),"new".into(),"other".into()];
        assert_eq!(renamed_favorite_keys(&current,"old","new"),vec!["new","other"]);
        assert_eq!(renamed_favorite_keys(&current,"missing","new"),current);
    }
    #[test]
    fn rename_uses_fresh_snapshot_and_one_exact_cas() {
        let current=vec!["old".into(),"classic-added".into()];
        let result=rename_favorite_snapshot("old","new",||Ok(current.clone()),|expected,next|{
            assert_eq!(expected,current);
            assert_eq!(next,["new","classic-added"]);
            Ok(next.to_vec())
        }).unwrap();
        assert_eq!(result,(vec!["new".into(),"classic-added".into()],true));
        let result=rename_favorite_snapshot("old","new",||Ok(vec!["classic-added".into()]),|_,_|panic!("unstarred old ref must not be revived")).unwrap();
        assert_eq!(result,(vec!["classic-added".into()],false));
    }
    #[test]
    fn rename_refuses_conflict_malformed_readback_and_ambiguous_namespace() {
        let attempts=std::cell::Cell::new(0);
        let result=rename_favorite_snapshot("old","new",||Ok(vec!["old".into()]),|_,_|{
            attempts.set(attempts.get()+1);Err("git_favorites_revision_conflict".into())
        });
        assert!(result.is_err());assert_eq!(attempts.get(),1);
        assert!(rename_favorite_snapshot("old","new",||Ok(vec!["old".into()]),|_,_|Ok(vec!["unexpected".into()])).is_err());
        assert!(rename_favorite_snapshot("refs/remotes/origin/old","new",||Ok(vec!["refs/remotes/origin/old".into()]),|_,_|panic!("ambiguous namespace must not write")).is_err());
    }
}
