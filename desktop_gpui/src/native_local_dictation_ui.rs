//! Reviewed local or explicitly authorized remote speech for the exact Composer draft.
//! Nothing writes to a PTY until the existing explicit Send path is used.
use super::*;
#[path = "native_system_dictation.rs"]
mod system_dictation;
use crate::native_microphone::{self as microphone,CaptureControl};
use alera_core::native_remote_dictation_contract::RemoteDictationPlan;
use alera_core::native_ai_assist_contract::NativeSpeechPlan;
use std::sync::{Arc,atomic::{AtomicBool,Ordering}};

#[derive(Clone,Debug,PartialEq,Eq)]
struct Plan{
    model:String,language:Option<String>,timeout:u64,rewrite_mode:String,
    remote:Option<RemoteDictationPlan>,
    system:bool,
}
impl Plan{
    fn from_snapshot(snapshot:&serde_json::Value)->Result<Self,&'static str>{
        let values=&snapshot["values"];
        if values["aiDictation.enabled"]!=true{return Err("Enable AI Dictation in Settings first.");}
        let system=values["aiDictation.transcriptionEngine"]=="systemRecognition" && system_dictation::supported();
        if !system && values["aiDictation.transcriptionEngine"]!="localWhisper"{
            return Err("The saved system speech engine is unavailable on this platform.");
        }
        let model=if system{"systemRecognition"}else{values["aiDictation.localModelId"].as_str()
            .filter(|id|alera_core::whisper_models::MODELS.iter().any(|m|m.id==*id))
            .ok_or("Select a supported local Whisper model in Settings.")?};
        let language=match values.get("aiDictation.language"){
            None=>return Err("Saved dictation language is unavailable."),
            Some(value)=>match value{
            serde_json::Value::Null=>None,
            serde_json::Value::String(value) if !value.is_empty()&&value.len()<=64
                &&value.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_')=>Some(value.clone()),
            _=>return Err("Invalid dictation language setting."),
            }
        };
        let timeout=values["aiDictation.timeoutSeconds"].as_u64().filter(|v|(5..=300).contains(v)).ok_or("Invalid dictation timeout setting.")?;
        let rewrite_mode=values["aiDictation.rewriteMode"].as_str()
            .filter(|value|matches!(*value,"off"|"cleanUp"|"summarize"))
            .ok_or("Invalid dictation processing setting.")?.to_owned();
        Ok(Self{model:model.to_owned(),language,timeout,rewrite_mode,remote:None,system})
    }

    fn load(bridge:&RuntimeCliBridge)->Result<Self,String>{
        let snapshot=bridge.desktop_settings_snapshot().map_err(|_|"Cannot confirm shared dictation settings.".to_owned())?;
        if matches!(snapshot["values"]["aiDictation.transcriptionEngine"].as_str(),Some("openAiCompatible"|"codexSubscription")){
            let remote=bridge.native_remote_dictation_settings(None).map_err(|e|e.to_string())?;
            let plan=RemoteDictationPlan::from_saved(&snapshot,&remote).map_err(str::to_owned)?;
            Ok(Self{model:plan.model_label().into(),language:plan.language.clone(),timeout:plan.timeout_seconds,
                rewrite_mode:plan.rewrite_mode.clone(),remote:Some(plan),system:false})
        }else{Self::from_snapshot(&snapshot).map_err(str::to_owned)}
    }

    fn matches_shared(&self,snapshot:&serde_json::Value)->bool{
        if let Some(plan)=self.remote.as_ref(){plan.matches_shared(snapshot)}
        else{Self::from_snapshot(snapshot).as_ref()==Ok(self)}
    }

    fn label(&self)->&str{
        if let Some(remote)=self.remote.as_ref(){remote.model_label()}
        else if self.system{"System Recognition"}
        else{alera_core::whisper_models::model(&self.model).map_or(self.model.as_str(),|model|model.label)}
    }
}
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub(super) enum DictationStage{Checking,Consent,Recording,Transcribing,Improving,Review}
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub(super) enum DictationOwner{Composer(u64),CommitMessage,SettingsTest}

