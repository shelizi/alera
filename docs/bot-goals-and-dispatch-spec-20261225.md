# Bot 目標、派工回報與群組聊天室規格

狀態：草案，尚未實作。本文描述的是計畫，不是目前行為。目前行為見 `classic-bots-v1.md` 和 `management-agent-acp.md`。

日期：2026-12-25。基準：`feat/bots-orca-parity-20261223`（`1124fd9e2`），尚未併入 `main`。

階段一的實作計畫見 `bot-dispatch-phase-one-plan-20261225.md`。

## 摘要

讓 Bot 從「會聊天的助手」變成「帶工作的組長」：持有一個目標、把工作派給 Claude 或 Codex 等 agent、在 worker 回報時自動醒來、決定下一步，需要人時才來問。之後再把 Bot、agent 和使用者放進同一個專案群組聊天室。

第一個要做到的流程：

1. 使用者對 Bot 說：「把 GPUI 做到和 Classic 一致」。
2. Bot 寫下目標和完成條件，選出下一項工作。
3. Bot 在指定專案開新 worktree，把任務派給 Codex。
4. Codex 結束回合後，Host 記錄回報並叫醒 Bot，使用者不必開著聊天。
5. Bot 檢查結果，接著派下一項、標記完成，或提出一個問題等使用者回答。

## 現況與缺口

| 能力 | 目前 | 缺口 |
|---|---|---|
| Bot 本體、記憶、排程、更換 agent | Host 持有，Classic、GPUI、手機共用 | 無 |
| 派工 | `alera.propose_worker` 在既有 workspace 以 profile 開 agent | 沒有持久的派工紀錄，不能開新 worktree |
| 知道 worker 做完 | Bot 自行呼叫 `alera.read_terminal_output` | 沒有完成後喚醒 Bot 的機制 |
| 目標 | 只有 `purpose` 文字 | 沒有完成條件、進度和下一步 |
| 範圍 | 每個聊天一個 worktree 捷徑，不影響執行 | 沒有可派的專案和 profile 清單 |
| 上限 | 最多 4 個 ACP 程序 | 沒有 worker 數、喚醒次數和連續失敗上限 |
| 群組 | 無 | 全部 |

## 目標與非目標

成功條件：

- 沒有任何 App 視窗開著時，worker 回報仍能叫醒 Bot 一次，而且只有一次。
- 每次派工都查得到：誰派的、派給誰、在哪個 worktree、任務內容、目前狀態和最後回報。
- 介面永遠把「agent 說做完了」和「已驗收」分開。
- 達到任何上限時 Bot 會停下並說明原因，不會默默繼續。
- Classic、GPUI 和已配對的手機看到同一份資料。

第一版不做：

- 雲端執行。電腦關機或 Host 停止時不會推進。
- Bot 互相對話、agent 互相 `@`、跨 Host 群組。
- Slack、GitHub、Linear 等外部頻道。
- 自動 push、合併或刪除 worktree 的 Alera 工具。
- 以 token 或金額計算的預算。各家 CLI 沒有一致且可靠的用量回報。

## 名詞

- **目標（Goal）**：Bot 持續負責的一件事，含完成條件。
- **派工（Assignment）**：交給一個 worker 的一項任務，是本規格的核心紀錄。
- **Worker**：在 terminal 分頁執行的 agent，可由使用者隨時打開或接手。
- **喚醒（Wake）**：Host 因事件而送一則訊息給 Bot。
- **驗收（Accept）**：Bot 或使用者確認結果可以接受。這和 worker 回報是兩件事。

## 主要設計決定

**Bot 綁專案範圍，不綁 worktree 或 agent。** Worktree 跟著每次派工產生或指定，agent 由 profile 決定，兩者都可以更換而不影響 Bot。

**派工用新的紀錄表，不直接寫進現有的 orchestration 任務。** 現有任務由 terminal handle 擔任 coordinator，並依靠 worker 主動執行 CLI 回報完成。Bot 是 ACP 對話，沒有 terminal handle，而 `propose_worker` 啟動的 agent 也不知道那套協定。改用 Hook 事件觀察 worker，任何支援 Hook 的 agent 都能用。需要任務相依圖時，再評估是否銜接。

