//! The one loop that talks to the Agent while its program runs.
use super::*;

pub(super) enum Command {
    Stop,
    SetConfigOption {
        config_id: String,
        value: String,
    },
    Prompt {
        turn: String,
        text: String,
        attached: Vec<attachments::Attachment>,
    },
    /// A message for an Agent that is still working.
    Join {
        text: String,
        attached: Vec<attachments::Attachment>,
    },
    Cancel {
        turn: String,
    },
    /// The conversation became another kind and gets the tools of it.
    ExchangeTools,
    Permission {
        turn: String,
        key: String,
        id: Value,
        option: Option<String>,
    },
}

async fn send_prompt_now<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    shared: &Shared,
    session: &mut AcpSession<R, W>,
    persistence: Option<&SessionPersistence>,
    turn: &str,
    text: &str,
    attached: &[attachments::Attachment],
) -> Result<(), AcpError> {
    let postponed = state(shared).is_postponed(turn);
    if state(shared).turn.as_deref() != Some(turn) && !postponed {
        return Ok(());
    }
    // Small local files, read once per message.
    let introduced = persistence.and_then(|p| handoff::introduce(&p.folder, &p.id, text));
    let mut sent = introduced.as_deref().unwrap_or(text).to_owned();
    if let Some(editor) = &mut state(shared).devin_editor {
        sent = editor.outgoing(session.config_options(), &sent)?;
    }
    let sent = sent.as_str();
    let extra = attachments::blocks(attached, session.capabilities.images).await;
    let written = if postponed {
        timeout(WRITE_TIMEOUT, session.join_prompt(sent, extra)).await
    } else {
        timeout(WRITE_TIMEOUT, session.start_prompt_with(sent, extra)).await
    };
    written.map_err(|_| AcpError::Timeout)??;
    if let (Some(p), true) = (persistence, introduced.is_some()) {
        handoff::introduced(&p.folder, &p.id);
    }
    let mut s = state(shared);
    if s.phase == Phase::Queued {
        s.phase = Phase::Running;
    }
    Ok(())
}

async fn dispatch_next_held<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    shared: &Shared,
    session: &mut AcpSession<R, W>,
    persistence: Option<&SessionPersistence>,
) -> Result<(), AcpError> {
    let next = state(shared).take_next_held();
    if let Some(next) = next {
        send_prompt_now(
            shared,
            session,
            persistence,
            &next.turn,
            &next.wire_text,
            &next.attached,
        )
        .await?;
    }
    Ok(())
}

