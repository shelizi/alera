# 1.34：被忽略的 junction 擋住合併（未完成）

狀態：原因已重現，程式和測試都還沒寫。使用者要求先慢下來，暫停中。

## 已確認

- 重現方式：暫存儲存庫、Git 2.45.1，以及 Visual Studio 附的 LibGit2Sharp 0.31（不是 Host 內的 libgit2 1.9.7，但 1.9.7 的原始碼是同樣做法）。
- `.gitignore` 寫 `build/`，而 `build` 是 junction：`git status` 沒有東西，libgit2 的狀態清單卻列出未追蹤的 `build`。libgit2 把 junction 當成連結，結尾有 `/` 的規則只比對資料夾。
- 用 `status_should_ignore` 查同一路徑並在結尾加 `/`，會得到「已忽略」，目標不存在的 junction 也一樣。
- 真正的符號連結不同：Git 不會用 `neg/` 忽略它，所以判斷時要看 reparse tag，只放行 junction（`0xA0000003`）。
- 未追蹤資料夾裡只有被忽略的 junction 時，不遞迴的 libgit2 狀態會列出該資料夾，Git 不會。
- 風險：`git worktree remove`（沒有 `--force`）移除含 junction 的 worktree 時，junction 指到的資料夾內容也被刪掉。只試過一次，Host 的移除流程是否會先拆掉 junction 還沒查。

## 要做

1. 在 `rust/alera-core/src/git/` 加一個共用判斷：只有 `WT_NEW`、類型是連結、確實是 junction，而且加 `/` 後被忽略的項目才不算變更。`windows` 套件要加 `Win32_Storage_FileSystem`，並改成一律使用。
2. `bot_merge_batches.rs` 的 `clean_checkout` 改用它，拒絕時列出前幾個路徑和其餘數量。合併前另外檢查：要寫入的路徑若經過任何連結就拒絕並寫出路徑。
3. 改用同一判斷：`mobile_workspace_git_branch_remote.rs`、`_checkout.rs`、`_remote_checkout.rs`、`_integrate.rs`、`_scope_branches.rs`、`_scope_integrate.rs`、`_scope_recovery.rs`、`_scope_rewrite.rs`、`mobile_workspace_file_requests.rs` 的清單，以及 `alera-core` 的 `remote_sync.rs`、`repository_metadata.rs`、`recent_work.rs`（關閉 Agent 用）、`work_snapshot.rs`。
4. 不要改：移除 worktree 的檢查用 Git 指令，沒有誤判；`branch_operations.rs` 和 `commit_operations.rs` 的重疊檢查應該繼續擋住連結。
5. `repository_metadata.rs` 的 `is_worktree_clean` 也決定自動化能否清掉 worktree。放寬它之前，要先解決上面刪到 junction 目標的風險。
6. 測試：被忽略的 junction 可合併且目標內容不變、沒被忽略的 junction、符號連結、未追蹤檔和已改檔仍被擋、訊息列出路徑和數量、要寫進 junction 的合併被拒絕。
