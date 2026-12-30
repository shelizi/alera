# 繁體中文用詞差異

此清單由 `python tool/quality/zh_tw_wording.py --update` 產生，`--check` 會比對經典版、手機、網頁與 GPUI 的繁體中文目錄。
共用管理 UI 目錄併入各版本的字串範圍；有應用程式專屬譯文時以該譯文為準。英文字串至少出現在兩個版本且譯文不同時才列出。
掃描範圍是有明確英文來源鍵的靜態目錄；依執行值組合的動態翻譯規則不會展開。

## 已統一用詞

| 英文原文 | 統一用詞 | 適用版本 | 理由 |
| --- | --- | --- | --- |
| Close Others | 關閉其他分頁 | 經典版、手機、網頁、GPUI | 同一個工作區的分頁關閉操作，統一使用分頁。 |
| Close Tab | 關閉分頁 | 經典版、手機、網頁、GPUI | 同一個工作區分頁操作，採用經典版、網頁與 GPUI 已使用的譯法。 |
| Close Tabs to the Right | 關閉右側分頁 | 經典版、手機、網頁、GPUI | 同一個工作區的分頁關閉操作，統一使用分頁。 |
| New Tab | 新增分頁 | 經典版、手機、網頁、GPUI | 同一個工作區的分頁操作，統一使用分頁。 |
| Pin Tab | 釘選分頁 | 經典版、手機、網頁、GPUI | 同一個工作區的分頁操作，統一使用分頁。 |
| Pinned Tab | 已釘選分頁 | 手機、網頁 | 同一個工作區的分頁狀態，統一使用分頁。 |
| Tabs | 分頁 | 經典版、手機、GPUI | 此處指工作區中的 UI 分頁，不是文字縮排用的 Tab。 |
| Unpin Tab | 取消釘選分頁 | 經典版、手機、網頁、GPUI | 同一個工作區的分頁操作，統一使用分頁。 |
| Agent | Agent | 經典版、手機、網頁、GPUI | 經典版多數保留單數 Agent；一般 Alera AI 工作角色統一使用 Agent，頁面名稱與正式元件名稱另列複數例外。 |
| Branch | 分支 | 經典版、手機、網頁、GPUI | Git 分支概念在各版本統一譯為分支；格式佔位符如 {branch} 維持原樣。 |
| Checkout | 簽出 | 經典版、手機、GPUI | 經典版 Checkout 按鈕與確認視窗都使用簽出；同一操作的選單和狀態文字也統一使用簽出。 |
| Command | 指令 | 經典版、手機、網頁、GPUI | 經典版多數使用指令；一般 command 統一譯為指令。 |
| Commit | Commit | 經典版、手機、網頁、GPUI | 經典版 Git 畫面多保留 Commit；Git 操作與物件名稱統一使用 Commit，未提交狀態與完整句中的動詞另保留自然譯法。 |
| Merge | 合併 | 經典版、手機、網頁、GPUI | 經典版 Git 合併操作多使用合併；此處統一使用繁中合併。 |
| Profile | Profile | 經典版、手機、網頁、GPUI | Alera Profile 統一保留單數英文；安裝元件正式名稱與 Shell 設定檔另列語境例外。 |
| Pull | Pull | 經典版、手機、網頁、GPUI | 經典版 Git 畫面多保留 Pull；操作文字統一使用 Pull，Pull Request 專名與完整句中的動詞另列例外。 |
| Push | Push | 經典版、手機、網頁、GPUI | 經典版 Git 畫面多保留 Push；按鈕、選單與確認文字統一使用 Push，完整句中的動詞推送另列例外。 |
| Rebase | Rebase | 經典版、手機、網頁、GPUI | 經典版 Rebase 操作多保留英文；按鈕、選單和確認文字統一使用 Rebase。 |
| Remote | 遠端 | 經典版、手機、網頁、GPUI | 經典版 Git 遠端參照多譯為遠端；統一使用遠端，格式佔位符維持原樣。 |
| Stash | Stash | 經典版、手機、網頁、GPUI | 經典版 Stash 操作多保留英文；Git Stash 項目與按鈕統一使用 Stash，完整句中的動詞另列例外。 |
| Tag | Tag | 經典版、手機、網頁、GPUI | Git Tag 操作文字統一保留單數 Tag；工作區與自動化標籤另列語境例外。 |
| Worktree | Worktree | 經典版、手機、網頁、GPUI | 經典版多保留 Git Worktree 專名；Git Worktree 一律使用 Worktree，工作目錄另列語境例外。 |

## 繁中譯法不同的原文

語境例外列出保留的理由；其他項目只供檢視，本批不自動改動。`待確認` 表示目前沒有足夠把握統一，不代表已判定為不同語境。

