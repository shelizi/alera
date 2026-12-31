part of 'alera_localizations.dart';

/// The Agents page: its board, the New Agent dialog and the window that shows a
/// running Agent. Placeholders in {braces} are filled after lookup.
const Map<String, String> _traditionalChineseAgentBoard = <String, String>{
  'Waiting': '等待中',
  'Search Agents': '搜尋 Agent',
  'Clear search': '清除搜尋',
  '{shown} of {total} Agent sessions': '顯示 {total} 個 Agent 工作階段中的 {shown} 個',
  'Waiting / blocked Agents requiring review (not inferred approval)':
      '等待中或受阻、需要你查看的 Agent（不代表需要核准）',
  'Needs You ({count})': '需要你處理（{count}）',
  'Show visible only': '只顯示未隱藏的卡片',
  'Show hidden cards': '顯示已隱藏的卡片',
  'Live Agents': '執行中的 Agent',
  'History Search': '搜尋歷史紀錄',
  'Target: {target}': '對象：{target}',
  'Send an instruction to this Agent without opening its Tab':
      '不開啟分頁，直接傳送指示給這個 Agent',
  'Send': '傳送',
  'No verified live Agent sessions in registered workspaces.':
      '已登錄的工作區沒有已確認的執行中 Agent。',
  'No matching live Agent sessions.': '沒有符合的執行中 Agent。',
  'Unpin Agent': '取消釘選 Agent',
  'Pin Agent to top': '將 Agent 釘選到最上方',
  'Inspect live Agent': '檢視執行中的 Agent',
  'Read': '已讀',
  'Needs review · {state} · last reported {time}':
      '需要查看 · {state} · 最後回報 {time}',
  'Timeline ({count})': '時間軸（{count}）',
  'Open Agent': '開啟 Agent',
  'More actions': '更多動作',
  'Mark as read': '標為已讀',
  'Mark as unread': '標為未讀',
  'Original conversation': '原始對話',
  'Show card': '顯示卡片',
  'Hide (keeps running)': '隱藏（繼續執行）',
  'Interrupt': '中斷',
  'Terminate': '終止',
  'Confirm terminate': '確認終止',
  'Confirm interrupt': '確認中斷',
  'Cancel confirmation': '取消確認',
  'Original Claude/Codex conversation · read only': '原始 Claude/Codex 對話 · 唯讀',
  'Close original conversation': '關閉原始對話',
  'You': '你',
  'Load older conversation messages': '載入較早的對話訊息',
  'Close Agent inspector': '關閉 Agent 檢視視窗',
  'Confirm terminate: this ends the Host PTY and may remove its retained Terminal history. Hide card instead to keep working.':
      '確認終止：這會結束 Host 的終端機，並可能移除保留的終端機紀錄。想讓它繼續工作，請改用隱藏卡片。',
  'Confirm interrupt: this sends the Agent adapter interrupt bytes without terminating its Session.':
      '確認中斷：這會送出中斷鍵給 Agent，但不會終止它的工作階段。',
  'Agent identity changed. Refresh status before controlling.':
      'Agent 的身分已改變。請重新整理狀態後再操作。',
  'Host does not support verified Agent lifecycle control.':
      '這個 Host 不支援經確認的 Agent 中斷與終止。',
  'Requesting verified Agent lifecycle action…': '正在要求 Agent 執行動作…',
  'Host confirmed Session termination. Refresh the Agent list.':
      'Host 已確認工作階段終止。請重新整理 Agent 清單。',
  'Host accepted Agent interrupt. Check its next Hook status.':
      'Host 已接受中斷。請查看 Agent 接下來回報的狀態。',
  'Lifecycle result unconfirmed. Inspect Host status before retrying.':
      '無法確認動作結果。重試前請先查看 Host 狀態。',
  'The original Agent identity changed. Refresh before reading.':
      '原本的 Agent 身分已改變。請重新整理後再讀取。',
  'This Host version does not support restored conversations.':
      '這個 Host 版本不支援讀取原始對話。',
  'Reading original native Session messages (read only)…': '正在讀取原始對話訊息（唯讀）…',
  'No native user/assistant messages found in this page.': '這一頁沒有找到對話訊息。',
  'Native conversation history · read-only (Terminal remains live)':
      '原始對話紀錄 · 唯讀（終端機繼續執行）',
  'History unavailable: this saved Claude/Codex Tab has no unique Host-verified original Session source.':
      '無法讀取紀錄：Host 無法確認這個 Claude/Codex 分頁的原始對話來源。',
  'Enter a prompt up to 4 KiB.': '請輸入最多 4 KiB 的指示。',
  'Agent target changed. Select it again.': '對象 Agent 已改變，請重新選擇。',
  'Current Host does not support guarded Agent input.':
      '目前的 Host 不支援安全傳送指示給 Agent。',
  'Sending to the verified Host Session…': '正在傳送給已確認的 Agent…',
  'Host acknowledged Agent input.': 'Host 已收到給 Agent 的指示。',
  'Host acknowledged input to the previously selected Agent.':
      'Host 已收到給先前所選 Agent 的指示。',
  'Could not confirm delivery. Refresh status before retrying.':
      '無法確認是否送達。重試前請先重新整理狀態。',
  'Agent tab created. New sessions appear after Host/Hook confirmation.':
      '已建立 Agent 分頁。Host 確認後，新的 Agent 就會出現。',
  'Agent Session changed. Pin was not saved.': 'Agent 工作階段已改變，沒有儲存釘選。',
  'Could not save this Agent pin.': '無法儲存這個 Agent 的釘選。',
  'Agent Session changed. Refresh the board.': 'Agent 工作階段已改變，請重新整理看板。',
  'The original Worktree is not available.': '原本的 Worktree 無法使用。',
  'Terminal Session identity changed.': '終端機工作階段已改變。',
  'New Agent': '新增 Agent',
  'Detecting installed Agents…': '正在偵測已安裝的 Agent…',
  'Agent detection failed.': '無法偵測 Agent。',
  'No installed Agents detected. Check Settings.': '沒有偵測到已安裝的 Agent，請檢查設定。',
  'The selected Workspace or Agent changed. Select again.':
      '所選的工作區或 Agent 已改變，請重新選擇。',
  'Could not confirm Agent creation. Check this workspace before retrying.':
      '無法確認是否已建立 Agent。重試前請先查看這個工作區。',
  'Creating…': '正在建立…',
  'Create Agent': '建立 Agent',
  'Session changed. Escape was not sent.': '工作階段已改變，沒有送出 Esc。',
  'Esc sent to this Agent.': '已送出 Esc 給這個 Agent。',
  'Esc delivery could not be confirmed.': '無法確認 Esc 是否送達。',
  'Click Confirm terminate again to end this Host PTY.': '再按一次「確認終止」就會結束這個終端機。',
  'Session changed. No action was taken.': '工作階段已改變，沒有執行任何動作。',
  'Host does not support verified termination.': '這個 Host 不支援經確認的終止。',
  'Host confirmed session termination.': 'Host 已確認工作階段終止。',
  'Termination unconfirmed. Check Host status.': '無法確認是否已終止，請查看 Host 狀態。',
  'Objective': '目標',
  'Latest progress': '最新進度',
  'No progress update yet.': '還沒有進度更新。',
  'Progress timeline ({count})': '進度時間軸（{count}）',
  'No verified milestones yet.': '還沒有已確認的進度。',
  'Live Session': '執行中',
  'Session options': '工作階段選項',
  'Terminate Session…': '終止工作階段…',
  'Type directly in the Terminal. Esc reaches the Agent; close with ×.':
      '直接在終端機輸入。Esc 會送給 Agent，按 × 關閉視窗。',
  'Agent identity is no longer verified; input is disabled.':
      '無法再確認這個 Agent 的身分，已停用輸入。',
};

