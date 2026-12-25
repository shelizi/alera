//! Versioned Classic automation catalog transfer; imported tasks remain drafts.
use super::*;

pub(super) struct ImportUi{
    bundle_input:Entity<QuickOpenInput>,
    mapping_input:Entity<QuickOpenInput>,
    /// The inspected catalog and the source keys the Host found in it.
    preview:Option<(Value,Vec<String>)>,
    /// An import the Host did not confirm may have created some entries.
    unconfirmed:bool,
    error:&'static str,
}
impl ImportUi{
    fn new(cx:&mut Context<Workbench>)->Self{
        let input=|cx:&mut Context<Workbench>|{
            let input=cx.new(|cx|QuickOpenInput::automation_input("",true,cx));
            cx.observe(&input,|_,_,cx|cx.notify()).detach();
            input
        };
        Self{bundle_input:input(cx),mapping_input:input(cx),preview:None,unconfirmed:false,error:""}
    }
}

/// Every source key needs one local id, and nothing else may be mapped.
fn valid_mapping(keys:&[String],text:&str)->Option<Value>{
    let mapping=serde_json::from_str::<Value>(text).ok()?;
    let entries=mapping.as_object()?;
    (entries.len()==keys.len()&&keys.iter().all(|key|entries.get(key).and_then(Value::as_str).is_some_and(|id|!id.is_empty()&&id.trim()==id)))
        .then_some(mapping)
}

