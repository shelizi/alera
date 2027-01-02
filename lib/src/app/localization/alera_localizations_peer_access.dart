part of 'alera_localizations.dart';

/// Peer access (accepting work from other Alera computers). Placeholders in
/// {braces} are filled after lookup.
const Map<String, String> _traditionalChinesePeerAccess = <String, String>{
  'Request Expired': '請求已過期',
  'It was not approved in time. Connect again and approve it on that computer.':
      '對方沒有在時間內批准。請重新連線，並在那台電腦上批准。',
  'Selected: {selected}/{total}': '已選 {selected}/{total}',
  'Show All ({count})': '顯示全部（{count}）',
  'Other Computers': '其他電腦',
  'Accept work from other Alera computers on your account.':
      '接受來自同一帳號其他 Alera 電腦的派工。',
  'Access From Other Computers': '接受其他電腦派工',
  'Allowed Agents': '允許的 Agent',
  'Pairing Requests': '配對請求',
  'Approved Computers': '已批准的電腦',
  'Recent Activity': '近期活動紀錄',
  'Other computer access unavailable': '無法取得其他電腦設定',
  'Accept Work From Other Computers': '接受來自其他電腦的派工',
  'Allow approved computers on your Alera account to dispatch work to this computer.':
      '允許 Alera 帳號中已批准的電腦派工到這台電腦。',
  'Security Notice': '安全提醒',
  'Agents dispatched by another computer run as the current user on this computer. Project limits are not a sandbox.':
      '其他電腦派來的 Agent 會以這台電腦目前使用者的身分執行，專案限制不是沙盒。',
  'Private Cloud Disabled': '私有雲未啟用',
  'Enable your own private cloud server before accepting work from other computers.':
      '請先啟用自己的私有雲伺服器，再開啟接受其他電腦派工。',
  'Sign In Required': '需要登入',
  'Sign in to your Alera account before accepting work from other computers.':
      '請先登入 Alera 帳號，再開啟接受其他電腦派工。',
  'Relay Status': '轉發狀態',
  'Connected to the encrypted relay.': '已連上加密轉發。',
  'Connecting to the relay.': '正在連線到轉發。',
  'The relay is unavailable. Reconnecting automatically.': '轉發暫時無法使用，正在自動重連。',
  'Authorization failed. Review your Alera account sign-in.':
      '授權失敗，請檢查你的 Alera 帳號登入狀態。',
  'The relay is not connected.': '轉發尚未連線。',
  'This runtime does not report relay connection health.': '此執行環境未回報轉發連線狀態。',
  'Not Accepting': '未接受派工',
  'Accepting Work': '接受派工中',
  'Enabled, but no project is selected so nothing is offered.':
      '已啟用，但尚未勾選任何專案，目前不會對外開放。',
  'Max Concurrent Tasks': '同時任務上限',
  'Maximum remote tasks running at the same time (1 to 8).':
      '同時執行的遠端任務數量上限（1 到 8）。',
  'Daily Task Limit': '每日任務上限',
  'Maximum remote tasks accepted per day (1 to 200).':
      '每天最多接受的遠端任務數量（1 到 200）。',
  'Allowed Projects': '允許的專案',
  'Choose which projects other computers can dispatch work into. Project limits are not a sandbox.':
      '選擇允許其他電腦派工的專案。專案限制不是沙盒。',
  'Choose which agent profiles other computers can run.':
      '選擇允許其他電腦執行的 Agent Profile。',
  'Review incoming six-digit verification codes.': '檢視收到的六位數驗證碼。',
  'Limit, revoke, or forget computers allowed to dispatch work.':
      '限制、撤銷或忘記允許派工的電腦。',
  'View 90-day metadata-only peer access history.': '檢視過去 90 天的中繼資料活動紀錄。',
  'No projects found.': '找不到專案。',
  'Save Changes': '儲存變更',
  'Saving…': '儲存中…',
  'Changes saved.': '變更已儲存。',
  'Discard Changes': '放棄變更',
  'Unsaved changes': '有未儲存的變更',
  'Select which agent profiles other computers can run. Profiles that skip permission prompts require explicit confirmation for every listed risk.':
      '選擇允許其他電腦執行的 Agent Profile。會跳過權限提示的 Profile 必須逐一確認所有風險。',
  'No agent profiles found.': '找不到 Agent Profile。',
  'No Risks Reported': '無已知風險',
  'Needs Reconfirmation': '需要重新確認',
  'Confirmed': '已確認',
  'Review Risks': '檢視風險',
  'Confirm Agent Profile Risks': '確認 Agent Profile 風險',
  '"{name}" reports the following permissions or risks. Only allow it if you trust approved computers to run it without these safeguards:':
      '「{name}」回報了以下權限或風險。只有在你信任已批准的電腦可在少了這些保護下執行時才允許：',
  'I Understand And Allow': '我了解並允許',
  'Enable Access From Other Computers?': '確定要接受其他電腦派工？',
  'Allowing other computers to dispatch work carries real risk. Agents run as the current user on this computer, and project limits are not a sandbox.':
      '允許其他電腦派工具有實際風險。Agent 會以這台電腦目前使用者的身分執行，專案限制不是沙盒。',
  'Enable Access': '啟用派工',
  'Active Work Handling': '處理進行中的工作',
  'Access is being closed while remote tasks may still be running. Choose what to do with active tasks.':
      '關閉權限時可能還有遠端派來的任務在執行，請選擇如何處理這些工作。',
  'Stop Active Work': '停止進行中的工作',
  'Keep Active Work': '保留進行中的工作',
  'Ask In Group Chat': '在群組聊天室詢問',
  'Stopped {count} active task(s).': '已停止 {count} 個進行中的工作。',
  'Kept {count} active task(s) running.': '已保留 {count} 個進行中的工作繼續執行。',
  'Cancelled {count} task(s) that waited for files.': '已取消 {count} 個還在等待檔案的工作。',
  'Asked in the group chat whether to stop or keep active work.':
      '已在群組聊天室詢問要停止或保留進行中的工作。',
  'Access was updated, but handling active work failed. Check recent activity and the group chat.':
      '權限已更新，但處理進行中的工作失敗，請檢查近期活動紀錄與群組聊天室。',
  'No pending pairing requests.': '目前沒有待處理的配對請求。',
  'Verification Code': '驗證碼',
  'Confirm this six-digit code matches the requesting computer before approving.':
      '批准前，請確認這組六位數驗證碼與發起請求的電腦相同。',
  'Expires in {time}': '{time}後過期',
  'Expired': '已過期',
  'Approve': '批准',
  'Refuse': '拒絕',
  'No approved computers yet.': '尚未批准任何電腦。',
  'Allowed': '已允許',
  'Key Changed': '金鑰已變更',
  'Revoked': '已撤銷',
  'All allowed projects': '所有已允許的專案',
  '{count} project(s)': '{count} 個專案',
  'All allowed agents': '所有已允許的 Agent',
  '{count} agent(s)': '{count} 個 Agent',
  'Approved: {time}': '批准時間：{time}',
  'Last seen: {time}': '最後連線：{time}',
  'Never': '從未',
  'Limit Access': '限制範圍',
  'Revoke': '撤銷',
  'Forget': '忘記',
  'Limit Access For {name}': '限制「{name}」的範圍',
  'Restrict this computer to a subset of the projects and agent profiles allowed above. It can never exceed global limits.':
      '將這台電腦限制在上述已允許的專案與 Agent Profile 子集合內，不可超過全域上限。',
  'All Allowed Projects': '所有已允許的專案',
  'All Allowed Agents': '所有已允許的 Agent',
  'Revoke {name}?': '確定要撤銷「{name}」？',
  'This computer loses access immediately. Choose what to do with any active work it dispatched.':
      '這台電腦會立刻失去權限。請選擇如何處理它已派出的進行中工作。',
  'Forget {name}?': '確定要忘記「{name}」？',
  'This computer is removed from the list and loses access immediately. Choose what to do with any active work it dispatched.':
      '這台電腦會從清單移除並立刻失去權限。請選擇如何處理它已派出的進行中工作。',
  'Metadata only from the past 90 days (up to 200 entries). No prompts, file contents, or paths are recorded.':
      '僅保留過去 90 天的中繼資料（最多 200 筆），不記錄提示詞、檔案內容或路徑。',
  'No activity recorded yet.': '尚無活動紀錄。',
  'Show Activity Log': '顯示活動紀錄',
  'Hide Activity Log': '隱藏活動紀錄',
  'Loading…': '載入中…',
  'Unknown': '未知',
  'Work ID: {id}': '工作編號：{id}',
  'Reason: {reason}': '原因：{reason}',
  'OK': '成功',
  'Refused': '已拒絕',
  'Failed': '失敗',
  'Uses a custom launch command that Alera cannot inspect.':
      '使用自訂啟動指令，Alera 無法檢查其行為。',
  'Runs a custom executable chosen in the settings.':
      '執行設定中自行指定的執行檔。',
  'Uses an unknown agent type whose approvals Alera cannot verify.':
      '使用未知的 Agent 類型，Alera 無法確認其權限提示行為。',
  'Does not declare known approval settings.': '未宣告已知的審批設定。',
  'Bypasses approvals and sandbox checks.': '會略過審批與沙盒檢查。',
  'Grants full unrestricted filesystem and system access.':
      '授與完整且不受限的檔案系統與系統存取權。',
  'Never asks before running actions.': '執行操作前從不詢問。',
  'Bypasses permission prompts.': '會跳過權限提示。',
  'Runs actions without asking for confirmation.': '直接執行操作，不要求確認。',
  'Allows skipping permission prompts.': '允許跳過權限提示。',
  'Automatically allows all tool actions.': '自動允許所有工具操作。',
  'Runs autonomously in autopilot mode.': '以自動駕駛模式自主執行。',
  'Proceeds without asking the user.': '不詢問使用者便繼續執行。',
  'Forces tool execution without approval prompts.': '強制執行工具，不顯示審批提示。',
  'Runs with the sandbox disabled.': '在停用沙盒的情況下執行。',
  'Automatically trusts the workspace.': '自動信任工作區。',
  'Skips permission checks.': '跳過權限檢查。',
  'Automatically approves actions.': '自動核准操作。',
  'Automatically approves project trust prompts.': '自動核准專案信任提示。',
  'Uses dangerous mode without permission prompts.': '使用危險模式，不顯示權限提示。',
  'Uses smart auto-approval mode.': '使用智慧自動核准模式。',
  'Automatically approves actions classified as safe.': '自動核准判定為安全的操作。',
  'Changes files without asking.': '不經詢問就變更檔案。',
  'The settings changed in the meantime. Refresh and try again.':
      '設定在這段期間已變更，請重新整理後再試。',
  'A selected project is no longer available.': '所選專案已不存在。',
  'A selected agent profile is no longer available.': '所選 Agent Profile 已不存在。',
  'Confirm every risk for each selected agent profile before saving.':
      '儲存前請先確認每個所選 Agent Profile 的全部風險。',
  'This pairing request has expired. Start again on the other computer.':
      '此配對請求已過期，請在另一台電腦重新發起。',
  'Computers You Can Give Work To': '可派工的電腦',
  'Pair with another computer of your account.': '與同一帳號的另一台電腦配對。',
  'Other computers of your account. On each one, turn on Accept Work From Other Computers and choose a project first.':
      '同一帳號的其他電腦。請先在那台電腦開啟「接受來自其他電腦的派工」並勾選專案。',
  'Pairing Is Not Available': '目前無法配對',
  'Enable your own private cloud server and sign in, both under Account, to pair computers.':
      '要配對電腦，請先到「帳號」啟用自己的私有雲伺服器並登入。',
  'Sign in to your Alera account under Account to pair computers.':
      '要配對電腦，請先到「帳號」登入 Alera 帳號。',
  'Your private server is too old to pair computers. Update the server, then refresh.':
      '私有雲伺服器版本太舊，無法配對電腦。請更新伺服器後重新整理。',
  'This computer is not approved in the account yet. Approve it under Account, then refresh.':
      '這台電腦在帳號中尚未核准。請到「帳號」核准後重新整理。',
  'The server cannot be reached. Check that it runs, then refresh.':
      '連不上伺服器。請確認伺服器正在執行後重新整理。',
  'Looking for computers…': '正在尋找電腦…',
  'No other computer is signed in to this account. Sign in on the other computer, then refresh.':
      '這個帳號沒有其他已登入的電腦。請在另一台電腦登入後重新整理。',
  'Refresh List': '重新整理清單',
  'Refresh': '重新整理',
  'This computer stops asking it for work. Work already sent there may go on and cannot be followed until you pair again.':
      '這台電腦不再向它派工。已派出的工作可能繼續執行，重新配對前無法追蹤。',
  'Connect': '連線',
  'Connect Again': '重新連線',
  'Not Paired': '未配對',
  'Checking': '確認中',
  'Waiting For Approval': '等待對方批准',
  'Paired': '已配對',
  'Needs Update': '需要更新',
  'Not Accepting Work': '對方未開放派工',
  'Access Refused': '對方拒絕存取',
  'New Key': '金鑰已更換',
  'Removed From Account': '已從帳號移除',
  'Offline': '離線',
  'Busy': '忙碌中',
  'Unreachable': '無法確認',
  'Connect and compare six digits on both computers.': '連線後在兩台電腦比對六位數。',
  'Asking this computer how it stands.': '正在向這台電腦確認狀態。',
  'Approve the request on that computer under Settings, Other Computers. A request ends after five minutes.':
      '請到那台電腦的「設定 → 其他電腦」批准請求。請求五分鐘後失效。',
  'Projects offered: {count}. Choose one in the group chat to give it work.':
      '開放的專案：{count}。在群組聊天室選擇專案即可派工。',
  'It refused the connection or needs a newer Alera. Update Alera there and refresh.':
      '對方拒絕連線，或需要更新版本的 Alera。請更新那台電腦的 Alera 後重新整理。',
  'Turn on Accept Work From Other Computers there and choose a project.':
      '請在那台電腦開啟「接受來自其他電腦的派工」並勾選專案。',
  'It no longer accepts work from this computer. Remove this computer from its list there, then connect again.':
      '對方不再接受這台電腦派工。請在那台電腦的清單移除這台電腦後重新連線。',
  'Its key changed. Connect again and compare the digits.':
      '對方的金鑰已更換，請重新連線並比對數字。',
  'It is no longer a computer of this account.': '它已不是這個帳號的電腦。',
  'Open Alera there and let it accept work from other computers.':
      '請在那台電腦開啟 Alera，並開放接受其他電腦派工。',
  'It is busy. Refresh in a moment.': '對方忙碌中，請稍後重新整理。',
  'Its state could not be read. Refresh.': '無法讀取對方狀態，請重新整理。',
  'Compare The Six Digits': '比對六位數',
  '{name} shows six digits under Pairing Requests. Continue only when both computers show the same ones, and approve there too.':
      '「{name}」的「配對請求」會顯示六位數。兩台電腦數字相同才繼續，對方也要批准。',
  'They Match': '數字相符',
  'They Do Not Match': '不相符',
  'The other computer is not connected.': '另一台電腦沒有連線。',
  'The other computer is busy. Try again in a moment.': '另一台電腦正在忙，請稍後再試。',
  'The other computer does not accept work.': '另一台電腦沒有開啟接受工作。',
  'The other computer refused the connection or needs a newer Alera.':
      '另一台電腦拒絕連線，或需要更新 Alera。',
  'This computer is not approved in the account yet.': '這台電腦還沒有在帳號中核准。',
  'The other computer has a new key. Connect to it again.':
      '另一台電腦換了新的金鑰，請重新連線。',
  'The server needs an update for this.': '伺服器需要更新才能使用這項功能。',
  'The server cannot be reached.': '無法連到伺服器。',
  'The other computer sent an invalid answer.': '另一台電腦傳回無法辨識的回應。',
  'The other computer refused the request.': '另一台電腦拒絕了這個要求。',
  'The other computer is being asked by another one.': '另一台電腦正在回應其他電腦的連線要求。',
  'Too many requests. Try again in ten minutes.': '要求次數過多，請十分鐘後再試。',
  'The other computer does not accept work from this one any more.':
      '另一台電腦不再接受這一台的工作。',
  'The other computer needs a newer Alera.': '另一台電腦需要更新 Alera。',
  'This request is gone. Start again.': '這個請求已失效，請重新開始。',
  'Connect to this computer first.': '請先連線到這台電腦。',
  'The other computer could not answer. Try again in a moment.':
      '另一台電腦暫時無法回應，請稍後再試。',
  'Selected Projects Only': '只開放選取的專案',
  'All Agents': '全部 Agent',
  'Selected Agents Only': '只開放選取的 Agent',
  'All projects are currently open, including those you add later.':
      '目前開放全部專案，之後新增的專案也會包含在內。',
  'All projects are currently open.': '目前開放全部專案。',
  'All Agents are currently allowed.': '目前允許全部 Agent。',
  'Open Selected Projects Only': '改成只開放選取的專案',
  'Allow Selected Agents Only': '改成只開放選取的 Agent',
  'Allow Agents That Act Without Asking?': '允許不經詢問就動作的 Agent？',
  'These Agents act without asking for permission. Approved computers can run them on this computer without these safeguards:':
      '以下 Agent 會略過權限詢問。已批准的電腦可以在沒有這些保護的情況下，在這台電腦執行它們：',
  'Accepting work from other computers is off.': '尚未開啟接受其他電腦派工。',
  'No project is open to other computers.': '沒有任何專案開放給其他電腦。',
  'No Agent is allowed for other computers.': '沒有任何 Agent 允許給其他電腦使用。',
  'Paired With {name}': '已與 {name} 配對',
  'Nothing else is needed. You can change this at any time in these settings.':
      '不需要再做其他設定。之後隨時可以在這裡調整。',
  'Close': '關閉',
  'Computer Name': '電腦名稱',
  'Leave it empty to use the name of the system.': '留空則使用系統的電腦名稱。',
  'Save Name': '儲存名稱',
  'Installed Agents and your own profiles that other computers can run. One that skips permission prompts only runs after you confirm it.':
      '其他電腦可以執行的已安裝 Agent 和你的 Profile。會略過權限詢問的，要你確認後才會執行。',
  'Maximum remote tasks accepted per day (1 to 1000).':
      '每天最多接受的遠端任務數量（1 到 1000）。',
  'Other computers of your account. On each one, turn on Accept Work From Other Computers first.':
      '你帳號中的其他電腦。請先在每台電腦開啟「接受來自其他電腦的派工」。',
  'That computer offers no project yet. Allow one there under Settings, Other Computers.':
      '那台電腦還沒有開放任何專案。請在那台電腦的「設定」「其他電腦」中允許。',
  'That computer allows no Agent yet. Allow one there under Settings, Other Computers.':
      '那台電腦還沒有允許任何 Agent。請在那台電腦的「設定」「其他電腦」中允許。',
  'Turn on Accept Work From Other Computers there.': '請在那台電腦開啟「接受來自其他電腦的派工」。',
  'Not updated since {time}. Trying again. {reason}':
      '{time} 之後沒有更新，正在重試。{reason}',
  'Save And Connect': '儲存並連線',
  'Sign in to your Alera account to connect.': '請登入 Alera 帳號以連線。',
};

