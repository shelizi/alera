//! A branch merge can outlast the time an Agent waits for its tool. Then the
//! lead gets a receipt, the merge goes on, and Alera wakes the lead with the
//! result. A Host that ended meanwhile leaves a row, and the next one judges
//! from the repository what happened.
use super::super::merge_lane::{RunningClaim, RunningMerge};
use super::*;
use alera_core::runtime::MergeRunRecord;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const SLOW_MERGE: Duration = Duration::from_secs(10);

/// Where the time of a long merge went, for the log.
pub(super) struct Phases {
    began: Instant,
    last: Instant,
    spent: String,
    /// The files the merge changes, once they were compared.
    files: Option<usize>,
}

impl Phases {
    pub(super) fn start() -> Self {
        let now = Instant::now();
        Self {
            began: now,
            last: now,
            spent: String::new(),
            files: None,
        }
    }

    pub(super) fn mark(&mut self, name: &str) {
        let now = Instant::now();
        let millis = (now - self.last).as_millis();
        self.spent.push_str(&format!("{name}={millis}ms "));
        self.last = now;
    }

    pub(super) fn changes(&mut self, files: usize) {
        self.files = Some(files);
    }

    fn line(&self) -> String {
        let rest = self.last.elapsed().as_millis();
        let files = self
            .files
            .map(|files| format!(" files={files}"))
            .unwrap_or_default();
        format!("{}rest={rest}ms{files}", self.spent)
    }
}

impl Drop for Phases {
    fn drop(&mut self) {
        let total = self.began.elapsed();
        if total >= SLOW_MERGE {
            tracing::warn!(
                total_ms = total.as_millis() as u64,
                phases = %self.line(),
                "a merge took long"
            );
        }
    }
}

fn merging(batch_id: &str, branch: &str, run: &RunningMerge) -> Value {
    json!({"kind":"mergeBatchBranchMerging","merging":true,"batchId":batch_id,"branch":branch,
        "integrationBranch":run.integration_branch,"startedAt":run.started_at,
        "next":lead_rules::BATCH_MERGING})
}

/// The title and body of what the lead is told about an ended merge.
fn ended(run: &MergeRunRecord, result: &HostResult<Value>) -> (String, String) {
    let (outcome, said) = match result {
        Ok(value) => (
            if value["merged"] == true {
                "merged"
            } else {
                "not merged"
            },
            value.to_string(),
        ),
        Err(error) => ("failed", error.to_string()),
    };
    (
        format!("{}: {outcome}", run.branch),
        format!(
            "The merge of \"{}\" into \"{}\" in batch {} that was still running has ended.\n{said}",
            run.branch, run.integration_branch, run.batch_id
        ),
    )
}

enum Found {
    Merged {
        integration_tip: String,
    },
    NotMerged {
        locks: Vec<PathBuf>,
        pending: Option<String>,
    },
}

/// Only reads. Nothing is restored or removed for the user.
fn judge(run: &MergeRunRecord) -> Result<Found, String> {
    let repo = open_repository(&run.repository_path)?;
    let tip = branch_tip(&repo, &run.integration_branch)?;
    let head = Oid::from_str(&tip).map_err(git_problem)?;
    let source = Oid::from_str(&run.source_commit).map_err(git_problem)?;
    if head == source
        || repo
            .graph_descendant_of(head, source)
            .map_err(git_problem)?
    {
        return Ok(Found::Merged {
            integration_tip: tip,
        });
    }
    let mut locks = vec![repo.path().join("index.lock")];
    for branch in [&run.integration_branch, &run.branch] {
        locks.push(repo.commondir().join(format!("refs/heads/{branch}.lock")));
    }
    locks.retain(|lock| lock.exists());
    Ok(Found::NotMerged {
        locks,
        pending: clean_checkout(&repo).err(),
    })
}

fn found_notice(run: &MergeRunRecord, found: &Result<Found, String>) -> (String, String) {
    let mut body = format!(
        "The Host restarted during the merge of \"{}\" into \"{}\" in batch {}. This Host is not running it.\n",
        run.branch, run.integration_branch, run.batch_id
    );
    let outcome = match found {
        Ok(Found::Merged { integration_tip }) => {
            body.push_str(&format!(
                "Git shows that it is merged: \"{}\" is at {integration_tip}.",
                run.integration_branch
            ));
            "merged"
        }
        Ok(Found::NotMerged { locks, pending }) => {
            body.push_str("Git shows that it is not merged.");
            for lock in locks {
                body.push_str(&format!("\nLeft over lock file: {}", lock.display()));
            }
            if let Some(pending) = pending {
                body.push_str(&format!("\nThe integration worktree: {pending}"));
            }
            if locks.is_empty() && pending.is_none() {
                body.push_str(" The worktree is clean, so the merge can be sent again.");
            } else {
                body.push_str("\nThese may come from the interrupted merge. Do not restore or delete anything yourself: tell the user and ask first.");
            }
            "not merged"
        }
        Err(problem) => {
            body.push_str(&format!(
                "The result could not be read from Git: {problem}\nLook with alera.get_merge_batch and ask the user before you change anything."
            ));
            "unknown"
        }
    };
    (format!("{}: {outcome}", run.branch), body)
}

