# Alera 重構盤點（2026-12-29）

基準：`main` ea483db09。這次只盤點，沒有改程式，也沒有編譯或跑整套測試。第 11 項是之後加上的，有自己的基準和條件。

標示：**已實測** 是有實驗、工具輸出或 CI 紀錄；**看程式確認** 是流程已逐行讀過；**推測** 是還沒量過。工作量：小 = 幾個檔案；中 = 一個模組；大 = 要分多批。

## 總覽

| 範圍 | 手寫檔案 | 行數 | 超過 500 行的檔案 |
| --- | ---: | ---: | ---: |
| 經典版 `lib/` | 1,358 | 248,529 | 89 |
| 共用套件 `packages/`（含測試） | 155 | 46,885 | 16 |
| 手機 `mobile/lib` | 557 | 149,464 | 67 |
| 網頁 `web_app/`（含測試） | 254 | 36,895 | 4 |
| GPUI `desktop_gpui/`（含測試） | 527 | 279,617 | 156 |
| Host 和 CLI `rust/alera-cli/src`（含測試） | 789 | 279,033 | 139 |
| `rust/alera-core/src`（含測試） | 211 | 73,975 | 42 |
| 原生橋接 `rust/src`（含測試） | 95 | 36,776 | 20 |

逐字重複不多：用連續 12 行相同的方式掃描，Dart 約 3,300 行、Rust 約 3,200 行。因此主要問題不是複製貼上，而是檢查沒在跑、單一類別太大，以及同一份清單要手動改好幾處。

## 最值得先做的 10 項

### 1. 讓自動檢查重新運作

- 證據（已實測）：
  - fork 的 `PR Checks` 最後一次執行是 2026-11-05，之後到現在有 2,159 個 commit。原因是 `.github/workflows/pr.yml` 只在 PR 或手動時執行，而 fork 現在直接合併進 main。
  - Rust 測試在 Linux 和 macOS 無法編譯：`rust/alera-cli/tests/terminal_host_test_platform/mod.rs:106` 用 `if cfg!(windows) { shell() }`，但 `shell()`（第 24 行）只存在於 Windows。`cfg!` 不會把那段程式拿掉，要改用 `#[cfg]`。`Warm CI caches` 在 2026-12-28 因此失敗，上次成功是 2026-09-28。
  - GPUI 的無畫面測試在 HEAD 失敗：Ubuntu 16 個、Windows 15 個。看得到的錯誤多數是「Configure Git user.name/user.email」，測試靠電腦上的 Git 設定才會過。Ubuntu 另有 `quick_open_path.rs:156` 一個不同的失敗，原因未查。macOS 那次被取消，沒有結果。
  - `dart tool/quality/agent_extension_guard.dart` 目前失敗，多出 3 個未登記的檔案：`agent_status_providers.dart`、`claude_code_message_store.dart`、`ai_assist_pane.dart`。
  - 格式：Rust 283 個、GPUI 388 個、Dart 78 個檔案不符。
  - 即使 `PR Checks` 有跑，也不含 `packages/alera_management_ui` 的 292 個測試和 `web_app` 的 183 個測試（`pr.yml:113` 只列 `alera_configuration`）。GPUI 的 604 個畫面層測試只檢查能不能編譯，沒有執行。
- 影響：目前發布流程只跑手機測試和 `alera-core` 的 `workspace_files` 測試。後面每一項重構都缺安全網。
- 做法：先修 `shell()`、GPUI 測試自帶 Git 身分、處理 3 個登記項；再讓檢查在推送 main 時執行，並補上兩個漏掉的套件。格式化單獨一個 commit，挑沒有其他分支在改的時候做。
- 工作量：中。風險：低，但格式化會和所有進行中的分支衝突。測試保護：不改產品行為。

### 2. 經典版連上 Host 後自動載入 Bot 清單

狀態：已修正（分支 `fix/bot-list-and-busy-store-20261229`）。以下是修正前的情況。

