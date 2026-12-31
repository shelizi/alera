part of 'alera_localizations.dart';

/// The history search of the Agents page and the kinds of its timeline.
/// Placeholders in {braces} are filled after lookup.
const Map<String, String> _traditionalChineseAgentHistory = <String, String>{
  'Search is off until you explicitly enable local indexing.':
      '搜尋目前關閉，允許在本機建立索引後才會啟用。',
  'Search changed. Press Search History to refresh results.':
      '搜尋條件已變更。請按「搜尋歷史紀錄」更新結果。',
  'Enter 1–256 characters to search.': '請輸入 1 到 256 個字元來搜尋。',
  'This Host client does not support historical search.': '這個 Host 不支援搜尋歷史紀錄。',
  'Searching verified workspaces; no Agent will be started…':
      '正在搜尋已確認的工作區，不會啟動 Agent…',
  '{count} preview-only match(es) found.': '找到 {count} 筆相符結果（僅供預覽）。',
  '{count} preview-only match(es) found. Scan budget reached; results may be incomplete.':
      '找到 {count} 筆相符結果（僅供預覽）。已達掃描上限，結果可能不完整。',
  'History search failed or Host is unavailable. No Agent was started.':
      '搜尋歷史紀錄失敗，或無法使用 Host。沒有啟動 Agent。',
  'This Host does not support cache clearing.': '這個 Host 不支援清除快取。',
  'Local search index cleared. Native Claude/Codex files were not changed.':
      '已清除本機搜尋索引。Claude/Codex 的原始檔案沒有變更。',
  'Could not confirm cache deletion. Check Host status.':
      '無法確認快取是否已刪除。請檢查 Host 狀態。',
  'Verified source account or Host lookup unavailable.':
      '沒有已確認的來源帳號，或 Host 無法查詢。',
  'Looking for an existing verified Tab; no Agent will start…':
      '正在尋找已確認的現有分頁，不會啟動 Agent…',
  'Existing Tab {tab} found in Worktree {worktree}. Select Open verified Tab to navigate; no Agent was started.':
      '在 Worktree {worktree} 找到現有分頁 {tab}。選擇「開啟已確認的分頁」即可前往；沒有啟動 Agent。',
  'No verified existing Tab found. You can explicitly Resume after confirming the source account.':
      '找不到已確認的現有分頁。確認來源帳號後，可以自行選擇續接。',
  'Host lookup returned an unexpected identity; no action taken.':
      'Host 回傳的分頁身分不符，沒有執行任何動作。',
  'Cannot confirm an existing Tab on this Host. No Agent was started.':
      '無法在這個 Host 確認現有分頁。沒有啟動 Agent。',
  'Rechecking the saved Tab before navigation…': '前往前正在重新確認已儲存的分頁…',
  'Saved Tab changed or could not be opened. Find it again; no duplicate Resume was attempted.':
      '已儲存的分頁有變動或無法開啟。請重新尋找；沒有重複續接。',
  'Exact Resume requires a known Claude/Codex source account.':
      '續接原工作階段需要已知的 Claude/Codex 來源帳號。',
  'Enter the matching official Claude/Codex Profile ID from Settings.':
      '請輸入設定中對應的官方 Claude/Codex Profile ID。',
  'Previous Resume acknowledgement was unconfirmed. Inspect Live Agents first; then confirm this SAME result again to resend the ORIGINAL request ID. No duplicate Agent is created.':
      '上次續接沒有得到確認。請先查看「執行中的 Agent」，再對「同一筆」結果確認一次，會以原本的要求 ID 重送，不會建立重複的 Agent。',
  'Alera will select the configured {provider} account "{account}" and verify this Session again. Confirm exact Resume on the SAME result to create a Tab. No old prompt is replayed; the provider may reject an incompatible login.': 'Alera 會選用設定好的 {provider} 帳號「{account}」，並再次確認這個工作階段。請在「同一筆」結果按「確認續接」來建立分頁。不會重送舊的指示；登入不相容時，供應商可能會拒絕。',
  'Rechecking the native source before exact Resume…': '續接前正在重新確認原始紀錄…',
  'Host reply did not confirm a Tab. Inspect Live Agents.':
      'Host 的回覆沒有確認分頁。請查看「執行中的 Agent」。',
  'Exact Resume Tab {tab} created. Open it from Live Agents. Do not retry while the CLI login or PTY is connecting.':
      '已建立續接分頁 {tab}。請從「執行中的 Agent」開啟。CLI 登入或終端機連線期間請勿重試。',
  'Exact Resume failed or its acknowledgement was ambiguous. Inspect Live Agents first; a deliberate retry on this SAME result will reuse the original request ID.':
      '續接失敗，或回應不明確。請先查看「執行中的 Agent」；對「同一筆」結果重試會沿用原本的要求 ID。',
  'Clear local history index?': '要清除本機歷史索引嗎？',
  'This removes only the private local search cache. Claude and Codex source conversations will not be changed.':
      '只會移除本機私有的搜尋快取，不會變更 Claude 和 Codex 的原始對話。',
  'Clear index': '清除索引',
  'Search historical Claude / Codex Sessions': '搜尋過去的 Claude / Codex 工作階段',
  'Search by task, code, goal or progress': '依任務、程式碼、目標或進度搜尋',
  'Clear search text': '清除搜尋文字',
  'Search History': '搜尋歷史紀錄',
  'Project ID': '專案 ID',
  'Worktree ID': 'Worktree 識別碼',
  'Source account ID': '來源帳號 ID',
  'Reset filters': '重設篩選條件',
  'Untitled Agent Session': '未命名的 Agent 工作階段',
  'Goal': '目標',
  'Progress': '進度',
  'Milestone': '里程碑',
  'The original Host Tab was found and verified': '已找到並確認原本的 Host 分頁',
  'Unknown account': '未知帳號',
  'Matched: {field} · Preview only (no Agent started)':
      '相符欄位：{field} · 僅供預覽（沒有啟動 Agent）',
  'Preview only · Exact source account unavailable': '僅供預覽 · 無法確定來源帳號',
  'Find existing Tab': '尋找現有分頁',
  'Open verified Tab': '開啟已確認的分頁',
  'Hide Resume': '隱藏續接',
  'Resume Session…': '續接工作階段…',
  'Resume creates a new Tab only after identity verification. Find an existing Tab first to avoid duplicates.':
      '續接會先確認身分，再建立新分頁。請先尋找現有分頁，避免重複。',
  'Official Claude / Codex Profile ID': '官方 Claude / Codex Profile 的 ID',
  'Exact Profile ID from Settings': '設定中完整的 Profile ID',
  'Confirm exact Resume': '確認續接',
  'Resume exact Session…': '續接這個工作階段…',
  'Advanced filters': '進階篩選',
  'Advanced filters ({count})': '進階篩選（{count}）',
  'Allow local indexing of limited user-message previews':
      '允許在本機為部分使用者訊息預覽建立索引',
  'Opt in per view · private local SQLite (not encrypted) · no cloud upload':
      '每次開啟都要重新允許 · 只存在本機的 SQLite（未加密） · 不上傳雲端',
  '{count} history results': '{count} 筆歷史結果',
  'Clear local index': '清除本機索引',
  'Enable local preview indexing to search history.': '允許在本機建立預覽索引後，才能搜尋歷史紀錄。',
  'Search to find a past Claude or Codex Session.':
      '搜尋過去的 Claude 或 Codex 工作階段。',
  'Follow-up': '補充指示',
  'Agent report': 'Agent 回報',
};