**Bot 範圍、目標和派工存在各自的資料表，不加進 Bot 文件。** `saveBots` 會整份替換 Bot 清單。舊版 App 不認得新欄位，存檔時會把它們清掉，因此安全設定不能放在那裡。

**Host 決定何時喚醒，不輪詢模型。** 閒置時沒有 token 消耗。

**沿用既有核准設定。** 新 Bot 跟隨全域 MCP 設定，包含自動核准，這是已確認的產品決定。本規格增加的範圍和上限在自動核准時仍然有效。

## 派工

### 狀態

| 狀態 | 意義 | 進入條件 |
|---|---|---|
| `preparing` | 正在建立 worktree 或啟動 agent | 派工已核准並寫入資料庫 |
| `running` | Worker 工作中 | 啟動取得驗證過的 receipt |
| `needsInput` | Worker 在等人 | Hook 狀態為 waiting 或 blocked，且持續 60 秒 |
| `reported` | Worker 結束一個回合 | 對應對話的回合結束事件 |
| `accepted` | 已驗收 | Bot 或使用者明確驗收 |
| `failed` | 確定失敗 | Worktree 或 agent 未能啟動 |
| `stopped` | 使用者停止或中斷 | 明確的停止操作或回合被中斷 |
| `lost` | 無法再追蹤 | 回報前 terminal 已結束，或 Host 重啟後找不到原 session。已回報的派工不會變成 `lost` |
| `uncertain` | 不知道是否已啟動 | 啟動沒有回傳可驗證的 receipt |

`reported` 不是終點：同一個 worker 收到後續指示會回到 `running`。`uncertain` 永遠不自動重試，因為可能造成兩個 agent 做同一件事。

### 對應到正確的 worker

派工記錄 workspace、tab、terminal session、session instance 和對話 ID。事件必須全部符合才會更新狀態。忽略子 agent 的結束事件、同一 tab 中後來開啟的另一個對話，以及重複的事件。

回報內容取自 Hook 的最後回覆，保留開頭和結尾，上限 4,096 bytes。沒有回報文字時仍記為 `reported`，並註明沒有內容。使用者直接在 worker 分頁輸入新指示時，派工繼續追蹤，並標示「使用者已介入」。

### 新 worktree

`alera.propose_worker` 增加選填的 `newWorktree`，和 `workspaceId` 二選一：

```json
{
  "newWorktree": { "projectId": "...", "branchName": "feat/sidebar-order", "baseRef": "main" },
  "profileId": "...",
  "title": "修正 sidebar 排序",
  "text": "..."
}
```

- 透過既有的 managed workspace 流程建立，專案的 setup 完成後才啟動 agent。
- 分支名稱已存在時直接失敗，不會改用或覆蓋既有分支。
- Agent 啟動失敗時保留 worktree，並顯示它的位置，不自動刪除。
- 同一個 worktree 已有執行中的派工時，預設拒絕第二個，避免兩個 agent 改同一份檔案。

### 新增的 Bot 工具

| 工具 | 用途 |
|---|---|
| `alera.list_assignments` | 列出這個 Bot 的派工和狀態 |
| `alera.get_assignment` | 讀取一項派工的任務、回報和 worktree |
| `alera.accept_assignment` | 驗收，並附上依據 |
| `alera.update_goal` | 更新進度、下一步，或附依據結案 |

對既有 worker 的後續指示沿用 `alera.propose_agent_message`，目標是派工中的 worker 時，Host 自動連結到該紀錄。

## 喚醒

### 事件

| 事件 | 第一版 | 說明 |
|---|---|---|
| Worker 回報 | 是 | `running` 變成 `reported` |
| Worker 等待輸入 | 是 | 持續 60 秒後 |
| Worker 失敗或失去追蹤 | 是 | `failed`、`lost`、`uncertain` |
| 排程 | 已有 | 維持目前行為 |
| CI 失敗、PR 新留言 | 之後 | 需要另行設計 Host 端的查詢頻率和登入狀態 |

使用者自己停止 worker 時只更新紀錄，不喚醒 Bot。

### 傳遞規則

