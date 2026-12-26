# 群組聊天室：實作計畫

狀態：實作中，分支 `feat/group-chat-rooms-20261225`。規格見 `bot-goals-and-dispatch-spec-20261225.md` 的「群組聊天室」。

## 改版：單一聊天室

使用者決定改成一個大聊天室，對話、派工、回報和引用都在裡面，專案只用來篩選過往訊息。這一節取代下文中「群組就是專案」、大廳，以及每個 Bot 在每個群組各有一個對話的設計。

- [x] 訊息可以不屬於任何專案，舊的專案群組合併成一個聊天室，舊訊息保留
- [x] 每個 Bot 只有一個聊天室對話；舊對話仍會貼出尚未完成的回報
- [x] Bot 對 worker 回報的回應引用該則回報
- [x] 篩選不影響 `@` 名單和正在輸入的文字
- [x] `#` 指定訊息屬於哪個專案，不受目前篩選影響；worker 固定屬於工作所在的專案
- [x] Classic、GPUI 和手機使用相同的畫面

## 範圍

完成標準：使用者在專案群組寫 `@Bot` 或 `@worker`，對方收到並回覆在同一個討論串。派工、等待、回報和驗收也出現在群組。關閉 App 不影響送達。

與規格的差異：

- Bot 目前沒有專案範圍設定（屬於階段二），因此每個群組都能 `@` 任何未封存的 Bot。
- `@worker` 只能選派工紀錄中仍可接續的 worker，或以 Agent profile 啟動新的 worker。在 Alera 其他地方自行開啟的 agent 不在清單中。
- 使用者從群組啟動的 worker 只向使用者回報，不喚醒任何 Bot，也不受每個 Bot 兩個 worker 的上限和連續失敗暫停的限制。同一個 worktree 同時只有一個 worker 的規則仍然適用。
- **Send Now** 先送出 agent 自己的中斷鍵，1.5 秒後輸入訊息，不等 agent 回報空閒，因為不是每個 agent 都會回報中斷。
- 手機可以讀寫訊息、啟動 worker 和使用 **Send Now**，但不能驗收結果或停止 worker。這沿用先前「工作由桌面決定」的規則。

## 設計

- 群組就是專案，沒有另外的群組紀錄。大廳是所有專案訊息的合併，worktree 是篩選。
- 每個 Bot 在每個群組有一個專用對話。Bot 的每個群組回合結束後，Host 將最後一段回答貼到群組，並連回觸發它的訊息。由派工回報喚醒的回合也一樣。
- 每個專用對話記住已貼到哪一筆歷史。貼文和這個位置在同一個交易中寫入，重啟後不會重複或遺漏。
- 派工事件和狀態變更在同一個交易中寫入群組。群組保存當時的回報文字，目前狀態永遠由派工紀錄讀取。
- 訊息送出前先標為 `sending`。Host 在送出途中結束時標為 `uncertain`，不重送。
- Bot 只收到指定給它的訊息和該討論串，worker 只收到訊息本身。回報和其他人的文字標為未驗證資料。
- Bot 和 worker 寫的 `@` 只是文字，不會觸發任何人。

| 訊息狀態 | 意義 |
|---|---|
| `queued` | 等待對方空閒，可以取消 |
| `sending` | 正在送出 |
| `answering` | Bot 正在處理 |
| `delivered` | Worker 已收到 |
| `answered` | 對方已回覆 |
| `failed` | 沒有送達，可以重試 |
| `interrupted` | 已送達，但沒有完成回覆 |
| `uncertain` | 不知道是否送達，不會重送 |
| `cancelled` | 使用者取消 |

RPC（`managementAgent.` 前綴，能力 `roomsV1`）：`rooms`、`roomMessages`、`postRoomMessage`、`cancelRoomMessage`、`retryRoomMessage`、`startRoomWorker`、`sendRoomMessageNow`、`markRoomRead`、`setRoomLead`、`saveRoomLead`。組長只有一個：`rooms` 的 `room.lead` 是它的設定，`saveRoomLead` 建立或修改它（名稱、預設指令、Agent、派工前先問）。更換 Agent 時對話、記憶與派工不變，聊天室留下一行紀錄。`postRoomMessage` 的 `note: true` 只記下訊息，不通知任何人。`setRoomLead` 只留給舊版 App。變更時廣播 `roomsChanged`，只帶專案 ID。協定版本不變。

## 任務

- [x] R1 儲存：訊息、已讀、組長、專用對話，以及派工事件
- [x] R2 Host：RPC、送給 Bot、貼回答案、重啟復原
- [x] R3 Host：送給 worker、排隊與確認
- [x] R4 Classic：右下角面板的群組清單、聊天畫面、`@` 選單
- [x] R5 GPUI：相同的畫面
- [x] R6 手機與工作區分頁入口
- [x] R7 從群組啟動 agent、**Send Now**
- [x] R8 以真實 Claude 和 Codex 驗證，更新說明文件
