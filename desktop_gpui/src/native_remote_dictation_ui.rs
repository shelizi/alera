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
        if self.settings_section.as_deref()!=Some("aiDictation")||self.local_dictation.stage().is_some(){return;}
        let state=&mut self.remote_dictation;
        let Some(snapshot)=state.snapshot.as_ref()else{return;};
        if state.busy||snapshot.credential==RemoteCredentialStatus::Unavailable||snapshot.config.base_url.is_none()
            ||state.base.as_ref()!=Some(&snapshot.config)||state.draft(cx)!=snapshot.config{return;}
        state.confirm_remove=false;
        // Use the Kit password input directly: no plaintext QuickOpen
        // adapter, no undo history shared with ordinary settings, no reveal.
        let input=cx.new(|cx|InputState::new(window,cx).masked(true)
            .placeholder("Bearer token").validate(|value,_|value.len()<=4096&&!value.chars().any(char::is_control)));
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
                state.status="Enter a nonempty valid Bearer token.".into();cx.notify();return;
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
        state.status=if clear{"Removing saved token…".into()}else{"Saving token to system credential store…".into()};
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
                        state.status=if clear{"Token removed.".into()}else{"Token saved for this API origin.".into()};
                    }
                    Err(_)=>{
                        state.snapshot=None;
                        state.status="Token change refused or settings changed. Refresh before retrying.".into();
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    fn render_remote_credential_controls(&self,ready:bool,cx:&mut Context<Self>)->gpui::AnyElement{
        let state=&self.remote_dictation;
        let snapshot=state.snapshot.as_ref();
        let configured=snapshot.is_some_and(|s|matches!(s.credential,RemoteCredentialStatus::Matched|RemoteCredentialStatus::OtherOrigin));
        let can_save=ready&&snapshot.is_some_and(|s|s.config.base_url.is_some());
        let mut panel=div().flex().flex_col().gap_2();
        if let Some(input)=state.credential_input.as_ref(){
            panel=panel.child(Input::new(input).w_full().disabled(!can_save))
                .child(div().flex().items_center().flex_wrap().gap_2()
                    .child(native_components::graph_review_action("remote-token-save",can_save,
                        native_components::compact_action("remote-token-save","Save token",can_save)
                            .on_click(cx.listener(|view,_,window,cx|view.edit_remote_credential(false,window,cx)))))
                    .child(native_components::compact_action("remote-token-cancel","Cancel",true)
                        .on_click(cx.listener(|view,_,window,cx|{
                            if let Some(input)=view.remote_dictation.credential_input.take(){
                                input.update(cx,|input,cx|input.set_value("",window,cx));
                            }
                            cx.notify();
                        }))));
        }else if state.confirm_remove{
            panel=panel.child(div().text_xs().child("Remove the shared Classic/Native API token?"))
                .child(div().flex().items_center().gap_2()
                    .child(native_components::graph_review_action("remote-token-confirm-remove",ready&&configured,
                        native_components::compact_action("remote-token-confirm-remove","Confirm removal",ready&&configured)
                            .on_click(cx.listener(|view,_,window,cx|view.edit_remote_credential(true,window,cx)))))
                    .child(native_components::compact_action("remote-token-keep","Keep token",true)
                        .on_click(cx.listener(|view,_,_,cx|{view.remote_dictation.confirm_remove=false;cx.notify();}))));
        }else{
            panel=panel.child(div().flex().items_center().flex_wrap().gap_2()
                .child(native_components::graph_review_action("remote-token-open",can_save,
                    native_components::compact_action("remote-token-open",if configured{"Replace token"}else{"Add token"},can_save)
                        .on_click(cx.listener(|view,_,window,cx|view.open_remote_credential_input(window,cx)))))
                .when(configured,|row|row.child(native_components::graph_review_action("remote-token-remove",ready,
                    native_components::compact_action("remote-token-remove","Remove token",ready)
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
            self.remote_dictation.status="Connect to a compatible Runtime Host.".into();cx.notify();return;
        };
        let state=&mut self.remote_dictation;
        state.busy=true;
        state.ticket=state.ticket.wrapping_add(1);
        let ticket=state.ticket;
        let submitted=edit.as_ref().map(|edit|edit.next.clone());
        let saved=edit.is_some();
        state.status=if saved{"Saving reviewed configuration…".into()}else{"Reading Classic configuration…".into()};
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
                        state.status=if saved{"Saved to Classic's shared configuration.".into()}else{"Remote settings refreshed.".into()};
                        state.snapshot=Some(snapshot);
                    }
                    Err(_)=>{
                        state.snapshot=None;
                        state.status="Remote settings unavailable, invalid or changed. Refresh before retrying. Custom URL credentials or private query parameters must be managed in Classic.".into();
                    }
                }
                cx.notify();
            });
        }).detach();
    }
    fn save_remote_dictation(&mut self,window:&mut Window,cx:&mut Context<Self>){
        let state=&mut self.remote_dictation;
        if state.busy||state.credential_input.is_some()||state.confirm_remove
            ||self.settings_section.as_deref()!=Some("aiDictation"){return;}
        for input in [&state.endpoint,&state.model,&state.codex_model]{
            if !input.update(cx,|input,cx|input.form_action_ready(window,cx)){return;}
        }
        let Some(expected)=state.base.clone()else{return;};
        if state.snapshot.as_ref().is_none_or(|snapshot|snapshot.config!=expected){return;}
        let next=state.draft(cx);
        if next==expected||next.validate_shape().is_err(){return;}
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
        let field=|title:&'static str,input:Entity<QuickOpenInput>|div().flex().flex_col().gap_1()
            .child(div().text_xs().text_color(rgb(MUTED)).child(title))
            .child(div().rounded_md().border_1().border_color(rgb(BORDER)).bg(rgb(TOOLBAR)).px_2().child(input));
        let credential=match state.snapshot.as_ref().map(|s|s.credential){
            Some(RemoteCredentialStatus::Matched)=>"A Classic token is stored for the saved API origin.",
            Some(RemoteCredentialStatus::Missing)=>"No token stored. Tokenless APIs are supported.",
            Some(RemoteCredentialStatus::OtherOrigin)=>"Saved token belongs to another origin. Replace or remove it before transcription.",
            Some(RemoteCredentialStatus::Unavailable)=>"System credential store unavailable.",
            None=>"Refresh to check the saved token status.",
        };
        div().p_3().flex().flex_col().gap_2()
            .child(div().text_sm().child("Remote API configuration"))
            .child(div().text_xs().text_color(rgb(MUTED)).child("Shared with Classic. Tokens remain in the system credential store and are never shown here."))
            .child(field("OpenAI-compatible base URL",state.endpoint.clone()))
            .child(field("Transcription model",state.model.clone()))
            .child(field("Codex realtime model · blank = subscription default",state.codex_model.clone()))
            .child(div().text_xs().child(credential))
            .child(self.render_remote_credential_controls(credential_ready,cx))
            .child(div().text_xs().text_color(rgb(MUTED)).child("Tokens are saved for the current API origin in the shared system credential store. Save endpoint changes first. Saving does not authorize audio processing."))
            .when(stale,|p|p.child(div().text_xs().child("Classic changed this configuration. Reset draft before saving.")))
            .child(div().flex().items_center().flex_wrap().gap_2()
                .child(native_components::graph_review_action("remote-dictation-save",ready,
                    native_components::compact_action("remote-dictation-save","Save",ready)
                        .on_click(cx.listener(|view,_,window,cx|view.save_remote_dictation(window,cx)))))
                .child(native_components::graph_review_action("remote-dictation-refresh",!state.busy,
                    native_components::compact_action("remote-dictation-refresh","Refresh",!state.busy)
                        .on_click(cx.listener(|view,_,_,cx|view.refresh_remote_dictation(cx)))))
                .child(native_components::graph_review_action("remote-dictation-reset",!state.busy&&state.snapshot.is_some(),
                    native_components::compact_action("remote-dictation-reset","Reset draft",!state.busy&&state.snapshot.is_some())
                        .on_click(cx.listener(|view,_,window,cx|{
                            let state=&mut view.remote_dictation;
                            if state.busy||state.credential_input.is_some()||state.confirm_remove{return;}
                            for input in [&state.endpoint,&state.model,&state.codex_model]{
                                if !input.update(cx,|input,cx|input.form_action_ready(window,cx)){return;}
                            }
                            if let Some(config)=state.snapshot.as_ref().map(|s|s.config.clone()){state.reset(&config,cx);}
                            cx.notify();
                        })))))
            .child(div().text_xs().text_color(rgb(MUTED)).child(state.status.clone()))
            .into_any_element()
    }
}