- 證據（看程式確認）：`management_bots_pane.dart:146` 只在開啟時呼叫一次 `load()`。之後每 4 秒的計時（217 行）和回到視窗（231 行）都呼叫 `refresh()`，但 `management_bots_controller.dart` 的 `refresh()` 在 `!_loaded` 時直接返回。所以第一次失敗後不會自己恢復，只能按重試（732 行）。
- 手機（`mobile_bots_screen.dart:106`）和網頁（`open_chats.dart:30`）都已寫成 `loaded ? refresh() : load()`，只有經典版漏掉。
- 做法：把這個判斷放進共用的 controller，三邊都用它；經典版另外監聽 Host 連線事件，立即載入。自動重試不要反覆清掉再跳出錯誤訊息。
- 工作量：小。風險：低。測試保護：不足，要補「第一次失敗、之後恢復」的測試。

### 3. 資料庫忙碌時不要立刻失敗

狀態：先讀後寫的交易已修正（同一分支）。盤點漏列的 `retire_removed_features`（Host 啟動時執行）和 `migrate_legacy_orchestration_schema` 也一起改了。`mcp_tab_index.rs` 用的是單一連線的記憶體資料庫，沒有別人會搶鎖，所以不改。64 處手寫的 `BEGIN IMMEDIATE` 還沒有改用共用函式。以下是修正前的情況。

- 證據（已實測）：`rust/alera-core/src/runtime/store.rs:1362` 的 `upsert_workspace_tab` 用一般交易先讀後寫。暫存資料庫實驗中，別人持有寫入鎖 300 ms 時，這種寫法約 10 ms 就回報 `database is locked`；`BEGIN IMMEDIATE` 等到鎖放開後成功（324 ms）。15 秒的等待設定對前者無效。
- 同樣先讀後寫的地方：`store.rs` 716、931、1174、1721、1732、1801；`orchestration_dispatch_store.rs` 343、560、721、958、1021；`orchestration_task_store.rs` 450、657、731；`orchestration_run_store.rs` 70；`orchestration_stall_store.rs` 22；`store_tab_transfer.rs` 118、410、536；`agent_profile_launch_receipt_store.rs` 21；`schema_migrations.rs` 42；`mcp_tab_index.rs` 81；`agent_session_history_fts.rs` 425。
- 做法：仿照 `history_store.rs:244` 已有的 `begin_write()`，在 `RuntimeStore` 加一個共用函式，64 處手寫的 `begin_with("BEGIN IMMEDIATE")` 之後也改用它。唯讀交易維持原樣。
- 工作量：小到中。風險：低；要確認交易裡沒有慢的外部工作，也沒有在交易內再借第二條連線。測試保護：現有 `store_lock_contention_tests.rs` 只測直接寫入，沒測先讀後寫，要補。

### 4. Host 能力清單只留一份

狀態：已完成（分支 `refactor/host-capabilities-20261229`）。以下的證據是修改前的情況。

- 結果：清單現在只有一份，在 `rust/alera-cli/src/terminal_host/host_capabilities.rs`，每一項標明寫在兩處、只在控制檔或只在狀態回應。兩處的名稱和順序都和修改前相同（控制檔 53 項、狀態回應 57 項），由 `host_status_tests.rs` 用寫死的名稱固定。新增能力時要改清單，也要改這份測試。
- 6 項差異逐一查過讀取的程式，都不補：

| 能力 | 只在 | 誰在讀 | 不補的理由 |
| --- | --- | --- | --- |
| `binaryFrames` | 控制檔 | 經典版讀控制檔，手機讀自己的清單 | 用戶端在送出 `hello` 前就要知道，那時還問不到狀態 |
| `codexResetCreditsV1` | 狀態回應 | 手機讀 `MOBILE_HELLO_CAPABILITIES` | 本機沒有程式讀它 |
| `mobilePromptImageUploadV1` | 狀態回應 | 手機讀 `MOBILE_HELLO_CAPABILITIES` | 本機沒有程式讀它 |
| `orchestrationAgentProfileRevisionsV1` | 狀態回應 | 經典版和 CLI 在修改設定檔前讀狀態 | 讀取的地方正確 |
| `shellEnvironmentReloadV1` | 狀態回應 | 沒有 | 沒有程式讀它 |
| `hostDiagnosticsLogsV1` | 狀態回應 | 沒有，經典版直接看 `logDirectory` | `logDirectory` 也在狀態回應裡 |

