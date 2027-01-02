part of 'alera_localizations.dart';

/// Synchronizing the lead and the group chat. Placeholders in {braces} are
/// filled after lookup.
const Map<String, String> _traditionalChineseLeadSettings = <String, String>{
  'Combine Agent Reports': '整合 Agent 回報',
  'Finished reports wait for each other, and the lead is woken once for them.':
      '完工回報會互相等待，一起喚醒組長一次。',
  'Review': '檢視',
  'Your server is too old for the lead settings. Update it to synchronize them. Everything else is still synchronized.':
      '你的伺服器版本太舊，還不能同步組長設定。更新伺服器後即可使用，其他設定照常同步。',
  'Update the Runtime Host to synchronize the lead settings. Everything else is still synchronized.':
      '請更新 Runtime Host 才能同步組長設定，其他設定照常同步。',
  'Lead And Group Chat': '組長和群組聊天室',
  'The name, instructions, picture, pin and Agent of the lead and the settings of the group chat. Conversations, memory, folders and sign-ins stay on this computer.':
      '同步組長的名稱、指令、頭像、釘選和 Agent，以及群組聊天室的設定。對話、記憶、資料夾和登入資料留在這台電腦。',
  'This computer has no lead yet, so only the settings of the group chat are compared.':
      '這台電腦還沒有組長，所以只比較群組聊天室的設定。',
  'Everything is the same on both sides.': '兩邊的設定相同。',
  'Only these settings change. A running answer ends first, and the lead reads new instructions with your next message.':
      '只會變更這些設定。進行中的回答會先完成，組長在你下一則訊息時讀取新指令。',
  'Saved on this computer and on your server.': '已儲存到這台電腦和你的伺服器。',
  'Saved on this computer.': '已儲存到這台電腦。',
  'Saved on this computer. The upload did not finish, so retry it.':
      '已儲存到這台電腦，但上傳沒有完成，請重試。',
  'Saved on this computer, but another computer uploaded first. Review the changes again.':
      '已儲存到這台電腦，但另一台電腦先上傳了，請重新檢查變更。',
  'Nothing is on the server yet.': '伺服器上還沒有這些設定。',
  'Version {revision} from {device}': '版本 {revision}，來自 {device}',
  'This is an older version.': '這是較舊的版本。',
  'Not On The Server': '伺服器上沒有',
  'Replace The Instructions On This Computer': '取代這台電腦上的指令',
  'Let The Lead Start Workers Without Asking': '允許組長不先詢問就派工',
  'It was not uploaded yet.': '尚未上傳。',
  'Changed on this computer.': '這台電腦改過。',
  'Changed on another computer.': '另一台電腦改過。',
  'Both sides differ. Choose what to keep.': '兩邊不同，請選擇要保留哪一個。',
  'Keep This Computer': '保留這台電腦',
  'Do Not Upload': '不要上傳',
  'Use The Server': '使用伺服器',
  'Lead Name': '組長名稱',
  'Lead Instructions': '預設指令',
  'Picture': '頭像',
  'Pinned': '釘選',
  'Agent, Model And Effort': 'Agent、模型和思考程度',
  'Ask Before Starting Workers': '派工前先問我',
  'Undo Send': '收回傳送',
  'Live Replies': '即時顯示回覆',
  'Automatic Turns A Day': '每日自動通知次數',
  'Automatic Checks': '自動確認',
  'Default Model': '預設模型',
  'Default Instructions': '預設指令',
  'Automatic': '自動',
  'On': '開',
  'Off': '關',
  'Keep The Cache Alive': '保持快取',
  'Stop after {hours} hours without you': '你離開 {hours} 小時後停止',
  'Check silent Agents after {minutes} minutes': 'Agent 沒有動靜 {minutes} 分鐘後確認',
  '{minutes} minutes': '{minutes} 分鐘',
  'Each computer counts on its own, so two computers use twice as much.':
      '每台電腦各自計算，兩台一起用就是兩倍。',
  '{agent} is not installed on this computer. The choice is kept, and the lead goes on with {current}.':
      '這台沒有安裝 {agent}。會保留這個選擇，組長繼續使用 {current}。',
  '{agent} does not offer {model} on this computer and uses its default model.':
      '這台的 {agent} 沒有提供 {model}，會使用它的預設模型。',
  'Used for the next new conversation. Now in use: {current}. Change it beside Send.':
      '下次開新對話時使用。目前使用：{current}，可在傳送按鈕旁更改。',
  'Line {line} may hold a key or a password: {text}':
      '第 {line} 行可能含有金鑰或密碼：{text}',
  'Line {line} has an address with a password: {text}':
      '第 {line} 行的網址含有密碼：{text}',
  'Line {line} names a folder of this computer: {text}':
      '第 {line} 行含有這台電腦的路徑：{text}',
  'Text To Upload': '要上傳的文字',
  'Your server and its backups can read this text.': '你的伺服器和它的備份讀得到這些文字。',
  'The text changed. Check it before you go on.': '文字已變更，請先檢查再繼續。',
  'Check The Text': '檢查文字',
  'These instructions were only a note on this computer so far. Uploading them also gives them to the Agent.':
      '這些指令以前只是這台電腦上的備註。上傳後也會交給 Agent。',
  'Upload These Instructions': '上傳這些指令',
  'The settings changed in the meantime. Review them again.':
      '設定在這段期間已變更，請重新檢查。',
  'The settings on this computer changed. Review them again.':
      '這台電腦的設定已變更，請重新檢查。',
  'The settings changed. Review them again.': '設定已變更，請重新檢查。',
  'Finish the current account operation first.': '請先等目前的帳號操作完成。',
  'The shared lead settings have something this version does not know. Update Alera on this computer.':
      '伺服器上的組長設定含有這個版本不認得的內容，請更新這台電腦的 Alera。',
};