impl Workbench{
    pub(super) fn begin_automation_import(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if self.automations_ui.busy{return;}
        self.automations_ui.transfer=Some(ImportUi::new(cx));
        self.open_automation_layer("Import Automations",560.0,Self::render_automation_import,window,cx);
    }
    pub(super) fn export_automation_catalog(&mut self,cx:&mut Context<Self>){
        if !self.automations_ui.open||self.automations_ui.busy{return;}
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{
            self.automation_notice(ToastTone::Error,"Runtime Host is unavailable.",cx);return;
        };
        self.automations_ui.busy=true;cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{bridge.automation_transfer("export",None)}).await;
            let _=owner.update(cx,|view,cx|{
                view.automations_ui.busy=false;
                match result.ok().filter(|value|value["bundle"].is_object()){
                    Some(value)=>{
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(value["bundle"].to_string()));
                        view.automation_notice(ToastTone::Success,"Automation catalog copied to clipboard",cx);
                    }
                    None=>view.automation_notice(ToastTone::Error,"The automation catalog could not be exported.",cx),
                }
                cx.notify();
            });
        }).detach();
    }
    /// Inspect the pasted catalog first, then import it with its mapping.
    fn continue_automation_import(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if self.automations_ui.busy{return;}
        let bridge=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok());
        let Some(ui)=self.automations_ui.transfer.as_mut().filter(|ui|!ui.unconfirmed)else{return;};
        let input=if ui.preview.is_some(){&ui.mapping_input}else{&ui.bundle_input};
        if !input.update(cx,|input,cx|input.form_action_ready(window,cx)){return;}
        let text=input.read(cx).query().to_owned();
        let request=match ui.preview.as_ref(){
            Some((bundle,keys))=>valid_mapping(keys,&text).map(|remap|json!({"bundle":bundle,"remap":remap})).ok_or("Map every source key to an existing local id."),
            None=>serde_json::from_str::<Value>(&text).ok().filter(Value::is_object).ok_or("Catalog JSON must be an object."),
        };
        let importing=ui.preview.is_some();
        ui.error="";
        let (bridge,request)=match (bridge,request){
            (Some(bridge),Ok(request))=>(bridge,request),
            (_,Err(error))=>{ui.error=error;cx.notify();return;}
            (None,_)=>{ui.error="Runtime Host is unavailable.";cx.notify();return;}
        };
        self.automations_ui.busy=true;cx.notify();
        cx.spawn_in(window,async move|owner,cx|{
            let (request,result)=cx.background_spawn(async move{
                let result=bridge.automation_transfer(if importing{"import"}else{"inspectImport"},Some(&request));
                (request,result)
            }).await;
            let _=owner.update_in(cx,|view,window,cx|{
                view.automations_ui.busy=false;
                if importing{view.finish_automation_import(result.is_ok(),window,cx);}
                else{view.show_automation_mapping(request,result.ok(),window,cx);}
                cx.notify();
            });
        }).detach();
    }
    fn show_automation_mapping(&mut self,bundle:Value,summary:Option<Value>,window:&mut Window,cx:&mut Context<Self>){
        let Some(ui)=self.automations_ui.transfer.as_mut()else{return;};
        let Some(summary)=summary else{ui.error="This is not a supported automation catalog.";return;};
        let keys=summary["keys"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>();
        let blank=keys.iter().map(|key|(key.clone(),json!(""))).collect::<serde_json::Map<_,_>>();
        let text=serde_json::to_string_pretty(&blank).unwrap_or_default();
        if !ui.mapping_input.update(cx,|input,cx|input.set_query(&text,cx)){ui.error="This is not a supported automation catalog.";return;}
        let mapped=keys.is_empty();
        ui.preview=Some((bundle,keys));
        // Classic asks for a mapping only when the catalog has keys to map.
        if mapped{self.continue_automation_import(window,cx);}
    }
    fn finish_automation_import(&mut self,confirmed:bool,window:&mut Window,cx:&mut Context<Self>){
        if confirmed{
            self.automations_ui.transfer=None;
            window.close_dialog(cx);
            self.automation_notice(ToastTone::Success,"Automation catalog imported as drafts",cx);
            self.refresh_automations(cx);
        }else if let Some(ui)=self.automations_ui.transfer.as_mut(){
            ui.unconfirmed=true;
            ui.error="The import was not confirmed and some entries may exist. Close this dialog and check the list before trying again.";
        }
    }
    fn render_automation_import(&self,_:f32,cx:&mut Context<Self>)->gpui::AnyElement{
        let locale=self.settings_menu_locale;
        let state=&self.automations_ui;
        let Some(ui)=state.transfer.as_ref()else{return div().into_any_element();};
        let mapping=ui.preview.is_some();
        let mut body=div().flex().flex_col().gap(px(12.0));
        body=if mapping{
            body.child(div().font_weight(gpui::FontWeight::MEDIUM).child(tr(locale,"Map Imported Targets")))
                .child(labelled(tr(locale,"Source Key To Local Id JSON"),ui.mapping_input.clone()))
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale,"Map every source key to an existing local id.")))
        }else{
            body.child(labelled(tr(locale,"Versioned JSON Catalog"),ui.bundle_input.clone()))
        };
        body.when(!ui.error.is_empty(),|body|body.child(div().text_sm().text_color(rgb(AGENT_BLOCKED)).child(tr(locale,ui.error))))
            .child(div().flex().justify_end().gap_2()
                .child(native_components::compact_action("automation-import-cancel",tr(locale,"Cancel"),!state.busy)
                    .on_click(cx.listener(|view,_,window,cx|{
                        window.close_dialog(cx);
                        if view.automations_ui.transfer.take().is_some_and(|ui|ui.unconfirmed){view.refresh_automations(cx);}
                    })))
                .child(native_components::action_button("automation-import-confirm",tr(locale,if mapping{"Continue"}else{"Import"}),true,false)
                    .disabled(state.busy||ui.unconfirmed).loading(state.busy)
                    .on_click(cx.listener(|view,_,window,cx|view.continue_automation_import(window,cx)))))
            .into_any_element()
    }
}

#[cfg(test)]
#[test]
fn mapping_must_cover_exactly_the_catalog_keys(){
    let keys=["a".to_owned(),"b".to_owned()];
    assert!(valid_mapping(&keys,r#"{"a":"1","b":"2"}"#).is_some());
    for text in [r#"{"a":"1"}"#,r#"{"a":"1","b":""}"#,r#"{"a":"1","b":" 2"}"#,r#"{"a":"1","b":"2","c":"3"}"#,"[]","{"]{
        assert!(valid_mapping(&keys,text).is_none(),"{text}");
    }
    assert!(valid_mapping(&[],"{}").is_some());
}
