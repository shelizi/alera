//! Versioned Classic automation catalog transfer; imported tasks remain drafts.
use super::*;

pub(super) struct ImportUi {
    bundle_input:Entity<QuickOpenInput>,
    mapping_input:Entity<QuickOpenInput>,
    preview:Option<(Value,Value)>,
    locked:bool,
    status:String,
}
impl ImportUi{
    fn new(cx:&mut Context<Workbench>)->Self{
        let bundle_input=cx.new(|cx|QuickOpenInput::automation_input("Paste versioned catalog JSON",true,cx));
        let mapping_input=cx.new(|cx|QuickOpenInput::automation_input("Source key to local ID mapping JSON",true,cx));
        cx.observe(&bundle_input,|_,_,cx|cx.notify()).detach();
        cx.observe(&mapping_input,|_,_,cx|cx.notify()).detach();
        Self{bundle_input,mapping_input,preview:None,locked:false,status:String::new()}
    }
}
impl Workbench{
    pub(super) fn begin_automation_import(&mut self,cx:&mut Context<Self>){
        if self.automations_ui.busy{return;}
        self.automations_ui.pending=None;
        self.automations_ui.transfer=Some(ImportUi::new(cx));cx.notify();
    }
    pub(super) fn export_automation_catalog(&mut self,cx:&mut Context<Self>){
        if !self.automations_ui.open||self.automations_ui.busy{return;}
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{return;};
        self.automations_ui.busy=true;cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{bridge.automation_transfer("export",None)}).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.automations_ui;state.busy=false;
                match result{
                    Ok(v) if state.open=>{
                        match serde_json::to_string(&v["bundle"]){
                            Ok(s)=>{cx.write_to_clipboard(gpui::ClipboardItem::new_string(s));state.status="Classic catalog copied to clipboard. Review prompt content before sharing.".into();}
                            Err(_)=>state.status="Catalog export encoding failed.".into(),
                        }
                    }
                    _=>state.status="Catalog export not completed.".into(),
                }
                cx.notify();
            });
        }).detach();
    }
    fn inspect_automation_import(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if self.automations_ui.busy{return;}
        let Some(ui)=self.automations_ui.transfer.as_mut()else{return;};
        if ui.locked||ui.preview.is_some()||!ui.bundle_input.update(cx,|i,cx|i.form_action_ready(window,cx)){return;}
        let bundle=match serde_json::from_str::<Value>(ui.bundle_input.read(cx).query()){
            Ok(v) if v.is_object()=>v,
            _=>{ui.status="Expected a versioned JSON object.".into();cx.notify();return;}
        };
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{ui.status="Existing Runtime Host unavailable.".into();cx.notify();return;};
        self.automations_ui.busy=true;cx.notify();
        cx.spawn(async move|owner,cx|{
            let (bundle,result)=cx.background_spawn(async move{let result=bridge.automation_transfer("inspectImport",Some(&bundle));(bundle,result)}).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.automations_ui;state.busy=false;
                if let Some(ui)=state.transfer.as_mut(){
                    match result{
                        Ok(summary)=>{
                            let keys=summary["keys"].as_array().into_iter().flatten().filter_map(Value::as_str);
                            let mapping:serde_json::Map<String,Value>=keys.map(|key|(key.to_owned(),json!(""))).collect();
                            let text=serde_json::to_string_pretty(&mapping).unwrap_or_default();
                            if ui.mapping_input.update(cx,|i,cx|i.set_query(&text,cx)){
                                ui.preview=Some((bundle,summary));ui.status="Map every source key to a local ID. Imported definitions will be drafts.".into();
                            }else{ui.status="Mapping exceeds editor limit.".into();}
                        }
                        Err(_)=>ui.status="Catalog preview rejected. Check version, mapping keys and size.".into(),
                    }
                }
                cx.notify();
            });
        }).detach();
    }
    fn confirm_automation_import(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if self.automations_ui.busy{return;}
        let Some(ui)=self.automations_ui.transfer.as_mut()else{return;};
        if ui.locked||!ui.mapping_input.update(cx,|i,cx|i.form_action_ready(window,cx)){return;}
        let Some((bundle,summary))=ui.preview.as_ref()else{return;};
        let remap=match serde_json::from_str::<Value>(ui.mapping_input.read(cx).query()){
            Ok(v) if v.is_object()=>v,
            _=>{ui.status="Mapping must be a JSON object.".into();cx.notify();return;}
        };
        let keys=summary["keys"].as_array().cloned().unwrap_or_default();
        if remap.as_object().map(|m|m.len())!=Some(keys.len())||!keys.iter().all(|k|k.as_str().and_then(|k|remap[k].as_str()).is_some_and(|s|!s.trim().is_empty()&&s.trim()==s)){
            ui.status="Every mapping key requires a non-empty local ID.".into();cx.notify();return;
        }
        let request=json!({"bundle":bundle,"remap":remap});
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{return;};
        self.automations_ui.busy=true;cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{bridge.automation_transfer("import",Some(&request))}).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.automations_ui;state.busy=false;
                match result{
                    Ok(v)=>{
                        let count=v["imported"].as_u64().unwrap_or_default();
                        state.transfer=None;
                        state.detail=None;
                        state.status=format!("Imported {count} draft automation(s). Refresh to view the catalog.");
                        state.rows.clear();state.total=0;state.selected=None;
                    }
                    Err(_)=>{
                        if let Some(ui)=state.transfer.as_mut(){ui.locked=true;ui.status="Import outcome not confirmed; some entries may have been created. Close and refresh before retrying.".into();}
                        state.detail=None;state.rows.clear();state.total=0;
                    }
                }
                cx.notify();
            });
        }).detach();
    }
    pub(super) fn render_automation_import(&self,cx:&mut Context<Self>)->gpui::AnyElement{
        let state=&self.automations_ui;
        let ui=state.transfer.as_ref().expect("import state");
        let mut panel=div().flex().flex_col().gap_2().child(div().text_sm().child("Import Automations"))
            .child(div().text_xs().text_color(rgb(MUTED)).child("Use the Classic versioned JSON catalog. No imported automation is automatically activated."));
        if let Some((_,summary))=ui.preview.as_ref(){
            panel=panel.child(div().text_sm().child(format!("{} definitions · {} templates · {} tags",summary["definitions"],summary["templates"],summary["tags"])))
                .child(div().text_xs().child("Map source keys to existing local project, workspace, tab, conversation and agent profile IDs."))
                .child(ui.mapping_input.clone())
                .child(native_components::compact_action("automation-import-confirm","Confirm Import as Drafts",!state.busy&&!ui.locked)
                    .on_click(cx.listener(|view,_,window,cx|view.confirm_automation_import(window,cx))));
        }else{
            panel=panel.child(ui.bundle_input.clone())
                .child(native_components::compact_action("automation-import-paste","Paste Catalog",!state.busy)
                    .on_click(cx.listener(|view,_,_,cx|{
                        if let Some(text)=cx.read_from_clipboard().and_then(|item|item.text()){
                            if let Some(ui)=view.automations_ui.transfer.as_mut(){
                                if !ui.bundle_input.update(cx,|i,cx|i.set_query(&text,cx)){ui.status="Catalog exceeds editor limit.".into();}
                                cx.notify();
                            }
                        }
                    })))
                .child(native_components::compact_action("automation-import-preview","Preview Mappings",!state.busy)
                    .on_click(cx.listener(|view,_,window,cx|view.inspect_automation_import(window,cx))));
        }
        panel.child(div().text_xs().text_color(rgb(MUTED)).child(ui.status.clone()))
            .child(native_components::compact_action("automation-import-cancel","Close",!state.busy)
                .on_click(cx.listener(|view,_,_,cx|{view.automations_ui.transfer=None;view.refresh_automations(cx);}))).into_any_element()
    }
}