const Map<String, String> _simplifiedChineseAgentBoard = <String, String>{
  'Waiting': '等待中',
  'Search Agents': '搜索 Agent',
  'Clear search': '清除搜索',
  '{shown} of {total} Agent sessions': '显示 {total} 个 Agent 会话中的 {shown} 个',
  'Waiting / blocked Agents requiring review (not inferred approval)':
      '等待中或受阻、需要你查看的 Agent（不代表需要批准）',
  'Needs You ({count})': '需要你处理（{count}）',
  'Show visible only': '只显示未隐藏的卡片',
  'Show hidden cards': '显示已隐藏的卡片',
  'Live Agents': '运行中的 Agent',
  'History Search': '搜索历史记录',
  'Target: {target}': '目标：{target}',
  'Send an instruction to this Agent without opening its Tab':
      '不打开标签页，直接向此 Agent 发送指示',
  'Send': '发送',
  'No verified live Agent sessions in registered workspaces.':
      '已注册的工作区没有已确认的运行中 Agent。',
  'No matching live Agent sessions.': '没有匹配的运行中 Agent。',
  'Unpin Agent': '取消固定 Agent',
  'Pin Agent to top': '将 Agent 固定到顶部',
  'Inspect live Agent': '查看运行中的 Agent',
  'Read': '已读',
  'Needs review · {state} · last reported {time}':
      '需要查看 · {state} · 最后汇报 {time}',
  'Timeline ({count})': '时间线（{count}）',
  'Open Agent': '打开 Agent',
  'More actions': '更多操作',
  'Mark as read': '标为已读',
  'Mark as unread': '标为未读',
  'Original conversation': '原始对话',
  'Show card': '显示卡片',
  'Hide (keeps running)': '隐藏（继续运行）',
  'Interrupt': '中断',
  'Terminate': '终止',
  'Confirm terminate': '确认终止',
  'Confirm interrupt': '确认中断',
  'Cancel confirmation': '取消确认',
  'Original Claude/Codex conversation · read only': '原始 Claude/Codex 对话 · 只读',
  'Close original conversation': '关闭原始对话',
  'You': '你',
  'Load older conversation messages': '加载更早的对话消息',
  'Close Agent inspector': '关闭 Agent 查看窗口',
  'Confirm terminate: this ends the Host PTY and may remove its retained Terminal history. Hide card instead to keep working.':
      '确认终止：这会结束 Host 的终端，并可能移除保留的终端记录。想让它继续工作，请改用隐藏卡片。',
  'Confirm interrupt: this sends the Agent adapter interrupt bytes without terminating its Session.':
      '确认中断：这会向 Agent 发送中断键，但不会终止它的会话。',
  'Agent identity changed. Refresh status before controlling.':
      'Agent 的身份已改变。请刷新状态后再操作。',
  'Host does not support verified Agent lifecycle control.':
      '此 Host 不支持经确认的 Agent 中断与终止。',
  'Requesting verified Agent lifecycle action…': '正在请求 Agent 执行操作…',
  'Host confirmed Session termination. Refresh the Agent list.':
      'Host 已确认会话终止。请刷新 Agent 列表。',
  'Host accepted Agent interrupt. Check its next Hook status.':
      'Host 已接受中断。请查看 Agent 接下来汇报的状态。',
  'Lifecycle result unconfirmed. Inspect Host status before retrying.':
      '无法确认操作结果。重试前请先查看 Host 状态。',
  'The original Agent identity changed. Refresh before reading.':
      '原来的 Agent 身份已改变。请刷新后再读取。',
  'This Host version does not support restored conversations.':
      '此 Host 版本不支持读取原始对话。',
  'Reading original native Session messages (read only)…': '正在读取原始对话消息（只读）…',
  'No native user/assistant messages found in this page.': '此页没有找到对话消息。',
  'Native conversation history · read-only (Terminal remains live)':
      '原始对话记录 · 只读（终端继续运行）',
  'History unavailable: this saved Claude/Codex Tab has no unique Host-verified original Session source.':
      '无法读取记录：Host 无法确认此 Claude/Codex 标签页的原始对话来源。',
  'Enter a prompt up to 4 KiB.': '请输入最多 4 KiB 的指示。',
  'Agent target changed. Select it again.': '目标 Agent 已改变，请重新选择。',
  'Current Host does not support guarded Agent input.':
      '当前的 Host 不支持安全地向 Agent 发送指示。',
  'Sending to the verified Host Session…': '正在发送给已确认的 Agent…',
  'Host acknowledged Agent input.': 'Host 已收到给 Agent 的指示。',
  'Host acknowledged input to the previously selected Agent.':
      'Host 已收到给先前所选 Agent 的指示。',
  'Could not confirm delivery. Refresh status before retrying.':
      '无法确认是否送达。重试前请先刷新状态。',
  'Agent tab created. New sessions appear after Host/Hook confirmation.':
      '已创建 Agent 标签页。Host 确认后，新的 Agent 就会出现。',
  'Agent Session changed. Pin was not saved.': 'Agent 会话已改变，固定状态没有保存。',
  'Could not save this Agent pin.': '无法保存此 Agent 的固定状态。',
  'Agent Session changed. Refresh the board.': 'Agent 会话已改变，请刷新看板。',
  'The original Worktree is not available.': '原来的 Worktree 不可用。',
  'Terminal Session identity changed.': '终端会话已改变。',
  'New Agent': '新建 Agent',
  'Detecting installed Agents…': '正在检测已安装的 Agent…',
  'Agent detection failed.': '无法检测 Agent。',
  'No installed Agents detected. Check Settings.': '没有检测到已安装的 Agent，请检查设置。',
  'The selected Workspace or Agent changed. Select again.':
      '所选的工作区或 Agent 已改变，请重新选择。',
  'Could not confirm Agent creation. Check this workspace before retrying.':
      '无法确认是否已创建 Agent。重试前请先查看此工作区。',
  'Creating…': '正在创建…',
  'Create Agent': '创建 Agent',
  'Session changed. Escape was not sent.': '会话已改变，没有发送 Esc。',
  'Esc sent to this Agent.': '已向此 Agent 发送 Esc。',
  'Esc delivery could not be confirmed.': '无法确认 Esc 是否送达。',
  'Click Confirm terminate again to end this Host PTY.': '再点一次“确认终止”就会结束此终端。',
  'Session changed. No action was taken.': '会话已改变，没有执行任何操作。',
  'Host does not support verified termination.': '此 Host 不支持经确认的终止。',
  'Host confirmed session termination.': 'Host 已确认会话终止。',
  'Termination unconfirmed. Check Host status.': '无法确认是否已终止，请查看 Host 状态。',
  'Objective': '目标',
  'Latest progress': '最新进度',
  'No progress update yet.': '还没有进度更新。',
  'Progress timeline ({count})': '进度时间线（{count}）',
  'No verified milestones yet.': '还没有已确认的进度。',
  'Live Session': '运行中',
  'Session options': '会话选项',
  'Terminate Session…': '终止会话…',
  'Type directly in the Terminal. Esc reaches the Agent; close with ×.':
      '直接在终端输入。Esc 会发送给 Agent，点 × 关闭窗口。',
  'Agent identity is no longer verified; input is disabled.':
      '无法再确认此 Agent 的身份，已停用输入。',
};

