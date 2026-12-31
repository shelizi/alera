# Git 暫存、取消暫存與捨棄差異

## 範圍與確認方式

這份盤點只讀取經典版 `rust/src/api/git.rs`、GPUI `desktop_gpui/src/git_actions.rs`、手機 Host 的 `mobile_workspace_file_requests.rs` 與 `mobile_workspace_git_discard.rs`，並新增共用測試碼。沒有改現有功能，沒有編譯或執行測試；下表是程式碼檢查結果，不能視為執行結果。

主要入口位置：經典版 `git_stage`／`git_unstage`／`git_discard` 在 `rust/src/api/git.rs:782`、`:804`、`:826`；GPUI 的單檔與批次方法在 `desktop_gpui/src/git_actions.rs:1991`、`:2015`、`:2064`、`:2080`，追蹤檔捨棄在 `:1919`；手機暫存／取消暫存在 `rust/alera-cli/src/terminal_host/server/mobile_workspace_file_requests.rs:1663`，reviewed discard 在 `mobile_workspace_git_discard.rs:64`、`:201`。

共用 fixture 在 `rust/test_support/git_stage_discard_contract.rs` 建立臨時儲存庫並核對 index blob 與工作檔案位元組。三個入口目前接上相同案例：單檔和批次暫存／取消暫存；沒有 HEAD 的新儲存庫暫存／取消暫存；捨棄單一追蹤檔的未暫存內容。fixture 包含有空白和中文的路徑、CRLF、修改、刪除、新增與忽略檔；取消暫存前會再改一次工作檔，檢查工作檔不被 index 的內容蓋掉。捨棄案例檢查只還原到已暫存版本，保留 index、其他追蹤檔和未追蹤檔。

## 行為差異

