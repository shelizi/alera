# Agent 動態清單規格

狀態：Host、Classic、GPUI 和手機（A1 到 A6）已實作，尚未發布。GPUI 和手機的畫面還沒有在實際裝置上看過，跨平台驗證（A7）未完成。

日期：2026-12-26。基準：`main`（`3122324dd`）。參考 Orca `f49f68dedd` 的 Agents feed 和 Activity 收件匣，只參考做法，不複製程式碼。

## 摘要

一個清單列出所有專案中的 agent，包括使用者直接在終端機開啟、沒有經過派工的 agent。使用者一眼看出誰在等自己、誰剛做完、誰還在跑，點一下就到該終端機。

群組聊天室維持原樣，負責對話和派工。直接開啟的 agent 不貼進群組，因為每個回合都貼一則會洗掉對話。使用者個別按了 **Add to Chat** 的除外，沒有一次全部納入的設定。

## 現況與缺口

| 能力 | 目前 | 缺口 |
|---|---|---|
| 目前狀態 | Host 的 `AgentPresenceRegistry` 有每個終端機的狀態、開始時間、prompt、最後回覆和是否中斷 | 只在記憶體中，也只有最新一筆，Host 重啟後消失 |
| 即時更新 | `agentPresence.list` 和 `agentPresenceChanged` | 無 |
| 未讀 | `workbench_tab_acknowledgements.dart` 記住看過的完成 | 只存在這個 App 的這次執行，重開後又變成未讀，手機也看不到 |
| 跨專案總覽 | Classic 已有 **Global Agents** 看板，直接開啟的 agent 也在其中 | 只有即時狀態：agent 結束後就消失，也沒有未讀、清除和依時間排列的清單 |
| 跳轉 | 系統通知已能開啟對應的 workspace 和 tab | 無，可重用 |
| 派工進度 | 群組聊天室和 Bot 對話 | 不含直接開啟的 agent |

## 目標與非目標

成功條件：

- 直接開啟、由 Bot 派出和從群組啟動的 agent 都在同一個清單，每個終端機分頁一列。
- 沒有 App 開著時完成的回合，下次開啟仍顯示為未讀。
- 在一個視窗讀過或清除後，連到同一個 Host 的其他視窗和手機同步。
- Agent 又開始工作時，尚未讀過的上一個結果不會消失。

第一版不做：

- 在清單中直接回覆 agent。點擊後在終端機處理。
- 每個 agent 的完整歷史。對話歷史已有自己的功能。
- 新 worktree 建立事件。
- Bot 一對一對話的回覆。
- 沒有 Hook 狀態的 agent。只靠程序偵測無法知道它是否做完，不能假裝知道。

## 畫面

清單是現有 **Global Agents** 頁面的一種檢視，不是另一個頁面。Host 支援時預設顯示清單，標題列可切換回看板，選擇保留到 App 關閉。Sidebar 的按鈕顯示數量：等待使用者的 agent，加上有未讀結果的 agent。

依狀態分成三組，空的組不顯示：

| 組別 | 內容 | 排序 |
|---|---|---|
| **Needs You** | `waiting`、`blocked` | 最近發生的在前 |
| **Finished** | `done`，包含被中斷的回合 | 最近發生的在前 |
| **Working** | `working` | 最近開始的在前 |

需要使用者的排在最前面。這和 Orca 把執行中置頂不同，但和 Alera sidebar 現有的 `AgentAttentionClass` 順序一致。

每一列顯示 agent 圖示、分頁標題、專案和 worktree、狀態、經過時間，以及一行內容預覽。結束的列預覽最後回覆，其他的列預覽 prompt。派工的 worker 另外標示 **Assigned**，被中斷的回合標示 **Interrupted**。沒有「已驗收」的標示，驗收只在群組和 Bot 對話中顯示。

操作：

- 點擊：開啟該 workspace 和分頁，並標為已讀。
- 右鍵或列尾的 **More Actions**：**Mark as Read**、**Mark as Unread**、**Clear**。
- 同一個選單的 **Add to Chat** 和 **Remove from Chat**：把這個 agent 納入群組聊天室或取消。已納入的列標示 **In the Chat**。Host 不支援、agent 沒有狀態回報或手機沒有操作權限時不顯示。
- 標題列：專案篩選、**Unread Only**、搜尋、**Mark All as Read**、**Clear Finished**。兩個批次操作只影響篩選後的列。
- 仍在等使用者的項目不能清除，因為清除會藏起未回答的問題。
- 清除後，該 agent 開始新的回合就會再出現。清除不會關閉終端機。

## 未讀規則

- 只有完成的回合會產生未讀。`waiting` 和 `blocked` 直接取自即時狀態，不保存成未讀：使用者在終端機回答後它自然消失，保存下來反而會留下過時的標記。
- 未讀的判斷是「完成時間晚於已讀時間」，不逐筆標記。
- 使用者正在看該終端機分頁時視為已讀，沿用目前分頁的行為。
- 被使用者中斷的回合不算未讀，因為是使用者自己停的。
- Bot 派出的 worker 會列出，但完成時不算未讀，因為 Bot 會先處理。等待輸入時仍在 **Needs You**。
- 使用者從群組啟動的 worker 照一般 agent 計算。
- 子 agent 的結束事件不更新主 agent 的列，沿用現有 Hook 規則。

## 設計

**Host 持有清單。** 只有 Host 在沒有 App 時仍會收到 Hook，也只有它能讓桌面和手機看到同一份已讀狀態。Orca 由畫面端從狀態計算事件，Alera 不照搬這一點。

