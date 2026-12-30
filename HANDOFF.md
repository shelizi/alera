# missed-finish 交接

- 已完成：Grok 子 Agent 事件不再搶走父對話身分；子 Agent 完成/SessionEnd 不會提前結束父派工；新增 Grok SubagentStart/SubagentStop 安裝與回歸測試；Grok session-end 的觀察用 Stop 已不再當成回合完成。
- 已驗證：第一次提交後，`grok_subagent_hooks_have_turn_boundaries` 與 `grok_subagent_work_updates_the_parent_without_replacing_or_finishing_it` 通過。最新 7 個檔案的後續修改尚未完成測試；其中 `grok_session_end_stop_is_not_a_turn_completion` 曾失敗，原因是 descriptor fallback 蓋過明確忽略，已改到 normalize_hook_event 入口攔截但未重跑。
- Antigravity：本機確認 Stop 的 transcriptPath 可能指向 `transcript_full.jsonl`；已讓嚴格驗證接受同一 conversation 目錄下的 `transcript.jsonl`/`transcript_full.jsonl`，並允許已儲存來源在兩者間切換，仍未測試。
- 待做：重跑相關 cargo tests、修正失敗；檢查 Grok 無 hook 狀態是否因 folder trust，必要時評估 managed_config.toml；檢查卡住 Running/NeedsInput 的驗收或停止流程；Host 版本尚未依規則調高。
- 不要動其他 worktree；本分支目前只做本機提交。
