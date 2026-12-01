//! Rust Host-owned Git favorites for GPUI Git Graph.
//! Never replace Host data with preview JSON, never block GPUI on CLI I/O.
use super::*;

impl Workbench {
    pub(super) fn refresh_shared_git_favorites(&mut self, cx: &mut Context<Self>) {
        if self.git_favorites_busy {
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.git_history_error = Some("Git favorites need the existing Rust Host/CLI".into());
            cx.notify();
            return;
        };
        let store = self.session_store.clone();
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        self.git_favorites_busy = true;
        self.git_favorites_last_refresh = Instant::now();
        self.git_favorites_request = self.git_favorites_request.wrapping_add(1);
        let request = self.git_favorites_request;
        cx.spawn(async move |view, cx| {
            let query_root = root.clone();
            let result = cx
                .background_spawn(async move {
                    // Unlike an explicit saved [], an absent Native snapshot
                    // must not establish an empty Host tombstone and suppress
                    // a delayed Classic first-time Drift import.
                    match store {
                        Some(store) if store.has_legacy_git_favorites(&query_root)? => {
                            let legacy = store.load_git_favorites(&query_root)?;
                            bridge.git_favorites_seed_native(&query_root, &legacy)
                        }
                        _ => bridge.git_favorites_for_workspace(&query_root),
                    }
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || view.git_favorites_request != request
                    || view.model.root() != root.as_path()
                {
                    return;
                }
                view.git_favorites_busy = false;
                match result {
                    Ok(snapshot) => {
                        match serde_json::from_value::<Vec<String>>(snapshot["branches"].clone()) {
                            Ok(branches) => {
                                if view.git_history_options.favorites != branches {
                                    view.git_history_options.favorites = branches;
                                    if view.git_history_open {
                                        view.refresh_git_history(cx);
                                    }
                                }
                            }
                            Err(_) => view
                                .model
                                .set_status("Host returned malformed Git favorites; unchanged"),
                        }
                    }
                    Err(error) => view.model.set_status(format!(
                        "Git favorites not synchronized; Rust Host unavailable: {error}"
                    )),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn persist_shared_git_favorite(&mut self, branch: String, cx: &mut Context<Self>) {
        if self.git_favorites_busy {
            self.model
                .set_status("Git favorites are syncing; retry the star click");
            cx.notify();
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.model
                .set_status("Cannot save Git favorites without Rust Host");
            cx.notify();
            return;
        };
        let expected = self.git_history_options.favorites.clone();
        let mut next = expected.clone();
        if let Some(index) = next.iter().position(|name| name == &branch) {
            next.remove(index);
        } else {
            next.push(branch);
        }
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        self.git_favorites_busy = true;
        self.git_favorites_last_refresh = Instant::now();
        self.git_favorites_request = self.git_favorites_request.wrapping_add(1);
        let request = self.git_favorites_request;
        cx.spawn(async move |view, cx| {
            let query_root = root.clone();
            let result = cx
                .background_spawn(async move {
                    bridge.git_favorites_compare_and_set(&query_root, &expected, &next)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || view.git_favorites_request != request
                    || view.model.root() != root.as_path()
                {
                    return;
                }
                view.git_favorites_busy = false;
                match result {
                    Ok(snapshot) => {
                        match serde_json::from_value::<Vec<String>>(snapshot["branches"].clone()) {
                            Ok(branches) => {
                                view.git_history_options.favorites = branches;
                                view.model
                                    .set_status("Git favorites saved in Rust Runtime Host");
                                if view.git_history_open {
                                    view.refresh_git_history(cx);
                                }
                            }
                            Err(_) => {
                                view.model.set_status("Git favorites readback invalid");
                                view.refresh_shared_git_favorites(cx);
                            }
                        }
                    }
                    Err(error) => {
                        view.model.set_status(format!(
                            "Git favorites conflict or Host offline; refreshing: {error}"
                        ));
                        view.refresh_shared_git_favorites(cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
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
    let decode=|snapshot:serde_json::Value|serde_json::from_value::<Vec<String>>(snapshot["branches"].clone()).map_err(|_|"Malformed Host favorites readback".to_owned());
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