**目前狀態只有一個來源。** 清單的目前狀態從 `AgentPresenceRegistry` 讀取。資料庫只保存 registry 沒有的：最近一次完成的回合，以及已讀和清除時間。

新資料表 `agentActivity`，每個分頁一筆：

| 欄位 | 內容 |
|---|---|
| `tabId` | 主鍵，分頁刪除時一併刪除 |
| `sessionId`、`agentType` | 用來辨識。workspace 由分頁得知，不重複保存 |
| `finishedAt` | 回合完成的時間，1970 年起的微秒數，和即時狀態的開始時間完全相同 |
| `interrupted` | 該回合是否被中斷 |
| `preview` | 最後回覆或 prompt 的開頭 |
| `readAt`、`clearedAt` | 已讀和清除到哪一個完成時間 |

- 只在有新的回合完成時寫入。工具呼叫頻繁，不能每個 Hook 都寫資料庫。
- `readAt` 和 `clearedAt` 只能往前，兩個裝置以任何順序回報都得到相同結果。**Mark as Unread** 是唯一例外，並帶上預期的 `finishedAt`，避免覆蓋較新的狀態。
- 寫入失敗只記錄，不影響 agent 狀態、通知或派工。
- Host 重啟後，沒有存活終端機的列只保留最近一次結果，不得顯示為執行中。
- 內容預覽可能含敏感文字，只存在本機資料庫，不得寫入紀錄檔或推播。

RPC：`agentActivity.list`、`agentActivity.markRead`、`agentActivity.markUnread`、`agentActivity.clear`。變更時廣播 `agentActivityChanged`，只帶受影響的 `tabId`，空內容代表全部重讀。能力名稱 `agentActivityV1`，手機為 `mobileAgentActivityV1`。手機可以呼叫全部四個 RPC。全部是附加功能，不改變協定版本。連到舊 Host 時只顯示原本的看板，沒有數量。

手機的 Agents 頁在清單下方另有「其他終端機」，列出一般終端機與沒有回報狀態的 Agent，預設收合，展開或搜尋時才讀取。舊 Host 的看板下方也有同一組。

App 端以現有的 `agentPresenceChanged` 更新執行中狀態，不輪詢。GPUI 是例外：它的事件管道只在有終端機連線時存在，所以清單經由 `native-management-bridge` 讀取，頁面開著時每 3 秒、關著時每 10 秒一次，並在 agent 狀態改變後立即再讀。因此其他裝置上的已讀最多晚這段時間才出現。清單使用虛擬捲動，經過時間共用一個每分鐘的計時器，只在清單開啟時執行。

分頁列和 sidebar 現有的已讀狀態改讀同一份資料，否則同一個 agent 會在兩處顯示不同的未讀狀態。連到舊 Host 時保留目前的本機行為。

各平台的差異：

- GPUI 只能開啟仍在執行的終端機。已結束的 agent 改為開啟它的 Worktree，並說明原因。
- 手機在顯示某個終端機分頁時就把該回合標為已讀，不論從哪個頁面進入。App 在背景或分頁被其他頁面蓋住時不會標記。
- 手機的清單可以切換到原本的 Agent Dashboard，該處保留引導、釘選、中斷和批次操作，並使用同一份已讀狀態。

## 任務

- [x] A1 儲存：資料表、狀態寫入、已讀和清除、分頁刪除
- [x] A2 Host：RPC、廣播、能力、Bot worker 規則
- [x] A3 Classic：狀態擁有者、清單畫面、入口和未讀數、翻譯
- [x] A4 Classic：分頁列和 sidebar 改用同一份已讀狀態
- [x] A5 GPUI：相同的畫面
- [x] A6 手機：清單和已讀同步
- [ ] A7 文件與跨平台驗證

A1 到 A4 可以先單獨發布。

## 測試

- 儲存：相同狀態重複到達只寫一次；較舊的已讀時間不會蓋過較新的；舊資料庫能升級。
- 未讀：完成後又開始工作仍為未讀；清除後有新狀態會再出現；等待中的項目不能清除。
- 來源：直接開啟的 agent 會出現，而且不會貼進群組；Bot 的 worker 完成時不算未讀。
- 重啟：沒有 App 時完成的回合，Host 重啟後仍為未讀，而且不顯示為執行中。
- 相容：新 App 連到舊 Host 時維持看板，舊 App 連到新 Host 時行為不變。
- 畫面：篩選、清除、開啟、看板切換，以及 200 列時的捲動。
- Host 測試使用 `--features isolated-host-conformance` 和 `ALERA_TEST_ISOLATED_HOST=1`，不得動到使用者的 agent 設定。

## 已採用的預設

| 問題 | 預設 |
|---|---|
| 是否併入群組聊天室 | 否，併入現有的 **Global Agents** 頁面 |
| 派工的 worker 是否列出 | 是，標示 **Assigned** |
| 哪一組在最前面 | **Needs You** |
| 關閉分頁後是否保留 | 否，跟著分頁刪除 |
| 能否直接回覆 | 第一版不能 |

## 參考

- [Orca：Agents feed](https://github.com/stablyai/orca/blob/f49f68dedd665fbff0677e54ec7eae9b8805ff39/docs/site/content/docs/activity.mdx)
- [Orca：activity 原始碼](https://github.com/stablyai/orca/tree/f49f68dedd665fbff0677e54ec7eae9b8805ff39/src/renderer/src/components/activity)
- `bot-goals-and-dispatch-spec-20261225.md`、`group-chat-rooms-plan-20261225.md`、`management-agent-acp.md`