| 情況 | 經典版 | GPUI | 手機 | 可能影響 |
| --- | --- | --- | --- | --- |
| 新增檔暫存 | 把工作檔加入 index。 | `stage_file` 和 `stage_files` 都加入 index。 | 驗證工作區內一般檔案後加入 index。 | 共同測試檢查 index 與原檔內容。 |
| 修改檔暫存 | 把目前工作檔內容加入 index。 | 把目前工作檔內容加入 index。 | 只接受狀態仍有工作目錄變更的選取檔，再加入 index。 | 都不應改寫工作檔。 |
| 刪除檔暫存 | 從 index 移除路徑。 | index 有該路徑時移除。 | 只在 index 有原條目時移除，未追蹤的刪除會拒絕。 | 新儲存庫和一般追蹤檔分支需分開驗證。 |
| 取消暫存新增檔 | 移除 index 條目，工作檔保留。 | 有 HEAD 時重設到 HEAD；無 HEAD 時移除 index 條目，工作檔保留。 | 從 HEAD index 重建；沒有 HEAD 條目時移除新增的 index 條目。 | 共用測試覆蓋一般及無 HEAD 情況。 |
| 取消暫存修改／刪除 | index 回到 HEAD，工作檔不因取消暫存而回寫。 | 批次方法檢查每個路徑都有 staged 狀態後重設 index；單檔方法沒有相同的 staged 狀態檢查。 | 從 HEAD index 還原 index，工作檔保留。 | 單檔 GPUI 取消暫存遇到衝突的風險見下方。 |
| 改名 | 以舊路徑和新路徑處理；暫存會先移除舊 index 路徑再加入新路徑，取消暫存會整理兩個端點。 | API 只對傳入路徑操作 index；呼叫端需提供正確端點，單檔和批次語義不同。 | 暫存和取消暫存明確拒絕 rename 狀態。 | 三端的改名行為不一致；本次共用案例尚未覆蓋。 |
| 子模組 | 不含 commit 變更的子模組工作目錄狀態不會被當成一般暫存；捨棄單檔遇到 dirty submodule 會拒絕，批次可略過 dirty 子模組。 | 批次暫存可操作 gitlink；單檔一般檔案檢查不同。追蹤檔捨棄要求普通檔案，不接受 gitlink。 | 一般檔案驗證不支援子模組目錄；取消暫存可從 HEAD index 還原 gitlink。 | 安全限制和批次略過行為不同；本次未建立子模組 fixture。 |
| 衝突 | 暫存路徑沒有明確的衝突拒絕；取消暫存只處理 staged 狀態；捨棄走 index checkout，衝突結果未由本次執行確認。 | 暫存沒有衝突拒絕；批次取消暫存和追蹤檔捨棄會檢查 index conflicts，單檔取消暫存沒有該檢查。 | 暫存、取消暫存及捨棄都拒絕衝突。 | GPUI 單檔取消暫存可能清除衝突 index stages，需由整合測試確認。 |
| 尚無提交的新儲存庫 | 可暫存新檔；取消暫存移除新 index 條目並保留工作檔。 | 單檔和批次取消暫存都有 unborn 分支處理，移除新 index 條目並保留工作檔。 | 以空的 HEAD index 為基準，移除新 index 條目並保留工作檔。 | 共用測試已接上三端。 |
| 未追蹤檔 | 可暫存；捨棄會直接刪除檔案。 | 可暫存；未追蹤檔另走預覽後移到系統垃圾桶。 | 可暫存；手機捨棄只接受既有追蹤檔，未追蹤檔會拒絕。 | 經典版刪除不可從垃圾桶復原，重現步驟見下方。 |
| 忽略檔 | 一般狀態清單不列入忽略檔。 | 精確路徑暫存會直接呼叫 `index.add_path`，沒有先用 Git 狀態排除忽略檔。 | 狀態清單和批次路徑解析排除忽略檔。 | GPUI 對被忽略檔的直接 API 呼叫可能比其他兩端更寬。 |
| 換行符號 | libgit2 index/filter 行為依 repo 設定。 | 暫存使用 index API，捨棄用 Git restore，依 repo 設定處理。 | 捨棄自行處理純 LF 或一般 `core.autocrlf`；自訂 attributes、混合 EOL 等情況拒絕。 | 共用 fixture 固定 `core.autocrlf=false` 並使用 CRLF；尚未涵蓋轉換設定。 |
| 空白與中文路徑 | 路徑解析後傳給 libgit2；本次共用 fixture 有空白與中文。 | 相對路徑傳入 index；本次共用 fixture 有空白與中文。 | RPC 使用 UTF-8 相對路徑並驗證每個 component；本次共用 fixture 有空白與中文。 | 非 UTF-8 路徑不在共同範圍內。 |
| 單檔與多檔 | 有單檔與範圍操作。 | 有單檔和批次方法，檢查不完全相同。 | 有單檔和批次暫存；捨棄只有單檔 review token 流程。 | 共用測試已覆蓋單檔、批次暫存／取消暫存；捨棄共用案例是單檔。 |

## 資料遺失風險與重現

### 經典版捨棄未追蹤檔會永久刪除

`git_discard`／`git_discard_area` 對未追蹤項目呼叫 `delete_workspace_relative_path`，其中檔案用 `remove_file`，資料夾會遞迴移除。這和 GPUI 的系統垃圾桶、手機拒絕未追蹤捨棄不同。這是目前可見的不可逆行為；若捨棄介面已清楚說明並要求使用者確認，屬於已知產品語義差異，仍應讓使用者知道檔案不會進垃圾桶。

重現：建立並提交一個追蹤檔；另建立未追蹤 `draft.txt`；呼叫經典版 `git_discard(repo, None)` 或未追蹤區域捨棄；檢查 `draft.txt` 已不存在。這份盤點沒有執行該步驟，也沒有改成垃圾桶操作。

### GPUI 單檔取消暫存沒有衝突防護

`GitActions::unstage_file` 直接對傳入路徑呼叫 `reset_default`；`unstage_files` 則先檢查 `index.has_conflicts()` 並拒絕。單檔路徑在 merge conflict 時可能重設衝突 index stages，使衝突雙方的 index 記錄消失。這是從呼叫差異推得的風險，工作檔內容是否改變以及 libgit2 最終 index 結果尚未實測，不能當成已確認的資料遺失錯誤。

