//! Shared Classic model files; no network or hashing on the GPUI render thread.
use super::*;
use alera_core::whisper_models::{self as whisper,ModelStatus,WhisperModel,StoreLock,MODELS,LOCAL_MODEL_PATH};
use std::sync::{Arc,atomic::{AtomicBool,Ordering}};

pub(super) struct Transfer {
    pub(super) id:&'static str,
    cancel:Arc<AtomicBool>,
}
#[derive(Default)]
pub(super) struct WhisperModelsUi {
    pub(super) rows:Option<Vec<Option<ModelStatus>>>,
    pub(super) refreshing:bool,
    refresh_pending:bool,
    pub(super) selecting:bool,
    pub(super) transfer:Option<Transfer>,
    pub(super) queue:std::collections::VecDeque<usize>,
    pub(super) outcomes:std::collections::HashMap<&'static str,String>,
    pub(super) removing:bool,
    pub(super) remove_confirmation:Option<usize>,
    pub(super) status:String,
    suspect:std::collections::HashSet<&'static str>,
    #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
    pub(super) fixture_root:Option<PathBuf>,
    #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
    pub(super) fixture_catalog:Option<[WhisperModel;4]>,
    #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
    pub(super) fixture_port:Option<u16>,
}
impl Drop for WhisperModelsUi{
    fn drop(&mut self){if let Some(job)=&self.transfer{job.cancel.store(true,Ordering::Release);}}
}
impl WhisperModelsUi{
    fn root(&self)->Option<PathBuf>{
        #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
        if let Some(root)=&self.fixture_root{return Some(root.clone());}
        whisper::classic_support_directory()
    }
    fn catalog(&self)->[WhisperModel;4]{
        #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
        if let Some(catalog)=self.fixture_catalog{return catalog;}
        MODELS
    }
}
fn human_size(bytes:u64)->String{
    if bytes>=1_048_576{format!("{:.1} MiB",bytes as f64/1_048_576.0)}
    else if bytes>=1024{format!("{:.1} KiB",bytes as f64/1024.0)}
    else{format!("{bytes} B")}
}
const SELECT_PROBES:[&str;4]=["whisper-select-tiny","whisper-select-base","whisper-select-small","whisper-select-turbo"];
const DOWNLOAD_PROBES:[&str;4]=["whisper-download-tiny","whisper-download-base","whisper-download-small","whisper-download-turbo"];
const REMOVE_PROBES:[&str;4]=["whisper-remove-tiny","whisper-remove-base","whisper-remove-small","whisper-remove-turbo"];

impl Workbench {
    pub(super) fn refresh_whisper_models(&mut self,cx:&mut Context<Self>){
        let state=&mut self.whisper_models;
        if state.refreshing{state.refresh_pending=true;return;}
        let Some(root)=state.root() else{state.rows=None;state.status="Classic model storage unavailable.".into();cx.notify();return;};
        let catalog=state.catalog();
        state.refreshing=true;
        cx.notify();
        cx.spawn(async move|owner,cx|{
            let rows=cx.background_spawn(async move{
                catalog.iter().map(|model|model.status(&root,cfg!(target_os="macos")).ok()).collect::<Vec<_>>()
            }).await;
            let _=owner.update(cx,|view,cx|{
                view.whisper_models.rows=Some(rows);
                view.whisper_models.refreshing=false;
                if std::mem::take(&mut view.whisper_models.refresh_pending){view.refresh_whisper_models(cx);}
                cx.notify();
            });
        }).detach();
    }