struct Job{
    owner:DictationOwner,
    generation:u64,
    capture:Arc<CaptureControl>,
    cancelled:Arc<AtomicBool>,
    stage:DictationStage,
    transcript:Option<String>,
    raw:Option<String>,
    processed:Option<String>,
    speech:Option<NativeSpeechPlan>,
    processing_note:Option<String>,
    plan:Option<Plan>,
    audio_ms:u64,
    inference_ms:u64,
}
impl Job{
    fn cancel(&self){self.capture.cancel();self.cancelled.store(true,Ordering::Release);}
}
#[derive(Default)]
pub(super) struct LocalDictationUi{
    job:Option<Job>,
    generation:u64,
    message:Option<(DictationOwner,String)>,
    // Cancelled jobs retain the worker slot until the actual capture or CLI
    // exits. A new recording cannot overlap an old driver or inference job.
    draining:bool,
    #[cfg(all(debug_assertions,feature="workbench-graph-smoke"))]
    pub(super) fixture:bool,
}
impl Drop for LocalDictationUi{
    fn drop(&mut self){if let Some(job)=&self.job{job.cancel();}}
}
impl LocalDictationUi{
    fn fixture(&self)->bool{
        #[cfg(all(debug_assertions,feature="workbench-graph-smoke"))]
        {self.fixture}
        #[cfg(not(all(debug_assertions,feature="workbench-graph-smoke")))]
        {false}
    }
    pub(super) fn busy_for(&self,ticket:u64)->bool{
        self.job.as_ref().is_some_and(|j|j.owner==DictationOwner::Composer(ticket))
    }
    pub(super) fn testing(&self)->bool{self.job.as_ref().is_some_and(|j|j.owner==DictationOwner::SettingsTest)}
    pub(super) fn stage(&self)->Option<DictationStage>{self.job.as_ref().map(|j|j.stage)}
    pub(super) fn transcript(&self)->Option<&str>{self.job.as_ref().and_then(|j|j.transcript.as_deref())}
    pub(super) fn message(&self)->Option<&str>{self.message.as_ref().map(|(_,s)|s.as_str())}
}
impl Workbench{
    pub(super) fn cancel_local_dictation(&mut self,cx:&mut Context<Self>){
        if let Some(job)=self.local_dictation.job.take(){
            job.cancel();
            self.local_dictation.draining=!matches!(job.stage,DictationStage::Review|DictationStage::Consent);
            self.local_dictation.message=Some((job.owner,if job.owner==DictationOwner::SettingsTest{
                "Test cancelled; no transcript saved.".into()
            }else{"Dictation cancelled; draft unchanged.".into()}));
            cx.notify();
        }
    }
    /// Closing or leaving Settings clears its ephemeral result. A Composer
    /// job is cancelled when entering Settings, so two owners never overlap.
    pub(super) fn leave_dictation_settings(&mut self,cx:&mut Context<Self>){
        self.close_remote_credential_input();
        if self.local_dictation.testing(){self.cancel_local_dictation(cx);}
        if self.local_dictation.message.as_ref().is_some_and(|(owner,_)|*owner==DictationOwner::SettingsTest){
            self.local_dictation.message=None;
        }
    }

    fn dictation_owner_active(&self,owner:DictationOwner,cx:&App)->bool{
        match owner{
            DictationOwner::Composer(ticket)=>self.settings_section.is_none()&&self.dictation_composer_input(ticket,cx).is_some(),
            DictationOwner::CommitMessage=>self.settings_section.is_none()&&self.right_sidebar_visible
                &&self.right_sidebar_view==RightSidebarView::Git&&self.dictation_input(owner,cx).is_some(),
            DictationOwner::SettingsTest=>self.settings_section.as_deref()==Some("aiDictation"),
        }
    }
    fn dictation_input(&self,owner:DictationOwner,cx:&App)->Option<Entity<QuickOpenInput>>{
        match owner{
            DictationOwner::Composer(ticket)=>self.dictation_composer_input(ticket,cx),
            DictationOwner::CommitMessage=>(!self.git_action_busy&&!self.git_ai_generate_loading&&!self.git_ai_prompt_loading)
                .then(||self.git_commit_input.clone()),
            DictationOwner::SettingsTest=>None,
        }
    }
    fn dictation_job_matches(&self,generation:u64,owner:DictationOwner,cx:&App)->bool{
        self.local_dictation.job.as_ref().is_some_and(|job|job.generation==generation&&job.owner==owner)
            && self.dictation_owner_active(owner,cx)
    }

    /// A confirmed new shared settings snapshot invalidates an active
    /// recording/review immediately, including cleanup -> summarize changes.
    pub(super) fn dictation_settings_changed(&mut self,snapshot:&serde_json::Value,cx:&mut Context<Self>){
        let changed=self.local_dictation.job.as_ref().is_some_and(|job|{
            job.plan.as_ref().is_some_and(|plan|!plan.matches_shared(snapshot))
        });
        if changed{
            let owner=self.local_dictation.job.as_ref().unwrap().owner;
            self.cancel_local_dictation(cx);
            self.local_dictation.message=Some((owner,"Saved dictation settings changed; start a new recording.".into()));
            cx.notify();
        }
    }

    fn finish_dictation_failure(&mut self,generation:u64,owner:DictationOwner,message:String,cx:&mut Context<Self>){
        if self.local_dictation.generation!=generation{return;}
        let matches=self.dictation_job_matches(generation,owner,cx);
        if let Some(job)=self.local_dictation.job.take(){job.cancel();}
        self.local_dictation.draining=false;
        if matches{self.local_dictation.message=Some((owner,message));}
        cx.notify();
    }
    fn start_local_dictation(&mut self,owner:DictationOwner,window:&mut Window,cx:&mut Context<Self>){
        if self.settings_section.is_some(){return;}
        let Some(input)=self.dictation_input(owner,cx)else{return;};
        if !input.update(cx,|input,cx|input.form_action_ready(window,cx)){return;}
        self.start_dictation_for(owner,cx);
    }