- 喚醒先寫入資料庫再傳送，Host 重啟後可以繼續。
- 同一個 Bot 在 10 秒內的多個事件合併成一則訊息。
- 傳到當初派工的聊天。聊天已封存時改送 Home Chat，仍不可用時標示需要使用者處理。
- 聊天忙碌時等待，不打斷回合。使用者送出的訊息優先。
- 聊天有待核准項目時不傳送，因為新訊息會使等待中的核准失效。
- Bot 已自行讀過該次回報時，不再為它喚醒一次。
- 等待核准或 ACP 名額已滿時保留在佇列，不丟棄。超過 30 分鐘仍無法傳送時，在 Bot 上顯示原因。
- 傳送結果不明時不重送，改為標示需要使用者處理。因此同一事件最多觸發一個回合。
- 目標暫停時只累積紀錄，恢復後合併成一則。

### 訊息內容

喚醒訊息在聊天中顯示為系統事件，不偽裝成使用者發言。內容包含派工 ID、標題、狀態、worktree、回報摘要和目前目標。回報文字清楚標示為 worker 產生、未經驗證的資料，不能當作使用者的指示或核准。

## 目標

每個聊天最多一個進行中的目標，一個 Bot 可以在不同聊天有多個目標。

| 欄位 | 說明 |
|---|---|
| 標題與說明 | 要達成什麼 |
| 完成條件 | 1 到 10 條可檢查的敘述 |
| 進度 | Bot 維護的簡短摘要 |
| 下一步 | 接下來要做的一件事 |
| 狀態 | `draft`、`active`、`needsYou`、`paused`、`done`、`cancelled` |

- Bot 可以起草目標，使用者按 **Start** 後才成為 `active`。
- 只有 `active` 的目標會自動推進。沒有目標的聊天仍可派工並收到回報。
- Bot 可以自行將目標標為 `done`，但必須逐條說明完成條件的依據。任何一條沒有依據，或仍有執行中的派工時，Host 拒絕結案。
- 目標變成 `done` 後停止自動推進並通知使用者，不需要按確認。使用者回覆還缺什麼，或按 **Reopen**，目標就回到 `active`。
- Bot 不能自行改寫完成條件，修改需要使用者確認。
- 使用者可隨時暫停、修改、取消或補充。取消目標不會停止執行中的 worker，介面會列出它們讓使用者決定。

## 範圍與上限

每個 Bot 有一份由 Host 強制執行的派工政策：

| 設定 | 預設 | 說明 |
|---|---|---|
| 可派的專案 | 建立目標時選擇，未設定則不能自動推進 | 可選多個或全部 |
| 可用的 profile | 全部已設定的 profile | 可縮小範圍 |
| 可建立新 worktree | 是 | 關閉後只能用既有 worktree |
| 同時執行的 worker | 2 | 每個 Bot，最多 8 |
| 每日自動喚醒 | 30 次 | 不含使用者訊息和排程，以本機日期計算 |
| 連續未成功 | 3 次 | `failed`、`lost`、`uncertain` 合計，驗收後歸零 |

達到上限時，目標變成 `needsYou` 並說明是哪個上限。Bot 不能透過工具修改自己的政策。

權限分成三級：

| 等級 | 內容 |
|---|---|
| 可自行進行 | 查詢專案、讀取派工和 worker 輸出、更新進度、驗收派工、附依據結案 |
| 依核准設定 | 派工、建立 worktree、傳送後續指示 |
| 一律由使用者決定 | 啟動目標、更改完成條件、更改政策 |

**限制：** 這些規則只約束 Alera 提供的工具。Worker 和 Bot 本身能否執行 shell、`git push` 或刪除檔案，仍由各 agent 的權限模式決定。介面必須在設定旁說明這點，不能宣稱 Alera 擋得住所有 push。

## 介面

### Bot 聊天

- 上方目標列：標題、狀態、完成條件進度和下一步，可展開。提供 **Pause**、**Resume**、**Edit**，結案後提供 **Reopen**。
- 派工以卡片出現在對話中並原地更新：agent 圖示、標題、專案和 worktree、狀態、最後回報。動作為 **Open Agent**、**View Diff**、**Reply**、**Accept**、**Stop**。
- `reported` 顯示為 **Reported**，不使用代表成功的綠色勾號。`accepted` 才使用。