| 英文原文 | 經典版 | 手機 | 網頁 | GPUI | 建議用詞 | 語境不同而保留 |
| --- | --- | --- | --- | --- | --- | --- |
| Abort Merge? | 要中止合併嗎？ | （未收錄） | 要中止合併嗎？ | 中止合併？ | 建議參考：要中止合併嗎？ | 待確認 |
| Aborting restores the repository to its pre-merge state. | 中止合併會將 Repository 還原至合併前的狀態。 | （未收錄） | （未收錄） | 中止後，儲存庫會回到合併前的狀態。 | 暫不統一，待人工確認 | 待確認 |
| Accept Current | 採用目前變更 | （未收錄） | （未收錄） | 接受目前版本 | 暫不統一，待人工確認 | 待確認 |
| Accept Incoming | 採用傳入變更 | （未收錄） | （未收錄） | 接受傳入版本 | 暫不統一，待人工確認 | 待確認 |
| Action | 動作 | 操作 | （未收錄） | 動作 | 建議參考：動作 | 待確認 |
| Active | （未收錄） | 作用中 | 作用中 | 啟用中 | 建議參考：作用中 | 待確認 |
| Active Quota Host | 目前配額 Host | （未收錄） | （未收錄） | 作用中的配額 Host | 暫不統一，待人工確認 | 待確認 |
| Active Workspaces Only | （未收錄） | 僅顯示作用中的工作區 | 僅顯示作用中的工作區 | 僅顯示活躍的工作區 | 建議參考：僅顯示作用中的工作區 | 待確認 |
| Add a project before configuring workspace setup. | 請先新增專案，再設定工作區。 | （未收錄） | （未收錄） | 請先新增專案，再設定工作區初始化。 | 暫不統一，待人工確認 | 待確認 |
| Add project-specific agent instructions | 新增專案專屬的 Agent 指示 | 新增專案專用的 Agent 指示 | （未收錄） | 新增專案專屬的 Agent 指示 | 建議參考：新增專案專屬的 Agent 指示 | 待確認 |
| Added | 新增時間 | 新增 | 新增時間 | 新增時間 | 建議參考：新增時間 | 待確認 |
| AI Dictation | AI 聽寫 | AI 語音輸入 | （未收錄） | AI 聽寫 | 建議參考：AI 聽寫 | 待確認 |
| Alera builds the interactive command from these agent-specific settings. | Alera 會依這些 Agent 專屬設定建立互動式指令。 | （未收錄） | （未收錄） | Alera 會依這些 Agent 專屬設定組合互動式指令。 | 暫不統一，待人工確認 | 待確認 |
| Alera CLI Skill | Alera CLI 技能 | Alera CLI Skill | （未收錄） | Alera CLI Skill | 建議參考：Alera CLI Skill | 待確認 |
| Alera Orchestration Skill | Alera 協調技能 | Alera 協調 Skill | （未收錄） | Alera Orchestration Skill | 暫不統一，待人工確認 | 待確認 |
| Alias and profile are required. | 別名與 Profile 為必填。 | 必須輸入別名及 Profile。 | （未收錄） | 別名與 Profile 為必填。 | 建議參考：別名與 Profile 為必填。 | 待確認 |
| Alias and profile must be unique. | 別名與 Profile 不可重複。 | 別名及 Profile 不可重複。 | （未收錄） | 別名與 Profile 不可重複。 | 建議參考：別名與 Profile 不可重複。 | 待確認 |
| All changed files | 所有變更檔案 | 所有變更的檔案 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| All changes | 全部 | （未收錄） | 全部變更 | 全部 | 建議參考：全部 | 待確認 |
| Allow Codex to search the web. | 允許 Codex 搜尋網頁。 | （未收錄） | （未收錄） | 允許 Codex 搜尋網路。 | 暫不統一，待人工確認 | 待確認 |
| Allow tools and paths without individual prompts. | 允許工具與路徑，不逐項提示。 | （未收錄） | （未收錄） | 允許工具與路徑，不需逐項提示。 | 暫不統一，待人工確認 | 待確認 |
| Also notify when an agent finishes. Most agents report the end of a turn, not the end of a task, so this notifies on every reply. | Agent 完成時也通知。多數 Agent 回報的是一個回合結束而非整個工作結束，因此每次回覆都會通知。 | （未收錄） | （未收錄） | Agent 完成時也發出通知。多數 Agent 回報的是一輪對話結束，而非整個工作結束，因此每次回覆都可能通知。 | 暫不統一，待人工確認 | 待確認 |
| Always required because removal closes all tabs, stops running processes, and discards unsaved changes. | 此確認一律必要，因為移除會關閉所有分頁、停止執行中的程序並捨棄未儲存變更。 | （未收錄） | （未收錄） | 移除會關閉所有分頁、停止執行中的程序並捨棄未儲存變更，因此一律需要確認。 | 暫不統一，待人工確認 | 待確認 |
| Amend | 修改 Commit | （未收錄） | （未收錄） | 修改 | 暫不統一，待人工確認 | 待確認 |
| Amend Commit | 修改 Commit | （未收錄） | （未收錄） | 修改上次 Commit | 暫不統一，待人工確認 | 待確認 |
| Amp Hooks | Amp 狀態 Hook | （未收錄） | （未收錄） | Amp Hooks | 暫不統一，待人工確認 | 待確認 |
| Antigravity Hooks | Antigravity 狀態 Hook | （未收錄） | （未收錄） | Antigravity Hooks | 暫不統一，待人工確認 | 待確認 |
| API Token | API Token | API 權杖 | （未收錄） | API Token | 建議參考：API Token | 待確認 |
| App Language | 應用程式語言 | 介面語言 | （未收錄） | 應用程式語言 | 建議參考：應用程式語言 | 待確認 |
| Applies only while Codex is in plan mode, which is entered with Shift+Tab or /plan. Codex has no way to start there. | 僅在 Codex 進入 Plan 模式時套用；可用 Shift+Tab 或 /plan 進入，Codex 無法直接以此模式啟動。 | （未收錄） | （未收錄） | 僅在 Codex 進入 Plan Mode 時套用；可透過 Shift+Tab 或 /plan 進入。Codex 無法直接以此模式啟動。 | 暫不統一，待人工確認 | 待確認 |
| Apply To Device | 套用到裝置 | 套用至裝置 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Applying... | （未收錄） | 正在套用… | （未收錄） | 正在套用... | 暫不統一，待人工確認 | 待確認 |
| Approve | 核准 | 核准 | 核准 | 批准 | 建議參考：核准 | 待確認 |
| Approve Exact Revision | 核准指定版本 | 只核准此版本 | （未收錄） | 核准指定版本 | 建議參考：核准指定版本 | 待確認 |
| Archive Workspace? | 封存工作區？ | 要封存工作區嗎？ | 封存工作區？ | （未收錄） | 建議參考：封存工作區？ | 待確認 |
| Ask Management Agent... | 詢問管理代理… | 詢問管理代理… | 詢問管理代理… | 詢問管理 Agent… | 建議參考：詢問管理代理… | 待確認 |
| Audit | 稽核 | 稽核紀錄 | （未收錄） | 稽核 | 建議參考：稽核 | 待確認 |
| Audited Draft Test | 稽核草稿測試 | 測試草稿並留下稽核紀錄 | （未收錄） | 稽核草稿測試 | 建議參考：稽核草稿測試 | 待確認 |
| Auto-detect uses public hosts. Select GitHub for GitHub Enterprise Server. | 自動偵測會使用公開 Host；GitHub Enterprise Server 請選擇 GitHub。 | （未收錄） | （未收錄） | 自動偵測只使用公開 Host。GitHub Enterprise Server 請選擇 GitHub。 | 暫不統一，待人工確認 | 待確認 |
| Automation catalog imported as drafts | 自動化 Catalog 已以草稿匯入 | 已將自動化清單匯入為草稿 | （未收錄） | 自動化 Catalog 已以草稿匯入 | 建議參考：自動化 Catalog 已以草稿匯入 | 待確認 |
| Background Opacity | 背景不透明度 | （未收錄） | （未收錄） | 背景透明度 | 暫不統一，待人工確認 | 待確認 |
| Base | 基底 (Base) | 基準 | （未收錄） | 基底 (Base) | 建議參考：基底 (Base) | 待確認 |
| Base URL | Base URL | 基礎網址 | （未收錄） | Base URL | 建議參考：Base URL | 待確認 |
| Blinking Cursor | 閃爍游標 | （未收錄） | （未收錄） | 游標閃爍 | 暫不統一，待人工確認 | 待確認 |
| Both sides changed this value. Choose what to keep. | 本機與遠端都修改了此值，請選擇要保留哪一個。 | 兩端都修改了此值，請選擇要保留的值。 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Bottom Left | 左下 | （未收錄） | （未收錄） | 左下角 | 暫不統一，待人工確認 | 待確認 |
| Bottom Right | 右下 | （未收錄） | （未收錄） | 右下角 | 暫不統一，待人工確認 | 待確認 |
| Branch "{branch}" was not fully merged. Force deletion removes the branch reference and cannot be undone. | 分支「{branch}」尚未完全合併。強制刪除會移除分支參照，且無法復原。 | （未收錄） | （未收錄） | 分支「{branch}」尚未完全合併。強制刪除會移除此分支，且無法復原。 | 暫不統一，待人工確認 | 待確認 |
| Bypass both approval prompts and sandbox isolation. | 同時略過核准提示與沙盒隔離。 | （未收錄） | （未收錄） | 同時略過核准提示與 Sandbox 隔離。 | 暫不統一，待人工確認 | 待確認 |
| Cache Savings | 快取節省 | （未收錄） | （未收錄） | 快取節省金額 | 暫不統一，待人工確認 | 待確認 |
| Cancel Active | 取消目前執行 | 取消執行中的作業 | （未收錄） | 取消目前執行 | 建議參考：取消目前執行 | 待確認 |
| Cancel review | 取消審查 | 取消檢查 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Cannot run this action from detached HEAD. | 無法在 detached HEAD 狀態執行此操作。 | （未收錄） | （未收錄） | HEAD 分離時無法執行此操作。 | 暫不統一，待人工確認 | 待確認 |
| Catalog JSON must be an object. | （未收錄） | 清單 JSON 必須是物件。 | （未收錄） | 目錄 JSON 必須是物件。 | 暫不統一，待人工確認 | 待確認 |
| Change Shortcut | 變更快速鍵 | （未收錄） | （未收錄） | 變更快捷鍵 | 暫不統一，待人工確認 | 待確認 |
| Changed files | （未收錄） | 變更的檔案 | （未收錄） | 變更檔案 | 暫不統一，待人工確認 | 待確認 |
| Changes | （未收錄） | 異動 | 異動 | 變更 | 建議參考：異動 | 待確認 |
| Check Again | 重新檢查 | 立即重新檢查 | 重新檢查 | 立即重新檢查 | 暫不統一，待人工確認 | 待確認 |
| Check Delivery | 檢查傳送狀態 | 確認是否已送達 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Check Environment | 檢查環境 | 檢查環境變數 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Check whether each configured variable exists without reading its secret value. | 檢查各已設定的環境變數是否存在，不讀取其 Secret 值。 | （未收錄） | （未收錄） | 只檢查各設定變數是否存在，不讀取其 Secret 值。 | 暫不統一，待人工確認 | 待確認 |
| Checking... | 檢查中… | 檢查中… | 檢查中… | 檢查中... | 建議參考：檢查中… | 待確認 |
| Cherry pick was aborted because of conflicts. | Cherry-pick 因衝突而中止。 | （未收錄） | （未收錄） | 因發生衝突，已中止 Cherry pick。 | 暫不統一，待人工確認 | 待確認 |
| Choose A Value | 選擇一個值 | 選擇值 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Choose what to do with active runs. | 選擇如何處理目前執行中的工作。 | 選擇如何處理執行中的作業。 | （未收錄） | 選擇如何處理目前執行中的工作。 | 建議參考：選擇如何處理目前執行中的工作。 | 待確認 |
| Choose which usage sources appear for the active workspace host. | 選擇目前工作區 Host 要顯示哪些用量來源。 | （未收錄） | （未收錄） | 選擇作用中工作區 Host 要顯示哪些用量來源。 | 暫不統一，待人工確認 | 待確認 |
| Circuit Failure Threshold | Circuit 失敗門檻 | 觸發熔斷的失敗次數 | （未收錄） | Circuit 失敗門檻 | 建議參考：Circuit 失敗門檻 | 待確認 |
| Circuit Open (Seconds) | Circuit 開啟時間（秒） | 熔斷暫停時間（秒） | （未收錄） | Circuit 開啟時間（秒） | 建議參考：Circuit 開啟時間（秒） | 待確認 |
| Claude Code Hooks | Claude Code 狀態 Hook | （未收錄） | （未收錄） | Claude Code Hooks | 暫不統一，待人工確認 | 待確認 |
| Claude Default in Usage | 在用量中顯示 Claude 預設帳號 | （未收錄） | （未收錄） | 在 Usage 顯示 Claude 預設帳號 | 暫不統一，待人工確認 | 待確認 |
| Claude Default Quotas | Claude 預設帳號配額 | Claude 預設額度 | （未收錄） | Claude 預設帳號配額 | 建議參考：Claude 預設帳號配額 | 待確認 |
| Clean Up | 整理 | 整理文字 | （未收錄） | 整理 | 建議參考：整理 | 待確認 |
| Clear Parent Workspace | 清除父工作區 | 清除上層工作區 | 清除父工作區 | 清除父工作區 | 建議參考：清除父工作區 | 待確認 |
| Clear Source Control Root | 清除原始碼控制根目錄 | （未收錄） | （未收錄） | 清除原始檔控制根目錄 | 暫不統一，待人工確認 | 待確認 |
| CLI used for AI Assist jobs. | AI Assist 工作使用的 CLI。 | （未收錄） | （未收錄） | AI Assist 工作所使用的 CLI。 | 暫不統一，待人工確認 | 待確認 |
| Clone | 建立副本 | 複製 | （未收錄） | 建立副本 | 建議參考：建立副本 | 待確認 |
| Close Unsaved Editor? | 關閉未儲存的編輯器？ | （未收錄） | （未收錄） | 要關閉未儲存的編輯器嗎？ | 暫不統一，待人工確認 | 待確認 |
| Close Unsaved Editors? | 關閉未儲存的編輯器分頁？ | （未收錄） | （未收錄） | 要關閉未儲存的編輯器嗎？ | 暫不統一，待人工確認 | 待確認 |
| Codex Hooks | Codex 狀態 Hook | （未收錄） | （未收錄） | Codex Hooks | 暫不統一，待人工確認 | 待確認 |
| Commands run from the new linked workspace. | 從新的 linked workspace 執行的指令。 | （未收錄） | （未收錄） | 在新建立的連結工作區中執行的指令。 | 暫不統一，待人工確認 | 待確認 |
| Commit Amend | 修改上一筆 Commit | （未收錄） | （未收錄） | 修改上次 Commit | 暫不統一，待人工確認 | 待確認 |
| Commit Graph | Commit 圖譜 | （未收錄） | Commit 圖譜 | Commit 圖 | 建議參考：Commit 圖譜 | 待確認 |
| Commit Hash | Commit 雜湊值 | （未收錄） | （未收錄） | Commit 雜湊 | 暫不統一，待人工確認 | 待確認 |
| Commits | （未收錄） | （未收錄） | Commits | Commit 紀錄 | 暫不統一，待人工確認 | 待確認 |
| Compact | 縮小 | 精簡 | 縮小 | 縮小 | 建議參考：縮小 | 待確認 |
| Compact review and CI status for workspaces backed by a hosted Git repository. | 為使用託管 Git Repository 的工作區顯示精簡的審查與 CI 狀態。 | （未收錄） | （未收錄） | 顯示由託管 Git Repository 支援之工作區的精簡檢閱與 CI 狀態。 | 暫不統一，待人工確認 | 待確認 |
| Compare Files with Current Branch | 與目前分支比較檔案差異 | （未收錄） | （未收錄） | 與目前分支比較檔案 | 暫不統一，待人工確認 | 待確認 |
| Compare With Branch | （未收錄） | 與分支比較 | （未收錄） | 與指定分支比較 | 暫不統一，待人工確認 | 待確認 |
| Compare With Branch... | 與分支比較… | （未收錄） | （未收錄） | 與指定分支比較… | 暫不統一，待人工確認 | 待確認 |
| Compare with Branch... | 與其他分支比較… | （未收錄） | （未收錄） | 與分支比較... | 暫不統一，待人工確認 | 待確認 |
| Completed | 完成時間 | 已完成 | 已完成 | 已完成 | 建議參考：已完成 | 待確認 |
| Configuration is stored in your Alera account and can be read by the service. Review custom commands and prompts for embedded secrets. Credentials and device permissions stay local. | 設定會儲存在你的 Alera 帳戶中，服務可讀取這些設定。請檢查自訂指令與提示詞是否包含機密資訊；憑證與裝置權限仍只保留在本機。 | 設定儲存於 Alera 帳號且服務可讀取。請檢查自訂指令與提示詞是否包含機敏資訊。憑證與裝置權限留在本機。 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Configure environment variable names for the active workspace host. | 設定目前工作區 Host 使用的環境變數名稱。 | （未收錄） | （未收錄） | 設定作用中工作區 Host 使用的環境變數名稱。 | 暫不統一，待人工確認 | 待確認 |
| Configure the agent, model, reasoning and instructions for this prompt. | 設定此 Prompt 使用的 Agent、模型、推理強度與指示。 | （未收錄） | （未收錄） | 設定此提示詞使用的 Agent、模型、推理與指示。 | 暫不統一，待人工確認 | 待確認 |
| Confirm Project Removal | 確認移除專案 | 移除專案前確認 | 確認移除專案 | 確認移除專案 | 建議參考：確認移除專案 | 待確認 |
| Confirm Workspace Removal | 確認移除工作區 | 移除工作區前確認 | 確認移除工作區 | 確認移除工作區 | 建議參考：確認移除工作區 | 待確認 |
| Confirmation prompts for destructive workspace actions. | 破壞性工作區操作的確認提示。 | （未收錄） | （未收錄） | 針對破壞性工作區操作顯示確認提示。 | 暫不統一，待人工確認 | 待確認 |
| Connected through your Alera account. Disable Remote Access to disconnect these devices. | 這些裝置透過你的 Alera 帳號連線；停用遠端存取即可中斷連線。 | （未收錄） | （未收錄） | 透過你的 Alera 帳號連線。停用「遠端存取」即可中斷這些裝置。 | 暫不統一，待人工確認 | 待確認 |
| Context | Context | 上下文 | （未收錄） | Context | 建議參考：Context | 待確認 |
| Continue Active | 繼續目前執行 | 讓執行中的作業繼續 | （未收錄） | 繼續目前執行 | 建議參考：繼續目前執行 | 待確認 |
| Copy Commit Hash | 複製 Commit Hash | （未收錄） | （未收錄） | 複製 Commit 雜湊 | 暫不統一，待人工確認 | 待確認 |
| Could not paste clipboard image. | 無法貼上剪貼簿圖片。 | （未收錄） | （未收錄） | 無法貼上剪貼簿中的圖片。 | 暫不統一，待人工確認 | 待確認 |
| Create Local Branch | 新增本機分支 | （未收錄） | 新增本機分支 | 新增分支 | 建議參考：新增本機分支 | 待確認 |
| Creates a new commit that reverts the changes in {commit} "{subject}". | 將建立新的 Commit，還原 {commit}「{subject}」造成的變更。 | （未收錄） | （未收錄） | 會建立一個新 Commit，還原 {commit}「{subject}」的變更。 | 暫不統一，待人工確認 | 待確認 |
| Creating... | （未收錄） | （未收錄） | 建立中... | 正在建立… | 暫不統一，待人工確認 | 待確認 |
| Credential Availability | 憑證可用狀態 | （未收錄） | （未收錄） | 憑證可用性 | 暫不統一，待人工確認 | 待確認 |
| Credential Environment | 憑證環境 | 憑證環境變數 | （未收錄） | 憑證環境變數 | 建議參考：憑證環境變數 | 待確認 |
| Cursor Hooks | Cursor 狀態 Hook | （未收錄） | （未收錄） | Cursor Hooks | 暫不統一，待人工確認 | 待確認 |
| Cursor Opacity | 游標不透明度 | （未收錄） | （未收錄） | 游標透明度 | 暫不統一，待人工確認 | 待確認 |
| Daily Activity | 每日活動 | （未收錄） | （未收錄） | 每日用量 | 暫不統一，待人工確認 | 待確認 |
| Days without activity before a workspace moves to the Archived section. Set to 0 to keep workspaces listed. | 工作區連續未活動達指定天數後移至「已封存」區段。設為 0 可讓工作區持續顯示。 | （未收錄） | （未收錄） | 工作區多久未活動後移至「已封存」區段。設為 0 可讓工作區持續顯示。 | 暫不統一，待人工確認 | 待確認 |
| Default terminal typography for new sessions. | 新工作階段的預設終端機字型設定。 | （未收錄） | （未收錄） | 新終端機工作階段的預設字型設定。 | 暫不統一，待人工確認 | 待確認 |
| Delete Branch? | 要刪除此分支嗎？ | （未收錄） | （未收錄） | 要刪除分支嗎？ | 暫不統一，待人工確認 | 待確認 |
| Delete {branch} on {remote}? | 要從 {remote} 刪除分支 {branch} 嗎？ | （未收錄） | （未收錄） | 要刪除 {remote} 上的 {branch} 嗎？ | 暫不統一，待人工確認 | 待確認 |
| Deleted | 已刪除 | 刪除 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Description | 說明 | 描述 | 說明 | 說明 | 建議參考：說明 | 待確認 |
| Detached HEAD | （未收錄） | 分離 HEAD | 分離 HEAD | 分離的 HEAD | 建議參考：分離 HEAD | 待確認 |
| Detaches HEAD at {commit} "{subject}". Commits made in this state do not belong to a branch. | 會在 {commit}「{subject}」進入 detached HEAD 狀態；此後的 Commit 不屬於任何分支。 | （未收錄） | （未收錄） | 會將 HEAD 分離到 {commit}「{subject}」。在此狀態下的 Commit 不屬於任何分支。 | 暫不統一，待人工確認 | 待確認 |
| Devin Hooks | Devin 狀態 Hook | （未收錄） | （未收錄） | Devin Hooks | 暫不統一，待人工確認 | 待確認 |
| Disable Grok Build web search and web fetch tools. | 停用 Grok Build 的網頁搜尋與網頁擷取工具。 | （未收錄） | （未收錄） | 停用 Grok Build 的網路搜尋與 Web Fetch 工具。 | 暫不統一，待人工確認 | 待確認 |
| Disable Shortcut | 停用快速鍵 | （未收錄） | （未收錄） | 停用快捷鍵 | 暫不統一，待人工確認 | 待確認 |
| Disable Web Search | 停用網頁搜尋 | （未收錄） | （未收錄） | 停用網路搜尋 | 暫不統一，待人工確認 | 待確認 |
| Disabled | 已停用 | 已停用 | 停用 | 已停用 | 建議參考：已停用 | 待確認 |
| Discard All Changes? | 要捨棄所有變更嗎？ | （未收錄） | （未收錄） | 捨棄所有變更？ | 暫不統一，待人工確認 | 待確認 |
| Done | 完成 | 完成 | 完成 | 已完成 | 建議參考：完成 | 待確認 |
| Draw how many agents are waiting for review onto the tray icon itself. Linux only; macOS and Windows show that count on the Dock or taskbar. | 直接在系統匣圖示上顯示等待審查的 Agent 數量。僅限 Linux；macOS 與 Windows 會在 Dock 或工作列顯示。 | （未收錄） | （未收錄） | 直接在系統匣圖示顯示等待檢閱的 Agent 數量。僅限 Linux；macOS 與 Windows 會顯示在 Dock 或工作列。 | 暫不統一，待人工確認 | 待確認 |
| Drop was aborted because of conflicts. | 移除 Commit 因衝突而中止。 | （未收錄） | （未收錄） | 因發生衝突，已中止移除提交。 | 暫不統一，待人工確認 | 待確認 |
| Duration | 時間長度 | 時長 | 時間長度 | 時間長度 | 建議參考：時間長度 | 待確認 |
| Effective Policy | 生效政策 | 生效的政策 | （未收錄） | 生效政策 | 建議參考：生效政策 | 待確認 |
| Enable AI Dictation | 啟用 AI 聽寫 | 啟用 AI 語音輸入 | （未收錄） | 啟用 AI 聽寫 | 建議參考：啟用 AI 聽寫 | 待確認 |
| Enable the Antigravity sandbox. | 啟用 Antigravity 沙盒。 | （未收錄） | （未收錄） | 啟用 Antigravity Sandbox。 | 暫不統一，待人工確認 | 待確認 |
| Endpoint | Endpoint | 端點 | （未收錄） | Endpoint | 建議參考：Endpoint | 待確認 |
| Exact Model ID | 精確模型 ID | （未收錄） | （未收錄） | 指定模型 ID | 暫不統一，待人工確認 | 待確認 |
| Exact Persona | 精確 Persona | （未收錄） | （未收錄） | 指定 Persona | 暫不統一，待人工確認 | 待確認 |
| Expand panel | 展開面板 | 放大面板 | 放大面板 | 展開面板 | 暫不統一，待人工確認 | 待確認 |
| Expires In | 有效時間 | （未收錄） | （未收錄） | 到期時間 | 暫不統一，待人工確認 | 待確認 |
| Expires in {time} | {time}後過期 | 有效時間剩餘 {time} | （未收錄） | {time} 後到期 | 暫不統一，待人工確認 | 待確認 |
| Fetch | Fetch | 擷取 | Fetch | 擷取遠端 | 建議參考：Fetch | 待確認 |
| Files copied from the main worktree. Gitignored matches from .worktreeinclude are copied too. | 從主 Worktree 複製的檔案；.worktreeinclude 中符合但被 Git 忽略的檔案也會複製。 | （未收錄） | （未收錄） | 從主要 Worktree 複製檔案；`.worktreeinclude` 中符合但被 Gitignore 的檔案也會複製。 | 暫不統一，待人工確認 | 待確認 |
| Files to exclude | 要排除的檔案 | 排除的檔案 | （未收錄） | 要排除的檔案 | 建議參考：要排除的檔案 | 待確認 |
| Files to include | 要包含的檔案 | 包含的檔案 | （未收錄） | 要包含的檔案 | 建議參考：要包含的檔案 | 待確認 |
| Filter changed files | 篩選變更檔案 | 篩選異動檔案 | 篩選變更檔案 | 篩選變更檔案 | 建議參考：篩選變更檔案 | 待確認 |
| Find | 查找 | 查找 | 查找 | 尋找 | 建議參考：查找 | 待確認 |
| Find in Files | 在檔案中尋找 | （未收錄） | 在檔案中尋找 | 在檔案中搜尋 | 建議參考：在檔案中尋找 | 待確認 |
| Find in Terminal | 在終端機中尋找 | （未收錄） | 在終端機中尋找 | 在終端機中搜尋 | 建議參考：在終端機中尋找 | 待確認 |
| Find References | 尋找引用 | （未收錄） | 尋找參照 | 尋找參照 | 建議參考：尋找參照 | 待確認 |
| Find references for the symbol at the editor cursor. | 尋找編輯器游標所在符號的引用。 | （未收錄） | （未收錄） | 尋找游標所在符號的參照。 | 暫不統一，待人工確認 | 待確認 |
| Finished | 已結束 | 已結束 | 已完成 | 已結束 | 建議參考：已結束 | 待確認 |
| Fit | （未收錄） | 適合畫面 | （未收錄） | 符合寬度 | 暫不統一，待人工確認 | 待確認 |
| Five-field Cron | 五欄 Cron | 五欄 Cron 表達式 | （未收錄） | 五欄 Cron | 建議參考：五欄 Cron | 待確認 |
| Font Family | 字型家族 | （未收錄） | （未收錄） | 字型 | 暫不統一，待人工確認 | 待確認 |
| Force Delete Branch? | 要強制刪除此分支嗎？ | （未收錄） | （未收錄） | 要強制刪除分支嗎？ | 暫不統一，待人工確認 | 待確認 |
| Force Parallel | 強制平行執行 | 強制並行 | （未收錄） | 強制平行執行 | 建議參考：強制平行執行 | 待確認 |
| From {name} | 來自 {name} | 來源：{name} | 來自 {name} | 來自 {name} | 建議參考：來自 {name} | 是：手機上傳檔案時指改名前的原檔名，群組聊天指派工來自哪台電腦；意思不同，分別譯為「來源」與「來自」。 |
| Full path to git-bash.exe used when Windows Terminal is unavailable. Leave blank to auto-detect Git for Windows. | Windows Terminal 無法使用時所用 git-bash.exe 的完整路徑。留空會自動偵測 Git for Windows。 | （未收錄） | （未收錄） | Windows Terminal 無法使用時所使用的 git-bash.exe 完整路徑。留空會自動偵測 Git for Windows。 | 暫不統一，待人工確認 | 待確認 |
| Generate text for source control, workspaces, and agent conversations. | 為原始碼控制、工作區與 Agent 對話產生文字。 | （未收錄） | （未收錄） | 為版本控制、工作區與 Agent 對話產生文字。 | 暫不統一，待人工確認 | 待確認 |
| Git History | （未收錄） | Git 歷程 | （未收錄） | Git 歷史紀錄 | 暫不統一，待人工確認 | 待確認 |
| Git hosting provider used for pull requests and checks. | Pull Request 與檢查使用的 Git 託管 Provider。 | （未收錄） | （未收錄） | Pull Request 與檢查所使用的 Git 託管 Provider。 | 暫不統一，待人工確認 | 待確認 |
| GitHub Copilot Hooks | GitHub Copilot 狀態 Hook | （未收錄） | （未收錄） | GitHub Copilot Hooks | 暫不統一，待人工確認 | 待確認 |
| Go to Definition | 跳至定義 | （未收錄） | 跳到定義 | 跳至定義 | 建議參考：跳至定義 | 待確認 |
| Go to Implementation | 跳至實作 | （未收錄） | 跳到實作 | 跳至實作 | 建議參考：跳至實作 | 待確認 |
| Go to Last Tab | 前往最後一個分頁 | （未收錄） | 前往最後一個分頁 | 切換至最後分頁 | 建議參考：前往最後一個分頁 | 待確認 |
| Go to Line | （未收錄） | （未收錄） | 前往行號 | 前往行 | 暫不統一，待人工確認 | 待確認 |
| Go to Tab 1 | 前往分頁 1 | （未收錄） | 前往分頁 1 | 切換至分頁 1 | 建議參考：前往分頁 1 | 待確認 |
| Go to Tab 2 | 前往分頁 2 | （未收錄） | 前往分頁 2 | 切換至分頁 2 | 建議參考：前往分頁 2 | 待確認 |
| Go to Tab 3 | 前往分頁 3 | （未收錄） | 前往分頁 3 | 切換至分頁 3 | 建議參考：前往分頁 3 | 待確認 |
| Go to Tab 4 | 前往分頁 4 | （未收錄） | 前往分頁 4 | 切換至分頁 4 | 建議參考：前往分頁 4 | 待確認 |
| Go to Tab 5 | 前往分頁 5 | （未收錄） | 前往分頁 5 | 切換至分頁 5 | 建議參考：前往分頁 5 | 待確認 |
| Go to Tab 6 | 前往分頁 6 | （未收錄） | 前往分頁 6 | 切換至分頁 6 | 建議參考：前往分頁 6 | 待確認 |
| Go to Tab 7 | 前往分頁 7 | （未收錄） | 前往分頁 7 | 切換至分頁 7 | 建議參考：前往分頁 7 | 待確認 |
| Go to Tab 8 | 前往分頁 8 | （未收錄） | 前往分頁 8 | 切換至分頁 8 | 建議參考：前往分頁 8 | 待確認 |
| Grok Build Hooks | Grok Build 狀態 Hook | （未收錄） | （未收錄） | Grok Build Hooks | 暫不統一，待人工確認 | 待確認 |
| Hard | Hard | （未收錄） | Hard | Hard（捨棄變更） | 建議參考：Hard | 待確認 |
| Heartbeat Interval (Seconds) | Heartbeat 間隔（秒） | 心跳間隔（秒） | （未收錄） | Heartbeat 間隔（秒） | 建議參考：Heartbeat 間隔（秒） | 待確認 |
| Hide hidden items | 不顯示隱藏項目 | （未收錄） | （未收錄） | 隱藏隱藏項目 | 暫不統一，待人工確認 | 待確認 |
| Hide Merged Graph | 隱藏已合併 Branch 圖形 | （未收錄） | 隱藏已合併分支圖形 | 隱藏已合併的圖形 | 暫不統一，待人工確認 | 待確認 |
| Hide Merged Names | 隱藏已合併 Branch 名稱 | （未收錄） | 隱藏已合併分支名稱 | 隱藏已合併的名稱 | 暫不統一，待人工確認 | 待確認 |
| History | 歷史記錄 | 歷程 | （未收錄） | 歷史記錄 | 建議參考：歷史記錄 | 待確認 |
| History, shell startup and double-click selection behavior. | 歷史紀錄、Shell 啟動與雙擊選取行為。 | （未收錄） | （未收錄） | 歷程、Shell 啟動與雙擊選取行為。 | 暫不統一，待人工確認 | 待確認 |
| History: {file} | （未收錄） | 歷史：{file} | 歷程：{file} | 歷史：{file} | 建議參考：歷史：{file} | 待確認 |
| Hold the handle for 0.5s to reorder | 長按把手 0.5 秒，再拖曳排序 | （未收錄） | 按住把手 0.5 秒即可重新排序 | 長按把手 0.5 秒，再拖曳排序 | 建議參考：長按把手 0.5 秒，再拖曳排序 | 待確認 |
| Host Scrollback Size | Host 回捲大小 | （未收錄） | （未收錄） | Host Scrollback 大小 | 暫不統一，待人工確認 | 待確認 |
| How Alera reacts while agents are running. | 設定 Agent 執行期間 Alera 的行為。 | （未收錄） | （未收錄） | 設定 Agent 執行時 Alera 的行為。 | 暫不統一，待人工確認 | 待確認 |
| How much detail is written to the log files. | 設定寫入 Log 檔案的詳細程度。 | （未收錄） | （未收錄） | 設定寫入 Log 的詳細程度。 | 暫不統一，待人工確認 | 待確認 |
| How this agent is launched for a dispatched task. | 設定此 Agent 接收派送工作時的啟動方式。 | （未收錄） | （未收錄） | 設定此 Agent 接收到派送工作時的啟動方式。 | 暫不統一，待人工確認 | 待確認 |
| Improving Transcript | 正在改善轉錄內容 | 改善逐字稿中 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Include the default Claude account in Usage independently of quota polling. | 不受配額輪詢影響，獨立決定是否在「用量」中包含預設 Claude 帳號。 | （未收錄） | （未收錄） | 不受配額輪詢設定影響，獨立決定是否在 Usage 顯示預設 Claude 帳號。 | 暫不統一，待人工確認 | 待確認 |
| Install or update CLI and orchestration skills. Reapplies selected status hooks. | 安裝或更新 CLI 與協調 Skills，並重新套用已選取的狀態 Hook。 | （未收錄） | （未收錄） | 安裝或更新 CLI 與 Orchestration Skills，並重新套用已選擇的狀態 Hooks。 | 暫不統一，待人工確認 | 待確認 |
| Install or update orchestration and reapply selected status hooks. | 安裝或更新協調功能，並重新套用已選取的狀態 Hook。 | （未收錄） | （未收錄） | 安裝或更新 Orchestration，並重新套用已選擇的狀態 Hooks。 | 暫不統一，待人工確認 | 待確認 |
| Installed on this device. | 已安裝在此裝置。 | 已安裝於此裝置。 | （未收錄） | 已安裝在此裝置。 | 建議參考：已安裝在此裝置。 | 待確認 |
| Instructions | 指示 | 預設指令 | 預設指令 | 指示 | 暫不統一，待人工確認 | 待確認 |
| Keep Alera in the menu extra (macOS), notification area (Windows), or status bar (Ubuntu). Closing the window hides it; Quit from the tray or the app menu exits. | 讓 Alera 保留在 menu extra（macOS）、通知區域（Windows）或狀態列（Ubuntu）。關閉視窗只會隱藏程式；從系統匣或應用程式選單選擇結束才會退出。 | （未收錄） | （未收錄） | 讓 Alera 保留在 macOS 選單列、Windows 通知區或 Ubuntu 狀態列。關閉視窗只會隱藏；從系統匣或應用程式選單選擇結束才會退出。 | 暫不統一，待人工確認 | 待確認 |
| Keep All Local | 全部保留本機版本 | 全部保留本機 | （未收錄） | 全部保留本機版本 | 建議參考：全部保留本機版本 | 待確認 |
| Keep All Remote | 全部保留遠端版本 | 全部保留遠端 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Keep Computer Awake | 防止電腦休眠 | （未收錄） | （未收錄） | 保持電腦喚醒 | 暫不統一，待人工確認 | 待確認 |
| Keep Computer Awake While Agents Are Working | Agent 工作時防止電腦休眠 | （未收錄） | （未收錄） | Agent 工作時保持電腦喚醒 | 暫不統一，待人工確認 | 待確認 |
| Keep Local | 保留本機版本 | 保留本機 | （未收錄） | 保留本機版本 | 建議參考：保留本機版本 | 待確認 |
| Keep Remote | 保留遠端版本 | 保留遠端 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Kimi API Key Variable | Kimi API Key 環境變數 | Kimi API 金鑰變數 | （未收錄） | Kimi API Key 變數 | 暫不統一，待人工確認 | 待確認 |
| Language Intelligence | 語言智慧 | （未收錄） | （未收錄） | 語言智慧功能 | 暫不統一，待人工確認 | 待確認 |
| Leave the app-launched sidecar running after a clean quit. Persistent CLI runtimes are never stopped by quitting, and unexpected exits always leave the host up. | 應用程式正常結束後仍讓其啟動的 sidecar 保持執行。持久化 CLI Runtime 不會因結束應用程式而停止，非預期退出也會保留 Host。 | （未收錄） | （未收錄） | 正常結束應用程式後，保留由應用程式啟動的 Sidecar。持久型 CLI Runtime 不會因退出而停止，非預期退出也會保留 Host。 | 暫不統一，待人工確認 | 待確認 |
| Leaving this screen without applying keeps your configuration unchanged. If upload fails after applying, local changes remain pending. | 離開此畫面而不套用時，設定會保持不變。若套用後上傳失敗，本機變更會保留為待上傳狀態。 | 未套用即離開此畫面，設定保持不變。若套用後上傳失敗，本機異動將保留為待處理。 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Let terminal applications replace the system clipboard. | 允許終端機應用程式取代系統剪貼簿內容。 | （未收錄） | （未收錄） | 允許終端機應用程式覆寫系統剪貼簿。 | 暫不統一，待人工確認 | 待確認 |
| Lifecycle of the local runtime host that owns terminal sessions. | 管理終端機工作階段的本機 Runtime Host 生命週期。 | （未收錄） | （未收錄） | 管理終端機工作階段之本機 Runtime Host 的生命週期。 | 暫不統一，待人工確認 | 待確認 |
| Link | 連結 | 綁定 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Link Existing Pull Request | 連結現有 Pull Request | 綁定既有 PR | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Local agent CLIs run short background jobs from source control and workspace context. | 本機 Agent CLI 會依原始碼控制與工作區 Context 執行短時間背景工作。 | （未收錄） | （未收錄） | 本機 Agent CLI 會利用版本控制與工作區 Context 執行短時間背景工作。 | 暫不統一，待人工確認 | 待確認 |
| Managed hooks let terminal tabs show agent state. | 受管理的 Hook 可讓終端機分頁顯示 Agent 狀態。 | （未收錄） | （未收錄） | 受管理的 Hooks 可讓終端機分頁顯示 Agent 狀態。 | 暫不統一，待人工確認 | 待確認 |
| Managed Workspace | 受管理工作區 | 受管理的工作區 | （未收錄） | 受管理工作區 | 建議參考：受管理工作區 | 待確認 |
| Map Imported Targets | 對應匯入目標 | 對應匯入的目標 | （未收錄） | 對應匯入目標 | 建議參考：對應匯入目標 | 待確認 |
| Mark All as Read | 全部標為已讀 | 全部標示為已讀 | 全部標為已讀 | 全部標為已讀 | 建議參考：全部標為已讀 | 待確認 |
| Mark as read | （未收錄） | 標示為已讀 | （未收錄） | 標為已讀 | 暫不統一，待人工確認 | 待確認 |
| Mark as unread | （未收錄） | 標示為未讀 | （未收錄） | 標為未讀 | 暫不統一，待人工確認 | 待確認 |
| Match whole word | 全字符合 | （未收錄） | （未收錄） | 全字拼寫須相符 | 暫不統一，待人工確認 | 待確認 |
| Maximum Autopilot Continues | Autopilot 繼續次數上限 | （未收錄） | （未收錄） | Autopilot 自動繼續上限 | 暫不統一，待人工確認 | 待確認 |
| Maximum Scheduled Runs (Optional) | 最大排程執行次數（選填） | 最多排程執行次數（選填） | （未收錄） | 最大排程執行次數（選填） | 建議參考：最大排程執行次數（選填） | 待確認 |
| Merge {branch} into {current}? | 要將 {branch} 合併至 {current} 嗎？ | （未收錄） | （未收錄） | 要將 {branch} 合併到 {current} 嗎？ | 暫不統一，待人工確認 | 待確認 |
| Merge {commit} into {branch}? | 要將 {commit} 合併至 {branch} 嗎？ | （未收錄） | （未收錄） | 要將 {commit} 合併到 {branch} 嗎？ | 暫不統一，待人工確認 | 待確認 |
| Merged Branch Visibility | 已合併分支顯示 | （未收錄） | 已合併分支的顯示方式 | 已合併分支顯示 | 建議參考：已合併分支顯示 | 待確認 |
| MiniMax API Host Variable | MiniMax API Host 環境變數 | MiniMax API 主機變數 | （未收錄） | MiniMax API Host 變數 | 暫不統一，待人工確認 | 待確認 |
| MiniMax API Key Variable | MiniMax API Key 環境變數 | MiniMax API 金鑰變數 | （未收錄） | MiniMax API Key 變數 | 暫不統一，待人工確認 | 待確認 |
| Misfire | 錯過排程 | 錯過排程時 | （未收錄） | 錯過排程 | 建議參考：錯過排程 | 待確認 |
| Mixed | Mixed | （未收錄） | Mixed | Mixed（取消暫存） | 建議參考：Mixed | 待確認 |
| Mobile access unavailable | 無法使用行動裝置存取 | （未收錄） | （未收錄） | 行動裝置存取無法使用 | 暫不統一，待人工確認 | 待確認 |
| Modified | 修改後 | 修改 | （未收錄） | 已修改 | 暫不統一，待人工確認 | 待確認 |
| Mouse reports sent per wheel step while a TUI owns scrolling. | TUI 接管捲動時，每格滑鼠滾輪要送出的滑鼠事件數。 | （未收錄） | （未收錄） | TUI 接管捲動時，每個滾輪步進傳送的滑鼠事件數。 | 暫不統一，待人工確認 | 待確認 |
| Moves the current branch to {commit} "{subject}" and discards all working tree changes. This cannot be undone. | 將目前分支移至 {commit}「{subject}」，並捨棄工作目錄的所有變更。此操作無法復原。 | （未收錄） | （未收錄） | 會將目前分支移到 {commit}「{subject}」，並捨棄工作區的所有變更。此操作無法復原。 | 暫不統一，待人工確認 | 待確認 |
| Moves the current branch to {commit} "{subject}". Staged and working tree changes are kept. | 將目前分支移至 {commit}「{subject}」，保留已暫存及工作目錄變更。 | （未收錄） | （未收錄） | 會將目前分支移到 {commit}「{subject}」。保留已暫存與工作區的變更。 | 暫不統一，待人工確認 | 待確認 |
| Moves the current branch to {commit} "{subject}". Working tree changes are kept but become unstaged. | 將目前分支移至 {commit}「{subject}」，工作目錄變更保留但會取消暫存。 | （未收錄） | （未收錄） | 會將目前分支移到 {commit}「{subject}」。工作區變更會保留，但會取消暫存。 | 暫不統一，待人工確認 | 待確認 |
| Name new agent conversations from their first prompt or recent context. | 依第一個 Prompt 或最近 Context 為新的 Agent 對話命名。 | （未收錄） | （未收錄） | 依第一個提示詞或近期 Context 為新的 Agent 對話命名。 | 暫不統一，待人工確認 | 待確認 |
| Needs You | 需要你處理 | 需要您處理 | 需要你處理 | 需要你處理 | 建議參考：需要你處理 | 待確認 |
| Neutral | （未收錄） | 中立 | （未收錄） | 中性 | 暫不統一，待人工確認 | 待確認 |
| Never | 從未 | （未收錄） | 永不 | 從未 | 建議參考：從未 | 待確認 |
| New: {name} | 新啟動：{name} | 新名稱：{name} | 新啟動：{name} | 新啟動：{name} | 建議參考：新啟動：{name} | 待確認 |
| Next | 下一步 | 下一題 | 下一題 | 下一步 | 暫不統一，待人工確認 | 待確認 |
| Next Difference | 下一個差異 | （未收錄） | 下一處差異 | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Next Match | 下一個符合項目 | 下一個結果 | 下一個結果 | 下一個符合項目 | 暫不統一，待人工確認 | 待確認 |
| Next match | 下一個符合項目 | 下一個符合項目 | （未收錄） | 下一個結果 | 建議參考：下一個符合項目 | 待確認 |
| No active offers | 目前沒有有效邀請 | （未收錄） | （未收錄） | 沒有作用中的配對邀請 | 暫不統一，待人工確認 | 待確認 |
| No changes | （未收錄） | 沒有異動 | （未收錄） | 沒有變更 | 暫不統一，待人工確認 | 待確認 |
| No commands match | 沒有符合的指令： | （未收錄） | （未收錄） | 沒有符合的指令 | 暫不統一，待人工確認 | 待確認 |
| No copy rules | 尚無複製規則 | 沒有複製規則 | （未收錄） | 尚無複製規則 | 建議參考：尚無複製規則 | 待確認 |
| No favorite branch commits | 沒有我的最愛分支 Commit | （未收錄） | 我的最愛分支沒有 Commit | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| No matches | 沒有符合的結果 | 沒有符合項目 | 沒有符合的結果 | 沒有相符項目 | 建議參考：沒有符合的結果 | 待確認 |
| No matching sessions | 沒有符合的對話 | 沒有符合的 Session | 沒有符合的對話 | 沒有符合的對話 | 建議參考：沒有符合的對話 | 待確認 |
| No paired devices | 尚無已配對裝置 | （未收錄） | （未收錄） | 沒有已配對裝置 | 暫不統一，待人工確認 | 待確認 |
| No Parent | 無父工作區 | 沒有上層工作區 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| No projects | 尚無專案 | 沒有專案 | （未收錄） | 沒有專案 | 建議參考：沒有專案 | 待確認 |
| No quota data | （未收錄） | （未收錄） | 沒有額度資料 | 沒有配額資料 | 暫不統一，待人工確認 | 待確認 |
| Not shown in Usage | 不顯示於用量 | （未收錄） | （未收錄） | 不顯示於 Usage | 暫不統一，待人工確認 | 待確認 |
| Only the first changed files are shown. | 只顯示前面一部分變更的檔案。 | 只顯示前面一部分變更的檔案。 | 只顯示前面的變更檔案。 | 只顯示前面一部分變更的檔案。 | 建議參考：只顯示前面一部分變更的檔案。 | 待確認 |
| Open | 開啟 | 開啟中 | 開啟 | 開啟 | 建議參考：開啟 | 待確認 |
| Open Comment Location | 開啟留言位置 | 開啟留言對應位置 | （未收錄） | 開啟留言位置 | 建議參考：開啟留言位置 | 待確認 |
| Open Commit Graph | 開啟 Commit 圖譜 | （未收錄） | 開啟 Commit 圖譜 | 開啟 Commit 圖 | 建議參考：開啟 Commit 圖譜 | 待確認 |
| Open in Browser | 在瀏覽器中開啟 | 在瀏覽器開啟 | 在瀏覽器中開啟 | 在瀏覽器中開啟 | 建議參考：在瀏覽器中開啟 | 待確認 |
| Open source file | 開啟來源檔 | （未收錄） | （未收錄） | 開啟原始檔案 | 暫不統一，待人工確認 | 待確認 |
| Open Usage | 開啟用量 | （未收錄） | （未收錄） | 查看用量 | 暫不統一，待人工確認 | 待確認 |
| Open with Default Application | 使用預設應用程式開啟 | （未收錄） | （未收錄） | 使用系統預設程式開啟 | 暫不統一，待人工確認 | 待確認 |
| Open Workspace in External Editor | 在外部編輯器中開啟工作區 | （未收錄） | （未收錄） | 使用外部編輯器開啟工作區 | 暫不統一，待人工確認 | 待確認 |
| OpenCode 2 Hooks | OpenCode 2 狀態 Hook | （未收錄） | （未收錄） | OpenCode 2 Hooks | 暫不統一，待人工確認 | 待確認 |
| OpenCode Hooks | OpenCode 狀態 Hook | （未收錄） | （未收錄） | OpenCode Hooks | 暫不統一，待人工確認 | 待確認 |
| Optional expected name for the new device. | 新裝置的選用預期名稱。 | （未收錄） | （未收錄） | 新裝置的預期名稱（選填）。 | 暫不統一，待人工確認 | 待確認 |
| Optional prompt guidance. | 選用的 Prompt 指引。 | （未收錄） | （未收錄） | 選用的提示詞指引。 | 暫不統一，待人工確認 | 待確認 |
| Overlap | 重疊處理 | 執行重疊時 | （未收錄） | 重疊處理 | 建議參考：重疊處理 | 待確認 |
| Override a supported agent CLI executable on this device. Leave a path blank to use the default command from PATH. | 覆寫此裝置上支援的 Agent CLI 執行檔。路徑留空會使用 PATH 中的預設指令。 | （未收錄） | （未收錄） | 覆寫此裝置上支援的 Agent CLI 執行檔。路徑留空則使用 PATH 中的預設指令。 | 暫不統一，待人工確認 | 待確認 |
| Override the global agent for this prompt. | 為此 Prompt 覆寫全域 Agent。 | （未收錄） | （未收錄） | 針對此提示詞覆寫全域 Agent。 | 暫不統一，待人工確認 | 待確認 |
| Parallel | （未收錄） | 並行 | （未收錄） | 平行 | 暫不統一，待人工確認 | 待確認 |
| Parent Workspace | 父工作區 | 上層工作區 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Paste into this folder | （未收錄） | 貼上至此資料夾 | （未收錄） | 貼到此資料夾 | 暫不統一，待人工確認 | 待確認 |
| pending | 待處理 | 待處理 | 等待中 | 待處理 | 建議參考：待處理 | 待確認 |
| Pi Hooks | Pi 狀態 Hook | （未收錄） | （未收錄） | Pi Hooks | 暫不統一，待人工確認 | 待確認 |
| Picture | 圖示 | 圖示 | 圖示 | 頭像 | 建議參考：圖示 | 待確認 |
| Pin Workspace Tree | 釘選工作區樹 | 釘選工作區樹狀結構 | 釘選工作區樹 | 釘選工作區樹 | 建議參考：釘選工作區樹 | 待確認 |
| Pinned | 釘選 | 已釘選 | 已釘選 | 釘選 | 暫不統一，待人工確認 | 待確認 |
| Plan Mode Reasoning Effort | Plan 模式推理強度 | （未收錄） | （未收錄） | Plan Mode 推理強度 | 暫不統一，待人工確認 | 待確認 |
| Pop | （未收錄） | Pop（套用並移除） | （未收錄） | 取出 | 暫不統一，待人工確認 | 待確認 |
| Precheck Command (Optional) | 前置檢查指令（選填） | 預檢指令（選填） | （未收錄） | 前置檢查指令（選填） | 建議參考：前置檢查指令（選填） | 待確認 |
| Precheck Timeout (Seconds) | 前置檢查逾時（秒） | 預檢逾時（秒） | （未收錄） | 前置檢查逾時（秒） | 建議參考：前置檢查逾時（秒） | 待確認 |
| Prevents idle sleep and display sleep while Alera is running. Closing the lid still follows this device's power settings. | Alera 執行期間防止閒置休眠與顯示器休眠；闔上上蓋仍依此裝置的電源設定運作。 | （未收錄） | （未收錄） | Alera 執行時防止閒置睡眠與螢幕休眠。闔上螢幕仍依裝置電源設定處理。 | 暫不統一，待人工確認 | 待確認 |
| Previous Difference | 上一個差異 | （未收錄） | 上一處差異 | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Previous Match | 上一個符合項目 | 上一個結果 | 上一個結果 | 上一個符合項目 | 暫不統一，待人工確認 | 待確認 |
| Previous match | 上一個符合項目 | 上一個符合項目 | （未收錄） | 上一個結果 | 建議參考：上一個符合項目 | 待確認 |
| Project instructions appended to prompts that start an agent. | 附加到啟動 Agent Prompt 的專案指示。 | （未收錄） | （未收錄） | 附加到啟動 Agent 提示詞後方的專案指示。 | 暫不統一，待人工確認 | 待確認 |
| Project workspaces slept | 專案工作區已休眠 | （未收錄） | （未收錄） | 專案的工作區已休眠 | 暫不統一，待人工確認 | 待確認 |
| Prompt template contains an unmatched closing delimiter. | 提示詞範本包含未配對的結束分隔符。 | 提示詞範本有未配對的結束符號。 | （未收錄） | 提示範本包含未配對的結尾分隔符。 | 暫不統一，待人工確認 | 待確認 |
| Prompt template contains an unterminated variable. | 提示詞範本包含未結束的變數。 | 提示詞範本中的變數未閉合。 | （未收錄） | 提示範本包含未結束的變數。 | 暫不統一，待人工確認 | 待確認 |
| Publish Branch | 發佈分支 | （未收錄） | 發佈分支 | 發布分支 | 建議參考：發佈分支 | 待確認 |
| Pull Branch | Pull 此分支 | （未收錄） | Pull 分支 | Pull 此分支 | 建議參考：Pull 此分支 | 待確認 |
| Pull into Current Branch | Pull 到目前分支 | Pull 至目前分支 | （未收錄） | Pull 到目前分支 | 建議參考：Pull 到目前分支 | 待確認 |
| Pull Requests | Pull Requests | Pull Request | Pull Requests | Pull Requests | 建議參考：Pull Requests | 待確認 |
| Pull stopped with merge conflicts. Resolve them to finish the merge. | Pull 發生合併衝突，請解決衝突以完成合併。 | （未收錄） | （未收錄） | Pull 時發生合併衝突。請解決衝突以完成合併。 | 暫不統一，待人工確認 | 待確認 |
| Push Branch | Push 此分支 | （未收錄） | Push 分支 | Push 此分支 | 建議參考：Push 此分支 | 待確認 |
| Queue | 排入佇列 | 加入佇列 | （未收錄） | 排入佇列 | 建議參考：排入佇列 | 待確認 |
| Queue Cap (Maximum 10) | 佇列上限（最多 10） | 佇列容量（最多 10） | （未收錄） | 佇列上限（最多 10） | 建議參考：佇列上限（最多 10） | 待確認 |
| Queued | 已排入佇列 | 已排入佇列 | 排隊中 | 排隊中 | 暫不統一，待人工確認 | 待確認 |
| Quota refresh failed | （未收錄） | （未收錄） | 額度重新整理失敗 | 重新整理配額失敗 | 暫不統一，待人工確認 | 待確認 |
| Quotas | 配額 | 額度 | （未收錄） | 配額 | 建議參考：配額 | 待確認 |
| Re-read the login shell PATH so tools installed since the runtime started resolve in new terminals. | 重新讀取 Login Shell 的 PATH，讓 Runtime 啟動後新安裝的工具可在新終端機中解析。 | （未收錄） | （未收錄） | 重新讀取 Login Shell 的 PATH，讓 Runtime 啟動後新安裝的工具可在新終端機中找到。 | 暫不統一，待人工確認 | 待確認 |
| Realtime Model | Realtime 模型 | 即時模型 | （未收錄） | Realtime 模型 | 建議參考：Realtime 模型 | 待確認 |
| Rebase was aborted because of conflicts. | Rebase 因衝突而中止。 | （未收錄） | （未收錄） | 因發生衝突，已中止 Rebase。 | 暫不統一，待人工確認 | 待確認 |
| Rebase {branch} onto {commit} "{subject}". This rewrites the current branch history. | 要將 {branch} Rebase 到 {commit}「{subject}」。這會重寫目前分支的歷史紀錄。 | （未收錄） | （未收錄） | 會將 {branch} Rebase 到 {commit}「{subject}」。這會改寫目前分支的歷史。 | 暫不統一，待人工確認 | 待確認 |
| Recent | （未收錄） | 最近使用 | 最近使用 | 最近活動 | 建議參考：最近使用 | 待確認 |
| Refresh Commits | 重新整理 Commits | （未收錄） | 重新整理 Commits | 重新整理 Commit | 建議參考：重新整理 Commits | 待確認 |
| Refreshing quotas | （未收錄） | （未收錄） | 正在重新整理額度 | 正在重新整理配額 | 暫不統一，待人工確認 | 待確認 |
| Register the CLI command and install agent instructions. | 註冊 CLI 指令並安裝 Agent 指示。 | （未收錄） | （未收錄） | 註冊 CLI 指令並安裝 Agent 操作指引。 | 暫不統一，待人工確認 | 待確認 |
| Remove Queued Message | 移除佇列訊息 | 移除排隊訊息 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Remove Token | 移除 Token | 移除權杖 | （未收錄） | 移除 Token | 建議參考：移除 Token | 待確認 |
| Removes {commit} "{subject}" from the current branch. This cannot be undone. | 這會從目前分支移除 {commit}「{subject}」，且無法復原。 | （未收錄） | （未收錄） | 會從目前分支移除 {commit}「{subject}」。此操作無法復原。 | 暫不統一，待人工確認 | 待確認 |
| Replace in file | 在檔案中取代 | （未收錄） | （未收錄） | 取代檔案內全部符合項目 | 暫不統一，待人工確認 | 待確認 |
| Replace match | 取代符合項目 | （未收錄） | （未收錄） | 取代此項目 | 暫不統一，待人工確認 | 待確認 |
| Replace saved token | 替換已儲存的 Token | 取代已儲存的權杖 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Replace Token | 替換 Token | 取代權杖 | （未收錄） | 替換 Token | 建議參考：替換 Token | 待確認 |
| Research models and design, manage, and validate quota-aware Agent Profiles. | 研究模型，並設計、管理及驗證具配額感知能力的 Agent Profile。 | （未收錄） | （未收錄） | 研究模型，並設計、管理與驗證具配額感知能力的 Agent Profile。 | 暫不統一，待人工確認 | 待確認 |
| Reset to Default | 重設為預設值 | （未收錄） | （未收錄） | 還原預設 | 暫不統一，待人工確認 | 待確認 |
| Restore Defaults | 還原預設值 | （未收錄） | （未收錄） | 恢復預設值 | 暫不統一，待人工確認 | 待確認 |
| Resume | 繼續執行 | 繼續 | 繼續 | 繼續執行 | 暫不統一，待人工確認 | 待確認 |
| Resume Latest Session | 繼續最近的工作階段 | （未收錄） | （未收錄） | 繼續最近工作階段 | 暫不統一，待人工確認 | 待確認 |
| Resume Queue | 繼續佇列 | 恢復佇列 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Retry Backoff (Seconds) | 重試退避（秒） | 重試等待時間（秒） | （未收錄） | 重試退避（秒） | 建議參考：重試退避（秒） | 待確認 |
| Retry Pending Upload | 重試待上傳項目 | 重試待處理上傳 | （未收錄） | 重試待上傳項目 | 建議參考：重試待上傳項目 | 待確認 |
| Revert | 還原 | 反轉提交 | （未收錄） | 還原 | 建議參考：還原 | 待確認 |
| Revert Commit | Revert 此 Commit | （未收錄） | Revert 此 Commit | 還原此 Commit | 建議參考：Revert 此 Commit | 待確認 |
| Review | 檢視 | 確認 | 確認 | 檢視 | 暫不統一，待人工確認 | 是：此原文跨越檢視頁面、變更審查和確認操作；不同畫面的動作不完全相同，先保留現有譯法，待各處能用更具體的英文原文區分後再統一。 |
| Review Changes | 檢視變更 | 檢視異動 | （未收錄） | 檢視變更 | 建議參考：檢視變更 | 待確認 |
| Review Mode | 審查模式 | （未收錄） | （未收錄） | 檢閱模式 | 暫不統一，待人工確認 | 待確認 |
| Run Latest Once | 執行最新版本一次 | 只執行最新的一次 | （未收錄） | 執行最新版本一次 | 建議參考：執行最新版本一次 | 待確認 |
| Run Precheck | 執行前置檢查 | 先執行預檢 | （未收錄） | 執行前置檢查 | 建議參考：執行前置檢查 | 待確認 |
| Run quota commands locally or through the installed Alera runtime for this workspace. | 在本機或透過此工作區已安裝的 Alera 執行環境執行配額指令。 | （未收錄） | （未收錄） | 在本機或透過此工作區已安裝的 Alera Runtime 執行配額指令。 | 暫不統一，待人工確認 | 待確認 |
| Runtime | 執行環境 | Runtime | （未收錄） | 執行環境 | 建議參考：執行環境 | 待確認 |
| Sandbox | 沙盒 | （未收錄） | （未收錄） | Sandbox | 暫不統一，待人工確認 | 待確認 |
| Sandbox Devin exec-tool processes where supported. | 在支援的平台上，將 Devin exec-tool 程序置於沙盒中執行。 | （未收錄） | （未收錄） | 在支援的平台上將 Devin exec-tool 程序置於 Sandbox。 | 暫不統一，待人工確認 | 待確認 |
| Save Token | 儲存 Token | 儲存權杖 | （未收錄） | 儲存 Token | 建議參考：儲存 Token | 待確認 |
| Save unsaved editor buffers before changing Git | 變更 Git 前請先儲存未儲存的編輯器內容 | （未收錄） | （未收錄） | 變更 Git 前請先儲存未儲存的編輯內容 | 暫不統一，待人工確認 | 待確認 |
| Saving stops the active turn and replaces this message and all later responses. Files and actions already performed are not undone. Queued messages remain paused. | 儲存會停止目前的回合，並取代此訊息及之後的所有回覆。已執行的檔案變更與操作不會復原，佇列中的訊息會維持暫停。 | 儲存後會停止目前回合，並以此訊息取代它及後續所有回覆。已執行的檔案操作與動作不會復原。排隊中的訊息會繼續暫停。 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Saving... | （未收錄） | 儲存中… | （未收錄） | 正在儲存... | 暫不統一，待人工確認 | 待確認 |
| Scrollback Lines | 回捲行數 | （未收錄） | （未收錄） | Scrollback 行數 | 暫不統一，待人工確認 | 待確認 |
| Search changed files | （未收錄） | 搜尋變更的檔案 | （未收錄） | 搜尋變更檔案 | 暫不統一，待人工確認 | 待確認 |
| Search the active terminal scrollback. | 搜尋目前終端機的捲動緩衝內容。 | （未收錄） | （未收錄） | 搜尋目前終端機的歷史內容。 | 暫不統一，待人工確認 | 待確認 |
| Seconds to keep detached running sessions alive after the app closes. | 應用程式關閉後，分離且仍執行中的工作階段保持存活的秒數。 | （未收錄） | （未收錄） | 應用程式關閉後，分離且仍在執行的工作階段繼續存活的秒數。 | 暫不統一，待人工確認 | 待確認 |
| Seconds to keep the host alive after the app closes with no running sessions. | 應用程式關閉且沒有執行中工作階段後，Host 保持存活的秒數。 | （未收錄） | （未收錄） | 應用程式關閉且沒有執行中工作階段時，Host 繼續存活的秒數。 | 暫不統一，待人工確認 | 待確認 |
| Select | 選擇 | 選取 | （未收錄） | 請選擇 | 暫不統一，待人工確認 | 待確認 |
| Select a known agent persona or enter an exact name. | 選擇已知的 Agent Persona，或輸入精確名稱。 | （未收錄） | （未收錄） | 選擇已知的 Agent Persona，或輸入確切名稱。 | 暫不統一，待人工確認 | 待確認 |
| Select the eighth tab in the active pane. | 選取目前窗格中的第八個分頁。 | （未收錄） | （未收錄） | 選取目前窗格中的第 8 個分頁。 | 暫不統一，待人工確認 | 待確認 |
| Select the fifth tab in the active pane. | 選取目前窗格中的第五個分頁。 | （未收錄） | （未收錄） | 選取目前窗格中的第 5 個分頁。 | 暫不統一，待人工確認 | 待確認 |
| Select the first tab in the active pane. | 選取目前窗格中的第一個分頁。 | （未收錄） | （未收錄） | 選取目前窗格中的第 1 個分頁。 | 暫不統一，待人工確認 | 待確認 |
| Select the fourth tab in the active pane. | 選取目前窗格中的第四個分頁。 | （未收錄） | （未收錄） | 選取目前窗格中的第 4 個分頁。 | 暫不統一，待人工確認 | 待確認 |
| Select the second tab in the active pane. | 選取目前窗格中的第二個分頁。 | （未收錄） | （未收錄） | 選取目前窗格中的第 2 個分頁。 | 暫不統一，待人工確認 | 待確認 |
| Select the seventh tab in the active pane. | 選取目前窗格中的第七個分頁。 | （未收錄） | （未收錄） | 選取目前窗格中的第 7 個分頁。 | 暫不統一，待人工確認 | 待確認 |
| Select the sixth tab in the active pane. | 選取目前窗格中的第六個分頁。 | （未收錄） | （未收錄） | 選取目前窗格中的第 6 個分頁。 | 暫不統一，待人工確認 | 待確認 |
| Select the third tab in the active pane. | 選取目前窗格中的第三個分頁。 | （未收錄） | （未收錄） | 選取目前窗格中的第 3 個分頁。 | 暫不統一，待人工確認 | 待確認 |
| Selection Color | 選取顏色 | （未收錄） | （未收錄） | 選取範圍顏色 | 暫不統一，待人工確認 | 待確認 |
| Send | 送出 | 傳送 | 送出 | 傳送 | 暫不統一，待人工確認 | 待確認 |
| Sessions | 工作階段 | 對話 | 對話 | 工作階段 | 暫不統一，待人工確認 | 待確認 |
| Set Parent Workspace | 設定父工作區 | 設定上層工作區 | 設定父工作區 | 設定父工作區 | 建議參考：設定父工作區 | 待確認 |
| Set the left-to-right order of enabled providers in the status bar. | 設定狀態列中已啟用 Provider 由左到右的顯示順序。 | （未收錄） | （未收錄） | 設定已啟用 Provider 在狀態列由左至右的順序。 | 暫不統一，待人工確認 | 待確認 |
| Settings unavailable | （未收錄） | 無法取得設定 | （未收錄） | 無法使用設定 | 暫不統一，待人工確認 | 待確認 |
| Setup | 設定 | 前置作業 | （未收錄） | 設定 | 建議參考：設定 | 待確認 |
| Setup Commands | Setup 指令 | 設定指令 | （未收錄） | 設定指令 | 建議參考：設定指令 | 待確認 |
| Show Dock Badge | 顯示 Dock 徽章 | （未收錄） | （未收錄） | 顯示 Dock／工作列徽章 | 暫不統一，待人工確認 | 待確認 |
| Show draft, ready, running, failed, merged, and closed state beside each workspace. Alera batches GitHub workspaces into one refresh per repository. | 在各工作區旁顯示草稿、就緒、執行中、失敗、已合併與已關閉狀態。Alera 會依 Repository 批次重新整理 GitHub 工作區。 | （未收錄） | （未收錄） | 在每個工作區旁顯示草稿、就緒、執行中、失敗、已合併與已關閉狀態。Alera 會依 Repository 合併 GitHub 工作區的重新整理。 | 暫不統一，待人工確認 | 待確認 |
| Show how many agents are waiting for review on the Dock, taskbar, or Ubuntu Dock. | 在 Dock、工作列或 Ubuntu Dock 顯示等待審查的 Agent 數量。 | （未收錄） | （未收錄） | 在 Dock、工作列或 Ubuntu Dock 顯示等待檢閱的 Agent 數量。 | 暫不統一，待人工確認 | 待確認 |
| Show in Usage | 顯示於用量 | （未收錄） | （未收錄） | 顯示於 Usage | 暫不統一，待人工確認 | 待確認 |
| Show native notifications when an agent needs attention. Bursts are grouped into one notification. | Agent 需要注意時顯示原生通知；短時間大量事件會合併為一則通知。 | （未收錄） | （未收錄） | Agent 需要注意時顯示原生通知；短時間大量通知會合併成一則。 | 暫不統一，待人工確認 | 待確認 |
| Show one native notification when a pull request enters a failed-check state. Enabling this keeps the lightweight monitor active while Alera is hidden. | Pull Request 進入檢查失敗狀態時顯示一則原生通知。啟用後，即使 Alera 隱藏仍會保持輕量監控運作。 | （未收錄） | （未收錄） | Pull Request 進入檢查失敗狀態時顯示一次原生通知。啟用後，即使 Alera 隱藏仍會維持輕量監控。 | 暫不統一，待人工確認 | 待確認 |
| Show or hide the prompt composer for the active terminal. | 顯示或隱藏目前終端機的提示詞輸入區。 | （未收錄） | （未收錄） | 顯示或隱藏目前終端機的提示詞編輯器。 | 暫不統一，待人工確認 | 待確認 |
| Show Terminal Composer By Default | 預設顯示終端機輸入區 | （未收錄） | （未收錄） | 預設顯示終端機 Composer | 暫不統一，待人工確認 | 待確認 |
| Show the folder holding the app log files. | 顯示存放應用程式 Log 檔案的資料夾。 | （未收錄） | （未收錄） | 顯示保存應用程式 Log 的資料夾。 | 暫不統一，待人工確認 | 待確認 |
| Signals the orchestrator reads when planning a run. | 協調器規劃執行時會讀取的訊號。 | （未收錄） | （未收錄） | Orchestrator 規劃執行時會讀取的訊號。 | 暫不統一，待人工確認 | 待確認 |
| Skip Permissions | 略過權限 | （未收錄） | （未收錄） | 略過權限檢查 | 暫不統一，待人工確認 | 待確認 |
| Sleep Workspace? | （未收錄） | 要讓工作區進入休眠嗎？ | 要讓工作區進入休眠嗎？ | 要讓工作區休眠嗎？ | 建議參考：要讓工作區進入休眠嗎？ | 待確認 |
| Slug | Slug | 代稱 | （未收錄） | Slug | 建議參考：Slug | 待確認 |
| Soft | Soft | （未收錄） | Soft | Soft（保留所有變更） | 建議參考：Soft | 待確認 |
| Sort Projects By | （未收錄） | 專案排序依據 | 專案排序依據 | 專案排序方式 | 建議參考：專案排序依據 | 待確認 |
| Source Control | 原始碼控制 | 原始碼控制 | 原始碼控制 | 版本控制 | 建議參考：原始碼控制 | 待確認 |
| Source Key To Local Id JSON | 來源 Key 到本機 ID 的 JSON | 來源鍵對應本機 ID 的 JSON | （未收錄） | 來源 Key 到本機 ID 的 JSON | 建議參考：來源 Key 到本機 ID 的 JSON | 待確認 |
| Speech Processing | 語音處理 | 語音文字處理 | （未收錄） | 語音處理 | 建議參考：語音處理 | 待確認 |
| Stage | 暫存 | 暫存 | 暫存 | 階段 | 建議參考：暫存 | 待確認 |
| Start Dictation | 開始聽寫 | 開始語音輸入 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Stash description (optional) | （未收錄） | Stash 描述（選填） | （未收錄） | Stash 說明（選填） | 暫不統一，待人工確認 | 待確認 |
| Stash popped | 已套用 Stash | 已套用並移除 Stash | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Status Hooks | 狀態 Hook | 狀態 Hooks | （未收錄） | 狀態 Hook | 建議參考：狀態 Hook | 待確認 |
| Stop Dictation | 停止聽寫 | 停止語音輸入 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Stop Recording | 停止錄製 | 停止錄音 | （未收錄） | 停止錄製 | 建議參考：停止錄製 | 待確認 |
| Stopping… | 停止中… | 正在停止… | 停止中… | 正在停止… | 暫不統一，待人工確認 | 待確認 |
| Subscription default | 訂閱預設值 | 訂閱預設 | （未收錄） | 訂閱預設值 | 建議參考：訂閱預設值 | 待確認 |
| Switched to {branch} | 已切換至 {branch} | 已切換到 {branch} | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| System On-Device | 系統裝置端 | 系統裝置端辨識 | （未收錄） | 系統裝置端 | 建議參考：系統裝置端 | 待確認 |
| Tab Size | Tab 寬度 | 縮排寬度 | （未收錄） | Tab 寬度 | 建議參考：Tab 寬度 | 待確認 |
| Tag Name | Tag 名稱 | 標籤名稱 | （未收錄） | 標籤名稱 | 建議參考：標籤名稱 | 待確認 |
| Take Back | 取回 | 收回 | 收回 | 取回 | 暫不統一，待人工確認 | 待確認 |
| Target | 目標 | 執行目標 | （未收錄） | 目標 | 建議參考：目標 | 待確認 |
| Thanks for starring Alera | 感謝你為 Alera 加星 | （未收錄） | （未收錄） | 感謝你在 GitHub 為 Alera 加星 | 暫不統一，待人工確認 | 待確認 |
| The current branch will be replayed onto "{branch}". | 這會將目前分支的 Commit 重放至「{branch}」。 | （未收錄） | （未收錄） | 目前分支的提交會重新套用到「{branch}」之上。 | 暫不統一，待人工確認 | 待確認 |
| The host quotes these arguments for the actual platform shell. | Host 會依實際平台 Shell 對這些參數加上適當引號。 | （未收錄） | （未收錄） | Host 會依實際平台 Shell 正確引用這些參數。 | 暫不統一，待人工確認 | 待確認 |
| The message could not be saved. Your edit is still here. | 無法儲存訊息，你的編輯內容仍保留在這裡。 | 無法儲存訊息，編輯內容仍保留在此。 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| This closes all tabs and terminal sessions for "{name}". The workspace, branch, and files will be preserved. | （未收錄） | 將關閉「{name}」所有分頁與終端機工作階段，工作區、分支及檔案會保留。 | （未收錄） | 這會關閉「{name}」的所有分頁與終端機工作階段。工作區、分支與檔案會保留。 | 暫不統一，待人工確認 | 待確認 |
| This creates a merge or fast-forward on the current branch. | 這會在目前分支建立合併 Commit，或執行快轉合併。 | （未收錄） | （未收錄） | 會在目前分支上建立合併提交或快轉。 | 暫不統一，待人工確認 | 待確認 |
| This deletes the remote branch and cannot be undone. | 這會刪除遠端分支，且無法復原。 | （未收錄） | （未收錄） | 會刪除遠端分支，且無法復原。 | 暫不統一，待人工確認 | 待確認 |
| This permanently discards all staged, unstaged and untracked changes in this workspace. | 這會永久捨棄此工作區所有已暫存、未暫存及未追蹤的變更。 | （未收錄） | （未收錄） | 會永久捨棄此工作區中所有已暫存、未暫存與未追蹤的變更。 | 暫不統一，待人工確認 | 待確認 |
| This runtime does not report relay connection health. | 此執行環境未回報轉發連線狀態。 | （未收錄） | （未收錄） | 此執行環境未回報中繼連線狀態。 | 暫不統一，待人工確認 | 待確認 |
| This workspace is not a Git repository. | 此工作區不是 Git Repository。 | （未收錄） | （未收錄） | 此工作區不是 Git 儲存庫。 | 暫不統一，待人工確認 | 待確認 |
| Timed Out | （未收錄） | 逾時 | （未收錄） | 已逾時 | 暫不統一，待人工確認 | 待確認 |
| Toggle Terminal Composer | 切換終端機輸入區 | （未收錄） | （未收錄） | 切換終端機輸入編輯器 | 暫不統一，待人工確認 | 待確認 |
| Top Left | 左上 | （未收錄） | （未收錄） | 左上角 | 暫不統一，待人工確認 | 待確認 |
| Top Right | 右上 | （未收錄） | （未收錄） | 右上角 | 暫不統一，待人工確認 | 待確認 |
| Transcription | 轉錄 | 語音轉文字 | （未收錄） | 轉錄 | 建議參考：轉錄 | 待確認 |
| Transcription Engine | 轉錄引擎 | 語音轉文字引擎 | （未收錄） | 轉錄引擎 | 建議參考：轉錄引擎 | 待確認 |
| Tray icon and dock or taskbar badge while Alera is running. | Alera 執行期間的系統匣圖示與 Dock 或工作列徽章。 | （未收錄） | （未收錄） | Alera 執行時的系統匣圖示與 Dock／工作列徽章。 | 暫不統一，待人工確認 | 待確認 |
| Trust the workspace without an interactive prompt. | 不顯示互動提示並信任工作區。 | （未收錄） | （未收錄） | 不顯示互動提示，直接信任工作區。 | 暫不統一，待人工確認 | 待確認 |
| Try Again | 再試一次 | 重試 | 重試 | 再試一次 | 暫不統一，待人工確認 | 待確認 |
| Two-row tabs | 雙層分頁模式 | （未收錄） | （未收錄） | 雙列分頁 | 暫不統一，待人工確認 | 待確認 |
| Unavailable | （未收錄） | 無法連線 | 無法使用 | 無法使用 | 建議參考：無法使用 | 待確認 |
| Unlink Pull Request | 解除連結 Pull Request | 解除 PR 綁定 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| Unpin Workspace Tree | 取消釘選工作區樹 | 取消釘選工作區樹狀結構 | 取消釘選工作區樹 | 取消釘選工作區樹 | 建議參考：取消釘選工作區樹 | 待確認 |
| Unsaved changes will be discarded before reloading from disk. | 重新從磁碟載入前，未儲存的變更將會被捨棄。 | （未收錄） | （未收錄） | 從磁碟重新載入前將捨棄未儲存的變更。 | 暫不統一，待人工確認 | 待確認 |
| Unstaged | 已取消暫存 | 未暫存 | 未暫存 | 未暫存 | 建議參考：未暫存 | 待確認 |
| Use an Alera-managed Codex runtime home with status hooks. | 使用由 Alera 管理、含狀態 Hook 的 Codex runtime home。 | （未收錄） | （未收錄） | 使用由 Alera 管理且包含狀態 Hooks 的 Codex Runtime Home。 | 暫不統一，待人工確認 | 待確認 |
| Use As Source Control Root | 設為原始碼控制根目錄 | （未收錄） | （未收錄） | 設為原始檔控制根目錄 | 暫不統一，待人工確認 | 待確認 |
| Use regular expression | 使用正規表示式 | （未收錄） | （未收錄） | 使用規則運算式 | 暫不統一，待人工確認 | 待確認 |
| Use the platform speech service, which may process audio online. | 使用平台語音服務；音訊可能在線上處理。 | 使用可能在線上處理音訊的平台語音服務。 | （未收錄） | 使用平台語音服務；音訊可能在線上處理。 | 建議參考：使用平台語音服務；音訊可能在線上處理。 | 待確認 |
| Verifying downloaded model... | 正在驗證下載的模型… | 正在驗證已下載模型… | （未收錄） | 正在驗證下載的模型… | 建議參考：正在驗證下載的模型… | 待確認 |
| Versioned JSON Catalog | 版本化 JSON Catalog | 含版本的 JSON 清單 | （未收錄） | 版本化 JSON Catalog | 建議參考：版本化 JSON Catalog | 待確認 |
| Vertical spacing for terminal rows. | 終端機列的垂直間距。 | （未收錄） | （未收錄） | 終端機文字列的垂直間距。 | 暫不統一，待人工確認 | 待確認 |
| View Diff | 檢視 Diff | （未收錄） | 檢視 Diff | 檢視差異 | 建議參考：檢視 Diff | 待確認 |
| View File History | 檢視檔案歷史紀錄 | 檢視檔案歷程 | 檢視檔案歷程 | 檢視檔案歷史紀錄 | 暫不統一，待人工確認 | 待確認 |
| Web Search | 網頁搜尋 | （未收錄） | （未收錄） | 網路搜尋 | 暫不統一，待人工確認 | 待確認 |
| Working | 處理中 | 執行中 | 處理中 | 工作中 | 建議參考：處理中 | 待確認 |
| You | 你 | 您 | 你 | 你 | 建議參考：你 | 待確認 |
| Z.ai API Key Variable | Z.ai API Key 環境變數 | Z.ai API 金鑰變數 | （未收錄） | Z.ai API Key 變數 | 暫不統一，待人工確認 | 待確認 |
| Z.ai Base URL Variable | Z.ai Base URL 環境變數 | Z.ai 基礎網址變數 | （未收錄） | Z.ai Base URL 變數 | 暫不統一，待人工確認 | 待確認 |
| {count} changed files | {count} 個檔案已變更 | {count} 個檔案變更 | {count} 個檔案已變更 | {count} 個檔案有變更 | 建議參考：{count} 個檔案已變更 | 待確認 |
| {count} failed | {count} 個失敗 | {count} 項失敗 | {count} 個失敗 | {count} 個失敗 | 建議參考：{count} 個失敗 | 待確認 |
| {count} findings | {count} 項審查結果 | 發現 {count} 個問題 | （未收錄） | （未收錄） | 暫不統一，待人工確認 | 待確認 |
| {count} pending | {count} 項待處理 | {count} 項待處理 | {count} 項待處理 | {count} 個待處理 | 建議參考：{count} 項待處理 | 待確認 |
| {count} queued | {count} 則排隊中 | {count} 則待傳送 | {count} 則排隊中 | {count} 則排隊中 | 建議參考：{count} 則排隊中 | 待確認 |
| {provider} Quotas | （未收錄） | {provider} 額度 | （未收錄） | {provider} 配額 | 暫不統一，待人工確認 | 待確認 |