const Map<String, String> _simplifiedChineseLeadSettings = <String, String>{
  'Combine Agent Reports': '整合 Agent 回报',
  'Finished reports wait for each other, and the lead is woken once for them.':
      '完工回报会互相等待，一起唤醒组长一次。',
  'Review': '查看',
  'Your server is too old for the lead settings. Update it to synchronize them. Everything else is still synchronized.':
      '你的服务器版本太旧，还不能同步组长设置。更新服务器后即可使用，其他设置照常同步。',
  'Update the Runtime Host to synchronize the lead settings. Everything else is still synchronized.':
      '请更新 Runtime Host 才能同步组长设置，其他设置照常同步。',
  'Lead And Group Chat': '组长和群组聊天室',
  'The name, instructions, picture, pin and Agent of the lead and the settings of the group chat. Conversations, memory, folders and sign-ins stay on this computer.':
      '同步组长的名称、指令、头像、置顶和 Agent，以及群组聊天室的设置。对话、记忆、文件夹和登录数据留在这台电脑。',
  'This computer has no lead yet, so only the settings of the group chat are compared.':
      '这台电脑还没有组长，所以只比较群组聊天室的设置。',
  'Everything is the same on both sides.': '两边的设置相同。',
  'Only these settings change. A running answer ends first, and the lead reads new instructions with your next message.':
      '只会更改这些设置。进行中的回答会先完成，组长在你下一条消息时读取新指令。',
  'Saved on this computer and on your server.': '已保存到这台电脑和你的服务器。',
  'Saved on this computer.': '已保存到这台电脑。',
  'Saved on this computer. The upload did not finish, so retry it.':
      '已保存到这台电脑，但上传没有完成，请重试。',
  'Saved on this computer, but another computer uploaded first. Review the changes again.':
      '已保存到这台电脑，但另一台电脑先上传了，请重新检查更改。',
  'Nothing is on the server yet.': '服务器上还没有这些设置。',
  'Version {revision} from {device}': '版本 {revision}，来自 {device}',
  'This is an older version.': '这是较旧的版本。',
  'Not On The Server': '服务器上没有',
  'Replace The Instructions On This Computer': '替换这台电脑上的指令',
  'Let The Lead Start Workers Without Asking': '允许组长不先询问就派工',
  'It was not uploaded yet.': '尚未上传。',
  'Changed on this computer.': '这台电脑改过。',
  'Changed on another computer.': '另一台电脑改过。',
  'Both sides differ. Choose what to keep.': '两边不同，请选择要保留哪一个。',
  'Keep This Computer': '保留这台电脑',
  'Do Not Upload': '不要上传',
  'Use The Server': '使用服务器',
  'Lead Name': '组长名称',
  'Lead Instructions': '默认指令',
  'Picture': '头像',
  'Pinned': '置顶',
  'Agent, Model And Effort': 'Agent、模型和思考程度',
  'Ask Before Starting Workers': '派工前先问我',
  'Undo Send': '撤回发送',
  'Live Replies': '实时显示回复',
  'Automatic Turns A Day': '每日自动通知次数',
  'Automatic Checks': '自动确认',
  'Default Model': '默认模型',
  'Default Instructions': '默认指令',
  'Automatic': '自动',
  'On': '开',
  'Off': '关',
  'Keep The Cache Alive': '保持缓存',
  'Stop after {hours} hours without you': '你离开 {hours} 小时后停止',
  'Check silent Agents after {minutes} minutes': 'Agent 没有动静 {minutes} 分钟后确认',
  '{minutes} minutes': '{minutes} 分钟',
  'Each computer counts on its own, so two computers use twice as much.':
      '每台电脑各自计算，两台一起用就是两倍。',
  '{agent} is not installed on this computer. The choice is kept, and the lead goes on with {current}.':
      '这台没有安装 {agent}。会保留这个选择，组长继续使用 {current}。',
  '{agent} does not offer {model} on this computer and uses its default model.':
      '这台的 {agent} 没有提供 {model}，会使用它的默认模型。',
  'Used for the next new conversation. Now in use: {current}. Change it beside Send.':
      '下次开新对话时使用。当前使用：{current}，可在发送按钮旁更改。',
  'Line {line} may hold a key or a password: {text}':
      '第 {line} 行可能含有密钥或密码：{text}',
  'Line {line} has an address with a password: {text}':
      '第 {line} 行的网址含有密码：{text}',
  'Line {line} names a folder of this computer: {text}':
      '第 {line} 行含有这台电脑的路径：{text}',
  'Text To Upload': '要上传的文字',
  'Your server and its backups can read this text.': '你的服务器和它的备份读得到这些文字。',
  'The text changed. Check it before you go on.': '文字已更改，请先检查再继续。',
  'Check The Text': '检查文字',
  'These instructions were only a note on this computer so far. Uploading them also gives them to the Agent.':
      '这些指令以前只是这台电脑上的备注。上传后也会交给 Agent。',
  'Upload These Instructions': '上传这些指令',
  'The settings changed in the meantime. Review them again.':
      '设置在这段期间已更改，请重新检查。',
  'The settings on this computer changed. Review them again.':
      '这台电脑的设置已更改，请重新检查。',
  'The settings changed. Review them again.': '设置已更改，请重新检查。',
  'Finish the current account operation first.': '请先等当前的账号操作完成。',
  'The shared lead settings have something this version does not know. Update Alera on this computer.':
      '服务器上的组长设置含有这个版本不认得的内容，请更新这台电脑的 Alera。',
};