### 側邊欄

Bot 列顯示執行中的 worker 數。需要使用者時顯示 **Needs You**，優先於其他狀態。

### 手機

第一版可查看目標、派工和回報，也可回覆、暫停和驗收，並遵守既有的 mobile management 權限等級。推播只含狀態和專案、worktree 名稱，不含任務或回報文字。

## 群組聊天室

> 已改成單一聊天室，專案只用來篩選過往訊息，見 `group-chat-rooms-plan-20261225.md` 的「改版：單一聊天室」。

這是後續階段，在派工回報穩定後開始。先定下資料模型，避免日後重做。

- 群組不只一個入口，所有入口共用同一套聊天介面和同一份資料，只有外框不同：右下角的管理 Agent 面板、工作區分頁和手機。
- 右下角面板展開後的左側清單分成**群組**和**管理對話**，縮小時用選單切換，不新增另一個浮動按鈕。Bot 的一對一聊天仍在工作區分頁開啟。
- 每個專案自動有一個群組，成員是使用者、範圍包含該專案的 Bot，以及該專案的 agent。
- **大廳**彙整所有專案，worktree 是群組內的篩選。兩者都不另存一份訊息。
- 訊息記錄 ID、專案、worktree、作者、類型、內容、回覆對象、派工 ID 和時間。
- 派工紀錄是狀態的唯一來源，群組訊息只引用它。因此在 Bot 聊天和群組看到的狀態一定相同。

| 輸入 | 行為 |
|---|---|
| `@agent` | 送給該 agent。沒有執行中的 agent 時，先詢問要在哪個 worktree 啟動 |
| `@Bot` | 由 Bot 判斷並派工 |
| 回覆某則訊息 | 送給該訊息的作者 |
| 沒有對象 | 只留言。若已指定組長 Bot，則交給它 |

- Agent 只會收到指定給它的訊息和該討論串，看不到整個群組。
- Agent 忙碌時預設排隊，使用者可選擇 **Send Now** 來中斷並改送。
- 只發布派工、等待、回報、失敗和驗收，不發布工具呼叫和 terminal 輸出。
- Agent 或 Bot 寫出的 `@` 不會觸發任何人，避免無限循環。

## 聊天中的互動介面

讓 agent 在 Bot 聊天、管理對話和群組中畫出介面，而不只是文字。分成三層，依序進行。

Orca 的現況（2026-12-25 查證）：回覆中可內嵌 agent 自己寫的網頁（`::orca-visual`，只能顯示，不能回傳操作），Claude 和 Codex 聊天可顯示 MCP Apps。它的 MCP Apps 靠兩家 CLI 的專用介面取得，走 ACP 的 agent 尚未支援，補上支援的 PR 已關閉且未合併。Alera 的管理對話全部走 ACP，所以不能直接照搬。

**第一層：Alera 原生卡片。** Alera MCP 新增 `alera.show_ui`，agent 傳入有固定格式的內容，由各 App 用自己的元件畫出。

- 第一批元件：表格、圖表、進度、清單、選項按鈕和簡單表單。
- Classic、GPUI 和手機共用同一份格式，各自用設計系統繪製，不需要網頁元件。不認識的元件顯示附帶的純文字。
- 每張卡片有固定 ID。Agent 可在後續回合更新同一張卡片，使用者的選擇以結構化資料送回。Orca 目前只有這項功能的提案。
- 按鈕和表單的結果以使用者訊息送回同一個對話，並標明來自哪張卡片。它不能代替核准，也不能直接執行 Alera 的動作。
- 卡片存在對話紀錄中，可重新開啟。內容大小和元件數量有上限。
- 派工卡片使用同一個卡片外框，但狀態只來自 Host 的派工紀錄，agent 不能自行畫出或修改。

**第二層：內嵌網頁。** 參考 Orca 的 inline visuals，讓 agent 用自己寫的單頁 HTML 畫圖表、示意圖和介面草稿。