- 沒有功能因為這些差異受害。手機的 `MOBILE_HELLO_CAPABILITIES` 是另一份清單，內容本來就不同，這次沒有合併。
- 證據（看程式確認）：`control_file.rs:68` 和 `server/host_status.rs:72` 各手抄一份，測試裡又抄第三份，而且已經不同：55 項對 51 項。控制檔少了 DIAGNOSTICS_LOGS、SHELL_ENVIRONMENT_RELOAD、CODEX_RESET_CREDITS、MOBILE_PROMPT_IMAGE_UPLOAD、AGENT_PROFILE_REVISIONS；狀態回應少了 BINARY_FRAMES。
- 還沒查出哪個功能因此受害；BINARY_FRAMES 只放控制檔可能是刻意的。
- 做法：一份基本清單，加上明確列出的差異。先固定現有輸出，再逐項決定差異要不要補。
- 工作量：小。風險：低，輸出不變時不影響舊版。測試保護：控制檔有；要補兩份之間的差異測試。

### 5. 刪掉經典版已經不用的 Agent 環境準備程式

狀態：已完成（分支 `refactor/unused-agent-launch-20261229`）。以下的證據是修改前的情況。

- 結果：刪除 `terminalLaunchEnvironmentFor` 和只有它在用的程式：各 Agent 的啟動資料夾準備、Codex 的 `prepareForTerminalLaunch` 和資源複製，以及 4 個只有這條路在用的原生函式。手寫的正式程式少了約 3,100 行，測試少了約 1,450 行。和 Claude 重複的 Codex 資源複製也一起消失。
- 舊 Host 不需要它：`bbbe7f1c2` 之後經典版就沒有呼叫過這個入口，連到哪一版的 Host 都一樣。
- 保留：Claude 的 `prepareForTerminalLaunch`、安裝和移除，Codex 的 `install`、`remove` 和 `status`，以及 `clearTerminalOverlays`，它會清掉舊版留下的資料夾。
- 還沒處理：Codex 的 `install` 和 `remove` 目前也沒有正式程式會執行，因為 Host 已經負責 Codex 的 Hook。要不要刪另外決定。
- 證據（看程式確認）：`agent_status_providers.dart:290` 的 `terminalLaunchEnvironmentFor` 在 `lib/` 內沒有呼叫者。它是 Codex、Copilot、Pi、Amp 等啟動準備在正式程式裡的唯一入口，這些現在由 Host 負責。測試還在保護這些舊路徑。
- 不能整批刪：Claude 的 `prepareForTerminalLaunch` 仍由 `terminal_runtime_providers.dart:89` 在「程式碼複製按鈕」開啟時使用；安裝、移除和清理也還有用。
- 做法：從入口往下找出只剩測試使用的函式，連同測試一起刪。相關檔案共 4,261 行，可刪多少要逐一追，還沒算。`claude_runtime_resources.dart` 和 `codex_runtime_resource_sync.dart` 之間約 134 行重複也會一起減少。
- 工作量：中。風險：低到中，要先確認舊 Host 不需要它。測試保護：Host 端和 Dart 端都有。

### 6. 手機的 400 ms 檢查改成共用元件

- 證據（看程式確認）：19 個檔案、25 處各自寫 `Timer.periodic` 檢查 `isCurrent()`，例如 `workspace_nested_git_tag_screen.dart:40`、`workspace_nested_git_stash_screen.dart:44`。每頁還各自重複清空狀態和關閉計時器。
- 效能（推測）：頁面疊起來時會有多個計時器同時跑，耗電影響沒有量過。
- 做法：先抽成共用 mixin 並保持 400 ms；之後再改成連線或工作區改變時通知。
- 工作量：中。風險：中，這個檢查防止對錯誤的電腦或工作區寫入，寫入前的檢查必須保留。測試保護：巢狀 Git 只有一個大測試檔 `mobile_nested_git_scope_test.dart`，要先補共用元件的測試。

### 7. 新增一個手機請求不要改那麼多地方

- 證據（已實測，Git 紀錄）：12 月以來 `mobile_gateway_surface.rs` 改了 107 次、`protocol.rs` 104 次、`request_route_policy.rs` 101 次、手機的 `runtime_client_surfaces.dart` 59 次，是最常改的一批檔案。路由函式從 `request_route_policy.rs:375` 到 1219，約 840 行。
- 做法：Host 端先用一張表列出請求名稱、路由、能力和手機可否使用，現有查詢由表產生。不要一開始就做跨語言產生器。
- 工作量：中到大。風險：中，關係到手機權限。測試保護：路由測試和 wire fixtures 不錯，遷移時要逐項比對新舊結果。

