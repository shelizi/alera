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