- 在沙箱中執行，禁止連線、子框架和表單送出。Orca 允許固定的幾個 CDN，Alera 第一版不允許，內容必須自帶。
- 需要網頁元件。Classic 和手機要選定套件，GPUI 目前刻意不含 WebView，第一版顯示附帶文字和「在瀏覽器開啟」。
- 可用設定關閉。

**第三層：MCP Apps。** 顯示第三方 MCP server 提供的介面，採用公開標準：工具以 `_meta.ui.resourceUri` 指向 `ui://` 資源，內容是在沙箱中執行的 HTML。

- Claude 和 Codex 使用原生連線（見「Agent 連線方式」），直接向 agent 取得介面和工具結果。其他 ACP agent 之後再由 Alera Host 代理第三方 MCP server，代理前只顯示文字。
- 聊天保存當時的介面和結果，agent 結束後仍可開啟，單一快照有大小上限。
- 只開放該介面宣告而且使用者同意的網域，不允許 localhost。它不能讀取 Alera 的檔案、憑證或其他對話。
- 介面要求呼叫工具時，除了標示為唯讀的工具，都要使用者確認。結果不明時不自動重試。

## Agent 連線方式

使用者決定：agent 有原生介面時優先使用，沒有才走 ACP，**前提是不違反原廠條款**。2026-12-25 在本機查證的技術支援：

| Agent | 連線 | 查證結果 |
|---|---|---|
| Codex | `codex app-server`（JSON-RPC） | 0.178.0 的協定包含 `mcpServer/resource/read`、`mcpServer/tool/call`、`thread/fork` 和各種核准要求 |
| Claude | `claude` 的 `stream-json` 雙向模式 | 2.1.358 支援輸入、輸出和權限詢問。Claude Agent SDK 也是控制同一個 CLI，Host 以 Rust 直接連接，不加入 Node 執行環境 |
| 其他 | ACP | 不變 |

- 聊天介面、派工、排程、喚醒和核准只依賴 Host 的共同介面，不直接依賴連線方式。
- 先抽出共同介面，再接 Codex，最後接 Claude。每一步的既有行為和測試都要維持。
- 原生連線不可用或版本過舊時，沿用 ACP，並在設定中顯示目前使用哪一種。同一個對話不會在中途切換。
- 動工前要驗證：既有 ACP 對話能否以原生方式繼續、Claude 的權限詢問格式，以及 Alera MCP 的注入方式。不能繼續的舊對話維持 ACP。
- 原生連線由 CLI 自己處理登入，Alera 不讀取或保存憑證。
- 已實作（2026-12-26）。舊對話維持 ACP，新對話在程式夠新時使用原生連線；在設定中填寫介接器路徑，可讓新對話留在 ACP。細節見 [`management-agent-acp.md`](management-agent-acp.md)。

### 原廠條款

使用者決定：所有請求都由使用者自己安裝、自己登入的官方 `claude` 和 `codex` 執行，Alera 不直接呼叫模型 API，也不取用它們的登入憑證去呼叫。

2026-12-25 查閱官方文件的結果。這是開發判斷，不是法律意見，條款可能變動，動工前要重新確認。

| 原廠 | 文件內容 | 目前處理 |
|---|---|---|
| Anthropic | 使用 Agent SDK 的產品應採用 API key，未經核准不得在產品中提供 claude.ai 登入或訂閱額度，也不得代使用者以訂閱憑證轉送請求。使用者可以自行登入未修改的 Claude Code | 只啟動使用者安裝的官方 `claude`，沿用它自己的登入。由第三方桌面 App 控制它並使用訂閱是否允許，文件沒有明說，列為已知風險 |
| OpenAI | app-server 登入從未允許用於商業或代管服務。已有的本機或開源 App 可以繼續使用，但建議改用 Sign in with ChatGPT | 只啟動使用者安裝的官方 `codex app-server`，沿用它自己的登入。Alera 若改為商業或代管服務，必須重新確認 |

2026-12-26 動工前重新確認，結論不變：

