part of 'alera_localizations.dart';

/// Peer access (accepting work from other Alera computers). Placeholders in
/// {braces} are filled after lookup.
const Map<String, String> _traditionalChinesePeerAccess = <String, String>{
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
      '選擇其他電腦可以執行哪些 Agent 設定檔。',
  'Review incoming six-digit verification codes.': '檢查收到的六位數驗證碼。',
  'Limit, revoke, or forget computers allowed to dispatch work.':
      '限制、撤銷或忘記獲准派工的電腦。',
  'View 90-day metadata-only peer access history.': '查看近 90 天僅含中繼資料的跨電腦存取紀錄。',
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
  'Needs Confirmation': '需要重新確認',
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
};

const Map<String, String> _simplifiedChinesePeerAccess = <String, String>{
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
  'Needs Confirmation': '需要重新确认',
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
};

const Map<String, String> _japanesePeerAccess = <String, String>{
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
  'Needs Confirmation': '再確認が必要',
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
};