## 詞彙語境例外

| 詞彙 | 英文原文／比對樣式 | 容許複數 | 保留理由 |
| --- | --- | --- | --- |
| Agent | Agents | 是 | 「Agents」是側邊導覽與手機底部的正式頁面名稱，不是一般句子中的多個 Agent。 |
| Agent | 符合樣式 `\bmanagement\s+agent\b` | 否 | Management Agent 是管理聊天功能的專名；此功能沿用既有譯名「管理代理」，不套用一般 Agent 詞彙。 |
| Profile | Agent Profiles Skill | 是 | Agent Profiles Skill 是可安裝的 Alera Skill 元件正式名稱，保留識別字中的複數拼法。 |
| Profile | Install or update the CLI and Orchestration skills. The extra Agent Profiles skill is separate. | 是 | 此處提及正式元件名稱 Agent Profiles Skill，保留元件識別字中的複數拼法。 |
| Branch | Search Graph · author:, sha:, message:, branch:, tag: | 否 | branch: 與 tag: 是 Git Graph 搜尋語法，必須保留可輸入的原始篩選詞。 |
| Tag | Add tag: | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | Add tag… | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | All Tag | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | All tags selected | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | Apply Tags | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | Automation Tags | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | Confirm delete assigned tag globally | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | Delete assigned tag globally (confirm) | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | Deleting this shared tag affects all assigned Workspaces. Right-click to confirm. | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | Manage Tags | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | New Classic tag / workspace section | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | New shared tag | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | New Tag | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | No tags match "{query}" | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | No tags yet | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | Remove tag: | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | Tag Id | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | Tag IDs | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | Tag Ids (Comma-separated) | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | Tags &amp; sections | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | Tags of {workspace} | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | Use comma-separated existing tag IDs. | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | Workspace Tags | 否 | 這些字串指工作區、專案或自動化的使用者標籤，不是 Git Tag 參照；保留「標籤」。 |
| Tag | Delete Tag | 否 | 相同英文鍵同時用於 Git Tag 與工作區標籤操作；未拆分來源鍵前保留目前各處可用的「標籤」譯法。 |
| Tag | Tag | 否 | 相同英文鍵同時用於 Git Tag 與工作區標籤操作；未拆分來源鍵前保留目前各處可用的「標籤」譯法。 |
| Tag | Tag Name | 否 | 相同英文鍵同時用於 Git Tag 與工作區標籤操作；未拆分來源鍵前保留目前各處可用的「標籤」譯法。 |
| Tag | Tag name is required | 否 | 相同英文鍵同時用於 Git Tag 與工作區標籤操作；未拆分來源鍵前保留目前各處可用的「標籤」譯法。 |
| Tag | Tags | 否 | 相同英文鍵同時用於 Git Tag 與工作區標籤操作；未拆分來源鍵前保留目前各處可用的「標籤」譯法。 |
| Tag | Search Graph · author:, sha:, message:, branch:, tag: | 否 | branch: 與 tag: 是 Git Graph 搜尋語法，必須保留可輸入的原始篩選詞。 |
| Profile | Start shells as login shells so profile files such as ~/.zprofile and ~/.profile are loaded. | 否 | 此處指 Shell 啟動設定檔與實際檔名，不是 Alera 的 Profile 項目；保留「設定檔」。 |
| Commit | All merge conflicts are resolved. Commit to complete the merge. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Commit only the reviewed staged tree. Unstaged edits and untracked files are not included. No push. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Commit only the reviewed staged tree. Uses the Host Git identity; no push or CLI hooks. Configured signing requires desktop Git. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Commit or stash changes and finish any in-progress Git operation first. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Commit pending changes before switching branches. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Commit or stash all changes and finish other Git operations before continuing. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Commit or stash changes and finish any existing Git operation before integration. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | No staged changes to commit. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Nothing to commit. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Git could not switch branches. If the other branch would overwrite your changes, commit or discard them first. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Soft and Mixed reset preserve working files. Commit or stash changes before other integration operations. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Save, commit, or stash working tree changes before switching, or clear "Switch After Creating". | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Fetch the current branch's configured upstream and fast-forward the reviewed HEAD and working tree only. Save, commit, or stash changes first. Divergent history is refused; no merge commit or rebase. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Switch from {current_branch} to a new local branch at this exact reviewed commit and configure its upstream. Existing local branches are never overwritten. Save, commit, or stash any changes first. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Finish other operations and commit or stash changes before hard reset. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Save or commit tracked changes before applying another stash. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Stage and commit this checkout only. Shared branch management is unavailable. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | This workspace has uncommitted changes, so it was not removed. Commit or discard them first. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Worktree has uncommitted or untracked files ({count}). Commit or discard them, then remove it again. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Working tree has local changes. Commit or stash before pulling. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Only the parent index records this commit. Neither repository is checked out, committed, or pushed. Uncommitted submodule files are not included. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Commit, stash or discard the changes in this workspace first. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | AI Commit suggestion generated by {agent_label} using Classic settings. Review before committing. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | The changes of this commit are committed again on the current branch. | 否 | 完整句中的 commit 作動詞時保留自然的「提交」；同句有名詞與動詞時，名詞仍統一使用 Commit。 |
| Commit | Outline (default) asks Agents for commit hash, key files, test results, and risks, adding details only when needed. Full keeps the existing format with no extra instructions. | 否 | 這是一般回報格式欄位「提交編號」，不是 Git 畫面中的 Commit 名稱。 |
| Push | Commit only the reviewed staged tree. Unstaged edits and untracked files are not included. No push. | 否 | 完整說明句中的 push 是動作敘述，保留自然的「推送」；按鈕、選單與確認文字統一使用 Push。 |
| Push | Create a lightweight tag pointing to this commit, without checkout or push. | 否 | 完整說明句中的 push 是動作敘述，保留自然的「推送」；按鈕、選單與確認文字統一使用 Push。 |
| Push | Create a separate workspace with a new local tracking branch at this exact cached commit. The current workspace and terminals stay open. No fetch or push. | 否 | 完整說明句中的 push 是動作敘述，保留自然的「推送」；按鈕、選單與確認文字統一使用 Push。 |
| Push | Create a tracking branch at the locally known commit. Requires a clean working tree. Existing branches are not reset; terminals stay open. No fetch or push. | 否 | 完整說明句中的 push 是動作敘述，保留自然的「推送」；按鈕、選單與確認文字統一使用 Push。 |
| Push | Uses the last fetched remote-tracking commit. No automatic fetch, push or upstream changes. | 否 | 完整說明句中的 push 是動作敘述，保留自然的「推送」；按鈕、選單與確認文字統一使用 Push。 |
| Push | Checkout will detach HEAD and update only this submodule index and working files. Parent index, parent HEAD and existing branches are unchanged. No fetch or push. | 否 | 完整說明句中的 push 是動作敘述，保留自然的「推送」；按鈕、選單與確認文字統一使用 Push。 |
| Push | Publish the reviewed commit and set its upstream. No checkout or force push. | 否 | 完整說明句中的 push 是動作敘述，保留自然的「推送」；按鈕、選單與確認文字統一使用 Push。 |
| Push | Send the reviewed commit {id} to {target} using the Host Git credentials? No force push. | 否 | 完整說明句中的 push 是動作敘述，保留自然的「推送」；按鈕、選單與確認文字統一使用 Push。 |
| Push | This operation may rewrite local commit history. It does not push changes to a remote. | 否 | 完整說明句中的 push 是動作敘述，保留自然的「推送」；按鈕、選單與確認文字統一使用 Push。 |
| Push | /{root}<br>Branch: {branch}<br>{count} staged files<br><br>{message}<br><br>Only the reviewed staged tree will be committed. Unstaged changes stay on disk. No push. | 否 | 完整說明句中的 push 是動作敘述，保留自然的「推送」；按鈕、選單與確認文字統一使用 Push。 |
| Push | Commit only the reviewed staged tree. Uses the Host Git identity; no push or CLI hooks. Configured signing requires desktop Git. | 否 | 完整說明句中的 push 是動作敘述，保留自然的「推送」；按鈕、選單與確認文字統一使用 Push。 |
| Push | Push only this reviewed tag object to remote {remote}. No force or other tags will be pushed. | 否 | 完整說明句中的 push 是動作敘述，保留自然的「推送」；按鈕、選單與確認文字統一使用 Push。 |
| Push | Push the reviewed commit to its upstream. No checkout or force push. | 否 | 完整說明句中的 push 是動作敘述，保留自然的「推送」；按鈕、選單與確認文字統一使用 Push。 |
| Push | Push the reviewed local HEAD to the configured upstream. No force push. | 否 | 完整說明句中的 push 是動作敘述，保留自然的「推送」；按鈕、選單與確認文字統一使用 Push。 |
| Push | Push the selected branch to its configured upstream only. No checkout or force push. | 否 | 完整說明句中的 push 是動作敘述，保留自然的「推送」；按鈕、選單與確認文字統一使用 Push。 |
| Push | 符合樣式 `No remote push is performed\.` | 否 | 此句描述不執行遠端推送的動作，保留自然的動詞「推送」。 |
| Pull | 符合樣式 `\bpull\s+requests?\b` | 否 | Pull Request 是程式碼審查功能專名，不是 Pull 操作；保留其既有譯法。 |
| Rebase | Replay the current branch onto this exact commit. Commit IDs may change. Conflicts abort the rebase. | 否 | 完整句中的 rebase 是操作描述而非按鈕或選單名稱，保留自然的「重定基底」。 |
| Rebase | Replay current branch commits onto the reviewed target. Commit IDs may change. Conflicts abort the rebase. | 否 | 完整句中的 rebase 是操作描述而非按鈕或選單名稱，保留自然的「重定基底」。 |
| Stash | Commit, stash or discard the changes in this workspace first. | 否 | 完整句中的 stash 作動詞時保留自然的「暫存」或「暫藏」；Git Stash 項目與按鈕仍統一使用 Stash。 |
| Stash | Fetch the current branch's configured upstream and fast-forward the reviewed HEAD and working tree only. Save, commit, or stash changes first. Divergent history is refused; no merge commit or rebase. | 否 | 完整句中的 stash 作動詞時保留自然的「暫存」或「暫藏」；Git Stash 項目與按鈕仍統一使用 Stash。 |
| Stash | Switch from {current_branch} to a new local branch at this exact reviewed commit and configure its upstream. Existing local branches are never overwritten. Save, commit, or stash any changes first. | 否 | 完整句中的 stash 作動詞時保留自然的「暫存」或「暫藏」；Git Stash 項目與按鈕仍統一使用 Stash。 |
| Stash | Save, commit, or stash working tree changes before switching, or clear "Switch After Creating". | 否 | 完整句中的 stash 作動詞時保留自然的「暫存」或「暫藏」；Git Stash 項目與按鈕仍統一使用 Stash。 |
| Worktree | Worktree contains the running Runtime Host or its working directory | 否 | 此句的「工作目錄」指 Host 正在使用的目錄，不是 Git Worktree；保留此語境的譯法。 |
| Worktree | Switch "{name}" from {from} to {to} in the same worktree? Existing terminals remain open and will use the changed working directory. Conflicting local changes are not overwritten. | 否 | 前半句指 Git Worktree，後半句的 working directory 是終端機實際使用的工作目錄；保留兩種語境。 |
| Tag | Close all tabs and terminals in "{name}" and move it to Archived Workspaces. The workspace, branch, files, tags and section are preserved. | 否 | 此處的 tags 是工作區的分類標籤，不是 Git Tag 物件；保留「標籤」。 |

## 檢查規則

檢查會掃描各版本所有含詞彙原文的繁中目錄，阻擋同義詞偏離、未授權的複數形式、無理由的語境例外、既有差異內容改變或新增差異。確認差異確實來自不同語境時，才在 `tool/quality/zh_tw_wording_exceptions.json` 加入逐項原因；修正或審核後以 `--update` 更新基準與本清單。

本次沒有執行 Flutter、Dart 或 Cargo 測試；此清單只反映靜態目錄比對結果。