const Map<String, String> _japaneseAgentBoard = <String, String>{
  'Waiting': '待機中',
  'Search Agents': 'Agent を検索',
  'Clear search': '検索をクリア',
  '{shown} of {total} Agent sessions': '{total} 件中 {shown} 件の Agent セッション',
  'Waiting / blocked Agents requiring review (not inferred approval)':
      '確認が必要な待機中またはブロック中の Agent（承認が必要とは限りません）',
  'Needs You ({count})': '要対応（{count}）',
  'Show visible only': '表示中のカードのみ表示',
  'Show hidden cards': '非表示のカードを表示',
  'Live Agents': '実行中の Agent',
  'History Search': '履歴を検索',
  'Target: {target}': '対象：{target}',
  'Send an instruction to this Agent without opening its Tab':
      'タブを開かずにこの Agent へ指示を送信',
  'Send': '送信',
  'No verified live Agent sessions in registered workspaces.':
      '登録済みのワークスペースに確認済みの実行中 Agent はありません。',
  'No matching live Agent sessions.': '一致する実行中の Agent はありません。',
  'Unpin Agent': 'Agent のピン留めを解除',
  'Pin Agent to top': 'Agent を一番上にピン留め',
  'Inspect live Agent': '実行中の Agent を確認',
  'Read': '既読',
  'Needs review · {state} · last reported {time}':
      '要確認 · {state} · 最終報告 {time}',
  'Timeline ({count})': 'タイムライン（{count}）',
  'Open Agent': 'Agent を開く',
  'More actions': 'その他の操作',
  'Mark as read': '既読にする',
  'Mark as unread': '未読にする',
  'Original conversation': '元の会話',
  'Show card': 'カードを表示',
  'Hide (keeps running)': '非表示（実行は継続）',
  'Interrupt': '中断',
  'Terminate': '終了',
  'Confirm terminate': '終了を確定',
  'Confirm interrupt': '中断を確定',
  'Cancel confirmation': '確認を取り消す',
  'Original Claude/Codex conversation · read only':
      '元の Claude/Codex の会話 · 読み取り専用',
  'Close original conversation': '元の会話を閉じる',
  'You': 'あなた',
  'Load older conversation messages': '以前の会話メッセージを読み込む',
  'Close Agent inspector': 'Agent の確認ウィンドウを閉じる',
  'Confirm terminate: this ends the Host PTY and may remove its retained Terminal history. Hide card instead to keep working.': '終了の確認：Host のターミナルが終了し、保持されている履歴が削除されることがあります。作業を続けさせる場合は、カードを非表示にしてください。',
  'Confirm interrupt: this sends the Agent adapter interrupt bytes without terminating its Session.':
      '中断の確認：Agent に中断キーを送信します。セッションは終了しません。',
  'Agent identity changed. Refresh status before controlling.':
      'Agent の識別情報が変わりました。状態を更新してから操作してください。',
  'Host does not support verified Agent lifecycle control.':
      'この Host は確認済み Agent の中断と終了に対応していません。',
  'Requesting verified Agent lifecycle action…': 'Agent への操作を要求しています…',
  'Host confirmed Session termination. Refresh the Agent list.':
      'Host がセッションの終了を確認しました。Agent の一覧を更新してください。',
  'Host accepted Agent interrupt. Check its next Hook status.':
      'Host が中断を受け付けました。Agent の次の状態を確認してください。',
  'Lifecycle result unconfirmed. Inspect Host status before retrying.':
      '操作の結果を確認できません。再試行する前に Host の状態を確認してください。',
  'The original Agent identity changed. Refresh before reading.':
      '元の Agent の識別情報が変わりました。更新してから読み込んでください。',
  'This Host version does not support restored conversations.':
      'この Host のバージョンは元の会話の読み込みに対応していません。',
  'Reading original native Session messages (read only)…':
      '元の会話メッセージを読み込んでいます（読み取り専用）…',
  'No native user/assistant messages found in this page.':
      'このページに会話メッセージはありません。',
  'Native conversation history · read-only (Terminal remains live)':
      '元の会話の履歴 · 読み取り専用（ターミナルは実行中のまま）',
  'History unavailable: this saved Claude/Codex Tab has no unique Host-verified original Session source.':
      '履歴を読み込めません。Host はこの Claude/Codex タブの元の会話を特定できませんでした。',
  'Enter a prompt up to 4 KiB.': '4 KiB 以内の指示を入力してください。',
  'Agent target changed. Select it again.': '対象の Agent が変わりました。選び直してください。',
  'Current Host does not support guarded Agent input.':
      '現在の Host は Agent への安全な指示の送信に対応していません。',
  'Sending to the verified Host Session…': '確認済みの Agent に送信しています…',
  'Host acknowledged Agent input.': 'Host が Agent への指示を受け取りました。',
  'Host acknowledged input to the previously selected Agent.':
      'Host が前に選択した Agent への指示を受け取りました。',
  'Could not confirm delivery. Refresh status before retrying.':
      '届いたか確認できません。再試行する前に状態を更新してください。',
  'Agent tab created. New sessions appear after Host/Hook confirmation.':
      'Agent のタブを作成しました。Host が確認すると新しい Agent が表示されます。',
  'Agent Session changed. Pin was not saved.':
      'Agent のセッションが変わったため、ピン留めは保存されませんでした。',
  'Could not save this Agent pin.': 'この Agent のピン留めを保存できませんでした。',
  'Agent Session changed. Refresh the board.':
      'Agent のセッションが変わりました。ボードを更新してください。',
  'The original Worktree is not available.': '元の Worktree は利用できません。',
  'Terminal Session identity changed.': 'ターミナルのセッションが変わりました。',
  'New Agent': '新規 Agent',
  'Detecting installed Agents…': 'インストール済みの Agent を検出しています…',
  'Agent detection failed.': 'Agent を検出できませんでした。',
  'No installed Agents detected. Check Settings.':
      'インストール済みの Agent が見つかりません。設定を確認してください。',
  'The selected Workspace or Agent changed. Select again.':
      '選択したワークスペースまたは Agent が変わりました。選び直してください。',
  'Could not confirm Agent creation. Check this workspace before retrying.':
      'Agent が作成されたか確認できません。再試行する前にこのワークスペースを確認してください。',
  'Creating…': '作成しています…',
  'Create Agent': 'Agent を作成',
  'Session changed. Escape was not sent.': 'セッションが変わったため、Esc は送信されませんでした。',
  'Esc sent to this Agent.': 'この Agent に Esc を送信しました。',
  'Esc delivery could not be confirmed.': 'Esc が届いたか確認できません。',
  'Click Confirm terminate again to end this Host PTY.':
      '「終了を確定」をもう一度押すと、このターミナルが終了します。',
  'Session changed. No action was taken.': 'セッションが変わったため、何も実行しませんでした。',
  'Host does not support verified termination.': 'この Host は確認済みの終了に対応していません。',
  'Host confirmed session termination.': 'Host がセッションの終了を確認しました。',
  'Termination unconfirmed. Check Host status.':
      '終了したか確認できません。Host の状態を確認してください。',
  'Objective': '目標',
  'Latest progress': '最新の進捗',
  'No progress update yet.': '進捗の更新はまだありません。',
  'Progress timeline ({count})': '進捗のタイムライン（{count}）',
  'No verified milestones yet.': '確認済みの進捗はまだありません。',
  'Live Session': '実行中のセッション',
  'Session options': 'セッションのオプション',
  'Terminate Session…': 'セッションを終了…',
  'Type directly in the Terminal. Esc reaches the Agent; close with ×.':
      'ターミナルに直接入力できます。Esc は Agent に送信されます。閉じるには × を押してください。',
  'Agent identity is no longer verified; input is disabled.':
      'この Agent を確認できなくなったため、入力を無効にしました。',
};
