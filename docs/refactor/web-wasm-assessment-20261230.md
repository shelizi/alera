# 網頁版改用 WebAssembly 的評估

第 11 項第 7 點。這次只看程式和 Flutter 3.47.2 的原始碼，沒有建置、沒有量測，正式建置也沒有改。

## 結論

值得試行，但不要直接換掉正式版。`flutter build web --wasm` 會同時產生 WebAssembly 和 JavaScript 兩份，由瀏覽器端的載入程式挑選，所以不支援的瀏覽器會照舊。真正的風險是「挑了 WebAssembly 之後才載入失敗」：載入程式不會自己改用 JavaScript，使用者會看到空白頁。

盤點時量過一輪（單次，數字只供參考）：寫回覆 68% 變 39%，處理中 22% 變 15%，捲動 69% 變 45%。那是終端機限制重畫之前量的，要重量。

## 誰會用到

Flutter 3.47.2 的預設（`flutter_js/src/browser_environment.js`、`loader.js`）：

| 瀏覽器 | 預設使用 |
| --- | --- |
| Chrome、Edge 等 Chromium，有 WasmGC 和 WebGL | WebAssembly（skwasm） |
| Chromium，沒有 WebGL 或 WasmGC | JavaScript（canvaskit） |
| Firefox、Safari（包含 iPhone、iPad 上的瀏覽器） | JavaScript |

Firefox 和 Safari 可以用 `wasmAllowList` 打開，試行時不要打開。

## 需要改什麼

| 項目 | 內容 | 大小 |
| --- | --- | --- |
| 建置指令 | `flutter build web --release --wasm --no-web-resources-cdn`。三處文件：`web_app/readme.md`、`cloud/deploy/private/README.md`，以及實際部署用的步驟 | 小 |
| 啟動檔 | 新增 `web_app/web/flutter_bootstrap.js` 範本，放強制 JavaScript 的開關和載入失敗的處理（見下面） | 小 |
| 本機伺服器 | `web_app/tool/serve_web.mjs` 的 `TYPES` 沒有 `.mjs`，現在會送成 `application/octet-stream` | 小 |
| 檢查工具 | `web_app/tool/check_gateway.mjs` 加上 `/main.dart.mjs` 的類型和壓縮、`/main.dart.wasm` 的類型和壓縮 | 小 |
| 程式碼 | 沒有看到 `dart:html`、`dart:js` 或以 `dart.library.html` 選檔案的地方，都已經用 `dart:js_interop` 和 `package:web`。套件要由建置確認 | 可能是 0 |
| 部署大小 | 兩份程式加上兩種繪圖引擎，`build/web` 會變大。每個瀏覽器只下載其中一份 | 要量 |

## 伺服器怎麼送 `.mjs`

`main.dart.mjs` 是用 `import()` 載入的模組。瀏覽器只接受 JavaScript 類型，我們又送出 `X-Content-Type-Options: nosniff`，所以類型不對時一定載入失敗。

- 必須是 `Content-Type: text/javascript`。`.wasm` 必須是 `application/wasm`，否則不能邊下載邊編譯。
- 私人雲端的 Caddy（`caddy:2-alpine`）依副檔名決定類型，預期已經認得 `.mjs`，但沒有實測。為了不依賴映像檔裡的類型表，建議在 `alera-api.caddy` 明確指定，再由 `check_gateway.mjs` 檢查。
- 使用者自己的代理（README 的 Option A）只要原樣轉送就好。若它自己送檔案，也要設定同樣的類型。
- CSP 已有 `script-src 'self' 'wasm-unsafe-eval'`，單執行緒模式預期夠用。`Cache-Control: no-cache` 也要套用到這兩個檔案：它們沒有版本號，新舊混用會載入失敗。複製新版時應先放到新資料夾再整個換過去，避免有人剛好拿到一半舊一半新。

### 多執行緒先不要開

skwasm 的多執行緒需要 `Cross-Origin-Embedder-Policy: require-corp`。這會影響從 `fonts.gstatic.com` 下載的備用字型和 PDF 檢視。沒有這個標頭時會自動用單執行緒，只在主控台多一行警告，可用 `suppressMultithreadingWarning` 關掉。

## 怎麼退回 JavaScript

1. **不支援的瀏覽器**：載入程式自動處理，不用做事。
2. **單一使用者有問題**：網址加 `?renderer=canvaskit`。啟動檔把它傳成 `config.renderer`，載入程式就會跳過 WebAssembly 那一份。只接受 `canvaskit` 這個值。
3. **載入失敗**：啟動檔接住 `_flutter.loader.load()` 的錯誤，再重新載入一次並帶上同一個參數，另外記在 `sessionStorage`，避免一直重試。程式已經開始執行後的錯誤不在此列，因為重新載入可能讓使用者遺失內容。要實測哪些錯誤真的會傳到這裡：`.mjs` 或 `main.dart.wasm` 是 404、類型錯誤、下載中斷。
4. **全部退回**：用不帶 `--wasm` 的指令重建並換掉 `build/web`。伺服器設定可以留著，不影響 JavaScript 版。

## 上線前要確認的事

- 建置成功，且沒有套件的 WebAssembly 相容警告。
- 數字：JavaScript 的整數是雙精度浮點數，位元運算只有 32 位元；WebAssembly 是 64 位元。要確認中繼加密、檔案雜湊、終端機解析和提交圖的結果相同。現有的測試若只在 Dart VM 上跑，不能證明這一點，要用 `flutter test --platform chrome --wasm` 跑相關部分。
- 從 JavaScript 傳回來的數字、`Uint8Array` 和回呼：WebCrypto、IndexedDB、貼上和拖放檔案、下載、通知、離開前提醒。
- 中文輸入法、手機鍵盤、中文備用字型、終端機字寬、PDF、Lucide 圖示。
- Chrome、Edge 用 WebAssembly；Firefox、Safari、iPhone、Android Chrome 確認選到預期的那一份。
- 記憶體和第一次開啟時間，不只看 CPU。

## 建議的試行順序

1. 補 `.mjs` 類型和兩個檢查，對 JavaScript 版沒有影響，可以先做。
2. 加啟動檔和退回方式，此時仍用 JavaScript 建置。
3. 在本機測試環境用 `--wasm` 建置，跑上面的確認項目，並用盤點時的同一套情境各量 5 次。
4. 結果好再放到正式站，保留前一份 `build/web` 供退回。