### 8. 拆開共用聊天面板

- 證據（看程式確認）：`packages/alera_management_ui/lib/alera_management_ui.dart` 有 5,816 行，其中一個 State 類別從 621 行到 5,635 行，混合輪詢、草稿、附件、設定、歷史和畫面。經典版、手機、網頁都用它。12 月以來改了 62 次。
- 效能（推測）：對話進行中每次回覆後 150 ms（手機 300 ms）再問一次，見 `_schedule()`；另外約每 2.2 秒重抓整份對話清單。網頁版的負擔已量過，見第 11 項：貴的是每次查詢後重建整個面板，不是查詢本身。
- 做法：先抽出不需要畫面的同步控制器，再抽設定頁，最後拆畫面。輪詢改成事件通知要另外做，並保留給舊 Host 的輪詢。
- 工作量：大。風險：中。測試保護：292 個測試，算好，但第 1 項完成前不會自動執行。

### 9. 逐步拆開 GPUI 的 Workbench

- 證據（看程式確認）：`desktop_gpui/src/main.rs` 有 16,996 行；`Workbench`（940 行起）有 559 個欄位，136 個檔案為它加方法；單一 `render`（12995 行起）2,757 行。它是 12 月以來最常改的檔案，122 次。
- 效能（推測）：游標閃爍、終端機輸出等更新都掛在同一個大物件上，可能每次都重算整個視窗。已有量測工具 `native_render_metrics.rs`，但沒找到留存的數字。
- 做法：先用現有工具量基準。接著每批只搬一塊自己管狀態的區域，建議順序是狀態列、右側面板、終端機格。只把函式搬到別的檔案沒有太大幫助。
- 工作量：大。風險：高，焦點、輸入法和分割畫面容易壞。測試保護：純邏輯不錯，畫面層不足。

### 10. 統一翻譯用詞和共用小元件

- 證據（已實測）：桌面和手機有 353 個相同英文原文，其中 139 個繁中譯法不同；手機和網頁 144 個中有 29 個不同。例如「關閉分頁」和「關閉頁籤」、「AI 聽寫」和「AI 語音輸入」。有些是語境不同，不能全部自動合併。
- 桌面和手機的設計元件有 17 個同名檔案，例如 `alera_message_queue.dart`、`alera_search_field.dart`、`alera_chip.dart`、`alera_dialog.dart`。尺寸和觸控行為有些是刻意不同。
- 做法：先定一份詞彙表並加檢查。元件只抽無平台差異的，例如 `review_comment_task_list.dart`、`workspace_parent_selection_order.dart`、`log_redaction.dart`、`rotating_log_sink.dart`。
- 工作量：中，可以很小批進行。風險：低。測試保護：要補詞彙檢查；網頁不能帶入 `dart:io`。

### 第 11 項：網頁版效能優化

使用者的方向：**「共用功能可以慢慢推到host」**。原因是使用者覺得網頁版「蠻占用CPU的」。這次只量測和找原因，沒有改產品程式。

結論（已實測）：CPU 主要花在畫面重畫，不是網路請求。成本大致跟每秒重畫次數走，每多畫一次約多用 1-2% 的一個核心。

條件：`383297e7d` 的 release 建置、本機測試 Host（debug 建置）和測試雲端、測試資料、Chrome 無視窗模式、60 Hz、視窗 1440x900、i5-14500、GTX 1080 Ti。量測時其他 Agent 在編譯，整台電腦負載約 45-65%。每次量 5-6 秒，CPU 是 Chrome 所有程序的合計，100% = 一個核心。括號是範圍。沒有量手機、144 Hz 螢幕、其他瀏覽器和正式站。

