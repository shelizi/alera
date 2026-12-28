//! Native Remote Transcription settings. The same portable configuration
//! owner and system credential store serve Classic; never copy the token.
use super::*;
use alera_core::native_remote_dictation_contract::{RemoteCredentialStatus,RemoteDictationConfig,RemoteDictationEdit,RemoteDictationSnapshot,RemoteCredentialEdit,RemoteCredentialAction,valid_remote_token};
use gpui_kit::component::input::{Input,InputState};

pub(super) struct RemoteDictationUi{
    pub(super) snapshot:Option<RemoteDictationSnapshot>,
    pub(super) base:Option<RemoteDictationConfig>,
    pub(super) busy:bool,
    ticket:u64,
    pub(super) status:String,
    pub(super) endpoint:Entity<QuickOpenInput>,
    pub(super) model:Entity<QuickOpenInput>,
    pub(super) codex_model:Entity<QuickOpenInput>,
    pub(super) credential_input:Option<Entity<InputState>>,
    confirm_remove:bool,
}
impl RemoteDictationUi{
    pub(super) fn new(cx:&mut Context<Workbench>)->Self{
        let endpoint=cx.new(|cx|QuickOpenInput::with_placeholder("https://api.openai.com/v1",cx));
        let model=cx.new(|cx|QuickOpenInput::with_placeholder("gpt-4o-mini-transcribe",cx));
        let codex_model=cx.new(|cx|QuickOpenInput::with_placeholder("Subscription default",cx));
        for input in [&endpoint,&model,&codex_model]{
            cx.observe(input,|_,_,cx|cx.notify()).detach();
        }
        Self{snapshot:None,base:None,busy:false,ticket:0,status:String::new(),endpoint,model,codex_model,credential_input:None,confirm_remove:false}
    }
    fn shown_fields(&self,uses_codex:bool)->Vec<&Entity<QuickOpenInput>>{
        if uses_codex{vec![&self.codex_model]}else{vec![&self.endpoint,&self.model]}
    }
    fn draft(&self,cx:&App)->RemoteDictationConfig{
        let read=|input:&Entity<QuickOpenInput>|{
            let text=input.read(cx).query().trim();
            (!text.is_empty()).then(||text.to_owned())
        };
        RemoteDictationConfig{base_url:read(&self.endpoint),model:read(&self.model),codex_model:read(&self.codex_model)}
    }
    fn reset(&mut self,config:&RemoteDictationConfig,cx:&mut App){
        self.endpoint.update(cx,|input,cx|input.set_query(config.base_url.as_deref().unwrap_or(""),cx));
        self.model.update(cx,|input,cx|input.set_query(config.model.as_deref().unwrap_or(""),cx));
        self.codex_model.update(cx,|input,cx|input.set_query(config.codex_model.as_deref().unwrap_or(""),cx));
        self.base=Some(config.clone());
    }
}
impl Workbench{
    pub(super) fn close_remote_credential_input(&mut self){
        self.remote_dictation.credential_input=None;
        self.remote_dictation.confirm_remove=false;
    }

    fn open_remote_credential_input(&mut self,window:&mut Window,cx:&mut Context<Self>){
        let locale = self.settings_menu_locale;
        if self.settings_section.as_deref()!=Some("aiDictation")||self.local_dictation.stage().is_some(){return;}
        let state=&mut self.remote_dictation;
        let Some(snapshot)=state.snapshot.as_ref()else{return;};
        if state.busy||snapshot.credential==RemoteCredentialStatus::Unavailable||snapshot.config.base_url.is_none()
            ||state.base.as_ref()!=Some(&snapshot.config)||state.draft(cx)!=snapshot.config{return;}
        state.confirm_remove=false;
        // Use the Kit password input directly: no plaintext QuickOpen
        // adapter, no undo history shared with ordinary settings, no reveal.
        let input=cx.new(|cx|InputState::new(window,cx).masked(true)
            .placeholder(tr(locale, "Bearer token")).validate(|value,_|value.len()<=4096&&!value.chars().any(char::is_control)));
        state.credential_input=Some(input.clone());
        window.focus(&input.read(cx).focus_handle(cx),cx);
        cx.notify();
    }