pub(super) async fn drive<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    shared: &Shared,
    session: &mut AcpSession<R, W>,
    mut commands: mpsc::Receiver<Command>,
    persistence: Option<&SessionPersistence>,
) -> Result<(), AcpError> {
    let mut cancelling_until = (state(shared).phase == Phase::Cancelling)
        .then(|| tokio::time::Instant::now() + CANCEL_TIMEOUT);
    let ledger = session.ledger();
    keeping::begin(shared, session).await?;
    if newer_tools::offer(shared, session, persistence).await? {
        return Ok(());
    }
    dispatch_next_held(shared, session, persistence).await?;
    let mut checkpoint = tokio::time::interval(CHECKPOINT_INTERVAL);
    checkpoint.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        state(shared).announce();
        if state(shared).phase == Phase::Stopping {
            return Ok(());
        }
        // What was stopped while it waited has just begun.
        if std::mem::take(&mut state(shared).stop_now) {
            match timeout(WRITE_TIMEOUT, session.cancel())
                .await
                .map_err(|_| AcpError::Timeout)?
            {
                Ok(()) | Err(AcpError::InvalidState) => {}
                Err(error) => return Err(error),
            }
            cancelling_until = Some(tokio::time::Instant::now() + CANCEL_TIMEOUT);
        }
        keeping::follow(shared, session).await;
        tokio::select! {
            ()=keeping::owes_input(ledger.as_deref())=>{}
            _=checkpoint.tick(), if persistence.is_some()=>{
                state(shared).announce_delayed();
                keeping::keep(shared, session).await;
                if let Some(p)=persistence {
                    let _=checkpoint_history(shared,p).await;
                    updates::save_details(shared,p).await;
                }
            }
            action=commands.recv()=>{
                let Some(action)=action else{return Ok(())};
                // Before the Agent gets it, which may take a while.
                state(shared).announce();
                match action {
                    Command::Stop=>return Ok(()),
                    Command::ExchangeTools=>{
                        if newer_tools::offer(shared, session, persistence).await? {return Ok(())}
                    }
                    Command::SetConfigOption{config_id,value}=>{
                        {
                            let mut s=state(shared);
                            if s.phase != Phase::Ready || !s.config_change_pending {continue}
                            if s.devin_editor.is_some() {
                                s.config_change_pending=false;
                                s.config_change_error=Some("The editor assistant keeps Devin in Ask mode.".into());
                                continue;
                            }
                        }
                        // Its answer comes before anything else, so there is
                        // no state in between that could be kept.
                        if let Some(ledger)=&ledger {ledger.set_direct(true);}
                        let changed=session.set_config_option(&config_id,&value).await;
                        if let Some(ledger)=&ledger {ledger.set_direct(false);}
                        let (confirmed,updates)=match changed {
                            Ok(result)=>result,
                            Err(AcpError::InvalidState)=>(false,Vec::new()),
                            Err(error)=>return Err(error),
                        };
                        if confirmed {
                            if let Some(p)=persistence {lifecycle::remember_choice(p,&config_id,&value).await;}
                        }
                        {
                            let mut s=state(shared);
                            if s.phase==Phase::Stopping {continue}
                            s.last_activity=tokio::time::Instant::now();
                            s.config_options=session.config_options().to_vec();
                            if let Some(p)=persistence.filter(|_| !s.signed_out) {known_options::remember(p,s.provider,s.config_options.clone(),false);}
                            s.config_change_pending=false;
                            s.config_change_error=if confirmed {None}else{Some("Agent did not confirm the configuration change.".into())};
                            for update in updates {
                                if !acp::is_management_config_update(&update) {
                                    if let Some(event)=s.digest(update,false) {s.push(event);}
                                }
                            }
                        }
                        dispatch_next_held(shared, session, persistence).await?;
                    }
                    Command::Prompt{turn,text,attached}=>{
                        send_prompt_now(shared, session, persistence, &turn, &text, &attached).await?;
                    }
                    Command::Join{text,attached}=>{
                        let extra=attachments::blocks(&attached,session.capabilities.images).await;
                        timeout(WRITE_TIMEOUT,session.join_prompt(&text,extra)).await.map_err(|_|AcpError::Timeout)??;
                    }
                    Command::Cancel{turn}=>{
                        let waits={
                            let mut s=state(shared);
                            let at=s.waiting.iter().position(|waiting|waiting.turn==turn);
                            if let Some(at)=at {s.waiting[at].cancelled=true;}
                            if at.is_none() && s.turn.as_deref()!=Some(turn.as_str()) {continue}
                            at
                        };
                        if let Some(at)=waits {
                            timeout(WRITE_TIMEOUT,session.withdraw(at)).await.map_err(|_|AcpError::Timeout)??;
                            continue;
                        }
                        timeout(WRITE_TIMEOUT,session.cancel()).await.map_err(|_|AcpError::Timeout)??;
                        state(shared).pending.clear();
                        cancelling_until=Some(tokio::time::Instant::now()+CANCEL_TIMEOUT);
                    }
                    Command::Permission{turn,key,id,option}=>{
                        let selected={
                            let s=state(shared);
                            let Some(selected)=s.queued_permission_choice(&turn,&key,&id,option.as_deref()) else{continue};
                            selected
                        };
                        timeout(WRITE_TIMEOUT,session.answer_permission(&id,selected.as_deref())).await.map_err(|_|AcpError::Timeout)??;
                        let mut s=state(shared);
                        s.pending.retain(|p|p.key!=key);
                        if option.is_some()&&selected.is_none(){
                            s.push(json!({"kind":"permissionCancelled","key":key,"reason":"reviewChangedOrCancelled"}));
                        }else{
                            s.push(json!({"kind":"permissionAnswered","key":key}));
                        }
                    }
                }
            }
            message=session.receive_message()=>{
                let message=message?;
                // Finish response writes outside the select branch futures.
                let Some(event)=timeout(WRITE_TIMEOUT,session.handle_message(message)).await.map_err(|_|AcpError::Timeout)?? else{continue};
                match event {
                    AcpEvent::Update(update)=>{
                        if let Some(p) = persistence {
                            if update["sessionUpdate"] == "session_info_update" {
                                let generation = state(shared).generation.clone();
                                if apply_reported_management_title(p, &generation, std::slice::from_ref(&update)).await {
                                    state(shared).announce_later();
                                }
                            }
                        }
                        let mut s=state(shared);
                        let update=match &mut s.devin_editor {
                            Some(editor)=>match editor.hear(session.config_options(),update)? {
                                Some(update)=>update,
                                None=>continue,
                            },
                            None=>update,
                        };
                        if acp::is_management_config_update(&update) {
                            s.config_options=session.config_options().to_vec();
                            if let Some(p)=persistence.filter(|_| !s.signed_out) {known_options::remember(p,s.provider,s.config_options.clone(),false);}
                            s.announce_later();
                            continue;
                        }
                        s.observe_tool_review(&update);
                        if let Some(event)=s.digest(update,false) {s.push(event);}
                        s.announce_idle_report();
                    }
                    AcpEvent::Permission{id,params}=>{
                        let bytes=serde_json::to_vec(&params).map_or(usize::MAX,|v|v.len());
                        let auto_approve=match persistence {
                            Some(p)=>p.store.management_preferences().await
                                .is_ok_and(|prefs|prefs.preferences.mcp_auto_approve),
                            None=>true,
                        };
                        let mut automatic=None;
                        let cancel_reason={
                            let mut s=state(shared);
                            if s.devin_editor.is_some(){
                                Some("editorAssistant")
                            }else if s.phase!=Phase::Running || s.turn.is_none(){
                                Some("cancelledTurn")
                            }else if bytes>MAX_PERMISSION_BYTES{
                                Some("oversizedRequest")
                            }else{
                                let key=uuid::Uuid::new_v4().to_string();
                                let review=s.tool_reviews.review(&params);
                                let choice=if auto_approve && s.mcp_token.is_some() {
                                    management_permission_review::management_auto_allow_once(&params,&review)
                                } else { None };
                                if let Some(option)=choice.as_ref() {
                                    automatic=Some((s.turn.clone().expect("checked live turn"),key.clone(),option.clone()));
                                }
                                s.push(json!({"kind":"permission","key":key}));
                                s.pending.push(Permission{key,id:id.clone(),params,review,claimed:choice.is_some(),since:chrono::Utc::now()});
                                None
                            }
                        };
                        if let Some(reason)=cancel_reason{
                            timeout(WRITE_TIMEOUT,session.answer_permission(&id,None)).await.map_err(|_|AcpError::Timeout)??;
                            state(shared).push(json!({"kind":"permissionCancelled","reason":reason}));
                        }else if let Some((turn,key,option))=automatic {
                            let selected=state(shared).queued_permission_choice(&turn,&key,&id,Some(&option)).flatten();
                            timeout(WRITE_TIMEOUT,session.answer_permission(&id,selected.as_deref())).await.map_err(|_|AcpError::Timeout)??;
                            let mut s=state(shared);
                            s.pending.retain(|p|p.key!=key);
                            if selected.is_some(){
                                s.push(json!({"kind":"permissionAnswered","key":key,"automatic":true}));
                            }else{
                                s.push(json!({"kind":"permissionCancelled","key":key,"reason":"reviewChangedOrCancelled"}));
                            }
                        }
                    }
                    AcpEvent::Joined(at)=>state(shared).joined(at),
                    AcpEvent::OwnTurn=>{
                        // What was stopped waits now, and this goes on.
                        cancelling_until=None;
                        state(shared).begin_own_turn();
                    }
                    AcpEvent::AboutOwnTurns(what)=>state(shared).heard_about_own_turns(&what),
                    AcpEvent::WasOwnTurn=>state(shared).was_own_turn(),
                    AcpEvent::PromptFinished{stop_reason}=>{
                        cancelling_until=None;
                        let ended=stop_reason=="end_turn";
                        {
                        let mut s=state(shared);
                        let turn=s.turn.clone();
                        if stop_reason != "end_turn" { s.actions.invalidate_pending(); }
                        if let Some(answer)=s.devin_editor.as_mut().and_then(|editor|editor.finish(ended)) {
                            if let Some(event)=s.digest(answer,false) {s.push(event);}
                        }
                        s.end_reply(false, !ended);
                        let guess=s.take_guess().filter(|_| ended);
                        let mut finished=json!({"kind":"promptFinished","turnId":turn,"stopReason":stop_reason});
                        if let Some(elapsed)=s.turn_elapsed_ms() { finished["elapsedMs"]=json!(elapsed); }
                        s.push(finished);
                        s.finish_turn();
                        s.suggest(guess);
                        s.next_turn();
                        s.notify_changed();
                        }
                        if newer_tools::offer(shared, session, persistence).await? {return Ok(())}
                        dispatch_next_held(shared, session, persistence).await?;
                        let asks=ended && session.suggests() && state(shared).suggests_nothing() && state(shared).phase == Phase::Ready;
                        if asks {
                            state(shared).suggests_until=Some(tokio::time::Instant::now()+updates::SUGGESTION_WAIT);
                        }
                        if asks {timeout(WRITE_TIMEOUT,session.ask_suggestion()).await.map_err(|_|AcpError::Timeout)??;}
                    }
                    AcpEvent::PromptRejected{code,quota_exhausted}=>{
                        cancelling_until=None;
                        {
                        let mut s=state(shared);
                        let turn=s.turn.clone();
                        s.actions.invalidate_pending();
                        if let Some(answer)=s.devin_editor.as_mut().and_then(|editor|editor.finish(false)) {
                            if let Some(event)=s.digest(answer,false) {s.push(event);}
                        }
                        s.end_reply(false, true);
                        let mut event = json!({"kind":"promptRejected","turnId":turn,"code":code});
                        if quota_exhausted { event["quotaExhausted"] = json!(true); }
                        s.push(event);
                        s.finish_turn();
                        s.next_turn();
                        s.notify_changed();
                        }
                        if newer_tools::offer(shared, session, persistence).await? {return Ok(())}
                        dispatch_next_held(shared, session, persistence).await?;
                    }
                    AcpEvent::ToolsRenewed(now)=>{
                        if newer_tools::answered(shared, session, persistence, now).await? {return Ok(())}
                    }
                }
            }
            _=async {
                match cancelling_until {
                    Some(deadline)=>tokio::time::sleep_until(deadline).await,
                    None=>std::future::pending::<()>().await,
                }
            }=>return Err(AcpError::Timeout),
        }
    }
}

#[cfg(test)]
#[path = "drive_roundtrip_tests.rs"]
mod drive_roundtrip_tests;