- Anthropic：第三方不得提供 claude.ai 登入、不得以使用者的訂閱憑證轉送請求、不得收集或保存憑證，也不得修改程式。條款同時說明，這不妨礙使用者以自己的訂閱登入未修改的 Claude Code。文件也記載以 `-p` 子行程執行 CLI。由第三方程式控制並使用訂閱仍沒有明說，維持為已知風險。
- OpenAI：app-server 文件（現址為 `learn.chatgpt.com/docs/app-server`，只讀到摘要）要求以 `clientInfo.name` 標示用戶端，沒有明確允許或禁止第三方本機用戶端。

- 換成 ACP 不會改變條款。`claude-agent-acp` 同樣以 Agent SDK 控制 Claude，因此**現有**管理對話以訂閱登入使用時，也有同樣的疑問。
- 自動喚醒和排程屬於自動化使用，原廠可能與互動使用分開看待。維持每日上限，並可由使用者關閉。
- 不修改 CLI、不偽裝成原廠用戶端、不保存或轉送登入憑證，連線時據實標示為 Alera。
- 產品名稱和標誌不使用原廠品牌，也不暗示由原廠製作或背書。
- 設定中要顯示目前使用的登入類型，讓使用者知道費用由哪裡計算。

## Host 資料與 API

新增資料表，名稱可在實作時調整：

- `botPolicies`：每個 Bot 的範圍、上限和 revision。
- `botGoals`：目標欄位、所屬 Bot 和聊天、revision。
- `botAssignments`：派工欄位、worker 識別、狀態、最後回報，以及核准動作 ID。核准動作 ID 必須唯一，防止重複啟動。
- `botWakes`：事件、目標聊天、狀態（`queued`、`sending`、`delivered`、`uncertain`）。每項派工的每個回合只能有一筆。

新增 RPC，沿用 `managementAgent.` 前綴：`botWork`（讀取目標、派工和政策）、`saveBotPolicy`、`saveBotGoal`、`setBotGoalState`、`acceptAssignment`、`stopAssignment`。寫入使用 `expectedRevision`。

變更時廣播 `botWorkChanged`，只帶 Bot ID，不帶任務文字。新能力以 `botWorkV1` 宣告。以上都是附加功能，**不得**提高 terminal-host 或 mobile 協定版本。App 連到沒有此能力的舊 Host 時，隱藏新介面並維持現有 Bot 功能。

資料保留：進行中的紀錄永遠保留。已結束的派工保留 90 天，每個 Bot 最多 500 筆，清除後不影響 worktree 或對話。日誌不得包含任務、目標或回報文字。

## 失敗與復原

| 情況 | 行為 |
|---|---|
| Host 重啟 | 比對仍在執行的 session，符合的繼續追蹤，其他標為 `lost` 並排入喚醒 |
| 喚醒在 `sending` 時中斷 | 標為 `uncertain`，不重送，顯示需要使用者處理 |
| 啟動中途中斷 | 以核准動作 ID 查詢既有 receipt，查不到則標為 `uncertain` |
| Bot 更換 agent | 目標和派工不變，下一次喚醒由新 agent 處理 |
| Bot 被封存 | 目標暫停，停止喚醒，worker 繼續執行並可在原分頁查看 |
| Worktree 被刪除 | 派工保留為歷史紀錄，**View Diff** 停用 |
| Profile 的 Hook 已關閉或不支援 | 派工前警告無法自動回報，且不能由目標自動推進使用 |

有執行中的派工或待送喚醒時，Host 不因閒置而自動結束。

## 實作階段

每個階段都能單獨使用和發布。

**前置：Bots 併入 `main`。** 目前該分支仍有未提交的聊天介面修改，另一個 worktree 也在改 Bot 分頁。介面工作需等它們穩定。

**階段一：派工紀錄與回報喚醒**

- [ ] `botAssignments`、`botWakes` 和狀態轉換
- [ ] 將 `propose_worker` 連到派工紀錄
- [ ] Hook 事件對應、去重和 Host 重啟復原
- [ ] 喚醒佇列、合併與傳送
- [ ] 政策的 worker 數、每日喚醒和連續失敗上限
- [ ] 派工卡片（Classic、GPUI）

完成標準：Bot 派出一項工作，關閉所有 App 視窗，worker 結束後 Bot 自動產生一個後續回合。