    fn edit_remote_credential(&mut self,clear:bool,window:&mut Window,cx:&mut Context<Self>){
        if self.settings_section.as_deref()!=Some("aiDictation")||self.local_dictation.stage().is_some(){return;}
        let state=&mut self.remote_dictation;
        let Some(snapshot)=state.snapshot.clone()else{return;};
        if state.busy||state.base.as_ref()!=Some(&snapshot.config)||state.draft(cx)!=snapshot.config{return;}
        let action=if clear{
            if !state.confirm_remove{return;}
            RemoteCredentialAction::Clear
        }else{
            let Some(input)=state.credential_input.as_ref()else{return;};
            if input.update(cx,|input,cx|gpui::EntityInputHandler::marked_text_range(input,window,cx).is_some()){return;}
            let token=input.read(cx).value().trim().to_owned();
            if !valid_remote_token(&token){
                state.status="Enter a valid Bearer token.".into();cx.notify();return;
            }
            RemoteCredentialAction::Save{token}
        };
        let edit=RemoteCredentialEdit{expected:snapshot.config,expected_status:snapshot.credential,action};
        if !edit.valid_shape(){return;}
        let Some(bridge)=self.runtime_bridge.clone()else{return;};
        // Destroy the masked widget rather than reusing its input/undo
        // history. A failed save requires entering the secret again.
        if let Some(input)=state.credential_input.take(){
            input.update(cx,|input,cx|input.set_value("",window,cx));
        }
        state.confirm_remove=false;
        state.busy=true;state.ticket=state.ticket.wrapping_add(1);
        let ticket=state.ticket;
        state.status.clear();
        cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{bridge.native_remote_dictation_credential(edit)}).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.remote_dictation;
                if state.ticket!=ticket{return;}
                state.busy=false;
                if view.settings_section.as_deref()!=Some("aiDictation"){state.snapshot=None;return;}
                match result{
                    Ok(snapshot)=>{
                        state.snapshot=Some(snapshot);
                        state.status.clear();
                    }
                    Err(_)=>{
                        state.snapshot=None;
                        state.status="The token was not changed because settings changed. Refresh before trying again.".into();
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    fn render_remote_credential_controls(&self,ready:bool,cx:&mut Context<Self>)->gpui::AnyElement{
        let locale=self.settings_menu_locale;
        let state=&self.remote_dictation;
        let snapshot=state.snapshot.as_ref();
        let configured=snapshot.is_some_and(|s|matches!(s.credential,RemoteCredentialStatus::Matched|RemoteCredentialStatus::OtherOrigin));
        let can_save=ready&&snapshot.is_some_and(|s|s.config.base_url.is_some());
        let mut panel=div().w_full().flex().flex_col().items_end().gap_2();
        if let Some(input)=state.credential_input.as_ref(){
            panel=panel.child(Input::new(input).w_full().disabled(!can_save))
                .child(div().flex().items_center().flex_wrap().gap_2()
                    .child(native_components::graph_review_action("remote-token-save",can_save,
                        native_components::compact_action("remote-token-save",tr(locale,"Save Token"),can_save)
                            .on_click(cx.listener(|view,_,window,cx|view.edit_remote_credential(false,window,cx)))))
                    .child(native_components::compact_action("remote-token-cancel",tr(locale,"Cancel"),true)
                        .on_click(cx.listener(|view,_,window,cx|{
                            if let Some(input)=view.remote_dictation.credential_input.take(){
                                input.update(cx,|input,cx|input.set_value("",window,cx));
                            }
                            cx.notify();
                        }))));
        }else if state.confirm_remove{
            panel=panel.child(div().text_xs().child(tr(locale,"Remove the saved API token?")))
                .child(div().flex().items_center().gap_2()
                    .child(native_components::graph_review_action("remote-token-confirm-remove",ready&&configured,
                        native_components::compact_action("remote-token-confirm-remove",tr(locale,"Remove Token"),ready&&configured)
                            .on_click(cx.listener(|view,_,window,cx|view.edit_remote_credential(true,window,cx)))))
                    .child(native_components::compact_action("remote-token-keep",tr(locale,"Cancel"),true)
                        .on_click(cx.listener(|view,_,_,cx|{view.remote_dictation.confirm_remove=false;cx.notify();}))));
        }else{
            panel=panel.child(div().flex().items_center().flex_wrap().gap_2()
                .child(native_components::graph_review_action("remote-token-open",can_save,
                    native_components::compact_action("remote-token-open",tr(locale,if configured{"Replace Token"}else{"Save Token"}),can_save)
                        .on_click(cx.listener(|view,_,window,cx|view.open_remote_credential_input(window,cx)))))
                .when(configured,|row|row.child(native_components::graph_review_action("remote-token-remove",ready,
                    native_components::compact_action("remote-token-remove",tr(locale,"Remove Token"),ready)
                        .on_click(cx.listener(|view,_,_,cx|{
                            if view.settings_section.as_deref()==Some("aiDictation")&&!view.remote_dictation.busy{
                                view.remote_dictation.confirm_remove=true;cx.notify();
                            }
                        }))))));
        }
        panel.into_any_element()
    }

    pub(super) fn refresh_remote_dictation(&mut self,cx:&mut Context<Self>){
        // A token entry is bound to the saved origin visible when opened.
        // Refresh must never rebase an unsaved secret onto a new endpoint.
        self.close_remote_credential_input();
        self.request_remote_dictation_settings(None,cx);
    }
    fn request_remote_dictation_settings(&mut self,edit:Option<RemoteDictationEdit>,cx:&mut Context<Self>){
        if self.settings_section.as_deref()!=Some("aiDictation")||self.remote_dictation.busy{return;}
        let Some(bridge)=self.runtime_bridge.clone()else{
            self.remote_dictation.status="Settings unavailable".into();cx.notify();return;
        };
        let state=&mut self.remote_dictation;
        state.busy=true;
        state.ticket=state.ticket.wrapping_add(1);
        let ticket=state.ticket;
        let submitted=edit.as_ref().map(|edit|edit.next.clone());
        let saved=edit.is_some();
        state.status.clear();
        cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{bridge.native_remote_dictation_settings(edit.as_ref())}).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.remote_dictation;
                if state.ticket!=ticket{return;}
                state.busy=false;
                if view.settings_section.as_deref()!=Some("aiDictation"){return;}
                match result{
                    Ok(snapshot)=>{
                        let clean=state.base.as_ref().is_none_or(|base|*base==state.draft(cx));
                        if clean||submitted.as_ref().is_some_and(|next|*next==state.draft(cx)){
                            state.reset(&snapshot.config,cx);
                        }else if saved{
                            // Preserve typing during the save and rebase only onto
                            // the exact successfully committed submission.
                            state.base=Some(snapshot.config.clone());
                        }
                        state.status.clear();
                        state.snapshot=Some(snapshot);
                    }
                    Err(_)=>{
                        state.snapshot=None;
                        state.status="Remote settings are unavailable or changed. Refresh before trying again.".into();
                    }
                }
                cx.notify();
            });
        }).detach();
    }
    fn dictation_uses_codex(&self)->bool{
        self.settings_extra_values.get("aiDictation.transcriptionEngine").and_then(serde_json::Value::as_str)==Some("codexSubscription")
    }
    fn save_remote_dictation(&mut self,window:&mut Window,cx:&mut Context<Self>){
        let uses_codex=self.dictation_uses_codex();
        let state=&mut self.remote_dictation;
        if state.busy||state.credential_input.is_some()||state.confirm_remove
            ||self.settings_section.as_deref()!=Some("aiDictation"){return;}
        // Only the fields of the selected engine are on screen.
        for input in state.shown_fields(uses_codex){
            if !input.update(cx,|input,cx|input.form_action_ready(window,cx)){return;}
        }
        let Some(expected)=state.base.clone()else{return;};
        if state.snapshot.as_ref().is_none_or(|snapshot|snapshot.config!=expected){return;}
        let next=state.draft(cx);
        if next==expected||next.validate_shape().is_err(){return;}
        self.request_remote_dictation_settings(Some(RemoteDictationEdit{expected,next}),cx);
    }
    /// "Reset AI Dictation" for the endpoint and model fields.
    pub(super) fn reset_remote_dictation_settings(&mut self,cx:&mut Context<Self>){
        let state=&mut self.remote_dictation;
        if state.busy||state.credential_input.is_some()||state.confirm_remove{return;}
        let Some(expected)=state.snapshot.as_ref().map(|snapshot|snapshot.config.clone())else{return;};
        let next=RemoteDictationConfig{
            base_url:Some("https://api.openai.com/v1".into()),
            model:Some("gpt-4o-mini-transcribe".into()),
            codex_model:None,
        };
        if next==expected{return;}
        state.reset(&expected,cx);
        self.request_remote_dictation_settings(Some(RemoteDictationEdit{expected,next}),cx);
    }
    pub(super) fn render_remote_dictation_settings(&self,cx:&mut Context<Self>)->gpui::AnyElement{
        let state=&self.remote_dictation;
        let draft=state.draft(cx);
        let stale=state.snapshot.as_ref().is_some_and(|s|state.base.as_ref()!=Some(&s.config));
        let dirty=state.base.as_ref().is_some_and(|base|*base!=draft);
        let ready=!state.busy&&state.snapshot.is_some()&&!stale&&dirty&&draft.validate_shape().is_ok()
            &&state.credential_input.is_none()&&!state.confirm_remove;
        let credential_ready=!state.busy&&!dirty&&!stale&&self.local_dictation.stage().is_none()
            &&state.snapshot.as_ref().is_some_and(|s|s.credential!=RemoteCredentialStatus::Unavailable);
        use native_settings_row::{divided_rows,setting_note,setting_row,setting_text,CONTROL_WIDTH,WIDE_CONTROL_WIDTH};
        let locale=self.settings_menu_locale;
        let engine=self.settings_extra_values.get("aiDictation.transcriptionEngine").and_then(serde_json::Value::as_str);
        let uses_openai=engine==Some("openAiCompatible");
        let uses_codex=engine==Some("codexSubscription");
        let field=|title:&str,detail:&str,input:Entity<QuickOpenInput>|setting_row(tr(locale,title),tr(locale,detail),CONTROL_WIDTH,
            div().w_full().rounded_md().border_1().border_color(rgb(BORDER)).bg(rgb(TOOLBAR)).px_2().child(input)).into_any_element();
        let credential=match state.snapshot.as_ref().map(|s|s.credential){
            Some(RemoteCredentialStatus::Matched)=>"A token is stored for this API origin.",
            Some(RemoteCredentialStatus::Missing)=>"No token is stored. Tokenless local APIs are also supported.",
            Some(RemoteCredentialStatus::OtherOrigin)=>"The saved token belongs to another API origin. Replace it before transcribing.",
            Some(RemoteCredentialStatus::Unavailable)=>"The system credential store is unavailable.",
            None=>"Checking saved token...",
        };
        let mut rows=vec![div().p_4().flex().child(setting_text(tr(locale,"Allow Remote Audio Processing"),
            tr(locale,"Alera asks before each recording is sent. Recordings are deleted locally after transcription."))).into_any_element()];
        if uses_codex{
            rows.push(field("Realtime Model","Optional Codex realtime model override. Leave blank to use the subscription default. This Codex API is experimental.",state.codex_model.clone()));
        }
        if uses_openai{
            rows.push(field("Base URL","Base API URL. Alera appends /audio/transcriptions when needed and preserves query parameters.",state.endpoint.clone()));
            rows.push(field("Model","Speech-to-text model accepted by the configured API.",state.model.clone()));
        }
        // The fields are saved together, so their buttons share one row.
        let undo=!state.busy&&state.snapshot.is_some()&&(dirty||stale);
        let failed=state.snapshot.is_none()&&!state.busy;
        if (uses_codex||uses_openai)&&(dirty||stale||failed||!state.status.is_empty()){
            rows.push(div().p_4().flex().items_center().flex_wrap().gap_2()
                .child(div().flex_1().min_w_0()
                    .when(stale,|note|note.child(setting_note(tr(locale,"These settings changed elsewhere. Undo your changes before saving."))))
                    .when(!state.status.is_empty(),|note|note.child(setting_note(tr_message(locale, &state.status)))))
                .when(failed,|row|row.child(native_components::graph_review_action("remote-dictation-refresh",!state.busy,
                    native_components::compact_action("remote-dictation-refresh",tr(locale,"Refresh"),!state.busy)
                        .on_click(cx.listener(|view,_,_,cx|view.refresh_remote_dictation(cx))))))
                .when(dirty||stale,|row|row
                    .child(native_components::graph_review_action("remote-dictation-reset",undo,
                        native_components::compact_action("remote-dictation-reset",tr(locale,"Undo"),undo)
                            .on_click(cx.listener(|view,_,window,cx|{
                                let uses_codex=view.dictation_uses_codex();
                                let state=&mut view.remote_dictation;
                                if state.busy||state.credential_input.is_some()||state.confirm_remove{return;}
                                for input in state.shown_fields(uses_codex){
                                    if !input.update(cx,|input,cx|input.form_action_ready(window,cx)){return;}
                                }
                                if let Some(config)=state.snapshot.as_ref().map(|s|s.config.clone()){state.reset(&config,cx);}
                                cx.notify();
                            }))))
                    .child(native_components::graph_review_action("remote-dictation-save",ready,
                        native_components::compact_action("remote-dictation-save",tr(locale,"Save"),ready)
                            .on_click(cx.listener(|view,_,window,cx|view.save_remote_dictation(window,cx))))))
                .into_any_element());
        }
        if uses_openai{
            rows.push(setting_row(tr(locale,"API Token"),
                tr(locale,"Optional Bearer token. It uses the system credential store, with a private 0600 file fallback on Linux, and is never stored in Settings."),
                WIDE_CONTROL_WIDTH,self.render_remote_credential_controls(credential_ready,cx))
                .child(setting_note(tr(locale,credential))).into_any_element());
        }
        divided_rows(rows).into_any_element()
    }
}
