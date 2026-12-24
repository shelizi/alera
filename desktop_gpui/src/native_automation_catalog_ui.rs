//! The Automations dialog: header, filters and the automation list.
use super::*;
use gpui_kit::component::resizable::{h_resizable,resizable_panel};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::spinner::Spinner;

pub(super) fn state_label(state:&str)->&str{
    match state{"draft"=>"Draft","active"=>"Active","paused"=>"Paused","blocked"=>"Blocked","archived"=>"Archived","trashed"=>"Trashed",other=>other}
}
const STATES:[&str;6]=["draft","active","paused","blocked","archived","trashed"];

pub(super) fn loading()->gpui::Div{div().size_full().flex().items_center().justify_center().child(Spinner::new())}

impl Workbench{
    /// Names for ids the desktop already knows; anything else stays an id.
    pub(super) fn automation_reference_name(&self,kind:&str,id:&str)->String{
        let catalog=self.runtime_catalog.as_ref();
        match kind{
            "Project"=>catalog.and_then(|c|c.projects.iter().find(|p|p.id==id)).map(|p|p.name.clone()),
            "Workspace"=>catalog.and_then(|c|c.workspaces.iter().find(|w|w.id==id)).map(|w|w.name.clone()),
            "Tag"=>catalog.and_then(|c|c.tags.iter().find(|t|t.id==id)).map(|t|t.name.clone()),
            "Profile"=>self.agent_profiles.iter().find(|p|p.id==id).map(|p|p.name.clone()),
            _=>None,
        }.unwrap_or_else(||id.to_owned())
    }
    pub(super) fn render_automations(&self,height:f32,cx:&mut Context<Self>)->gpui::AnyElement{
        let locale=self.settings_menu_locale;
        let state=&self.automations_ui;
        let body=if state.failed{
            empty_state(UiIcon::Error,tr(locale,"Automations unavailable"),tr(locale,"The Runtime Host did not answer. Check that it is running and try again."),
                Some(native_components::action_button("automations-retry",tr(locale,"Retry"),true,false)
                    .on_click(cx.listener(|view,_,_,cx|view.refresh_automations(cx))).into_any_element())).into_any_element()
        }else if state.busy&&state.rows.is_empty(){
            loading().into_any_element()
        }else{
            h_resizable("automations-master-detail")
                .child(resizable_panel().size(px(240.0)).size_range(px(180.0)..px(420.0)).child(self.render_automation_master(cx)))
                .child(resizable_panel().size_range(px(240.0)..px(DIALOG_WIDTH)).child(self.render_automation_detail(cx)))
                .into_any_element()
        };
        div().w_full().h(px(height)).flex().flex_col().gap(px(16.0))
            .child(div().flex().items_center().gap_2()
                .child(icon(UiIcon::Checks,24.0,MUTED))
                .child(div().flex_1().min_w_0().truncate().text_xl().font_weight(gpui::FontWeight::MEDIUM).child(tr(locale,"Automations")))
                .child(icon_button("automation-import",UiIcon::Download,tr(locale,"Import"),false).disabled(state.busy)
                    .on_click(cx.listener(|view,_,window,cx|view.begin_automation_import(window,cx))))
                .child(icon_button("automation-export",UiIcon::Publish,tr(locale,"Export"),false).disabled(state.busy)
                    .on_click(cx.listener(|view,_,_,cx|view.export_automation_catalog(cx))))
                .child(icon_button("automation-close",UiIcon::Close,tr(locale,"Close"),false)
                    .on_click(cx.listener(|view,_,window,cx|{view.automations_ui.open=false;window.close_dialog(cx);}))))
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }
    fn render_automation_master(&self,cx:&mut Context<Self>)->gpui::AnyElement{
        let locale=self.settings_menu_locale;
        let state=&self.automations_ui;
        let mut rows=div().flex().flex_col();
        let mut visible=0;
        let matching=state.rows.iter().filter(|row|state.matches(row,cx)).collect::<Vec<_>>();
        for row in matching{
            let Some(id)=row["id"].as_str().map(str::to_owned)else{continue;};
            visible+=1;
            rows=rows.child(self.render_automation_row(id,row,cx));
        }
        let new_button=native_components::action_button("automation-new-empty",tr(locale,"New Automation"),true,false).disabled(state.busy)
            .on_click(cx.listener(|view,_,window,cx|view.begin_automation_editor(false,window,cx))).into_any_element();
        let list=if visible==0{
            empty_state(UiIcon::Checks,tr(locale,"No automations"),tr(locale,"Create a schedule to run approved work in a runtime-owned target."),Some(new_button)).into_any_element()
        }else{
            div().size_full().overflow_y_scrollbar().child(rows).into_any_element()
        };
        div().size_full().pr(px(8.0)).flex().flex_col().gap_2()
            .child(div().h(px(32.0)).flex().items_center()
                .child(div().flex_1().min_w_0().truncate().font_weight(gpui::FontWeight::MEDIUM).child(tr(locale,"Automations")))
                .child(icon_button("automation-new",UiIcon::Add,tr(locale,"New Automation"),false).disabled(state.busy)
                    .on_click(cx.listener(|view,_,window,cx|view.begin_automation_editor(false,window,cx)))))
            .child(div().flex_1().min_h_0().flex().flex_col().overflow_hidden().rounded(px(10.0)).border_1().border_color(rgb(BORDER)).bg(rgb(PANEL))
                .child(div().p_2().flex().flex_col().gap_2().child(state.search.clone()).child(self.render_automation_filters(cx)))
                .child(div().flex_1().min_h_0().child(list)))
            .into_any_element()
    }
    fn render_automation_row(&self,id:String,row:&Value,cx:&mut Context<Self>)->gpui::AnyElement{
        let locale=self.settings_menu_locale;
        let selected=self.automations_ui.selected.as_deref()==Some(id.as_str());
        let approved=row["approved"]==true;
        let name=row["name"].as_str().unwrap_or_default().to_owned();
        let subtitle=format!("{} · {}",tr(locale,state_label(row["state"].as_str().unwrap_or_default())),tr(locale,row["scheduleKind"].as_str().unwrap_or_default()));
        Button::new(gpui::SharedString::from(format!("automation-item-{id}"))).ghost().w_full().h(px(52.0)).rounded(px(0.0)).px(px(12.0))
            .selected(selected).accessibility_label(format!("{name}, {subtitle}"))
            .child(div().w_full().flex().items_center().gap_2()
                .child(div().flex_1().min_w_0().flex().flex_col().items_start()
                    .child(div().w_full().truncate().text_left().text_sm().child(name))
                    .child(div().w_full().truncate().text_left().text_xs().text_color(rgb(MUTED)).child(subtitle)))
                .child(icon(if approved{UiIcon::Secure}else{UiIcon::Warning},15.0,if approved{AGENT_DONE}else{AGENT_WAITING})))
            .on_click(cx.listener(move|view,_,_,cx|view.select_automation(id.clone(),cx)))
            .into_any_element()
    }
    fn render_automation_filters(&self,cx:&mut Context<Self>)->gpui::AnyElement{
        let locale=self.settings_menu_locale;
        let state=&self.automations_ui;
        let ids=|values:Vec<&str>|values.into_iter().map(str::to_owned).collect::<std::collections::BTreeSet<_>>();
        let filters=[
            ("State","All State",&state.state_filter,STATES.map(|s|PickerOption::new(s,tr(locale,state_label(s)))).into()),
            ("Project","All Project",&state.project_filter,self.automation_filter_options("Project",ids(state.rows.iter().filter_map(|r|r["projectId"].as_str()).collect()))),
            ("Profile","All Profile",&state.profile_filter,self.automation_filter_options("Profile",ids(state.rows.iter().filter_map(|r|r["profileId"].as_str()).collect()))),
            ("Tag","All Tag",&state.tag_filter,self.automation_filter_options("Tag",ids(state.rows.iter().flat_map(|r|r["tagIds"].as_array().into_iter().flatten()).filter_map(Value::as_str).collect()))),
        ];
        let mut wrap=div().flex().flex_wrap().gap_2();
        for (kind,all,selected,mut options) in filters{
            options.insert(0,PickerOption::new("",tr(locale,all)));
            let selected=selected.clone().unwrap_or_default();
            wrap=wrap.child(div().w(px(100.0)).child(picker(format!("automation-filter-{kind}"),String::new(),options,&selected,true,
                Rc::new(move|view,value,cx|{
                    let state=&mut view.automations_ui;
                    let slot=match kind{"State"=>&mut state.state_filter,"Project"=>&mut state.project_filter,"Profile"=>&mut state.profile_filter,_=>&mut state.tag_filter};
                    *slot=(!value.is_empty()).then_some(value);
                    view.sync_automation_selection(cx);cx.notify();
                }),cx)));
        }
        wrap.child(native_components::choice_button("automation-trash-filter",tr(locale,"Trash"),state.include_trashed,!state.busy)
            .when(state.include_trashed,|button|button.icon(gpui_kit::component::IconName::Check))
            .on_click(cx.listener(|view,_,_,cx|{
                if view.automations_ui.busy{return;}
                view.automations_ui.include_trashed=!view.automations_ui.include_trashed;view.refresh_automations(cx);
            }))).into_any_element()
    }
    fn automation_filter_options(&self,kind:&str,ids:std::collections::BTreeSet<String>)->Vec<PickerOption>{
        ids.into_iter().map(|id|{let label=self.automation_reference_name(kind,&id);PickerOption::new(id,label)}).collect()
    }
}
