# 減少組長 context 離線效益驗證

此目錄提供不含其他專案內容、密碼、token 或個資的 Alera 合成樣本（小修改、大型修改、測試失敗各一件），搭配 `rust/alera-core/examples/context_saving_compare.rs` 呼叫實際的 `alera-core` 函式，讓組長或驗證 Agent 可以離線比較新舊做法給組長的內容與大小。

## 先決條件（Windows）

先在同一個 PowerShell session 準備建置目錄：

```powershell
& .\tool\development\prepare_windows_build_storage.ps1
$env:CARGO_BUILD_JOBS = '4'
$env:ALERA_TEST_ISOLATED_HOST = '1'
```

## 舊做法指令

```powershell
cargo run --manifest-path rust/Cargo.toml -p alera-core --features runtime --example context_saving_compare -- --mode old --input tool/context_saving/alera_sample_cases.json
```

## 新做法指令

```powershell
cargo run --manifest-path rust/Cargo.toml -p alera-core --features runtime --example context_saving_compare -- --mode new --input tool/context_saving/alera_sample_cases.json
```

兩個指令皆讀取同一份樣本，輸出為 JSON，頂層包含 `totalBytes`、`totalChars`、`sectionBytes` 與每個樣本的 `cases`（組長實際會收到的各段內容）。不需連線、不需啟動 Host，也不會碰觸使用者的設定或對話紀錄。

## 終端機輸出與狀態總覽

`terminal_samples/` 是 `make_terminal_samples.py` 產生的合成輸出：測試失敗、兩種重畫方式的 Agent 畫面、額度提示、重複重試、下載進度，以及一份沒有東西可省的紀錄。下列指令印出清理前後的大小與最慢一頁的時間；`ALERA_TERMINAL_SAMPLES` 可另指一個放 `.log` 或 `.ansi` 的資料夾，內容不會印出來。

```powershell
cargo test --manifest-path rust/Cargo.toml -p alera-cli terminal_output_cleaning::tests::measure -- --ignored --exact --nocapture
cargo test --manifest-path rust/Cargo.toml -p alera-cli measure_overview -- --ignored --nocapture
```

第二個指令比較 `alera.list_assignments` 的 `overview=true`，與分別呼叫 `list_assignments`、`list_agents`、`list_agent_quotas` 和每件 `get_assignment` 的總大小，派工數為 1、4、10。`jsonBefore` 含游標等欄位，單位是位元組，不是 token。