const Map<String, String> _simplifiedChineseAgentHistory = <String, String>{
  'Search is off until you explicitly enable local indexing.':
      '搜索目前关闭，允许在本地建立索引后才会启用。',
  'Search changed. Press Search History to refresh results.':
      '搜索条件已更改。请按“搜索历史记录”更新结果。',
  'Enter 1–256 characters to search.': '请输入 1 到 256 个字符来搜索。',
  'This Host client does not support historical search.': '这个 Host 不支持搜索历史记录。',
  'Searching verified workspaces; no Agent will be started…':
      '正在搜索已确认的工作区，不会启动 Agent…',
  '{count} preview-only match(es) found.': '找到 {count} 条匹配结果（仅供预览）。',
  '{count} preview-only match(es) found. Scan budget reached; results may be incomplete.':
      '找到 {count} 条匹配结果（仅供预览）。已达扫描上限，结果可能不完整。',
  'History search failed or Host is unavailable. No Agent was started.':
      '搜索历史记录失败，或无法使用 Host。没有启动 Agent。',
  'This Host does not support cache clearing.': '这个 Host 不支持清除缓存。',
  'Local search index cleared. Native Claude/Codex files were not changed.':
      '已清除本地搜索索引。Claude/Codex 的原始文件没有更改。',
  'Could not confirm cache deletion. Check Host status.':
      '无法确认缓存是否已删除。请检查 Host 状态。',
  'Verified source account or Host lookup unavailable.':
      '没有已确认的来源账号，或 Host 无法查询。',
  'Looking for an existing verified Tab; no Agent will start…':
      '正在查找已确认的现有标签页，不会启动 Agent…',
  'Existing Tab {tab} found in Worktree {worktree}. Select Open verified Tab to navigate; no Agent was started.':
      '在 Worktree {worktree} 找到现有标签页 {tab}。选择“打开已确认的标签页”即可前往；没有启动 Agent。',
  'No verified existing Tab found. You can explicitly Resume after confirming the source account.':
      '找不到已确认的现有标签页。确认来源账号后，可以自行选择继续会话。',
  'Host lookup returned an unexpected identity; no action taken.':
      'Host 返回的标签页身份不符，没有执行任何操作。',
  'Cannot confirm an existing Tab on this Host. No Agent was started.':
      '无法在这个 Host 确认现有标签页。没有启动 Agent。',
  'Rechecking the saved Tab before navigation…': '前往前正在重新确认已保存的标签页…',
  'Saved Tab changed or could not be opened. Find it again; no duplicate Resume was attempted.':
      '已保存的标签页有变动或无法打开。请重新查找；没有重复继续会话。',
  'Exact Resume requires a known Claude/Codex source account.':
      '继续原会话需要已知的 Claude/Codex 来源账号。',
  'Enter the matching official Claude/Codex Profile ID from Settings.':
      '请输入设置中对应的官方 Claude/Codex Profile ID。',
  'Previous Resume acknowledgement was unconfirmed. Inspect Live Agents first; then confirm this SAME result again to resend the ORIGINAL request ID. No duplicate Agent is created.': '上次继续会话没有得到确认。请先查看“运行中的 Agent”，再对“同一条”结果确认一次，会以原来的请求 ID 重发，不会创建重复的 Agent。',
  'Alera will select the configured {provider} account "{account}" and verify this Session again. Confirm exact Resume on the SAME result to create a Tab. No old prompt is replayed; the provider may reject an incompatible login.': 'Alera 会选用设置好的 {provider} 账号“{account}”，并再次确认这个会话。请在“同一条”结果按“确认继续”来创建标签页。不会重发旧的指示；登录不兼容时，提供商可能会拒绝。',
  'Rechecking the native source before exact Resume…': '继续前正在重新确认原始记录…',
  'Host reply did not confirm a Tab. Inspect Live Agents.':
      'Host 的回复没有确认标签页。请查看“运行中的 Agent”。',
  'Exact Resume Tab {tab} created. Open it from Live Agents. Do not retry while the CLI login or PTY is connecting.':
      '已创建标签页 {tab} 来继续会话。请从“运行中的 Agent”打开。CLI 登录或终端连接期间请勿重试。',
  'Exact Resume failed or its acknowledgement was ambiguous. Inspect Live Agents first; a deliberate retry on this SAME result will reuse the original request ID.':
      '继续会话失败，或响应不明确。请先查看“运行中的 Agent”；对“同一条”结果重试会沿用原来的请求 ID。',
  'Clear local history index?': '要清除本地历史索引吗？',
  'This removes only the private local search cache. Claude and Codex source conversations will not be changed.':
      '只会移除本地私有的搜索缓存，不会更改 Claude 和 Codex 的原始对话。',
  'Clear index': '清除索引',
  'Search historical Claude / Codex Sessions': '搜索过去的 Claude / Codex 会话',
  'Search by task, code, goal or progress': '按任务、代码、目标或进度搜索',
  'Clear search text': '清除搜索文字',
  'Search History': '搜索历史记录',
  'Project ID': '项目 ID',
  'Worktree ID': 'Worktree 标识',
  'Source account ID': '来源账号 ID',
  'Reset filters': '重置筛选条件',
  'Untitled Agent Session': '未命名的 Agent 会话',
  'Goal': '目标',
  'Progress': '进度',
  'Milestone': '里程碑',
  'The original Host Tab was found and verified': '已找到并确认原来的 Host 标签页',
  'Unknown account': '未知账号',
  'Matched: {field} · Preview only (no Agent started)':
      '匹配字段：{field} · 仅供预览（没有启动 Agent）',
  'Preview only · Exact source account unavailable': '仅供预览 · 无法确定来源账号',
  'Find existing Tab': '查找现有标签页',
  'Open verified Tab': '打开已确认的标签页',
  'Hide Resume': '收起继续选项',
  'Resume Session…': '继续会话…',
  'Resume creates a new Tab only after identity verification. Find an existing Tab first to avoid duplicates.':
      '继续会先确认身份，再创建新标签页。请先查找现有标签页，避免重复。',
  'Official Claude / Codex Profile ID': '官方 Claude / Codex Profile 的 ID',
  'Exact Profile ID from Settings': '设置中完整的 Profile ID',
  'Confirm exact Resume': '确认继续',
  'Resume exact Session…': '继续这个会话…',
  'Advanced filters': '高级筛选',
  'Advanced filters ({count})': '高级筛选（{count}）',
  'Allow local indexing of limited user-message previews': '允许在本地为部分用户消息预览建立索引',
  'Opt in per view · private local SQLite (not encrypted) · no cloud upload':
      '每次打开都要重新允许 · 只存在本地的 SQLite（未加密） · 不上传云端',
  '{count} history results': '{count} 条历史结果',
  'Clear local index': '清除本地索引',
  'Enable local preview indexing to search history.': '允许在本地建立预览索引后，才能搜索历史记录。',
  'Search to find a past Claude or Codex Session.': '搜索过去的 Claude 或 Codex 会话。',
  'Follow-up': '补充指示',
  'Agent report': 'Agent 报告',
};