重現：建立兩個分支並對同一檔案做互斥修改，合併產生衝突；記錄該路徑 index stages 和工作檔位元組；直接呼叫 GPUI `unstage_file`；再次檢查 stages、`has_conflicts` 和工作檔。整合時應確認單檔與批次都拒絕衝突，且完全不變更 index 與工作檔。

## 統一後建議

- 暫存只把已驗證的精確路徑目前內容寫入 index；遇到衝突、改名端點不完整、子模組或忽略檔時明確拒絕並回報，不要靜默改寫特殊狀態。
- 取消暫存只把選取路徑的 index 回到 HEAD；新儲存庫移除新增 index 條目。任何情況都保留工作檔位元組，衝突一律整批拒絕。
- 捨棄追蹤檔只從目前 index 還原工作檔，保留已暫存內容。批次先完整驗證再套用，避免半套用。
- 未追蹤檔預設不混入追蹤檔捨棄；要提供捨棄時一律先預覽、再以平台垃圾桶移動，忽略檔不列入候選。
- EOL 轉換由一個 Git 核心層負責並測試 repo attributes/config；手機的安全限制可由介面層保留，但不能各自重新實作轉換。

## 搬到 `alera-core/src/git/` 的步驟

1. 先把本文件中的現況差異轉成 adapter contract；補齊改名、子模組、衝突、忽略檔和 EOL fixture，並讓三入口在相同 fixture 上比較 index tree 與工作檔位元組。
2. 在 `alera-core/src/git/` 建立純 Git mutation API，輸入 canonical repository root、精確相對路徑和操作類型；核心統一 status/index/HEAD 檢查、批次 preflight、rename 端點和 EOL 行為，不接觸 UI、垃圾桶或手機 workspace 權限。
3. 先讓三個入口呼叫新 API，保留各自的授權、review token、垃圾桶和錯誤文字；同一組 contract 測試同時跑舊 adapter 對照與新 API，確認差異已被明確決策而非意外改變。
4. 將資料遺失與衝突案例列入必要回歸測試；經典版未追蹤檔改動前先定義遷移語義，GPUI 單檔衝突取消暫存先由測試重現。
5. 移除三端重複 index mutation 後，再檢查單檔／批次結果完全一致，並由整合分支執行相關 Rust 測試和平台實測。

## 尚未確認

- 本次新增的共用測試碼沒有編譯或執行，三個 adapter 的測試結果尚未確認。
- rename、submodule、conflict、不同 `core.autocrlf` 和自訂 `.gitattributes` 尚未納入共用 fixture。
- GPUI 單檔 conflict unstage 是否清除 stages，以及經典版 conflict discard 的實際結果，都需要整合時用臨時儲存庫驗證。
- Windows/macOS/Linux 垃圾桶與檔案系統行為沒有實測。

## 第二步結果

上面的表與風險是第一步當時的盤點。第二步把暫存與取消暫存的 index 寫入移到 `rust/alera-core/src/git/index_changes.rs`：各介面先檢查完整個選取，再一次套用，失敗時重新載入 index。路徑檢查、授權、確認流程與錯誤文字留在原介面。

GPUI 取消暫存原本用 `reset_default`，現在和其他兩端一樣只處理指定的精確路徑，名稱含 `[`、`*`、`?` 時不再比對到其他檔案。GPUI 單檔取消暫存在第一步之前已經和批次共用檢查，衝突時拒絕。

捨棄的三種寫法（經典版 libgit2 checkout、GPUI `git restore`、手機原子寫檔）保留，只共用一般追蹤檔的判斷。合併它們會改變換行、filter 或 review token 行為。經典版區域捨棄的子模組仍是邊檢查邊套用。

新增的共用案例（改名、autocrlf、子模組、衝突）沒有編譯或執行。衝突案例只接 GPUI 與手機。