impl MergeLead {
    /// Stored before the merge can begin.
    async fn record_run(
        &self,
        batch_id: &str,
        branch: &str,
        chat_id: String,
        run: &RunningMerge,
    ) -> HostResult<MergeRunRecord> {
        let entry = self
            .store
            .merge_batch_branch(batch_id, branch)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Merge branch not found."))?;
        let record = MergeRunRecord {
            id: uuid::Uuid::new_v4().to_string(),
            batch_id: batch_id.to_owned(),
            branch: branch.to_owned(),
            integration_branch: run.integration_branch.clone(),
            repository_path: self.merge_workspace(&entry.workspace_id).await?.path,
            source_commit: self.present_tip(batch_id, branch).await.unwrap_or_default(),
            bot_id: self.bot.clone(),
            chat_id,
            started_at: run.started_at,
        };
        self.store.save_merge_run(&record).await.map_err(stored)?;
        Ok(record)
    }

    async fn end_run(&self, record: &MergeRunRecord, notice: Option<(String, String)>) {
        let notice = notice
            .as_ref()
            .map(|(title, body)| (title.as_str(), body.as_str()));
        if let Err(error) = self
            .store
            .finish_merge_run(record, notice, Utc::now())
            .await
        {
            tracing::warn!("the end of a merge was not stored: {error}");
        }
    }
}

impl ServerActor {
    pub(super) async fn start_branch_merge(
        &mut self,
        client_id: u64,
        request_id: i64,
        generation: &str,
        lead: MergeLead,
        request: WorkRequest,
        lease: ManagementSearchLease,
    ) -> HostResult<()> {
        let WorkRequest::MergeBatchBranch {
            batch_id,
            branch,
            integration_branch,
        } = &request
        else {
            return Err(denied());
        };
        let (batch_id, branch) = (batch_id.clone(), branch.clone());
        let chat = self
            .management_agent
            .mcp_session_owner(generation)
            .ok()
            .flatten()
            .unwrap_or_default();
        let run = RunningMerge {
            integration_branch: integration_branch.clone(),
            started_at: Utc::now(),
        };
        let inbox = self.inbox.clone();
        let tick = self.bot_wakes.tick.clone();
        let claim = self
            .rooms
            .merges
            .running
            .claim(&batch_id, &branch, run.clone());
        let claim: RunningClaim = match claim {
            Ok(claim) => claim,
            Err(known) => {
                let _ = inbox.send(ServerCommand::ManagementLookupFinished {
                    client_id,
                    request_id,
                    lease,
                    result: Ok(merging(&batch_id, &branch, &known)),
                });
                return Ok(());
            }
        };
        let place = self.rooms.merges.take_place().await?;
        let answer_by = lead.received + self.rooms.merges.receipt_after;
        // Never cancelled when the client leaves: a merge that began has to
        // store its result.
        tokio::spawn(async move {
            let answer = |result, lease| {
                let _ = inbox.send(ServerCommand::ManagementLookupFinished {
                    client_id,
                    request_id,
                    lease,
                    result,
                });
            };
            let record = match lead.record_run(&batch_id, &branch, chat, &run).await {
                Ok(record) => record,
                Err(error) => {
                    drop(claim);
                    answer(Err(error), lease);
                    return;
                }
            };
            let promised = AtomicBool::new(false);
            let turn = lease.clone();
            let work = lead.in_turn(request, place, &turn, &promised);
            tokio::pin!(work);
            match tokio::time::timeout_at(answer_by, &mut work).await {
                Ok(result) => {
                    lead.end_run(&record, None).await;
                    drop(claim);
                    answer(result, lease);
                }
                Err(_) => {
                    promised.store(true, Ordering::SeqCst);
                    answer(Ok(merging(&batch_id, &branch, &run)), lease);
                    let result = work.await;
                    lead.end_run(&record, Some(ended(&record, &result))).await;
                    drop(claim);
                    tick.ask(&inbox);
                }
            }
        });
        Ok(())
    }

    /// Judges what the last Host left running. Git is read beside the server,
    /// in the lane, so no merge of this Host changes the worktree meanwhile.
    pub(in crate::terminal_host::server) async fn settle_merge_runs(&mut self) {
        let runs = match self.runtime_store.merge_runs().await {
            Ok(runs) => runs,
            Err(error) => {
                tracing::warn!("the merges of the last Host were not read: {error}");
                return;
            }
        };
        for record in runs {
            let running = RunningMerge {
                integration_branch: record.integration_branch.clone(),
                started_at: record.started_at,
            };
            let Ok(claim) =
                self.rooms
                    .merges
                    .running
                    .claim(&record.batch_id, &record.branch, running)
            else {
                continue;
            };
            let Ok(place) = self.rooms.merges.take_place().await else {
                continue;
            };
            let lead = MergeLead {
                store: self.runtime_store.clone(),
                bot: record.bot_id.clone(),
                name: String::new(),
                running: self.rooms.merges.running.clone(),
                received: tokio::time::Instant::now(),
            };
            let inbox = self.inbox.clone();
            let tick = self.bot_wakes.tick.clone();
            tokio::spawn(async move {
                // A closing Host leaves the row for the next one.
                let Ok(_turn) = place.turn().await else {
                    return;
                };
                let asked = record.clone();
                let found = with_git("The merge check failed.", move || Ok(judge(&asked)))
                    .await
                    .unwrap_or_else(|error| Err(error.to_string()));
                if let Ok(Found::Merged { integration_tip }) = &found {
                    let stored = lead
                        .store
                        .record_merge_result(
                            &record.batch_id,
                            &record.branch,
                            &record.integration_branch,
                            integration_tip,
                            Utc::now(),
                        )
                        .await;
                    if let Err(error) = stored {
                        tracing::warn!("the result of a merge was not stored: {error}");
                    }
                }
                lead.end_run(&record, Some(found_notice(&record, &found)))
                    .await;
                drop(claim);
                tick.ask(&inbox);
            });
        }
    }
}

#[cfg(test)]
#[path = "bot_merge_runs_tests.rs"]
mod bot_merge_runs_tests;