    fn start_settings_dictation_test(&mut self,cx:&mut Context<Self>){
        if self.settings_shared_busy||self.settings_shared_error.is_some()||!self.settings_native_profile_migrated{return;}
        self.start_dictation_for(DictationOwner::SettingsTest,cx);
    }

    fn start_dictation_for(&mut self,owner:DictationOwner,cx:&mut Context<Self>){
        if self.local_dictation.job.is_some()||self.local_dictation.draining||!self.dictation_owner_active(owner,cx){return;}
        let fixture=self.local_dictation.fixture();
        if !microphone::supported()&&!fixture{return;}
        let Some(bridge)=self.runtime_bridge.clone()else{
            self.local_dictation.message=Some((owner,"Connect to a compatible Runtime Host first.".into()));cx.notify();return;
        };
        let capture=Arc::new(CaptureControl::default());
        let cancelled=Arc::new(AtomicBool::new(false));
        self.local_dictation.generation=self.local_dictation.generation.wrapping_add(1);
        let generation=self.local_dictation.generation;
        self.local_dictation.job=Some(Job{owner,generation,capture:capture.clone(),cancelled:cancelled.clone(),
            stage:DictationStage::Checking,transcript:None,raw:None,processed:None,speech:None,processing_note:None,plan:None,audio_ms:0,inference_ms:0});
        self.local_dictation.message=None;
        cx.notify();
        let preflight_bridge=bridge.clone();
        let preflight_cancel=cancelled.clone();
        cx.spawn(async move|weak,cx|{
            let result=cx.background_spawn(async move{
                let plan=Plan::load(&preflight_bridge)?;
                if plan.system{
                    system_dictation::probe(plan.language.as_deref(),&preflight_cancel).map_err(|e|e.to_string())?;
                }else if plan.remote.is_none(){
                    let installed=preflight_bridge.native_local_dictation_probe(&plan.model,fixture,&preflight_cancel).map_err(|error|{
                        if error.kind()==std::io::ErrorKind::Unsupported{"Update Runtime CLI with local-whisper support.".to_owned()}
                        else{"Local Whisper capability check failed.".to_owned()}
                    })?;
                    if !installed{return Err("Download and verify the selected Whisper model in Settings.".into());}
                }
                let speech=if plan.rewrite_mode!="off"{
                    preflight_bridge.native_speech_plan().ok().flatten().filter(|p|p.mode==plan.rewrite_mode)
                }else{None};
                Ok::<_,String>((plan,speech))
            }).await;
            let _=weak.update(cx,|view,cx|{
                if !view.dictation_job_matches(generation,owner,cx){
                    view.finish_dictation_failure(generation,owner,"Dictation cancelled.".into(),cx);return;
                }
                match result{
                    Ok((plan,speech))=>{
                        let job=view.local_dictation.job.as_mut().unwrap();
                        job.plan=Some(plan.clone());
                        if plan.rewrite_mode!="off"&&speech.is_none(){
                            job.processing_note=Some("Speech processing unavailable. Raw transcript will be kept. Choose Codex, Claude or Pi in AI Assist > Speech Messages.".into());
                        }
                        job.speech=speech;
                        if plan.remote.is_some()||plan.system||job.speech.is_some(){
                            // Explicit consent is bound to this generation and exact
                            // destination. No device opens until the separate click.
                            job.stage=DictationStage::Consent;
                        }else{
                            job.stage=DictationStage::Recording;
                            view.capture_and_transcribe(generation,owner,bridge,plan,capture,cancelled,fixture,cx);
                        }
                    }
                    Err(error)=>view.finish_dictation_failure(generation,owner,error,cx),
                }
                cx.notify();
            });
        }).detach();
        // Ensure a tab switch, hidden/closed composer, workspace replacement,
        // or settings opening aborts the capture without a stale insertion.
        cx.spawn(async move|weak,cx|{
            loop{
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let active=weak.update(cx,|view,cx|{
                    if view.local_dictation.generation!=generation||view.local_dictation.job.is_none(){return false;}
                    if !view.dictation_job_matches(generation,owner,cx){
                        view.cancel_local_dictation(cx);return false;
                    }
                    // Review has no changing clock; avoid a permanent
                    // repaint every 100 ms while text is waiting for review.
                    if !matches!(view.local_dictation.stage(),Some(DictationStage::Review|DictationStage::Consent)){cx.notify();}
                    true
                }).unwrap_or(false);
                if !active{break;}
            }
        }).detach();
    }

