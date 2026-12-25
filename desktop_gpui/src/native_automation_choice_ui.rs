//! Classic's Run Now and Pause choice dialogs.
use super::*;

pub(super) struct ManualRunChoice{
    /// The exact row the dialog was opened for.
    review:Value,
    precheck:bool,
    overlap:&'static str,
    mode:&'static str,
}

pub(super) const OVERLAPS:[(&str,&str);4]=[("skip","Skip"),("queue","Queue"),("runLatestOnce","Run Latest Once"),("forceParallel","Force Parallel")];

fn actions()->gpui::Div{div().pt_2().flex().justify_end().gap_2()}

impl Workbench{
    pub(super) fn begin_manual_run(&mut self,window:&mut Window,cx:&mut Context<Self>){
        let state=&mut self.automations_ui;
        if !state.open||state.busy{return;}
        let Some(detail)=state.detail.as_ref().filter(|detail|automation_change_allowed(detail,"runNow"))else{return;};
        let review=detail["automation"].clone();
        // The Host refuses a plain run of anything but an approved active
        // schedule, so other states start on the audited test.
        let mode=if runs_as_approved(&review){"approved"}else{"draftTest"};
        state.manual_choice=Some(ManualRunChoice{review,precheck:true,overlap:"skip",mode});
        self.open_automation_layer("Run Now",420.0,Self::render_manual_run,window,cx);
    }
    fn submit_manual_run(&mut self,window:&mut Window,cx:&mut Context<Self>){
        let state=&mut self.automations_ui;
        if state.busy{return;}
        let Some(choice)=state.manual_choice.take()else{return;};
        window.close_dialog(cx);
        cx.notify();
        if state.detail.as_ref().is_none_or(|detail|detail["automation"]!=choice.review){
            self.automation_notice(ToastTone::Error,"The automation changed. Review it and run it again.",cx);return;
        }
        let row=choice.review;
        let Some(id)=row["id"].as_str().map(str::to_owned)else{return;};
        let options=json!({"precheck":choice.precheck,"overlap":choice.overlap,"mode":choice.mode});
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{
            self.automation_notice(ToastTone::Error,"Runtime Host is unavailable.",cx);return;
        };
        self.automations_ui.busy=true;
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{bridge.run_automation_now(&id,&row,&options)}).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.automations_ui;
                state.busy=false;
                let started=result.as_ref().is_ok_and(|detail|detail["manualRun"]["number"].is_i64());
                if let Ok(detail)=result{
                    let row=&detail["automation"];
                    if let Some(existing)=state.rows.iter_mut().find(|r|r["id"]==row["id"]){*existing=row.clone();}
                    state.detail=Some(detail);state.tab="Runs";
                }else{state.detail=None;}
                if started{view.automation_notice(ToastTone::Success,"Automation run started",cx);}
                else{view.automation_notice(ToastTone::Error,"The run was not confirmed. Refresh the run history before trying again.",cx);}
                cx.notify();
            });
        }).detach();
    }
    fn render_manual_run(&self,_:f32,cx:&mut Context<Self>)->gpui::AnyElement{
        let locale=self.settings_menu_locale;
        let Some(choice)=self.automations_ui.manual_choice.as_ref()else{return div().into_any_element();};
        let fallback=if runs_as_approved(&choice.review){"approved"}else{""};
        let mode_row=|mode:&'static str,label:&str,cx:&mut Context<Self>|{
            // Without an approved schedule one of the two modes must stay on.
            let locked=choice.mode==mode&&fallback.is_empty();
            switch_row(format!("automation-run-{mode}"),tr(locale,label),None,choice.mode==mode,!locked,
                move|view,checked,cx|{if let Some(choice)=view.automations_ui.manual_choice.as_mut(){choice.mode=if checked{mode}else{"approved"};cx.notify();}},cx)
        };
        let draft=mode_row("draftTest","Audited Draft Test",cx);
        let exact=mode_row("exactRevision","Approve Exact Revision",cx);
        div().flex().flex_col().gap(px(12.0))
            .child(switch_row("automation-run-precheck",tr(locale,"Run Precheck"),None,choice.precheck,true,
                |view,checked,cx|{if let Some(choice)=view.automations_ui.manual_choice.as_mut(){choice.precheck=checked;cx.notify();}},cx))
            .child(draft).child(exact)
            .child(labelled(tr(locale,"Overlap"),picker("automation-run-overlap",String::new(),
                OVERLAPS.iter().map(|(id,label)|PickerOption::new(*id,tr(locale,label))).collect(),choice.overlap,true,
                Rc::new(|view,value,cx|{
                    let overlap=OVERLAPS.iter().find(|(id,_)|*id==value).map(|(id,_)|*id);
                    if let (Some(choice),Some(overlap))=(view.automations_ui.manual_choice.as_mut(),overlap){choice.overlap=overlap;cx.notify();}
                }),cx)))
            .child(actions()
                .child(native_components::compact_action("automation-run-cancel",tr(locale,"Cancel"),true)
                    .on_click(cx.listener(|_,_,window,cx|window.close_dialog(cx))))
                .child(native_components::action_button("automation-run-confirm",tr(locale,"Run"),true,false)
                    .on_click(cx.listener(|view,_,window,cx|view.submit_manual_run(window,cx)))))
            .into_any_element()
    }
    pub(super) fn begin_automation_pause(&mut self,window:&mut Window,cx:&mut Context<Self>){
        let state=&self.automations_ui;
        if state.busy||state.detail.as_ref().is_none_or(|detail|!automation_change_allowed(detail,"pause")){return;}
        self.open_automation_layer("Pause Automation",420.0,Self::render_automation_pause,window,cx);
    }
    fn render_automation_pause(&self,_:f32,cx:&mut Context<Self>)->gpui::AnyElement{
        let locale=self.settings_menu_locale;
        div().flex().flex_col().gap(px(12.0))
            .child(div().text_sm().child(tr(locale,"Choose what to do with active runs.")))
            .child(actions()
                .child(native_components::compact_action("automation-pause-continue",tr(locale,"Continue Active"),true)
                    .on_click(cx.listener(|view,_,window,cx|{window.close_dialog(cx);view.change_automation_state("pause",cx);})))
                .child(native_components::action_button("automation-pause-cancel",tr(locale,"Cancel Active"),true,false)
                    .on_click(cx.listener(|view,_,window,cx|{window.close_dialog(cx);view.change_automation_state("pauseCancel",cx);}))))
            .into_any_element()
    }
}

fn runs_as_approved(row:&Value)->bool{row["state"]=="active"&&row["approved"]==true}