    fn verify_whisper_model(&mut self,index:usize,cx:&mut Context<Self>){
        if self.settings_section.as_deref()!=Some("aiDictation") || self.settings_shared_busy
            || self.settings_shared_error.is_some() || !self.settings_native_profile_migrated {
            return;
        }
        let state=&mut self.whisper_models;
        if state.selecting || state.removing || state.transfer.is_some() || state.refreshing || state.remove_confirmation.is_some() {return;}
        let Some(model)=state.catalog().get(index).copied() else{return;};
        if !state.rows.as_ref().and_then(|rows|rows.get(index)).copied().flatten().is_some_and(|s|s.installed){return;}
        let Some(expected)=self.settings_extra_values.get(LOCAL_MODEL_PATH).cloned() else{return;};
        let Some(bridge)=self.runtime_bridge.clone() else{return;};
        let Some(root)=state.root() else{return;};
        state.selecting=true;
        state.status=format!("Verifying {} with SHA-256…",model.label);
        self.settings_shared_busy=true;
        self.settings_shared_request=self.settings_shared_request.wrapping_add(1);
        let request=self.settings_shared_request;
        cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{
                let _lock=StoreLock::acquire(&root,&model)?;
                if !model.verify(&root,cfg!(target_os="macos"))?{
                    return Err(std::io::Error::new(std::io::ErrorKind::InvalidData,"Model checksum or installation verification failed."));
                }
                let next=serde_json::json!(model.id);
                if expected==next {
                    let snapshot=bridge.desktop_settings_snapshot()?;
                    if snapshot["values"][LOCAL_MODEL_PATH]!=expected{
                        return Err(std::io::Error::other("Classic changed the model selection; refresh."));
                    }
                    Ok(snapshot)
                }else{bridge.desktop_settings_compare_and_set(LOCAL_MODEL_PATH,&expected,&next)}
            }).await;
            let _=owner.update(cx,|view,cx|{
                view.whisper_models.selecting=false;
                if view.settings_shared_request!=request{return;}
                view.settings_shared_busy=false;
                match result{
                    Ok(snapshot)=>{
                        match view.install_shared_desktop_snapshot(&snapshot,cx){
                            Ok(())=>{view.settings_shared_error=None;view.whisper_models.suspect.remove(model.id);view.whisper_models.status=format!("{} verified and selected.",model.label);}
                            Err(_)=>{view.whisper_models.status="Model verified, but shared setting readback failed. Refresh.".into();}
                        }
                    }
                    Err(error)=>{
                        if error.kind()==std::io::ErrorKind::InvalidData {
                            view.whisper_models.suspect.insert(model.id);
                            view.whisper_models.status="Model checksum or file verification failed; use Repair / Download.".into();
                        }else{view.whisper_models.status="Model not selected. Close another active model transfer, or refresh after a Classic change.".into();}
                    }
                }
                view.refresh_whisper_models(cx);
                cx.notify();
            });
        }).detach();
    }

    fn start_whisper_download(&mut self,index:usize,cx:&mut Context<Self>){
        if cfg!(target_os="macos") || self.settings_section.as_deref()!=Some("aiDictation"){return;}
        let state=&mut self.whisper_models;
        // Progress polling is metadata-only. Never make a queued click
        // flicker between enabled and disabled while a transfer owns the slot.
        if state.selecting||state.removing||state.remove_confirmation.is_some()
            ||(state.refreshing&&state.transfer.is_none()){return;}
        let Some(model)=state.catalog().get(index).copied() else{return;};
        let Some(row)=state.rows.as_ref().and_then(|rows|rows.get(index)).copied().flatten() else{return;};
        if row.installed&&!state.suspect.contains(model.id){return;}
        if state.transfer.as_ref().is_some_and(|job|job.id==model.id)||state.queue.contains(&index){return;}
        if state.transfer.is_some() {
            state.queue.push_back(index);
            cx.notify();
            return;
        }
        self.run_whisper_download(index,cx);
    }

    fn run_whisper_download(&mut self,index:usize,cx:&mut Context<Self>){
        // The pending queue is owned by the Workbench, not the Settings
        // dialog. Closing the dialog doesn't cancel an explicit download.
        let state=&mut self.whisper_models;
        if state.transfer.is_some()||state.selecting||state.removing{return;}
        #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
        let fixture=match (&state.fixture_root,state.fixture_port){
            (Some(root),Some(port))=>Some((root.clone(),port)),
            (Some(_),None)=>return, // No real network in an isolated smoke.
            _=>None,
        };
        let Some(model)=state.catalog().get(index).copied() else{return;};
        let Some(bridge)=self.runtime_bridge.clone() else{
            state.queue.clear();
            state.status="Updated Runtime CLI required for model download.".into();cx.notify();return;
        };
        let cancel=Arc::new(AtomicBool::new(false));
        state.outcomes.remove(model.id);
        state.transfer=Some(Transfer{id:model.id,cancel:cancel.clone()});
        state.status=format!("Downloading {}. Partial data is retained on pause.",model.label);
        cx.notify();
        let worker_cancel=cancel.clone();
        let poll_cancel=cancel.clone();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{
                #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
                if let Some((root,port))=fixture{
                    return bridge.whisper_model_fixture_download(model.id,&root,port,&worker_cancel);
                }
                bridge.whisper_model_download(model.id,&worker_cancel)
            }).await;
            let _=owner.update(cx,|view,cx|{
                if view.whisper_models.transfer.as_ref().map(|job|job.id)!=Some(model.id){return;}
                view.whisper_models.transfer=None;
                view.whisper_models.outcomes.insert(model.id,result.as_ref().map(String::as_str).unwrap_or("unacknowledged").to_owned());
                if result.as_ref().is_ok_and(|s|s=="installed"){view.whisper_models.suspect.remove(model.id);}
                view.whisper_models.status=match result{
                    Ok(status) if status=="installed"=>format!("{} downloaded and SHA-256 verified. Choose Verify & Select to use it.",model.label),
                    Ok(status) if status=="busy"=>"Classic or another GPUI window is managing this model; retry after it finishes.".into(),
                    Ok(status) if status=="paused"=>"Paused; partial data retained.".into(),
                    Err(_) if cancel.load(Ordering::Acquire)=>"Pause was not acknowledged; refresh retained data before retrying.".into(),
                    _=>"Model download did not finish. Refresh and Resume or Repair; invalid data will not be selected.".into(),
                };
                view.refresh_whisper_models(cx);
                // Only the exiting worker can hand off to the next queued
                // job. A requested pause is not a completed cancellation.
                if let Some(next)=view.whisper_models.queue.pop_front(){
                    view.run_whisper_download(next,cx);
                }
                cx.notify();
            });
        }).detach();
        // Poll metadata only, at a bounded rate. The CLI owns network and
        // hashing; the settings dialog can close without blocking the editor.
        cx.spawn(async move|owner,cx|{
            loop{
                cx.background_executor().timer(Duration::from_millis(750)).await;
                let active=owner.update(cx,|view,cx|{
                    let active=view.whisper_models.transfer.as_ref().is_some_and(|job|Arc::ptr_eq(&job.cancel,&poll_cancel));
                    if active{view.refresh_whisper_models(cx);}
                    active
                }).unwrap_or(false);
                if !active{break;}
            }
        }).detach();
    }

    fn pause_whisper_download(&mut self,id:&str,cx:&mut Context<Self>){
        if let Some(transfer)=self.whisper_models.transfer.as_ref().filter(|t|t.id==id){
            transfer.cancel.store(true,Ordering::Release);
            self.whisper_models.status="Pausing download…".into();
            cx.notify();
        }
    }

    fn cancel_whisper_queue(&mut self,index:usize,cx:&mut Context<Self>){
        self.whisper_models.queue.retain(|queued|*queued!=index);
        // Cancellation of a queued item is not deletion of its partial file.
        cx.notify();
    }

    fn request_whisper_remove(&mut self,index:usize,cx:&mut Context<Self>){
        if cfg!(target_os="macos")||self.settings_section.as_deref()!=Some("aiDictation")
            ||self.settings_shared_busy||self.settings_shared_error.is_some()||!self.settings_native_profile_migrated{return;}
        let state=&mut self.whisper_models;
        if state.transfer.is_some()||!state.queue.is_empty()||state.selecting||state.removing||state.refreshing{return;}
        let Some(model)=state.catalog().get(index).copied()else{return;};
        if self.settings_extra_values.get(LOCAL_MODEL_PATH).and_then(serde_json::Value::as_str).is_none_or(|id|id==model.id){return;}
        if !state.rows.as_ref().and_then(|rows|rows.get(index)).copied().flatten().is_some_and(|row|row.installed||row.needs_verification||row.received>0){return;}
        state.remove_confirmation=Some(index);
        cx.notify();
    }

    fn confirm_whisper_remove(&mut self,index:usize,cx:&mut Context<Self>){
        if cfg!(target_os="macos")||self.settings_section.as_deref()!=Some("aiDictation"){return;}
        let state=&mut self.whisper_models;
        if state.remove_confirmation!=Some(index)||state.transfer.is_some()||!state.queue.is_empty()||state.selecting||state.removing{return;}
        let Some(model)=state.catalog().get(index).copied()else{return;};
        let Some(root)=state.root()else{return;};
        let Some(bridge)=self.runtime_bridge.clone()else{return;};
        state.remove_confirmation=None;
        state.removing=true;
        state.status=format!("Checking whether {} can be safely removed…",model.label);
        cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{
                let lock=StoreLock::acquire(&root,&model)?;
                let snapshot=bridge.desktop_settings_snapshot()?;
                // Default/unmigrated or unreachable Host must fail closed:
                // Classic may still have an unknown legacy model selected.
                if snapshot["present"][LOCAL_MODEL_PATH]!=true{
                    return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,"Authoritative model selection is not initialized"));
                }
                let selected=snapshot["values"][LOCAL_MODEL_PATH].as_str().ok_or_else(||std::io::Error::other("No authoritative model selection"))?;
                lock.remove_unselected(&root,&model,selected)
            }).await;
            let _=owner.update(cx,|view,cx|{
                view.whisper_models.removing=false;
                view.whisper_models.status=match result{
                    Ok(bytes)=>{
                        view.whisper_models.suspect.remove(model.id);
                        format!("{} removed ({})",model.label,human_size(bytes))
                    }
                    Err(error) if error.kind()==std::io::ErrorKind::PermissionDenied=>"Removal refused: selected model or unconfirmed Classic selection.".into(),
                    Err(_)=>"Removal refused or incomplete: model busy, unsafe storage or Host unavailable. Refresh before retrying.".into(),
                };
                view.refresh_whisper_models(cx);
                view.refresh_shared_desktop_settings(cx);
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_whisper_models(&self,cx:&mut Context<Self>)->gpui::AnyElement{
        let state=&self.whisper_models;
        let current=self.settings_extra_values.get(LOCAL_MODEL_PATH).and_then(serde_json::Value::as_str);
        let host_ready=current.is_some()&&!self.settings_shared_busy&&self.settings_shared_error.is_none()&&self.settings_native_profile_migrated;
        let idle=state.transfer.is_none()&&state.queue.is_empty()&&!state.selecting&&!state.removing&&!state.refreshing&&state.remove_confirmation.is_none();
        let can_download=!state.selecting&&!state.removing&&(!state.refreshing||state.transfer.is_some())&&state.remove_confirmation.is_none()&&self.runtime_bridge.is_some()&&!cfg!(target_os="macos");
        let mut panel=div().p_3().bg(rgb(PANEL)).flex().flex_col().gap_2()
            .child(div().flex().items_center().gap_2()
                .child(div().flex_1().text_sm().child("Local Whisper Models"))
                .child(native_components::graph_review_action("whisper-refresh",!state.refreshing,
                    native_components::compact_action("whisper-refresh",if state.refreshing{"Refreshing…"}else{"Refresh"},!state.refreshing)
                        .on_click(cx.listener(|view,_,_,cx|view.refresh_whisper_models(cx))))))
            .child(div().text_xs().text_color(rgb(MUTED)).child("Uses Classic's existing model files. Downloads run one at a time; Pause keeps partial bytes, and queued jobs can be canceled without deleting data."))
            .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{} queued",state.queue.len())))
            .when(cfg!(target_os="macos"),|p|p.child(div().text_xs().text_color(rgb(MUTED)).child("Download or repair in Classic for the required Core ML encoder. Installed models can be verified and selected here.")))
            .when(!host_ready,|p|p.child(div().text_xs().text_color(rgb(MUTED)).child("A compatible running Host is required to change the shared model selection.")))
            .when(!state.status.is_empty(),|p|p.child(div().text_xs().child(state.status.clone())));
        let catalog=state.catalog();
        for (index,model) in catalog.iter().enumerate(){
            let row=state.rows.as_ref().and_then(|rows|rows.get(index)).copied().flatten();
            let active=state.transfer.as_ref().is_some_and(|job|job.id==model.id);
            let selected=current==Some(model.id);
            let queued=state.queue.iter().position(|queued|*queued==index);
            let suspect=state.suspect.contains(model.id);
            let can_select=idle&&host_ready&&row.is_some_and(|s|s.installed);
            let download_ready=can_download&&row.is_some_and(|s|!s.installed||suspect);
            let status=match row{
                None=>if state.refreshing{"Checking files…".into()}else{"Storage unavailable or unsafe entry".into()},
                Some(s) if active=>if s.received==s.total{"Verifying download…".into()}else{format!("Downloading: {} / {}",human_size(s.received),human_size(s.total))},
                Some(_) if queued.is_some()=>format!("Queued · position {}",queued.unwrap_or(0)+1),
                Some(_) if suspect=>"Actual file verification failed — repair required".into(),
                Some(s) if s.installed=>"Installed (Classic checksum marker)".into(),
                Some(s) if s.needs_verification=>"Existing file needs verification or repair".into(),
                Some(s) if s.received>0=>format!("{}: {} / {}",if state.outcomes.get(model.id).is_some_and(|s|s=="paused"){"Paused"}else{"Partial"},human_size(s.received),human_size(s.total)),
                Some(_)=>"Not downloaded".into(),
            };
            let percent=row.map_or(0.0,|s|100.0*s.received.min(s.total) as f32/s.total.max(1) as f32);
            let model_id=model.id;
            let mut controls=div().flex().flex_wrap().gap_1()
                .child(native_components::graph_review_action(SELECT_PROBES[index],can_select,
                    native_components::compact_action(SELECT_PROBES[index],if selected{"Verify"}else{"Verify & Select"},can_select)
                        .on_click(cx.listener(move|view,_,_,cx|view.verify_whisper_model(index,cx)))));
            if active{
                let canceling=state.transfer.as_ref().is_some_and(|t|t.cancel.load(Ordering::Acquire));
                controls=controls.child(native_components::graph_review_action(DOWNLOAD_PROBES[index],!canceling,
                    native_components::compact_action(DOWNLOAD_PROBES[index],if canceling{"Pausing…"}else{"Pause"},!canceling)
                    .on_click(cx.listener(move|view,_,_,cx|view.pause_whisper_download(model_id,cx)))));
            }else if queued.is_some(){
                controls=controls.child(native_components::graph_review_action(DOWNLOAD_PROBES[index],true,
                    native_components::compact_action(DOWNLOAD_PROBES[index],"Cancel queued",true)
                        .on_click(cx.listener(move|view,_,_,cx|view.cancel_whisper_queue(index,cx)))));
            }else if !cfg!(target_os="macos") && row.is_some_and(|s|!s.installed||suspect){
                controls=controls.child(native_components::graph_review_action(DOWNLOAD_PROBES[index],download_ready,
                    native_components::compact_action(DOWNLOAD_PROBES[index],if state.transfer.is_some(){"Queue download"}else if suspect||row.is_some_and(|s|s.needs_verification){"Repair / Download"}else if row.is_some_and(|s|s.received>0){"Resume"}else{"Download"},download_ready)
                        .on_click(cx.listener(move|view,_,_,cx|view.start_whisper_download(index,cx)))));
            }
            if !cfg!(target_os="macos")&&row.is_some_and(|s|s.installed||s.needs_verification||s.received>0){
                let remove_ready=idle&&host_ready&&!selected;
                controls=controls.child(native_components::graph_review_action(REMOVE_PROBES[index],remove_ready,
                    native_components::compact_action(REMOVE_PROBES[index],"Remove",remove_ready)
                        .on_click(cx.listener(move|view,_,_,cx|view.request_whisper_remove(index,cx)))));
            }
            if state.remove_confirmation==Some(index){
                controls=controls.child(div().flex().flex_col().gap_1()
                    .child(div().text_xs().child("Remove this model and its partial data from both Classic and GPUI? Other files are preserved."))
                    .child(div().flex().gap_1()
                        .child(native_components::graph_review_action("whisper-confirm-remove",true,
                            native_components::action_button("whisper-confirm-remove","Confirm removal",false,true)
                                .on_click(cx.listener(move|view,_,_,cx|view.confirm_whisper_remove(index,cx)))))
                        .child(native_components::graph_review_action("whisper-cancel-remove",true,
                            native_components::compact_action("whisper-cancel-remove","Cancel",true)
                                .on_click(cx.listener(|view,_,_,cx|{view.whisper_models.remove_confirmation=None;cx.notify();}))))));
            }
            panel=panel.child(div().p_2().rounded_md().border_1().border_color(rgb(BORDER)).flex().flex_col().gap_1()
                .child(div().flex().items_center().gap_2().child(div().flex_1().text_sm().child(model.label)).child(div().text_xs().text_color(rgb(MUTED)).child(if selected{"Selected".into()}else{human_size(model.total_bytes(cfg!(target_os="macos")))})))
                .child(div().text_xs().text_color(rgb(MUTED)).child(status))
                .when(active||row.is_some_and(|s|!s.installed&&s.received>0),|p|p.child(div().h(px(5.0)).w_full().rounded_md().bg(rgb(TOOLBAR))
                    .child(div().h_full().w(gpui::relative(percent/100.0)).rounded_md().bg(rgb(alera_gpui_desktop::visual_tokens::ACCENT)))))
                .child(controls));
        }
        panel.into_any_element()
    }
}
