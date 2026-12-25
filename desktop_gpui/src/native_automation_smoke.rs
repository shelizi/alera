//! Real painted Automations dialog with synthetic Host answers. `busy` parks
//! every request, so the fixture never reaches a user's Runtime Host.
use super::*;

fn automation(id:&str,name:&str,state:&str,approved:bool)->Value{
    json!({"id":id,"name":name,"slug":id,"description":"Checks the repository each morning.","projectId":null,"profileId":"codex","tagIds":["nightly"],
        "state":state,"revision":3,"approved":approved,"updatedAt":"2026-12-24T00:00:00Z","scheduleKind":"Recurring","targetKind":"Fresh tab","circuitOpened":false})
}

fn detail()->Value{
    json!({"automation":automation("daily-review","Daily Review","paused",false),
        "definition":{"name":"Daily Review","slug":"daily-review","description":"Checks the repository each morning.","projectId":null,"tagIds":["nightly"],
            "promptTemplate":"Review {{workspace.name}} for {{automation.name}}.","schedule":{"recurring":{"cron":"0 9 * * 1-5","timezone":"Asia/Taipei"}},
            "target":{"freshTab":{"workspace_id":"workspace-1","agent_profile_id":"codex"}},"setupPolicy":"wait","cleanupPolicy":"preserve","overlapPolicy":"skip",
            "queueCap":10,"inactivityTimeoutSeconds":7200,"heartbeatIntervalSeconds":60,"misfirePolicy":"skip","retryMaxAttempts":3},
        "runs":[{"id":"r3","number":3,"status":"waitingForUser","trigger":"schedule","controlToken":"token","cancelRequested":false},
            {"id":"r2","number":2,"status":"failure","trigger":"schedule","error":"The agent stopped."},{"id":"r1","number":1,"status":"success","trigger":"manual","summary":"No problems found."}],
        "audit":[{"action":"created","createdAt":"2026-12-23T01:00:00Z","actorKind":"humanDesktop"}],
        "occurrences":[{"scheduledAt":"2026-12-25T01:00:00Z","localTime":"2026-12-25 09:00"}],
        "effectivePolicies":{"targetProfileId":"codex","targetProfile":{"mayActivateOrEditActive":false,"mayExecute":true},"project":{}}})
}

pub(crate) const STEPS:usize=6;

/// `view` holds one screen open for a capture: overview, runs, run or editor.
pub(crate) fn advance(step:usize,entity:&Entity<Workbench>,window:&mut Window,cx:&mut App)->Result<bool,String>{
    let hold=std::env::var("ALERA_GPUI_AUTOMATION_SMOKE_VIEW").ok();
    let held=|name:&str|hold.as_deref()==Some(name);
    let editor_focus=entity.read(cx).automations_ui.editor.is_some();
    match step{
        0=>entity.update(cx,|view,cx|{
            view.agent_profiles_loading=true;
            view.automations_ui.busy=true;
            view.open_automations(window,cx);
            view.automations_ui.rows=vec![automation("daily-review","Daily Review","paused",false),automation("weekly-report","Weekly Report","active",true)];
            view.automations_ui.selected=Some("daily-review".into());
            view.automations_ui.detail=Some(detail());
            view.automations_ui.busy=false;
        }),
        1=>{
            if !window.has_active_dialog(cx){return Ok(false);}
            if held("overview"){return Ok(false);}
            entity.update(cx,|view,cx|{view.automations_ui.tab="Runs";cx.notify();});
        }
        2=>{
            if held("runs"){return Ok(false);}
            entity.update(cx,|view,cx|view.begin_manual_run(window,cx));
            if entity.read(cx).automations_ui.manual_choice.is_none(){return Err("run now did not open".into());}
        }
        3=>{
            if held("run"){return Ok(false);}
            window.close_dialog(cx);
            entity.update(cx,|view,cx|view.begin_automation_editor(true,window,cx));
        }
        4=>{
            if held("editor"){return Ok(false);}
            if !editor_focus{return Err("editor did not open".into());}
            // Clearing the project filter keeps the detail of a visible row.
            window.close_dialog(cx);
            entity.update(cx,|view,cx|{
                view.automations_ui.state_filter=Some("archived".into());
                view.sync_automation_selection(cx);
            });
            if entity.read(cx).automations_ui.detail.is_some(){return Err("a hidden automation kept its detail".into());}
        }
        _=>{
            window.close_all_dialogs(cx);
            entity.update(cx,|view,_|view.automations_ui.open=false);
        }
    }
    Ok(true)
}