const Map<String, String> _simplifiedChinesePeerAccess = <String, String>{
  'Request Expired': '请求已过期',
  'It was not approved in time. Connect again and approve it on that computer.':
      '对方没有在时间内批准。请重新连接，并在那台电脑上批准。',
  'Selected: {selected}/{total}': '已选 {selected}/{total}',
  'Show All ({count})': '显示全部（{count}）',
  'Other Computers': '其他电脑',
  'Accept work from other Alera computers on your account.':
      '接受来自同一账号其他 Alera 电脑的派工。',
  'Access From Other Computers': '接受其他电脑派工',
  'Allowed Agents': '允许的 Agent',
  'Pairing Requests': '配对请求',
  'Approved Computers': '已批准的电脑',
  'Recent Activity': '近期活动记录',
  'Other computer access unavailable': '无法获取其他电脑设置',
  'Accept Work From Other Computers': '接受来自其他电脑的派工',
  'Allow approved computers on your Alera account to dispatch work to this computer.':
      '允许 Alera 账号中已批准的电脑派工到这台电脑。',
  'Security Notice': '安全提醒',
  'Agents dispatched by another computer run as the current user on this computer. Project limits are not a sandbox.':
      '其他电脑派来的 Agent 会以这台电脑当前用户的身份运行，项目限制不是沙盒。',
  'Private Cloud Disabled': '私有云未启用',
  'Enable your own private cloud server before accepting work from other computers.':
      '请先启用自己的私有云服务器，再开启接受其他电脑派工。',
  'Sign In Required': '需要登录',
  'Sign in to your Alera account before accepting work from other computers.':
      '请先登录 Alera 账号，再开启接受其他电脑派工。',
  'Relay Status': '转发状态',
  'Connected to the encrypted relay.': '已连上加密转发。',
  'Connecting to the relay.': '正在连接到转发。',
  'The relay is unavailable. Reconnecting automatically.': '转发暂时不可用，正在自动重连。',
  'Authorization failed. Review your Alera account sign-in.':
      '授权失败，请检查你的 Alera 账号登录状态。',
  'The relay is not connected.': '转发尚未连接。',
  'This runtime does not report relay connection health.': '此运行环境未上报转发连接状态。',
  'Not Accepting': '未接受派工',
  'Accepting Work': '接受派工中',
  'Enabled, but no project is selected so nothing is offered.':
      '已启用，但尚未勾选任何项目，目前不会对外开放。',
  'Max Concurrent Tasks': '同时任务上限',
  'Maximum remote tasks running at the same time (1 to 8).':
      '同时运行的远程任务数量上限（1 到 8）。',
  'Daily Task Limit': '每日任务上限',
  'Maximum remote tasks accepted per day (1 to 200).':
      '每天最多接受的远程任务数量（1 到 200）。',
  'Allowed Projects': '允许的项目',
  'Choose which projects other computers can dispatch work into. Project limits are not a sandbox.':
      '选择允许其他电脑派工的项目。项目限制不是沙盒。',
  'Choose which agent profiles other computers can run.':
      '选择其他电脑可以运行哪些 Agent 配置文件。',
  'Review incoming six-digit verification codes.': '查看收到的六位数验证码。',
  'Limit, revoke, or forget computers allowed to dispatch work.':
      '限制、撤销或忘记获准派工的电脑。',
  'View 90-day metadata-only peer access history.': '查看近 90 天仅含元数据的跨电脑访问记录。',
  'No projects found.': '找不到项目。',
  'Save Changes': '保存更改',
  'Saving…': '保存中…',
  'Changes saved.': '更改已保存。',
  'Discard Changes': '放弃更改',
  'Unsaved changes': '有未保存的更改',
  'Select which agent profiles other computers can run. Profiles that skip permission prompts require explicit confirmation for every listed risk.':
      '选择允许其他电脑运行的 Agent 配置文件。会跳过权限提示的配置文件必须逐一确认所有风险。',
  'No agent profiles found.': '找不到 Agent 配置文件。',
  'No Risks Reported': '无已知风险',
  'Needs Reconfirmation': '需要重新确认',
  'Confirmed': '已确认',
  'Review Risks': '查看风险',
  'Confirm Agent Profile Risks': '确认 Agent 配置文件风险',
  '"{name}" reports the following permissions or risks. Only allow it if you trust approved computers to run it without these safeguards:':
      '“{name}”报告了以下权限或风险。只有在你信任已批准的电脑可在少了这些保护下运行时才允许：',
  'I Understand And Allow': '我了解并允许',
  'Enable Access From Other Computers?': '确定要接受其他电脑派工？',
  'Allowing other computers to dispatch work carries real risk. Agents run as the current user on this computer, and project limits are not a sandbox.':
      '允许其他电脑派工具有实际风险。Agent 会以这台电脑当前用户的身份运行，项目限制不是沙盒。',
  'Enable Access': '启用派工',
  'Active Work Handling': '处理进行中的工作',
  'Access is being closed while remote tasks may still be running. Choose what to do with active tasks.':
      '关闭权限时可能还有远程派来的任务在运行，请选择如何处理这些工作。',
  'Stop Active Work': '停止进行中的工作',
  'Keep Active Work': '保留进行中的工作',
  'Ask In Group Chat': '在群组聊天室询问',
  'Stopped {count} active task(s).': '已停止 {count} 个进行中的工作。',
  'Kept {count} active task(s) running.': '已保留 {count} 个进行中的工作继续运行。',
  'Cancelled {count} task(s) that waited for files.': '已取消 {count} 个还在等待文件的工作。',
  'Asked in the group chat whether to stop or keep active work.':
      '已在群组聊天室询问要停止或保留进行中的工作。',
  'Access was updated, but handling active work failed. Check recent activity and the group chat.':
      '权限已更新，但处理进行中的工作失败，请检查近期活动记录与群组聊天室。',
  'No pending pairing requests.': '目前没有待处理的配对请求。',
  'Verification Code': '验证码',
  'Confirm this six-digit code matches the requesting computer before approving.':
      '批准前，请确认这组六位数验证码与发起请求的电脑相同。',
  'Expires in {time}': '{time}后过期',
  'Expired': '已过期',
  'Approve': '批准',
  'Refuse': '拒绝',
  'No approved computers yet.': '尚未批准任何电脑。',
  'Allowed': '已允许',
  'Key Changed': '密钥已变更',
  'Revoked': '已撤销',
  'All allowed projects': '所有已允许的项目',
  '{count} project(s)': '{count} 个项目',
  'All allowed agents': '所有已允许的 Agent',
  '{count} agent(s)': '{count} 个 Agent',
  'Approved: {time}': '批准时间：{time}',
  'Last seen: {time}': '最后连接：{time}',
  'Never': '从未',
  'Limit Access': '限制范围',
  'Revoke': '撤销',
  'Forget': '忘记',
  'Limit Access For {name}': '限制“{name}”的范围',
  'Restrict this computer to a subset of the projects and agent profiles allowed above. It can never exceed global limits.':
      '将这台电脑限制在上述已允许的项目与 Agent 配置文件子集内，不可超过全局上限。',
  'All Allowed Projects': '所有已允许的项目',
  'All Allowed Agents': '所有已允许的 Agent',
  'Revoke {name}?': '确定要撤销“{name}”？',
  'This computer loses access immediately. Choose what to do with any active work it dispatched.':
      '这台电脑会立刻失去权限。请选择如何处理它已派出的进行中工作。',
  'Forget {name}?': '确定要忘记“{name}”？',
  'This computer is removed from the list and loses access immediately. Choose what to do with any active work it dispatched.':
      '这台电脑会从列表移除并立刻失去权限。请选择如何处理它已派出的进行中工作。',
  'Metadata only from the past 90 days (up to 200 entries). No prompts, file contents, or paths are recorded.':
      '仅保留过去 90 天的元数据（最多 200 条），不记录提示词、文件内容或路径。',
  'No activity recorded yet.': '尚无活动记录。',
  'Show Activity Log': '显示活动记录',
  'Hide Activity Log': '隐藏活动记录',
  'Loading…': '加载中…',
  'Unknown': '未知',
  'Work ID: {id}': '工作编号：{id}',
  'Reason: {reason}': '原因：{reason}',
  'OK': '成功',
  'Refused': '已拒绝',
  'Failed': '失败',
  'Uses a custom launch command that Alera cannot inspect.':
      '使用自定义启动命令，Alera 无法检查其行为。',
  'Runs a custom executable chosen in the settings.':
      '运行设置中自行指定的可执行文件。',
  'Uses an unknown agent type whose approvals Alera cannot verify.':
      '使用未知的 Agent 类型，Alera 无法确认其权限提示行为。',
  'Does not declare known approval settings.': '未声明已知的审批设置。',
  'Bypasses approvals and sandbox checks.': '会跳过审批与沙盒检查。',
  'Grants full unrestricted filesystem and system access.':
      '授予完整且不受限的文件系统与系统访问权。',
  'Never asks before running actions.': '执行操作前从不询问。',
  'Bypasses permission prompts.': '会跳过权限提示。',
  'Runs actions without asking for confirmation.': '直接执行操作，不要求确认。',
  'Allows skipping permission prompts.': '允许跳过权限提示。',
  'Automatically allows all tool actions.': '自动允许所有工具操作。',
  'Runs autonomously in autopilot mode.': '以自动驾驶模式自主运行。',
  'Proceeds without asking the user.': '不询问用户便继续执行。',
  'Forces tool execution without approval prompts.': '强制执行工具，不显示审批提示。',
  'Runs with the sandbox disabled.': '在禁用沙盒的情况下运行。',
  'Automatically trusts the workspace.': '自动信任工作区。',
  'Skips permission checks.': '跳过权限检查。',
  'Automatically approves actions.': '自动批准操作。',
  'Automatically approves project trust prompts.': '自动批准项目信任提示。',
  'Uses dangerous mode without permission prompts.': '使用危险模式，不显示权限提示。',
  'Uses smart auto-approval mode.': '使用智能自动批准模式。',
  'Automatically approves actions classified as safe.': '自动批准判定为安全的操作。',
  'Changes files without asking.': '不经询问就更改文件。',
  'The settings changed in the meantime. Refresh and try again.':
      '设置在这段期间已更改，请刷新后重试。',
  'A selected project is no longer available.': '所选项目已不存在。',
  'A selected agent profile is no longer available.': '所选 Agent 配置文件已不存在。',
  'Confirm every risk for each selected agent profile before saving.':
      '保存前请先确认每个所选 Agent 配置文件的全部风险。',
  'This pairing request has expired. Start again on the other computer.':
      '此配对请求已过期，请在另一台电脑重新发起。',
  'Computers You Can Give Work To': '可派工的电脑',
  'Pair with another computer of your account.': '与同一账号的另一台电脑配对。',
  'Other computers of your account. On each one, turn on Accept Work From Other Computers and choose a project first.':
      '同一账号的其他电脑。请先在那台电脑开启“接受来自其他电脑的派工”并勾选项目。',
  'Pairing Is Not Available': '目前无法配对',
  'Enable your own private cloud server and sign in, both under Account, to pair computers.':
      '要配对电脑，请先到“账号”启用自己的私有云服务器并登录。',
  'Sign in to your Alera account under Account to pair computers.':
      '要配对电脑，请先到“账号”登录 Alera 账号。',
  'Your private server is too old to pair computers. Update the server, then refresh.':
      '私有云服务器版本太旧，无法配对电脑。请更新服务器后刷新。',
  'This computer is not approved in the account yet. Approve it under Account, then refresh.':
      '这台电脑在账号中尚未批准。请到“账号”批准后刷新。',
  'The server cannot be reached. Check that it runs, then refresh.':
      '连不上服务器。请确认服务器正在运行后刷新。',
  'Looking for computers…': '正在查找电脑…',
  'No other computer is signed in to this account. Sign in on the other computer, then refresh.':
      '这个账号没有其他已登录的电脑。请在另一台电脑登录后刷新。',
  'Refresh List': '刷新列表',
  'Refresh': '刷新',
  'This computer stops asking it for work. Work already sent there may go on and cannot be followed until you pair again.':
      '这台电脑不再向它派工。已派出的工作可能继续运行，重新配对前无法跟踪。',
  'Connect': '连接',
  'Connect Again': '重新连接',
  'Not Paired': '未配对',
  'Checking': '确认中',
  'Waiting For Approval': '等待对方批准',
  'Paired': '已配对',
  'Needs Update': '需要更新',
  'Not Accepting Work': '对方未开放派工',
  'Access Refused': '对方拒绝访问',
  'New Key': '密钥已更换',
  'Removed From Account': '已从账号移除',
  'Offline': '离线',
  'Busy': '忙碌中',
  'Unreachable': '无法确认',
  'Connect and compare six digits on both computers.': '连接后在两台电脑比对六位数。',
  'Asking this computer how it stands.': '正在向这台电脑确认状态。',
  'Approve the request on that computer under Settings, Other Computers. A request ends after five minutes.':
      '请到那台电脑的“设置 → 其他电脑”批准请求。请求五分钟后失效。',
  'Projects offered: {count}. Choose one in the group chat to give it work.':
      '开放的项目：{count}。在群聊中选择项目即可派工。',
  'It refused the connection or needs a newer Alera. Update Alera there and refresh.':
      '对方拒绝连接，或需要更新版本的 Alera。请更新那台电脑的 Alera 后刷新。',
  'Turn on Accept Work From Other Computers there and choose a project.':
      '请在那台电脑开启“接受来自其他电脑的派工”并勾选项目。',
  'It no longer accepts work from this computer. Remove this computer from its list there, then connect again.':
      '对方不再接受这台电脑派工。请在那台电脑的列表移除这台电脑后重新连接。',
  'Its key changed. Connect again and compare the digits.':
      '对方的密钥已更换，请重新连接并比对数字。',
  'It is no longer a computer of this account.': '它已不是这个账号的电脑。',
  'Open Alera there and let it accept work from other computers.':
      '请在那台电脑打开 Alera，并开放接受其他电脑派工。',
  'It is busy. Refresh in a moment.': '对方忙碌中，请稍后刷新。',
  'Its state could not be read. Refresh.': '无法读取对方状态，请刷新。',
  'Compare The Six Digits': '比对六位数',
  '{name} shows six digits under Pairing Requests. Continue only when both computers show the same ones, and approve there too.':
      '“{name}”的“配对请求”会显示六位数。两台电脑数字相同才继续，对方也要批准。',
  'They Match': '数字相符',
  'They Do Not Match': '不相符',
  'The other computer is not connected.': '另一台电脑尚未连接。',
  'The other computer is busy. Try again in a moment.': '另一台电脑忙碌中，请稍后再试。',
  'The other computer does not accept work.': '另一台电脑未接受派工。',
  'The other computer refused the connection or needs a newer Alera.':
      '另一台电脑拒绝连接，或需要更新版本的 Alera。',
  'This computer is not approved in the account yet.': '这台电脑在账号中尚未批准。',
  'The other computer has a new key. Connect to it again.':
      '另一台电脑的密钥已更换，请重新连接。',
  'The server needs an update for this.': '服务器需要更新才能使用此功能。',
  'The server cannot be reached.': '连不上服务器。',
  'The other computer sent an invalid answer.': '另一台电脑回复了无效的内容。',
  'The other computer refused the request.': '另一台电脑拒绝了请求。',
  'The other computer is being asked by another one.': '另一台电脑正在处理其他电脑的请求。',
  'Too many requests. Try again in ten minutes.': '请求次数过多，请十分钟后再试。',
  'The other computer does not accept work from this one any more.':
      '另一台电脑不再接受这台电脑派工。',
  'The other computer needs a newer Alera.': '另一台电脑需要更新版本的 Alera。',
  'This request is gone. Start again.': '这个请求已失效，请重新开始。',
  'Connect to this computer first.': '请先连接到这台电脑。',
  'The other computer could not answer. Try again in a moment.':
      '另一台电脑暂时无法回应，请稍后再试。',
  'Selected Projects Only': '仅开放选中的项目',
  'All Agents': '全部 Agent',
  'Selected Agents Only': '仅开放选中的 Agent',
  'All projects are currently open, including those you add later.':
      '当前开放全部项目，之后添加的项目也包括在内。',
  'All projects are currently open.': '当前开放全部项目。',
  'All Agents are currently allowed.': '当前允许全部 Agent。',
  'Open Selected Projects Only': '改为仅开放选中的项目',
  'Allow Selected Agents Only': '改为仅开放选中的 Agent',
  'Allow Agents That Act Without Asking?': '允许不经询问就操作的 Agent？',
  'These Agents act without asking for permission. Approved computers can run them on this computer without these safeguards:':
      '以下 Agent 会跳过权限询问。已批准的电脑可以在没有这些保护的情况下在本机运行它们：',
  'Accepting work from other computers is off.': '尚未开启接受其他电脑派工。',
  'No project is open to other computers.': '没有任何项目向其他电脑开放。',
  'No Agent is allowed for other computers.': '没有任何 Agent 允许其他电脑使用。',
  'Paired With {name}': '已与 {name} 配对',
  'Nothing else is needed. You can change this at any time in these settings.':
      '无需其他设置。之后可随时在这里调整。',
  'Close': '关闭',
  'Computer Name': '电脑名称',
  'Leave it empty to use the name of the system.': '留空则使用系统的电脑名称。',
  'Save Name': '保存名称',
  'Installed Agents and your own profiles that other computers can run. One that skips permission prompts only runs after you confirm it.':
      '其他电脑可以运行的已安装 Agent 和你的 Profile。会跳过权限询问的，需要你确认后才会运行。',
  'Maximum remote tasks accepted per day (1 to 1000).':
      '每天最多接受的远程任务数量（1 到 1000）。',
  'Other computers of your account. On each one, turn on Accept Work From Other Computers first.':
      '你账号中的其他电脑。请先在每台电脑上开启“接受来自其他电脑的派工”。',
  'That computer offers no project yet. Allow one there under Settings, Other Computers.':
      '那台电脑尚未开放任何项目。请在那台电脑的“设置”“其他电脑”中允许。',
  'That computer allows no Agent yet. Allow one there under Settings, Other Computers.':
      '那台电脑尚未允许任何 Agent。请在那台电脑的“设置”“其他电脑”中允许。',
  'Turn on Accept Work From Other Computers there.': '请在那台电脑上开启“接受来自其他电脑的派工”。',
  'Not updated since {time}. Trying again. {reason}':
      '自 {time} 起未更新，正在重试。{reason}',
  'Save And Connect': '保存并连接',
  'Sign in to your Alera account to connect.': '请登录 Alera 账号以连接。',
};