| 情境 | 次數 | CPU 中位數 | 每秒重畫 | 每秒送出請求 |
| --- | ---: | ---: | ---: | ---: |
| 群組聊天室閒置 | 3 | 3%（2-4） | 1 | 1.5 |
| 同上，游標在輸入框 | 3 | 6%（6） | 3 | 1.5 |
| 長對話開著，沒新訊息 | 3 | 9%（7-14） | 2 | 2.5 |
| 群組聊天室「處理中」動畫 | 3 | 23%（22-26） | 18 | 1.8 |
| 長對話處理中，還沒有輸出 | 3 | 24%（21-24） | 10 | 4.3 |
| 長對話，Agent 正在寫回覆 | 3 | 68%（60-69） | 31 | 8 |
| 長對話捲動 | 4 | 69%（62-93） | 39 | 2.5 |
| 群組聊天室捲動 | 3 | 48%（41-61） | 24 | 1.3 |
| 額度更新的轉圈，其他都閒置 | 2 | 61%、65% | 60 | 約 1 |
| 額度轉圈加「處理中」動畫 | 4 | 81%（77-82） | 60 | 約 1 |
| 終端機閒置 | 3 | 1%（1-2） | 0.3 | 1 |
| 終端機只有狀態列在動（每秒 10 次） | 4 | 9%（9-12） | 9 | 1 |
| 終端機大量輸出（約 1 MB/s） | 3 | 84%（83-90） | 58 | 1 |
| 分頁在背景：聊天、處理中、終端機大量輸出 | 各 1-2 | 0.4-2.3% | 0 | 0.1-2 |

三個問題的答案：

- 沒有變化時會不會一直重畫：閒置時不會，每秒 1-3 次。但任何一個轉圈都會讓整頁持續重畫。
- 背景分頁有沒有停：有，重畫是 0。但 `management_access.dart` 每 3 秒的權限查詢和聊天查詢沒有完全停。
- 定時查詢後是否整頁重建：是。聊天面板每次查詢都重建整個面板，內容沒變也一樣。長對話閒置時每秒重建約 1,500 個元件，處理中約 2,800 個，寫回覆時約 10,800 個。

最花時間的函式（長對話、正在寫回覆、有函式名稱的建置）：Flutter 畫一格的 `drawFrame` 占 39%，其中版面計算 `flushLayout` 24%，裡面幾乎都是重建元件；繪製 `flushPaint` 10%。解析 Markdown 約 1%，解密和處理回覆不到 1%。終端機大量輸出時：畫面 12%、解密 6%、終端機解析 6%，另有約 20% 在瀏覽器內部。

| 順序 | 原因 | 建議 | 工作量 | 單獨修或併入第 8 項 |
| --- | --- | --- | --- | --- |
| 1 | `quota_bar.dart` 的 `CircularProgressIndicator` 跟著螢幕更新率跑，每 5 分鐘自動更新一次，更新期間都在轉 | 改用現有的分段轉圈（`ManagementSpinner` 每秒 5 格）。網頁還有 21 個檔案、共用面板 4 個檔案用到 `CircularProgressIndicator`，會轉很久的一起換 | 小 | 單獨 |
| 2 | Agent 寫回覆時，文字每 50 ms 顯示一段，加上轉圈和查詢各自觸發重畫，每次又重建大量元件 | 文字、轉圈和查詢共用一個節奏（約 100 ms），只重建最後一則訊息 | 中 | 併入第 8 項 |
| 3 | 終端機有輸出就每格都畫 | 大量輸出時限制在每秒 20-30 次 | 小到中 | 單獨 |
| 4 | 聊天面板每次查詢都整個重建；對話只是「就緒」也每 450 ms 查一次 | 先做：結果沒變就不重建，就緒時改為 1.8 秒。之後改由 Host 通知變更，舊 Host 保留查詢 | 先做的小，通知的大 | 先做的可單獨，通知併入第 8 項 |
| 5 | 群組聊天室的動畫每 60 ms 一格 | 改成 120-150 ms。瀏覽器要求減少動態效果時重畫從每秒 19 次降到 3 次，CPU 少約 20 個百分點（各量 2 次，當時背景終端機有輸出） | 小 | 單獨 |
| 6 | 沒顯示的終端機分頁仍收下並處理全部輸出：在聊天頁時多用約 27 個百分點（長對話 9% 變 36%，各量 1 次） | 看不到時暫停輸出，回來再補。Host 已有這個機制 | 中 | 單獨 |
| 7 | 編譯成 JavaScript | 改用 WebAssembly 建置。只量一輪：寫回覆 68% 變 39%，處理中 22% 變 15%，捲動 69% 變 45%。需要伺服器正確送出 `.mjs`，並重測所有瀏覽器 | 中 | 單獨，先試行 |