    fn confirm_remote_recording(&mut self,generation:u64,owner:DictationOwner,allow_processing:bool,cx:&mut Context<Self>){
        if !self.dictation_job_matches(generation,owner,cx){return;}
        let Some(bridge)=self.runtime_bridge.clone()else{return;};
        let fixture=self.local_dictation.fixture();
        let Some(job)=self.local_dictation.job.as_mut().filter(|job|job.stage==DictationStage::Consent)else{return;};
        let Some(plan)=job.plan.clone()else{return;};
        if !allow_processing&&job.speech.take().is_some(){
            job.processing_note=Some("Text processing skipped for this recording.".into());
        }
        let speech=job.speech.clone();
        let capture=job.capture.clone();
        let cancelled=job.cancelled.clone();
        job.stage=DictationStage::Checking;
        cx.notify();
        cx.spawn(async move|weak,cx|{
            let probe=bridge.clone();
            let expected=plan.clone();
            let valid=cx.background_spawn(async move{
                Plan::load(&probe).as_ref()==Ok(&expected)
                    &&speech.as_ref().is_none_or(|plan|probe.native_speech_plan().ok().flatten().as_ref()==Some(plan))
            }).await;
            let _=weak.update(cx,|view,cx|{
                if !valid||!view.dictation_job_matches(generation,owner,cx){
                    view.finish_dictation_failure(generation,owner,"Remote or speech processing settings changed; review before recording again.".into(),cx);return;
                }
                view.local_dictation.job.as_mut().unwrap().stage=DictationStage::Recording;
                view.capture_and_transcribe(generation,owner,bridge,plan,capture,cancelled,fixture,cx);
                cx.notify();
            });
        }).detach();
    }