const Map<String, String> _japaneseLeadSettings = <String, String>{
  'Combine Agent Reports': 'Agent の報告をまとめる',
  'Finished reports wait for each other, and the lead is woken once for them.':
      '完了報告はまとめて待ち、リーダーを一度だけ起こします。',
  'Review': '確認',
  'Your server is too old for the lead settings. Update it to synchronize them. Everything else is still synchronized.':
      'サーバーが古いため、リーダー設定を同期できません。サーバーを更新すると使えます。ほかの設定は引き続き同期されます。',
  'Update the Runtime Host to synchronize the lead settings. Everything else is still synchronized.':
      'リーダー設定を同期するには Runtime Host を更新してください。ほかの設定は引き続き同期されます。',
  'Lead And Group Chat': 'リーダーとグループチャット',
  'The name, instructions, picture, pin and Agent of the lead and the settings of the group chat. Conversations, memory, folders and sign-ins stay on this computer.': 'リーダーの名前、指示、画像、固定、Agent と、グループチャットの設定を同期します。会話、メモリ、フォルダー、サインイン情報はこのコンピューターに残ります。',
  'This computer has no lead yet, so only the settings of the group chat are compared.':
      'このコンピューターにはまだリーダーがいないため、グループチャットの設定だけを比較します。',
  'Everything is the same on both sides.': '両方の設定は同じです。',
  'Only these settings change. A running answer ends first, and the lead reads new instructions with your next message.':
      '変更されるのはこれらの設定だけです。進行中の回答は最後まで続き、リーダーは次のメッセージで新しい指示を読みます。',
  'Saved on this computer and on your server.': 'このコンピューターとサーバーに保存しました。',
  'Saved on this computer.': 'このコンピューターに保存しました。',
  'Saved on this computer. The upload did not finish, so retry it.':
      'このコンピューターに保存しましたが、アップロードは完了していません。再試行してください。',
  'Saved on this computer, but another computer uploaded first. Review the changes again.':
      'このコンピューターに保存しましたが、別のコンピューターが先にアップロードしました。変更をもう一度確認してください。',
  'Nothing is on the server yet.': 'サーバーにはまだありません。',
  'Version {revision} from {device}': 'バージョン {revision}（{device}）',
  'This is an older version.': 'これは古いバージョンです。',
  'Not On The Server': 'サーバーにありません',
  'Replace The Instructions On This Computer': 'このコンピューターの指示を置き換える',
  'Let The Lead Start Workers Without Asking': '確認なしでリーダーがワーカーを開始することを許可',
  'It was not uploaded yet.': 'まだアップロードされていません。',
  'Changed on this computer.': 'このコンピューターで変更されました。',
  'Changed on another computer.': '別のコンピューターで変更されました。',
  'Both sides differ. Choose what to keep.': '両方が異なります。残す方を選んでください。',
  'Keep This Computer': 'このコンピューターを保持',
  'Do Not Upload': 'アップロードしない',
  'Use The Server': 'サーバーを使用',
  'Lead Name': 'リーダー名',
  'Lead Instructions': '指示',
  'Picture': '画像',
  'Pinned': '固定',
  'Agent, Model And Effort': 'Agent、モデル、思考レベル',
  'Ask Before Starting Workers': 'ワーカー開始前に確認',
  'Undo Send': '送信の取り消し',
  'Live Replies': '返信をリアルタイム表示',
  'Automatic Turns A Day': '1 日の自動通知回数',
  'Automatic Checks': '自動確認',
  'Default Model': '既定のモデル',
  'Default Instructions': '既定の指示',
  'Automatic': '自動',
  'On': 'オン',
  'Off': 'オフ',
  'Keep The Cache Alive': 'キャッシュを維持',
  'Stop after {hours} hours without you': '操作がないまま {hours} 時間で停止',
  'Check silent Agents after {minutes} minutes':
      '応答のない Agent を {minutes} 分後に確認',
  '{minutes} minutes': '{minutes} 分',
  'Each computer counts on its own, so two computers use twice as much.':
      'コンピューターごとに数えるため、2 台では 2 倍になります。',
  '{agent} is not installed on this computer. The choice is kept, and the lead goes on with {current}.':
      'このコンピューターには {agent} がインストールされていません。選択は保持され、リーダーは {current} を使い続けます。',
  '{agent} does not offer {model} on this computer and uses its default model.':
      'このコンピューターの {agent} には {model} がないため、既定のモデルを使います。',
  'Used for the next new conversation. Now in use: {current}. Change it beside Send.':
      '次の新しい会話から使います。現在: {current}。送信ボタンの横で変更できます。',
  'Line {line} may hold a key or a password: {text}':
      '{line} 行目にキーやパスワードが含まれている可能性があります: {text}',
  'Line {line} has an address with a password: {text}':
      '{line} 行目のアドレスにパスワードが含まれています: {text}',
  'Line {line} names a folder of this computer: {text}':
      '{line} 行目にこのコンピューターのフォルダーがあります: {text}',
  'Text To Upload': 'アップロードするテキスト',
  'Your server and its backups can read this text.':
      'サーバーとそのバックアップはこのテキストを読めます。',
  'The text changed. Check it before you go on.': 'テキストが変更されました。続ける前に確認してください。',
  'Check The Text': 'テキストを確認',
  'These instructions were only a note on this computer so far. Uploading them also gives them to the Agent.':
      'この指示はこれまでこのコンピューターのメモでした。アップロードすると Agent にも渡されます。',
  'Upload These Instructions': 'この指示をアップロード',
  'The settings changed in the meantime. Review them again.':
      'その間に設定が変更されました。もう一度確認してください。',
  'The settings on this computer changed. Review them again.':
      'このコンピューターの設定が変更されました。もう一度確認してください。',
  'The settings changed. Review them again.': '設定が変更されました。もう一度確認してください。',
  'Finish the current account operation first.': '先に現在のアカウント操作を完了してください。',
  'The shared lead settings have something this version does not know. Update Alera on this computer.':
      'サーバーのリーダー設定に、このバージョンが認識できない内容があります。このコンピューターの Alera を更新してください。',
};