const Map<String, String> _japanesePeerAccess = <String, String>{
  'Request Expired': 'リクエストは期限切れ',
  'It was not approved in time. Connect again and approve it on that computer.':
      '時間内に承認されませんでした。もう一度接続し、相手のコンピューターで承認してください。',
  'Selected: {selected}/{total}': '選択中 {selected}/{total}',
  'Show All ({count})': 'すべて表示（{count}）',
  'Other Computers': 'ほかのコンピューター',
  'Accept work from other Alera computers on your account.':
      '同じアカウントのほかの Alera コンピューターから作業を受け入れます。',
  'Access From Other Computers': 'ほかのコンピューターからのアクセス',
  'Allowed Agents': '許可する Agent',
  'Pairing Requests': 'ペアリング要求',
  'Approved Computers': '承認済みコンピューター',
  'Recent Activity': '最近のアクティビティ',
  'Other computer access unavailable': 'ほかのコンピューター設定を利用できません',
  'Accept Work From Other Computers': 'ほかのコンピューターからの作業を受け入れる',
  'Allow approved computers on your Alera account to dispatch work to this computer.':
      'Alera アカウントで承認されたコンピューターからこのコンピューターへ作業を送ることを許可します。',
  'Security Notice': 'セキュリティに関する注意',
  'Agents dispatched by another computer run as the current user on this computer. Project limits are not a sandbox.': '別のコンピューターから送られた Agent は、このコンピューターの現在のユーザーとして実行されます。プロジェクト制限はサンドボックスではありません。',
  'Private Cloud Disabled': 'プライベートクラウドが無効です',
  'Enable your own private cloud server before accepting work from other computers.':
      'ほかのコンピューターからの作業を受け入れる前に、プライベートクラウドサーバーを有効にしてください。',
  'Sign In Required': 'サインインが必要です',
  'Sign in to your Alera account before accepting work from other computers.':
      'ほかのコンピューターからの作業を受け入れる前に、Alera アカウントにサインインしてください。',
  'Relay Status': 'リレー状態',
  'Connected to the encrypted relay.': '暗号化リレーに接続しています。',
  'Connecting to the relay.': 'リレーに接続しています。',
  'The relay is unavailable. Reconnecting automatically.':
      'リレーを利用できません。自動的に再接続しています。',
  'Authorization failed. Review your Alera account sign-in.':
      '認証に失敗しました。Alera アカウントのサインイン状態を確認してください。',
  'The relay is not connected.': 'リレーは接続されていません。',
  'This runtime does not report relay connection health.':
      'このランタイムはリレーの接続状態を報告しません。',
  'Not Accepting': '受付停止中',
  'Accepting Work': '受付中',
  'Enabled, but no project is selected so nothing is offered.':
      '有効ですがプロジェクトが選択されていないため、何も公開されていません。',
  'Max Concurrent Tasks': '最大同時タスク数',
  'Maximum remote tasks running at the same time (1 to 8).':
      '同時に実行できるリモートタスクの上限（1 から 8）。',
  'Daily Task Limit': '1 日のタスク上限',
  'Maximum remote tasks accepted per day (1 to 200).':
      '1 日に受け入れるリモートタスクの上限（1 から 200）。',
  'Allowed Projects': '許可するプロジェクト',
  'Choose which projects other computers can dispatch work into. Project limits are not a sandbox.':
      'ほかのコンピューターが作業を送れるプロジェクトを選択します。プロジェクト制限はサンドボックスではありません。',
  'Choose which agent profiles other computers can run.':
      'ほかのコンピューターで実行できる Agent プロファイルを選択します。',
  'Review incoming six-digit verification codes.': '届いた 6 桁の確認コードを確認します。',
  'Limit, revoke, or forget computers allowed to dispatch work.':
      '作業を送ることが許可されたコンピューターを制限、取り消し、または削除します。',
  'View 90-day metadata-only peer access history.':
      '過去 90 日間のメタデータのみのコンピューターアクセス履歴を表示します。',
  'No projects found.': 'プロジェクトが見つかりません。',
  'Save Changes': '変更を保存',
  'Saving…': '保存中…',
  'Changes saved.': '変更を保存しました。',
  'Discard Changes': '変更を破棄',
  'Unsaved changes': '未保存の変更があります',
  'Select which agent profiles other computers can run. Profiles that skip permission prompts require explicit confirmation for every listed risk.': 'ほかのコンピューターが実行できる Agent プロファイルを選択します。権限プロンプトを省略するプロファイルは、すべてのリスクの確認が必要です。',
  'No agent profiles found.': 'Agent プロファイルが見つかりません。',
  'No Risks Reported': '既知のリスクなし',
  'Needs Reconfirmation': '再確認が必要',
  'Confirmed': '確認済み',
  'Review Risks': 'リスクを確認',
  'Confirm Agent Profile Risks': 'Agent プロファイルのリスク確認',
  '"{name}" reports the following permissions or risks. Only allow it if you trust approved computers to run it without these safeguards:':
      '「{name}」には次の権限またはリスクがあります。承認済みコンピューターがこれらの保護なしで実行しても信頼できる場合のみ許可してください:',
  'I Understand And Allow': '理解して許可',
  'Enable Access From Other Computers?': 'ほかのコンピューターからの作業受付を有効にしますか？',
  'Allowing other computers to dispatch work carries real risk. Agents run as the current user on this computer, and project limits are not a sandbox.': 'ほかのコンピューターからの作業受付にはリスクがあります。Agent はこのコンピューターの現在のユーザーとして実行され、プロジェクト制限はサンドボックスではありません。',
  'Enable Access': '受付を有効化',
  'Active Work Handling': '実行中の作業の処理',
  'Access is being closed while remote tasks may still be running. Choose what to do with active tasks.':
      'リモートタスクがまだ実行中の可能性があります。実行中の作業をどうするか選択してください。',
  'Stop Active Work': '実行中の作業を停止',
  'Keep Active Work': '実行中の作業を継続',
  'Ask In Group Chat': 'グループチャットで確認',
  'Stopped {count} active task(s).': '実行中の作業を {count} 件停止しました。',
  'Kept {count} active task(s) running.': '実行中の作業を {count} 件継続しました。',
  'Cancelled {count} task(s) that waited for files.':
      'ファイル待ちの作業を {count} 件取り消しました。',
  'Asked in the group chat whether to stop or keep active work.':
      '実行中の作業を停止するか継続するかグループチャットで確認しました。',
  'Access was updated, but handling active work failed. Check recent activity and the group chat.':
      'アクセス設定は更新されましたが、実行中の作業の処理に失敗しました。最近のアクティビティとグループチャットを確認してください。',
  'No pending pairing requests.': '保留中のペアリング要求はありません。',
  'Verification Code': '確認コード',
  'Confirm this six-digit code matches the requesting computer before approving.':
      '承認する前に、この 6 桁のコードが要求元のコンピューターと一致することを確認してください。',
  'Expires in {time}': 'あと {time} で期限切れ',
  'Expired': '期限切れ',
  'Approve': '承認',
  'Refuse': '拒否',
  'No approved computers yet.': '承認済みのコンピューターはまだありません。',
  'Allowed': '許可済み',
  'Key Changed': '鍵が変更されました',
  'Revoked': '取り消し済み',
  'All allowed projects': '許可されたすべてのプロジェクト',
  '{count} project(s)': '{count} 件のプロジェクト',
  'All allowed agents': '許可されたすべての Agent',
  '{count} agent(s)': '{count} 件の Agent',
  'Approved: {time}': '承認日時: {time}',
  'Last seen: {time}': '最終接続: {time}',
  'Never': 'なし',
  'Limit Access': '範囲を制限',
  'Revoke': '取り消す',
  'Forget': '削除',
  'Limit Access For {name}': '「{name}」の範囲を制限',
  'Restrict this computer to a subset of the projects and agent profiles allowed above. It can never exceed global limits.':
      'このコンピューターを上で許可されたプロジェクトと Agent プロファイルの一部に制限します。全体の上限は超えられません。',
  'All Allowed Projects': '許可されたすべてのプロジェクト',
  'All Allowed Agents': '許可されたすべての Agent',
  'Revoke {name}?': '「{name}」を取り消しますか？',
  'This computer loses access immediately. Choose what to do with any active work it dispatched.':
      'このコンピューターのアクセスは直ちに取り消されます。送信済みの実行中作業をどうするか選択してください。',
  'Forget {name}?': '「{name}」を削除しますか？',
  'This computer is removed from the list and loses access immediately. Choose what to do with any active work it dispatched.':
      'このコンピューターは一覧から削除され、アクセスは直ちに取り消されます。送信済みの実行中作業をどうするか選択してください。',
  'Metadata only from the past 90 days (up to 200 entries). No prompts, file contents, or paths are recorded.':
      '過去 90 日間のメタデータのみ（最大 200 件）。プロンプト、ファイル内容、パスは記録されません。',
  'No activity recorded yet.': 'まだアクティビティはありません。',
  'Show Activity Log': 'アクティビティを表示',
  'Hide Activity Log': 'アクティビティを非表示',
  'Loading…': '読み込み中…',
  'Unknown': '不明',
  'Work ID: {id}': '作業 ID: {id}',
  'Reason: {reason}': '理由: {reason}',
  'OK': '成功',
  'Refused': '拒否',
  'Failed': '失敗',
  'Uses a custom launch command that Alera cannot inspect.':
      'Alera が検査できないカスタム起動コマンドを使用します。',
  'Runs a custom executable chosen in the settings.':
      '設定で指定した独自の実行ファイルを使用します。',
  'Uses an unknown agent type whose approvals Alera cannot verify.':
      'Alera が承認設定を確認できない不明な Agent タイプです。',
  'Does not declare known approval settings.': '既知の承認設定がありません。',
  'Bypasses approvals and sandbox checks.': '承認とサンドボックスの検査を省略します。',
  'Grants full unrestricted filesystem and system access.':
      'ファイルシステムとシステムへの無制限アクセスを許可します。',
  'Never asks before running actions.': '操作の実行前に確認しません。',
  'Bypasses permission prompts.': '権限プロンプトを省略します。',
  'Runs actions without asking for confirmation.': '確認なしで操作を実行します。',
  'Allows skipping permission prompts.': '権限プロンプトの省略を許可します。',
  'Automatically allows all tool actions.': 'すべてのツール操作を自動許可します。',
  'Runs autonomously in autopilot mode.': 'オートパイロットモードで自律実行します。',
  'Proceeds without asking the user.': 'ユーザーに確認せず続行します。',
  'Forces tool execution without approval prompts.': '承認プロンプトなしでツールを強制実行します。',
  'Runs with the sandbox disabled.': 'サンドボックスを無効にして実行します。',
  'Automatically trusts the workspace.': 'ワークスペースを自動的に信頼します。',
  'Skips permission checks.': '権限チェックを省略します。',
  'Automatically approves actions.': '操作を自動承認します。',
  'Automatically approves project trust prompts.': 'プロジェクト信頼の確認を自動承認します。',
  'Uses dangerous mode without permission prompts.': '権限プロンプトなしの危険モードを使用します。',
  'Uses smart auto-approval mode.': 'スマート自動承認モードを使用します。',
  'Automatically approves actions classified as safe.': '安全と判定された操作を自動承認します。',
  'Changes files without asking.': '確認なしでファイルを変更します。',
  'The settings changed in the meantime. Refresh and try again.':
      'その間に設定が変更されました。再読み込みして再試行してください。',
  'A selected project is no longer available.': '選択したプロジェクトが見つかりません。',
  'A selected agent profile is no longer available.':
      '選択した Agent プロファイルが見つかりません。',
  'Confirm every risk for each selected agent profile before saving.':
      '保存する前に、選択した各 Agent プロファイルのすべてのリスクを確認してください。',
  'This pairing request has expired. Start again on the other computer.':
      'このペアリング要求は期限切れです。もう一方のコンピューターからやり直してください。',
  'Computers You Can Give Work To': '作業を依頼できるコンピューター',
  'Pair with another computer of your account.': '同じアカウントの別のコンピューターとペアリングします。',
  'Other computers of your account. On each one, turn on Accept Work From Other Computers and choose a project first.': '同じアカウントのほかのコンピューターです。先にそれぞれで「ほかのコンピューターからの作業を受け入れる」をオンにし、プロジェクトを選んでください。',
  'Pairing Is Not Available': 'ペアリングできません',
  'Enable your own private cloud server and sign in, both under Account, to pair computers.':
      'コンピューターをペアリングするには、「アカウント」で自分のプライベートクラウドサーバーを有効にしてサインインしてください。',
  'Sign in to your Alera account under Account to pair computers.':
      'コンピューターをペアリングするには、「アカウント」で Alera アカウントにサインインしてください。',
  'Your private server is too old to pair computers. Update the server, then refresh.':
      'プライベートサーバーが古いためペアリングできません。サーバーを更新してから再読み込みしてください。',
  'This computer is not approved in the account yet. Approve it under Account, then refresh.':
      'このコンピューターはアカウントでまだ承認されていません。「アカウント」で承認してから再読み込みしてください。',
  'The server cannot be reached. Check that it runs, then refresh.':
      'サーバーに接続できません。動作を確認してから再読み込みしてください。',
  'Looking for computers…': 'コンピューターを検索中…',
  'No other computer is signed in to this account. Sign in on the other computer, then refresh.':
      'このアカウントにサインインしているほかのコンピューターがありません。もう一方でサインインしてから再読み込みしてください。',
  'Refresh List': '一覧を再読み込み',
  'Refresh': '再読み込み',
  'This computer stops asking it for work. Work already sent there may go on and cannot be followed until you pair again.':
      'このコンピューターは今後そちらに作業を依頼しません。送信済みの作業は続く場合があり、再ペアリングするまで追跡できません。',
  'Connect': '接続',
  'Connect Again': '再接続',
  'Not Paired': '未ペアリング',
  'Checking': '確認中',
  'Waiting For Approval': '相手の承認待ち',
  'Paired': 'ペアリング済み',
  'Needs Update': '更新が必要',
  'Not Accepting Work': '作業を受け付けていません',
  'Access Refused': 'アクセス拒否',
  'New Key': '鍵が変わりました',
  'Removed From Account': 'アカウントから削除済み',
  'Offline': 'オフライン',
  'Busy': 'ビジー',
  'Unreachable': '確認できません',
  'Connect and compare six digits on both computers.':
      '接続して、両方のコンピューターで 6 桁の数字を照合します。',
  'Asking this computer how it stands.': 'このコンピューターに状態を問い合わせています。',
  'Approve the request on that computer under Settings, Other Computers. A request ends after five minutes.':
      'そのコンピューターの「設定 → ほかのコンピューター」でリクエストを承認してください。リクエストは 5 分で期限切れになります。',
  'Projects offered: {count}. Choose one in the group chat to give it work.':
      '公開中のプロジェクト: {count}。グループチャットで選ぶと作業を依頼できます。',
  'It refused the connection or needs a newer Alera. Update Alera there and refresh.':
      '接続が拒否されたか、新しい Alera が必要です。そちらの Alera を更新して再読み込みしてください。',
  'Turn on Accept Work From Other Computers there and choose a project.':
      'そちらで「ほかのコンピューターからの作業を受け入れる」をオンにし、プロジェクトを選んでください。',
  'It no longer accepts work from this computer. Remove this computer from its list there, then connect again.':
      'このコンピューターからの作業は受け付けられていません。そちらの一覧からこのコンピューターを削除して、接続し直してください。',
  'Its key changed. Connect again and compare the digits.':
      '相手の鍵が変わりました。接続し直して数字を照合してください。',
  'It is no longer a computer of this account.': 'このアカウントのコンピューターではなくなりました。',
  'Open Alera there and let it accept work from other computers.':
      'そちらで Alera を開き、ほかのコンピューターからの作業を受け付けてください。',
  'It is busy. Refresh in a moment.': '相手はビジーです。しばらくしてから再読み込みしてください。',
  'Its state could not be read. Refresh.': '状態を取得できませんでした。再読み込みしてください。',
  'Compare The Six Digits': '6 桁の数字を照合',
  '{name} shows six digits under Pairing Requests. Continue only when both computers show the same ones, and approve there too.':
      '{name} の「ペアリングリクエスト」に 6 桁の数字が表示されます。両方が同じ場合のみ続行し、相手側でも承認してください。',
  'They Match': '一致する',
  'They Do Not Match': '一致しない',
  'The other computer is not connected.': 'もう一方のコンピューターは接続されていません。',
  'The other computer is busy. Try again in a moment.':
      'もう一方のコンピューターはビジーです。しばらくしてから再試行してください。',
  'The other computer does not accept work.': 'もう一方のコンピューターは作業を受け付けていません。',
  'The other computer refused the connection or needs a newer Alera.':
      'もう一方のコンピューターが接続を拒否したか、新しい Alera が必要です。',
  'This computer is not approved in the account yet.':
      'このコンピューターはアカウントでまだ承認されていません。',
  'The other computer has a new key. Connect to it again.':
      'もう一方のコンピューターの鍵が変わりました。接続し直してください。',
  'The server needs an update for this.': 'この操作にはサーバーの更新が必要です。',
  'The server cannot be reached.': 'サーバーに接続できません。',
  'The other computer sent an invalid answer.': 'もう一方のコンピューターから無効な応答がありました。',
  'The other computer refused the request.': 'もう一方のコンピューターがリクエストを拒否しました。',
  'The other computer is being asked by another one.':
      'もう一方のコンピューターは別のコンピューターからのリクエストを処理中です。',
  'Too many requests. Try again in ten minutes.':
      'リクエストが多すぎます。10 分後に再試行してください。',
  'The other computer does not accept work from this one any more.':
      'もう一方のコンピューターはこのコンピューターからの作業を受け付けなくなりました。',
  'The other computer needs a newer Alera.': 'もう一方のコンピューターには新しい Alera が必要です。',
  'This request is gone. Start again.': 'このリクエストは無効になりました。最初からやり直してください。',
  'Connect to this computer first.': '先にこのコンピューターに接続してください。',
  'The other computer could not answer. Try again in a moment.':
      'もう一方のコンピューターが応答できません。しばらくしてから再試行してください。',
  'Selected Projects Only': '選択したプロジェクトのみ',
  'All Agents': 'すべての Agent',
  'Selected Agents Only': '選択した Agent のみ',
  'All projects are currently open, including those you add later.':
      '現在すべてのプロジェクトを公開しています。後から追加するものも含まれます。',
  'All projects are currently open.': '現在すべてのプロジェクトを公開しています。',
  'All Agents are currently allowed.': '現在すべての Agent を許可しています。',
  'Open Selected Projects Only': '選択したプロジェクトのみにする',
  'Allow Selected Agents Only': '選択した Agent のみにする',
  'Allow Agents That Act Without Asking?': '確認せずに動作する Agent を許可しますか？',
  'These Agents act without asking for permission. Approved computers can run them on this computer without these safeguards:':
      '次の Agent は許可を求めずに動作します。承認済みのコンピュータは、これらの保護なしでこのコンピュータ上で実行できます：',
  'Accepting work from other computers is off.': '他のコンピュータからの作業の受け付けがオフです。',
  'No project is open to other computers.': '他のコンピュータに公開しているプロジェクトがありません。',
  'No Agent is allowed for other computers.': '他のコンピュータに許可している Agent がありません。',
  'Paired With {name}': '{name} とペアリングしました',
  'Nothing else is needed. You can change this at any time in these settings.':
      '他に必要な設定はありません。この設定はいつでも変更できます。',
  'Close': '閉じる',
  'Computer Name': 'コンピュータ名',
  'Leave it empty to use the name of the system.': '空欄にするとシステムの名前を使います。',
  'Save Name': '名前を保存',
  'Installed Agents and your own profiles that other computers can run. One that skips permission prompts only runs after you confirm it.':
      '他のコンピュータが実行できるインストール済みの Agent と自分のプロファイルです。許可確認を省略するものは、確認した後にのみ実行されます。',
  'Maximum remote tasks accepted per day (1 to 1000).':
      '1日に受け付けるリモートタスクの上限（1～1000）。',
  'Other computers of your account. On each one, turn on Accept Work From Other Computers first.':
      'アカウント内の他のコンピュータです。まず各コンピュータで他のコンピュータからの作業の受け付けをオンにしてください。',
  'That computer offers no project yet. Allow one there under Settings, Other Computers.':
      'そのコンピュータはまだプロジェクトを公開していません。そちらの設定の「他のコンピュータ」で許可してください。',
  'That computer allows no Agent yet. Allow one there under Settings, Other Computers.':
      'そのコンピュータはまだ Agent を許可していません。そちらの設定の「他のコンピュータ」で許可してください。',
  'Turn on Accept Work From Other Computers there.':
      'そのコンピュータで他のコンピュータからの作業の受け付けをオンにしてください。',
  'Not updated since {time}. Trying again. {reason}':
      '{time} 以降更新されていません。再試行しています。{reason}',
  'Save And Connect': '保存して接続',
  'Sign in to your Alera account to connect.':
      '接続するには Alera アカウントにサインインしてください。',
};