    fn capture_and_transcribe(
        &mut self,generation:u64,owner:DictationOwner,bridge:RuntimeCliBridge,plan:Plan,
        capture:Arc<CaptureControl>,cancelled:Arc<AtomicBool>,fixture:bool,cx:&mut Context<Self>
    ){
        cx.spawn(async move|weak,cx|{
            let pcm=cx.background_spawn(async move{
                #[cfg(all(debug_assertions,feature="workbench-graph-smoke"))]
                if fixture{return microphone::fixture_capture(&capture);}
                microphone::capture(&capture)
            }).await;
            let mut pcm=match pcm{
                Ok(pcm)=>pcm,
                Err(_)=>{
                    let _=weak.update(cx,|view,cx|view.finish_dictation_failure(generation,owner,"Microphone unavailable, recording too short, or recording cancelled.".into(),cx));
                    return;
                }
            };
            let audio_ms=(pcm.len() as u64*1000)/16_000;
            let valid=weak.update(cx,|view,cx|{
                if !view.dictation_job_matches(generation,owner,cx){
                    view.finish_dictation_failure(generation,owner,"Dictation cancelled.".into(),cx);return false;
                }
                let job=view.local_dictation.job.as_mut().unwrap();
                job.stage=DictationStage::Transcribing;job.audio_ms=audio_ms;
                cx.notify();true
            }).unwrap_or(false);
            if !valid{pcm.fill(0);return;}
            let processing_bridge=bridge.clone();
            let processing_cancel=cancelled.clone();
            let result=cx.background_spawn(async move{
                // Re-read authoritative settings after capture. Do not
                // transcribe a recording with an engine/model that changed
                // while it was being recorded, and never fall back remotely.
                let current=Plan::load(&bridge).ok();
                if current.as_ref()!=Some(&plan)||cancelled.load(Ordering::Acquire){
                    pcm.fill(0);return Err("Dictation settings changed or the recording was cancelled.".to_owned());
                }
                let started=Instant::now();
                let text=if let Some(remote)=plan.remote.as_ref(){
                    bridge.native_remote_dictation_transcribe(remote,pcm,&cancelled)
                }else if plan.system{
                    system_dictation::transcribe(plan.language.as_deref(),pcm,plan.timeout,&cancelled)
                }else{
                    bridge.native_local_dictation_transcribe(&plan.model,plan.language.as_deref(),pcm,plan.timeout,fixture,&cancelled)
                }.map_err(|error|error.to_string())?;
                let inference_ms=started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                // Recheck after inference as well, before exposing any result.
                let current=Plan::load(&bridge).ok();
                if current.as_ref()!=Some(&plan)||cancelled.load(Ordering::Acquire){
                    return Err("Saved dictation settings changed; result discarded.".into());
                }
                Ok((text,inference_ms))
            }).await;
            let _=weak.update(cx,|view,cx|{
                if !view.dictation_job_matches(generation,owner,cx){
                    view.finish_dictation_failure(generation,owner,"Dictation cancelled.".into(),cx);return;
                }
                match result{
                    Ok((text,inference_ms))=>{
                        let job=view.local_dictation.job.as_mut().unwrap();
                        job.raw=Some(text.clone());
                        job.transcript=Some(text.clone());
                        job.inference_ms=inference_ms;
                        if let Some(speech)=job.speech.clone(){
                            job.stage=DictationStage::Improving;
                            view.process_speech_result(generation,owner,processing_bridge,speech,text,processing_cancel,cx);
                        }else{job.stage=DictationStage::Review;}
                    }
                    Err(message)=>view.finish_dictation_failure(generation,owner,message,cx),
                }
                cx.notify();
            });
        }).detach();
    }
    fn process_speech_result(&mut self,generation:u64,owner:DictationOwner,bridge:RuntimeCliBridge,
        speech:NativeSpeechPlan,raw:String,cancelled:Arc<AtomicBool>,cx:&mut Context<Self>){
        cx.spawn(async move|weak,cx|{
            let result=cx.background_spawn(async move{
                if cancelled.load(Ordering::Acquire){return Err("Speech processing cancelled".to_owned());}
                if bridge.native_speech_plan().ok().flatten().as_ref()!=Some(&speech){
                    return Err("Speech settings changed; raw transcript retained.".into());
                }
                let result=bridge.native_speech_process(&speech,&raw,&cancelled).map_err(|e|e.to_string())?;
                if bridge.native_speech_plan().ok().flatten().as_ref()!=Some(&speech){
                    return Err("Speech settings changed; raw transcript retained.".into());
                }
                Ok(result)
            }).await;
            let _=weak.update(cx,|view,cx|{
                if !view.dictation_job_matches(generation,owner,cx){
                    view.finish_dictation_failure(generation,owner,"Dictation cancelled.".into(),cx);return;
                }
                let Some(job)=view.local_dictation.job.as_mut().filter(|j|j.stage==DictationStage::Improving)else{return;};
                job.stage=DictationStage::Review;
                match result{
                    Ok(text)=>{
                        job.processed=Some(text.clone());job.transcript=Some(text);
                        job.processing_note=Some("Processed transcript ready. You can switch back to the original.".into());
                    }
                    Err(_)=>job.processing_note=Some("Speech processing unavailable, failed or changed. Original transcript retained.".into()),
                }
                cx.notify();
            });
        }).detach();
    }
    fn render_processing_review(&self,job:&Job,cx:&mut Context<Self>)->gpui::AnyElement{
        let locale = self.settings_menu_locale;
        let generation=job.generation;let owner=job.owner;
        let mut row=div().flex().flex_col().gap_1();
        if let Some(note)=job.processing_note.as_ref(){
            row=row.child(div().text_xs().text_color(rgb(MUTED)).child(note.clone()));
        }
        if let Some(processed)=job.processed.as_ref(){
            let showing_processed=job.transcript.as_ref()==Some(processed);
            let caption=if showing_processed{"Use original"}else{"Use processed"};
            row=row.child(div().flex().items_center().gap_2()
                .child(div().text_xs().text_color(rgb(MUTED)).child(if showing_processed{tr(locale, "Processed")}else{tr(locale, "Original")}))
                .child(native_components::graph_review_action("dictation-toggle-processed",true,
                    native_components::compact_action("dictation-toggle-processed",tr(locale, caption),true)
                    .on_click(cx.listener(move|view,_,_,cx|{
                        if !view.dictation_job_matches(generation,owner,cx){return;}
                        if let Some(job)=view.local_dictation.job.as_mut().filter(|j|j.stage==DictationStage::Review){
                            if let (Some(raw),Some(processed))=(&job.raw,&job.processed){
                                job.transcript=Some(if job.transcript.as_ref()==Some(processed){raw.clone()}else{processed.clone()});
                                cx.notify();
                            }
                        }
                    })))));
        }
        row.into_any_element()
    }

    fn stop_dictation_for(&mut self,owner:DictationOwner,cx:&mut Context<Self>){
        if let Some(job)=self.local_dictation.job.as_ref().filter(|j|j.owner==owner&&j.stage==DictationStage::Recording&&j.capture.started()){
            job.capture.stop();
            cx.notify();
        }
    }
    fn insert_local_dictation(&mut self,owner:DictationOwner,window:&mut Window,cx:&mut Context<Self>){
        let Some(job)=self.local_dictation.job.as_ref().filter(|j|j.owner==owner&&j.stage==DictationStage::Review)else{return;};
        let Some(text)=job.transcript.clone()else{return;};
        let Some(input)=self.dictation_input(owner,cx)else{self.cancel_local_dictation(cx);return;};
        if !input.update(cx,|input,cx|input.form_action_ready(window,cx)){return;}
        let mut draft=input.read(cx).query().to_owned();
        if !draft.is_empty()&&!draft.chars().last().is_some_and(char::is_whitespace){draft.push(' ');}
        draft.push_str(&text);
        if !input.update(cx,|input,cx|input.set_query(&draft,cx)){
            self.local_dictation.message=Some((owner,"Transcript exceeds the text limit. Shorten the draft and try again.".into()));
            cx.notify();return;
        }
        self.local_dictation.job=None;
        self.local_dictation.message=Some((owner,"Transcript added to draft. Review before sending.".into()));
        window.focus(&input.read(cx).focus_handle(cx),cx);
        cx.notify();
    }