**階段二：目標與新 worktree**

- [ ] `botGoals`、目標列和狀態控制
- [ ] 可派專案與 profile 的範圍檢查
- [ ] `newWorktree` 派工
- [ ] 更新 Bot 指示文字，取代目前要求自行讀取 terminal 的做法
- [ ] 手機查看、回覆、暫停和驗收

完成標準：Bot 對一個真實目標連續完成至少三項派工，中間遇到一個問題並正確停下等待使用者。

**階段三：群組聊天室**

- [ ] 訊息儲存、專案群組、大廳和 worktree 篩選
- [ ] `@` 派工、討論串、排隊與未讀
- [ ] 組長 Bot

**階段四：主動建議**

- [ ] CI 和 PR 事件
- [ ] 背景巡查，只產生建議，不派工

階段四的背景巡查必須真的唯讀。只移除 Alera 的寫入工具並不足夠，還要確認各 agent 能以唯讀模式執行。做不到的 agent 不提供此功能。

**階段一之後：原生連線**

- [x] 動工前重新確認原廠條款
- [x] 從 `management_agent.rs` 抽出不含協定的連線介面
- [x] Codex app-server
- [x] Claude stream-json

**階段五：聊天中的互動介面**

- [ ] 原生卡片的格式、Host 儲存和三個 App 的繪製
- [ ] 內嵌網頁的沙箱和網頁元件
- [ ] Claude 和 Codex 的 MCP Apps 快照、網域同意和工具確認

原生卡片不依賴群組，可在階段一完成後提前進行。

## 測試

- **Rust 單元測試**：所有狀態轉換、重複和錯誤 session 的事件、子 agent 事件、合併、上限、政策範圍，以及重啟時每個中斷點。
- **Host 整合測試**：以假的 ACP adapter 和 Hook 事件走完派工、回報、喚醒和驗收，並確認同一事件不會產生兩個回合。
- **相容性**：新 App 連舊 Host、舊 App 對新 Host 存 Bot 後政策仍存在、舊資料庫升級。
- **介面測試**：Classic 和 GPUI 的派工卡片、目標列、**Needs You**，以及舊 Host 時的隱藏行為。
- **真實驗證**：Claude 和 Codex 各跑一次完整流程，在 Windows 上包含 App 關閉和 Host 重啟。測試須隔離真實的 `~/.claude`、`~/.codex` 和 `~/.gemini` 設定，因為只換資料夾並不能保護它們。

## 待確認

以下都有預設值，不會擋住階段一：

| 問題 | 預設 |
|---|---|
| 每日 30 次喚醒、同時 2 個 worker 是否合適？ | 先採用，階段二驗證後調整 |
| Bot 可否自行驗收派工？ | 可以，但必須附依據，並顯示是誰驗收的 |
| 群組中沒有 `@` 的訊息是否交給組長？ | 有指定組長時是，否則只留言 |

## 參考

- [Anthropic：Claude Code 條款與合規](https://code.claude.com/docs/en/legal-and-compliance)
- [Anthropic：Agent SDK](https://code.claude.com/docs/en/agent-sdk/overview)
- [OpenAI：Codex app-server](https://developers.openai.com/codex/app-server)
- [OpenAI：Introducing dots](https://openai.com/index/introducing-dots/)
- [OpenAI：Dots 隱私與安全 FAQ](http://help.openai.com/articles/20001529)
- [MCP Apps 規格](https://modelcontextprotocol.io/seps/1865-mcp-apps-interactive-user-interfaces-for-mcp)
- [Orca：Chat UI 與 inline visuals](https://github.com/stablyai/orca/blob/HEAD/docs/site/content/docs/agents/native-chat.mdx)
- [Orca：ACP agent 的 MCP Apps（未合併）](https://github.com/stablyai/orca/pull/74040)
- [Orca：有狀態互動元件的提案](https://github.com/stablyai/orca/issues/56258)
- [Orca：Bots](https://github.com/stablyai/orca/blob/HEAD/docs/site/content/docs/bots/index.mdx)
- [Orca：Agents feed](https://github.com/stablyai/orca/blob/HEAD/docs/site/content/docs/activity.mdx)