第 8 項的假設已量過：查詢本身很便宜，貴的是每次查詢後的重建。因此第 8 項要先讓「結果沒變就不重建」，再談減少查詢次數。

可以慢慢移到 Host 的部分：對話、權限和額度的變更通知，以及未讀數、誰在工作等統計。畫面重畫留在瀏覽器，移到 Host 不會變快。

另外試了 3440x1440 的視窗，每種情境各一次，沒有看到明顯增加。

#### 權限查詢逾時

網頁隔一陣子顯示「無法驗證管理存取權限。」，原因是把「沒有回應」當成「權限被收回」。網頁的部分已修正（分支 `fix/web-access-check-20261229`）。以下是 Host 還沒改的部分。

- 證據（已實測）：平常這類小查詢約 1 ms，最久 34 ms。測試時讓另一個程式鎖住資料庫 14 秒，Host 剛好也要寫入，同時送出的小查詢就等了 13.8 秒，網頁跳出那句訊息。
- 原因（看程式確認）：Host 用同一個佇列依序處理請求，處理中會等待資料庫，寫入最多等 15 秒（`store.rs:29`），比網頁的 10 秒長。`mobile.management.access` 本身每 60 秒還會找一次已安裝的 Agent，沒有答案時每個程式最多等 3 秒，也在這個佇列裡等。
- 沒有證實：使用者實際遇到的是資料庫、Relay 還是網路。沒有讀使用中 Host 的資料。
- 建議一：權限改變時由 Host 主動通知，網頁和手機改成每 30-60 秒確認一次當備援。Host 要新增一個能力，舊 Host 維持每 3 秒。工作量：小到中，可單獨做。
- 建議二：權限查詢不排在寫入後面，改用已讀出的設定回答；找 Agent 移到背景。工作量：中。風險：中，權限撤銷必須立刻生效。
- 建議三：Host 記錄處理超過 1 秒的請求名稱，之後才能確定實際原因。目前只記錄超過 1 秒的資料庫指令（`runtime.log` 的 `slow statement`）。工作量：小，建議先做。
- 線索：測試 Host 在終端機大量輸出後，刪除舊輸出的指令（`history_store.rs` 的 `trim_output_rows`）有兩次花了 6.4 秒。沒有確認它會不會擋住其他請求。

## 其他項目

| 項目 | 證據 | 做法 | 工作量和風險 | 狀態 |
| --- | --- | --- | --- | --- |
| 工作區清單逐筆查資料庫 | `store.rs:2177-2228`，每個工作區多 5 次查詢，約 20 處會讀完整清單 | 改成幾次批次查詢 | 小、低；要補結果相同的測試 | 用 Python 記憶體資料庫模擬 100 個工作區：0.92 ms 對 0.15 ms。真正的 Host 沒量，收益可能不大 |
| 路徑規則沒有遵守 | 使用 `std::fs::canonicalize`：`managed_workspace.rs:411`、`management_agent.rs:463`、`launch_environment.rs:205`、`agent_context_agy.rs:123`、`management_action_requests.rs:991` | 改用 `dunce::canonicalize`，逐處確認比較對象 | 小、低到中 | 看程式確認；沒查出實際錯誤 |
| GPUI 沒有禁用清單 | `desktop_gpui` 沒有 `clippy.toml`，有多處直接 `Command::new`，例如 `git_merge_resolution.rs:538` | 加入相同規則，對使用者可見的程式列例外 | 小、低 | 看程式確認；是否會閃出黑視窗沒測 |
| 事件處理時直接讀檔案系統 | `management_action_requests.rs:991`、`terminal_session_requests.rs:381`、`terminal_spawn.rs:321` | 移到背景執行 | 小、中 | 推測；只有網路磁碟或慢硬碟可能有感 |
| GPUI 固定計時器 | `main.rs:12818`、12828、12892、12905，每 150 到 1500 ms 醒來 | 沒事做時停止，或改成事件 | 中、中 | 推測；要先量閒置 CPU |
| GPUI 狀態檔太大 | `git_actions.rs` 2,949 行、`runtime_bridge.rs` 非測試部分 3,020 行 | 按功能拆 | 中、低 | 看程式確認 |
| Host 的大檔 | `mobile_workspace_file_requests.rs` 非測試部分 3,094 行、`mcp.rs` 2,925 行、`store.rs` 2,447 行 | 改到哪個功能就拆哪一塊 | 中、低 | 看程式確認 |
| 手機最大畫面 | `workspace_directory_browser_screen.dart` 4,688 行 | 把批次操作和搜尋狀態抽出來 | 大、中 | 看程式確認 |
| Host 測試重複建資料 | `mobile_workspace_git_scope.rs`、`_upload.rs`、`_zip.rs`、`_entry_details.rs` 各抄一份相同的專案和工作區資料 | 一個共用測試建構函式 | 小、低 | 看程式確認 |
| 行數檢查失去作用 | 436 個檔案超過，工具只警告 | 不要追求歸零，只看新增和最常改的檔案 | 小、低 | 已實測 |
| 文件太多 | `docs/` 有 462 個檔案、15 MB；`history-session` 有 230 個 | 結案的交接文件移到封存資料夾，保留一份索引 | 小、低 | 已實測 |
| 與上游差距 | 比 `leynier/alera` 多 3,728 個 commit、少 265 個 | 大重構前先決定要不要再同步 | 需決定 | 已實測 |