    fn render_remote_recording_consent(&self,job:&Job,cx:&mut Context<Self>)->Option<gpui::AnyElement>{
        if job.stage!=DictationStage::Consent{return None;}
        let plan=job.plan.as_ref()?;
        let generation=job.generation;
        let owner=job.owner;
        let locale=self.settings_menu_locale;
        let mut panel=div().p_2().flex().flex_col().gap_2().rounded_md().border_1().border_color(rgb(BORDER))
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tr(locale,"Review recording destinations")));
        if let Some(remote)=plan.remote.as_ref(){
            let cleartext=remote.config.base_url.as_deref().is_some_and(|url|url.starts_with("http://"))&&remote.engine=="openAiCompatible";
            panel=panel.child(div().text_xs().child(tr_message(locale, &format!("Audio: {} · {}",remote.provider_label(),remote.model_label()))))
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale,"Stopping sends audio to this service, which may retain it.")))
                .when(cleartext,|row|row.child(div().text_xs().child(tr(locale,"HTTP endpoint: audio transport is not encrypted."))));
        }else if plan.system{
            panel=panel.child(div().text_xs().child(tr(locale,"Audio: Windows system speech recognition")))
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale,"The platform speech service handles recognition. No Whisper model is required.")));
        }else{
            panel=panel.child(div().text_xs().child(tr(locale,"Audio: local Whisper only")));
        }
        if let Some(speech)=job.speech.as_ref(){
            panel=panel.child(div().text_xs().child(tr_message(locale, &format!("{} text: {} · {}",speech.mode_label(),speech.agent,
                if speech.model.is_empty(){tr(locale, "CLI default")}else{speech.model.clone()}))))
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale,"Only the transcript is sent to AI Assist; subscription usage and provider retention may apply.")));
        }
        panel=panel.child(native_components::graph_review_action("dictation-allow-remote",true,
            native_components::compact_action("dictation-allow-remote",tr(locale,"Allow and Record"),true)
                .on_click(cx.listener(move|view,_,_,cx|view.confirm_remote_recording(generation,owner,true,cx)))));
        if job.speech.is_some(){
            panel=panel.child(native_components::graph_review_action("dictation-skip-processing",true,
                native_components::compact_action("dictation-skip-processing",tr(locale,"Record Without Text Processing"),true)
                    .on_click(cx.listener(move|view,_,_,cx|view.confirm_remote_recording(generation,owner,false,cx)))));
        }
        Some(panel.into_any_element())
    }

    /// Controls remain visible in the fixed Settings header during capture,
    /// even when the catalog row is scrolled out of view.
    pub(super) fn render_dictation_test_transport(&self,cx:&mut Context<Self>)->Option<gpui::AnyElement>{
        let job=self.local_dictation.job.as_ref().filter(|job|
            job.owner==DictationOwner::SettingsTest&&job.stage!=DictationStage::Review)?;
        let generation=job.generation;
        let locale=self.settings_menu_locale;
        let status=match job.stage{
            DictationStage::Checking=>tr(locale,"Checking saved test configuration…"),
            DictationStage::Consent=>tr(locale,"Review recording destinations in Test AI Dictation"),
            DictationStage::Recording if job.capture.started()=>format!("{} · {:.1}s / 120s",tr(locale,"Test recording"),job.capture.samples() as f64/16_000.0),
            DictationStage::Recording=>tr(locale,"Opening default microphone…"),
            DictationStage::Transcribing=>if job.plan.as_ref().is_some_and(|p|p.remote.is_some()){tr(locale,"Testing remote transcription…")}else if job.plan.as_ref().is_some_and(|p|p.system){tr(locale,"Testing system recognition…")}else{tr(locale,"Testing local Whisper…")},
            DictationStage::Improving=>tr(locale,"Processing transcript…"),
            DictationStage::Review=>return None,
        };
        let mut row=div().h(px(36.0)).flex_shrink_0().px_3().rounded_md()
            .bg(rgb(TOOLBAR)).flex().items_center().gap_2()
            .child(icon(UiIcon::Mic,14.0,alera_gpui_desktop::visual_tokens::ACCENT))
            .child(div().flex_1().min_w_0().text_xs().truncate().child(tr_message(locale, &status)));
        if job.stage==DictationStage::Recording&&job.capture.started(){
            row=row.child(native_components::graph_review_action("dictation-test-stop",true,
                native_components::compact_action("dictation-test-stop",tr(locale,"Stop"),true)
                    .on_click(cx.listener(move|view,_,_,cx|{
                        if view.dictation_job_matches(generation,DictationOwner::SettingsTest,cx){
                            view.stop_dictation_for(DictationOwner::SettingsTest,cx);
                        }
                    }))));
        }
        Some(row.child(native_components::graph_review_action("dictation-test-cancel",true,
            native_components::compact_action("dictation-test-cancel",tr(locale,"Cancel"),true)
                .on_click(cx.listener(move|view,_,_,cx|{
                    if view.dictation_job_matches(generation,DictationOwner::SettingsTest,cx){
                        view.cancel_local_dictation(cx);
                    }
                })))).into_any_element())
    }

    pub(super) fn render_dictation_test_settings(&self,cx:&mut Context<Self>)->gpui::AnyElement{
        let state=&self.local_dictation;
        let locale=self.settings_menu_locale;
        let owner=DictationOwner::SettingsTest;
        let job=state.job.as_ref().filter(|job|job.owner==owner);
        let supported=microphone::supported()||state.fixture();
        let enabled=self.settings_extra_values.get("aiDictation.enabled")==Some(&serde_json::json!(true));
        let local=self.settings_extra_values.get("aiDictation.transcriptionEngine").and_then(serde_json::Value::as_str)
            .is_some_and(|engine|matches!(engine,"localWhisper"|"openAiCompatible"|"codexSubscription")||(engine=="systemRecognition"&&system_dictation::supported()));
        let host_ready=self.runtime_bridge.is_some()&&!self.settings_shared_busy&&self.settings_shared_error.is_none()
            &&self.settings_native_profile_migrated;
        let ready=supported&&enabled&&local&&host_ready&&!state.draining&&state.job.is_none();
        let description=if !supported{"Microphone recording is not supported on this platform yet."}
            else if !host_ready{"Settings unavailable"}
            else if !enabled{"Enable AI Dictation before testing."}
            else if !local{"The selected speech engine is unavailable on this platform."}
            else{"Your test transcription appears here"};
        let mut panel=div().p_4().flex().flex_col().gap_2()
            .child(div().text_sm().font_weight(gpui::FontWeight::MEDIUM).child(tr(locale,"Test Transcript")))
            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale,description)));
        if let Some(job)=job{
            if let Some(plan)=job.plan.as_ref(){
                let model=plan.label();
                panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &format!(
                    "{} · {} · {}s timeout",model,plan.language.as_deref().unwrap_or(&tr(locale, "Auto language")),plan.timeout))));
            }
            if let Some(consent)=self.render_remote_recording_consent(job,cx){panel=panel.child(consent);}
            if job.stage==DictationStage::Review{
                let generation=job.generation;
                panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &format!(
                    "Test completed · {:.2}s audio · {:.2}s transcription",
                    job.audio_ms as f64/1000.0,job.inference_ms as f64/1000.0))));
                panel=panel.child(self.render_processing_review(job,cx));
                if let Some(transcript)=job.transcript.as_ref(){
                    panel=panel.child(div().id("dictation-test-transcript").max_h(px(110.0)).overflow_y_scroll()
                        .p_3().rounded_md().border_1().border_color(rgb(BORDER)).bg(rgb(TOOLBAR))
                        .text_sm().child(transcript.clone()));
                }
                panel=panel.child(div().flex().items_center().gap_2().flex_wrap()
                    .child(native_components::graph_review_action("dictation-test-copy",true,
                        native_components::compact_action("dictation-test-copy",tr(locale,"Copy Transcript"),true)
                            .on_click(cx.listener(move|view,_,_,cx|{
                                if !view.dictation_job_matches(generation,owner,cx){return;}
                                if let Some(text)=view.local_dictation.job.as_ref().and_then(|j|j.transcript.clone()){
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                                    view.local_dictation.message=Some((owner,tr(view.settings_menu_locale,"Test transcript copied.")));
                                    cx.notify();
                                }
                            }))))
                    .child(native_components::graph_review_action("dictation-test-clear",true,
                        native_components::compact_action("dictation-test-clear",tr(locale,"Clear"),true)
                            .on_click(cx.listener(move|view,_,_,cx|{
                                if view.dictation_job_matches(generation,owner,cx){
                                    view.leave_dictation_settings(cx);cx.notify();
                                }
                            }))))
                    .child(native_components::graph_review_action("dictation-test-again",host_ready&&enabled&&local,
                        native_components::compact_action("dictation-test-again",tr(locale,"Test Again"),host_ready&&enabled&&local)
                            .on_click(cx.listener(move|view,_,_,cx|{
                                if !view.dictation_job_matches(generation,owner,cx){return;}
                                view.leave_dictation_settings(cx);
                                view.start_settings_dictation_test(cx);
                            })))));
            }else if job.stage!=DictationStage::Consent{
                panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child(
                    tr(locale,"Use Stop or Cancel at the top of Settings.")));
            }
        }else{
            panel=panel.child(native_components::graph_review_action("dictation-test-start",ready,
                native_components::compact_action("dictation-test-start",tr(locale,if state.draining{"Stopping…"}else{"Record Test"}),ready)
                    .on_click(cx.listener(|view,_,_,cx|view.start_settings_dictation_test(cx)))));
        }
        if let Some((_,message))=state.message.as_ref().filter(|(id,_)|*id==owner){
            panel=panel.child(div().text_xs().child(native_settings_row::setting_status(self.settings_menu_locale,message)));
        }
        panel.into_any_element()
    }

    pub(super) fn render_local_dictation(&self,owner:DictationOwner,cx:&mut Context<Self>)->Option<gpui::AnyElement>{
        let state=&self.local_dictation;
        if !microphone::supported()&&!state.fixture(){return None;}
        let job=state.job.as_ref().filter(|j|j.owner==owner);
        let message=state.message.as_ref().filter(|(id,_)|*id==owner).map(|(_,m)|m.clone());
        let locale=self.settings_menu_locale;
        // The commit form stays compact until dictation is known to be on.
        if owner==DictationOwner::CommitMessage&&job.is_none()&&message.is_none()
            &&self.settings_extra_values.get("aiDictation.enabled")!=Some(&serde_json::json!(true)){
            return None;
        }
        if job.is_none()&&message.is_none()&&self.settings_extra_values.get("aiDictation.enabled")==Some(&serde_json::json!(false)){
            return None;
        }
        let mut panel=div().flex().flex_col().gap_1();
        if let Some(job)=job{
            let mut controls=div().flex().items_center().gap_2().flex_wrap();
            let status=match job.stage{
                DictationStage::Checking=>"Checking saved dictation configuration…".to_owned(),
                DictationStage::Consent=>"Recording consent required".to_owned(),
                DictationStage::Recording if job.capture.started()=>format!("Recording · {:.1}s / 120s",job.capture.samples() as f64/16_000.0),
                DictationStage::Recording=>"Opening default microphone…".to_owned(),
                DictationStage::Transcribing=>if job.plan.as_ref().is_some_and(|p|p.remote.is_some()){"Transcribing remotely…".into()}else{"Transcribing locally…".into()},
                DictationStage::Improving=>"Processing transcript with AI Assist…".to_owned(),
                DictationStage::Review=>"Review transcript".to_owned(),
            };
            controls=controls.child(div().flex_1().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &status)));
            if job.stage==DictationStage::Recording&&job.capture.started(){
                controls=controls.child(native_components::graph_review_action("dictation-stop",true,
                    native_components::compact_action("dictation-stop",tr(locale, "Stop"),true)
                        .on_click(cx.listener(move|view,_,_,cx|view.stop_dictation_for(owner,cx)))));
            }
            if job.stage==DictationStage::Review{
                controls=controls.child(native_components::graph_review_action("dictation-insert",true,
                    native_components::compact_action("dictation-insert",tr(locale, "Append to draft"),true)
                        .on_click(cx.listener(move|view,_,window,cx|view.insert_local_dictation(owner,window,cx)))));
            }
            controls=controls.child(native_components::graph_review_action("dictation-cancel",true,
                native_components::compact_action("dictation-cancel",tr(locale, "Cancel"),true)
                    .on_click(cx.listener(move|view,_,_,cx|{
                        if view.local_dictation.job.as_ref().is_some_and(|j|j.owner==owner){view.cancel_local_dictation(cx);}
                    }))));
            panel=panel.child(controls);
            if let Some(consent)=self.render_remote_recording_consent(job,cx){panel=panel.child(consent);}
            if job.stage==DictationStage::Review{panel=panel.child(self.render_processing_review(job,cx));}
            if let Some(text)=job.transcript.as_ref(){
                panel=panel.child(div().p_2().max_h(px(100.0)).id("dictation-review").overflow_y_scroll().rounded_md().bg(rgb(TOOLBAR)).text_sm().child(text.clone()));
            }
        }else{
            let ready=!state.draining&&state.job.is_none()&&self.dictation_input(owner,cx).is_some()&&self.runtime_bridge.is_some();
            panel=panel.child(div().flex().items_center().gap_2()
                .child(native_components::graph_review_action("dictation-start",ready,
                    native_components::compact_action("dictation-start",tr(locale,if state.draining{"Stopping…"}else{"Record voice"}),ready)
                        .on_click(cx.listener(move|view,_,window,cx|view.start_local_dictation(owner,window,cx)))))
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale,if owner==DictationOwner::CommitMessage{"Review before committing"}else{"Review before send"}))));
        }
        if let Some(message)=message{panel=panel.child(div().text_xs().child(tr_message(locale, &message)));}
        Some(panel.into_any_element())
    }
}