const Map<String, String> _japaneseAgentHistory = <String, String>{
  'Search is off until you explicitly enable local indexing.':
      '検索は無効です。ローカルでの索引作成を許可すると使えます。',
  'Search changed. Press Search History to refresh results.':
      '検索条件が変わりました。「履歴を検索」を押して結果を更新してください。',
  'Enter 1–256 characters to search.': '1～256 文字で入力してください。',
  'This Host client does not support historical search.':
      'この Host は履歴の検索に対応していません。',
  'Searching verified workspaces; no Agent will be started…':
      '確認済みのワークスペースを検索しています。Agent は起動しません…',
  '{count} preview-only match(es) found.': '{count} 件見つかりました（プレビューのみ）。',
  '{count} preview-only match(es) found. Scan budget reached; results may be incomplete.':
      '{count} 件見つかりました（プレビューのみ）。スキャンの上限に達したため、結果が不完全な可能性があります。',
  'History search failed or Host is unavailable. No Agent was started.':
      '履歴の検索に失敗したか、Host を利用できません。Agent は起動していません。',
  'This Host does not support cache clearing.': 'この Host はキャッシュの消去に対応していません。',
  'Local search index cleared. Native Claude/Codex files were not changed.':
      'ローカルの検索索引を消去しました。Claude/Codex の元のファイルは変更していません。',
  'Could not confirm cache deletion. Check Host status.':
      'キャッシュが削除されたか確認できません。Host の状態を確認してください。',
  'Verified source account or Host lookup unavailable.':
      '確認済みの元のアカウントがないか、Host で照会できません。',
  'Looking for an existing verified Tab; no Agent will start…':
      '確認済みの既存タブを探しています。Agent は起動しません…',
  'Existing Tab {tab} found in Worktree {worktree}. Select Open verified Tab to navigate; no Agent was started.': 'Worktree {worktree} に既存のタブ {tab} が見つかりました。「確認済みのタブを開く」を選ぶと移動します。Agent は起動していません。',
  'No verified existing Tab found. You can explicitly Resume after confirming the source account.':
      '確認済みの既存タブは見つかりません。元のアカウントを確認したうえで再開できます。',
  'Host lookup returned an unexpected identity; no action taken.':
      'Host から想定外のタブが返されたため、何も実行しませんでした。',
  'Cannot confirm an existing Tab on this Host. No Agent was started.':
      'この Host で既存のタブを確認できません。Agent は起動していません。',
  'Rechecking the saved Tab before navigation…': '移動する前に保存済みのタブを再確認しています…',
  'Saved Tab changed or could not be opened. Find it again; no duplicate Resume was attempted.':
      '保存済みのタブが変わったか、開けませんでした。もう一度探してください。重複した再開は行っていません。',
  'Exact Resume requires a known Claude/Codex source account.':
      '元のセッションを再開するには、元の Claude/Codex アカウントが必要です。',
  'Enter the matching official Claude/Codex Profile ID from Settings.':
      '設定にある、対応する公式 Claude/Codex の Profile ID を入力してください。',
  'Previous Resume acknowledgement was unconfirmed. Inspect Live Agents first; then confirm this SAME result again to resend the ORIGINAL request ID. No duplicate Agent is created.': '前回の再開は確認できていません。先に「実行中の Agent」を確認し、「同じ」結果でもう一度確定してください。元の要求 ID で再送するため、Agent は重複しません。',
  'Alera will select the configured {provider} account "{account}" and verify this Session again. Confirm exact Resume on the SAME result to create a Tab. No old prompt is replayed; the provider may reject an incompatible login.': 'Alera は設定済みの {provider} アカウント「{account}」を選び、このセッションを再確認します。「同じ」結果で「再開を確定」を押すとタブを作成します。以前の指示は再送しません。ログインが合わない場合、プロバイダーに拒否されることがあります。',
  'Rechecking the native source before exact Resume…': '再開する前に元の記録を再確認しています…',
  'Host reply did not confirm a Tab. Inspect Live Agents.':
      'Host の応答でタブを確認できませんでした。「実行中の Agent」を確認してください。',
  'Exact Resume Tab {tab} created. Open it from Live Agents. Do not retry while the CLI login or PTY is connecting.': '再開用のタブ {tab} を作成しました。「実行中の Agent」から開いてください。CLI のログイン中やターミナルの接続中は再試行しないでください。',
  'Exact Resume failed or its acknowledgement was ambiguous. Inspect Live Agents first; a deliberate retry on this SAME result will reuse the original request ID.':
      '再開に失敗したか、応答があいまいです。先に「実行中の Agent」を確認してください。「同じ」結果で再試行すると、元の要求 ID を使います。',
  'Clear local history index?': 'ローカルの履歴索引を消去しますか？',
  'This removes only the private local search cache. Claude and Codex source conversations will not be changed.':
      '削除するのはローカルの非公開検索キャッシュだけです。Claude と Codex の元の会話は変更しません。',
  'Clear index': '索引を消去',
  'Search historical Claude / Codex Sessions': '過去の Claude / Codex セッションを検索',
  'Search by task, code, goal or progress': 'タスク、コード、目標、進捗で検索',
  'Clear search text': '検索文字を消去',
  'Search History': '履歴を検索',
  'Project ID': 'プロジェクト ID',
  'Worktree ID': 'Worktree の ID',
  'Source account ID': '元のアカウント ID',
  'Reset filters': '絞り込みをリセット',
  'Untitled Agent Session': '無題の Agent セッション',
  'Goal': '目標',
  'Progress': '進捗',
  'Milestone': 'マイルストーン',
  'The original Host Tab was found and verified': '元の Host のタブが見つかり、確認できました',
  'Unknown account': '不明なアカウント',
  'Matched: {field} · Preview only (no Agent started)':
      '一致した項目：{field} · プレビューのみ（Agent は起動しません）',
  'Preview only · Exact source account unavailable':
      'プレビューのみ · 元のアカウントを特定できません',
  'Find existing Tab': '既存のタブを探す',
  'Open verified Tab': '確認済みのタブを開く',
  'Hide Resume': '再開オプションを隠す',
  'Resume Session…': 'セッションを再開…',
  'Resume creates a new Tab only after identity verification. Find an existing Tab first to avoid duplicates.':
      '再開すると、確認後に新しいタブを作成します。重複を避けるため、先に既存のタブを探してください。',
  'Official Claude / Codex Profile ID': '公式 Claude / Codex の Profile ID',
  'Exact Profile ID from Settings': '設定にある正確な Profile ID',
  'Confirm exact Resume': '再開を確定',
  'Resume exact Session…': 'このセッションを再開…',
  'Advanced filters': '詳細な絞り込み',
  'Advanced filters ({count})': '詳細な絞り込み（{count}）',
  'Allow local indexing of limited user-message previews':
      'ユーザーメッセージの一部プレビューをローカルで索引化することを許可',
  'Opt in per view · private local SQLite (not encrypted) · no cloud upload':
      '開くたびに許可が必要 · ローカルの非公開 SQLite（暗号化なし） · クラウドには送信しません',
  '{count} history results': '履歴の結果 {count} 件',
  'Clear local index': 'ローカル索引を消去',
  'Enable local preview indexing to search history.':
      '履歴を検索するには、ローカルでのプレビュー索引作成を許可してください。',
  'Search to find a past Claude or Codex Session.':
      '過去の Claude または Codex のセッションを検索できます。',
  'Follow-up': '追加の指示',
  'Agent report': 'Agent レポート',
};