不建議現在做：依行數機械式拆檔；把小型 Dart 運算搬到 Rust；重寫終端機核心。目前沒有數字支持。

## 舊文件還成不成立

| 文件 | 現在狀態 |
| --- | --- |
| `refactor-review202609120750.md` 的 P0（重啟後救回派工） | 已完成：`server_runner.rs:194` 啟動時呼叫 `recover_orphaned_dispatch_startups` |
| 同文件 P1（工作排隊上限） | 主要部分已完成：背景工作和本機請求都有上限。主收件匣仍無上限（`server_runner.rs:87`），`r1-runtime-admission-audit-20261029.md` 說明是刻意保留 |
| 同文件 P2（移除工作區） | 有預先檢查和對應測試，看起來已做；沒有逐項驗收 |
| 同文件 P3（自動啟動、Git 檢查） | 自動啟動已移到背景（`automation_autostart.rs:45`）；`coordinator_probe_drift` 這個名稱已不存在，沒有追到替代程式 |
| 同文件 P5（共用 wire 測試資料） | 已完成一批：Rust、桌面、手機都有 fixtures |
| 同文件 P6、P7（Workbench、終端機、手機分工） | 仍成立，見第 6 到 9 項 |
| `refactor-recommond.md` | 執行順序已過時，不要照做 |
| `q0-max-lines-inventory-20261029.md` | 當時 167 個超長檔、134 個違規，現在違規 436 個。逐檔追數字的做法沒有守住 |
| `rust-performance-optimization-roadmap.md` | Agent 資源、Git 狀態、完整檔案差異、診斷 ZIP 多數已完成。Git 差異逐列分頁和終端機核心仍未做，需要先量 |
| `handoff-architecture-refactor-2026-09-11.md` | 當作歷史紀錄；只核對了和上面重疊的部分 |

既有效能紀錄可沿用：終端機背景解析改用緊湊格式後，400 行輸出從 45 ms 降到 3 ms，清除並重印 2,000 行從約 900 ms 降到 20 ms 以下（`docs/performance.md`，Windows 測試環境，非安裝版）。這塊不用重做。

## 怎麼分工

1. 先做第 1 項的修復和自動執行，不含大量格式化。
2. 第 2、3、4、5 項可以平行。3 和 4 都會提高 Host 版本號，合併時只會在版本檔衝突。
3. 第 6 和 10 項可以平行，但翻譯不要和大量改手機畫面的工作同時做。

會互相衝突：

- 第 4 和 7 項都碰能力清單，先 4 後 7。
- 第 2 和 8 項都碰共用聊天套件，先 2 後 8。
- 第 3 項和「工作區清單逐筆查資料庫」都改 `store.rs`，由同一人依序做。
- 第 9 項會和任何 GPUI 新功能衝突，一次只能一個人改 `main.rs`。
- 全面格式化和所有工作衝突，單獨安排。

## 沒有做的事

- 沒有編譯或跑整套測試，也沒有連到使用中的 Host 或讀它的資料。
- 沒有量 GPUI 重繪、手機耗電，以及手機和經典版聊天輪詢的實際負擔。網頁版見第 11 項。
- 重複掃描只找逐字相同的程式，寫法不同但功能相同的不會出現。
