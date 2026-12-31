part of 'alera_localizations.dart';

/// The Agent Context panel beside a workspace. Placeholders in {braces} are
/// filled after lookup.
const Map<String, String> _traditionalChineseAgentContext = <String, String>{
  'Select an Agent tab to see its overall objective and timeline.':
      '選取一個 Agent 分頁，即可查看整體目標與工作時間線。',
  'The Host did not accept the summary request.': 'Host 沒有接受摘要要求。',
  'The Host did not report the summary status. Check that the Runtime Host is up to date.':
      'Host 未提供摘要狀態，請確認 Runtime Host 已更新。',
  'The summary could not be generated.': '無法產生摘要。',
  'No new summary or result arrived. Check the AI Assist model, its sign-in and the Runtime Host version, then try again.':
      '未取得新的摘要或完成狀態。請確認 AI 輔助的模型、登入及 Runtime Host 版本，再重試。',
  'The summary is not finished yet. Reload the work reports later.':
      '摘要尚未完成，請稍後重新讀取工作回報。',
  'Agent Context': 'Agent 脈絡',
  'Reload Work Reports': '重新讀取工作回報',
  'Work reports show the AI summary first, or the original reply when there is none. A report does not mean that the work was verified.':
      '工作回報優先顯示 AI 摘要；尚無摘要時顯示原始回覆。回報不代表已完成驗證。',
  'Overall Objective': '整體作業目標',
  'No objective yet. Tell the Agent what to work on first.':
      '尚未取得任務目標。請先在 Agent 輸入工作需求。',
  'Overall Progress Summary': '整體進度摘要',
  'No overall progress summary yet. You can create one from the retained work reports.':
      '尚未建立整體進度摘要。可整理已保留的工作回報。',
  'Generate Overall Summary': '產生總摘要',
  'Regenerate Overall Summary': '重做總摘要',
  'Latest Work Report (AI Summary)': '最新工作回報（AI 摘要）',
  'Latest Work Report (Original Reply)': '最新工作回報（原始回覆）',
  'Latest Work Report': '最新工作回報',
  'Loading work reports…': '正在讀取工作回報…',
  'No work report yet.': '尚未取得工作回報。',
  'Generate Summary': '產生摘要',
  'Regenerate Summary': '重做摘要',
  'Manual summaries use the model and custom instructions of Settings → AI Assist → Agent Work Reports and work without automatic summaries. Turn on Auto-Summarize Agent Work Reports to summarize later reports automatically.': '手動產生摘要會使用「設定 → AI 輔助 → Agent Work Reports」的模型與自訂指示，不必開啟自動摘要。開啟「自動摘要 Agent 工作報告」可自動整理後續回報。',
  'Timeline (Newest First)': '進度時間線（最新在前）',
  'No progress recorded yet.': '尚無進度紀錄。',
  'Agent Report (AI Summary)': 'Agent 工作回報（AI 摘要）',
  'Agent Report (Original Reply)': 'Agent 工作回報（原始回覆）',
  'Expand Objective': '展開目標',
  'Collapse Objective': '收合目標',
  'Expand Overall Summary': '展開總摘要',
  'Collapse Overall Summary': '收合總摘要',
  'Expand Summary': '展開摘要',
  'Collapse Summary': '收合摘要',
  'Expand Reply': '展開回覆',
  'Collapse Reply': '收合回覆',
  'Summary updated': '摘要已更新',
  'Could not generate the summary: {error}': '無法產生摘要：{error}',
  'Summarizing…': '摘要中…',
  'Summary Failed, Retry': '摘要失敗，重試',
};

const Map<String, String> _simplifiedChineseAgentContext = <String, String>{
  'Select an Agent tab to see its overall objective and timeline.':
      '选择一个 Agent 标签页，即可查看整体目标与工作时间线。',
  'The Host did not accept the summary request.': 'Host 没有接受摘要请求。',
  'The Host did not report the summary status. Check that the Runtime Host is up to date.':
      'Host 未提供摘要状态，请确认 Runtime Host 已更新。',
  'The summary could not be generated.': '无法生成摘要。',
  'No new summary or result arrived. Check the AI Assist model, its sign-in and the Runtime Host version, then try again.':
      '未获取新的摘要或完成状态。请确认 AI 辅助的模型、登录及 Runtime Host 版本，再重试。',
  'The summary is not finished yet. Reload the work reports later.':
      '摘要尚未完成，请稍后重新读取工作报告。',
  'Agent Context': 'Agent 上下文',
  'Reload Work Reports': '重新读取工作报告',
  'Work reports show the AI summary first, or the original reply when there is none. A report does not mean that the work was verified.':
      '工作报告优先显示 AI 摘要；尚无摘要时显示原始回复。报告不代表已完成验证。',
  'Overall Objective': '整体工作目标',
  'No objective yet. Tell the Agent what to work on first.':
      '尚未获取任务目标。请先在 Agent 中输入工作需求。',
  'Overall Progress Summary': '整体进度摘要',
  'No overall progress summary yet. You can create one from the retained work reports.':
      '尚未生成整体进度摘要。可以根据已保留的工作报告生成。',
  'Generate Overall Summary': '生成总摘要',
  'Regenerate Overall Summary': '重新生成总摘要',
  'Latest Work Report (AI Summary)': '最新工作报告（AI 摘要）',
  'Latest Work Report (Original Reply)': '最新工作报告（原始回复）',
  'Latest Work Report': '最新工作报告',
  'Loading work reports…': '正在读取工作报告…',
  'No work report yet.': '尚未获取工作报告。',
  'Generate Summary': '生成摘要',
  'Regenerate Summary': '重新生成摘要',
  'Manual summaries use the model and custom instructions of Settings → AI Assist → Agent Work Reports and work without automatic summaries. Turn on Auto-Summarize Agent Work Reports to summarize later reports automatically.': '手动生成摘要会使用“设置 → AI 辅助 → Agent Work Reports”的模型与自定义指示，不必开启自动摘要。开启“自动摘要 Agent 工作报告”可自动整理后续报告。',
  'Timeline (Newest First)': '进度时间线（最新在前）',
  'No progress recorded yet.': '尚无进度记录。',
  'Agent Report (AI Summary)': 'Agent 工作报告（AI 摘要）',
  'Agent Report (Original Reply)': 'Agent 工作报告（原始回复）',
  'Expand Objective': '展开目标',
  'Collapse Objective': '收起目标',
  'Expand Overall Summary': '展开总摘要',
  'Collapse Overall Summary': '收起总摘要',
  'Expand Summary': '展开摘要',
  'Collapse Summary': '收起摘要',
  'Expand Reply': '展开回复',
  'Collapse Reply': '收起回复',
  'Summary updated': '摘要已更新',
  'Could not generate the summary: {error}': '无法生成摘要：{error}',
  'Summarizing…': '正在生成摘要…',
  'Summary Failed, Retry': '摘要失败，重试',
};

const Map<String, String> _japaneseAgentContext = <String, String>{
  'Select an Agent tab to see its overall objective and timeline.':
      'Agent のタブを選ぶと、全体の目標とタイムラインを確認できます。',
  'The Host did not accept the summary request.': 'Host が要約のリクエストを受け付けませんでした。',
  'The Host did not report the summary status. Check that the Runtime Host is up to date.':
      'Host から要約の状態を取得できません。Runtime Host が最新か確認してください。',
  'The summary could not be generated.': '要約を生成できませんでした。',
  'No new summary or result arrived. Check the AI Assist model, its sign-in and the Runtime Host version, then try again.': '新しい要約も完了の通知も届きませんでした。AI Assist のモデル、ログイン、Runtime Host のバージョンを確認してから、もう一度お試しください。',
  'The summary is not finished yet. Reload the work reports later.':
      '要約はまだ完了していません。しばらくしてから作業レポートを再読み込みしてください。',
  'Agent Context': 'Agent コンテキスト',
  'Reload Work Reports': '作業レポートを再読み込み',
  'Work reports show the AI summary first, or the original reply when there is none. A report does not mean that the work was verified.':
      '作業レポートは AI 要約を優先し、要約がない場合は元の返信を表示します。レポートは検証済みであることを意味しません。',
  'Overall Objective': '全体の目標',
  'No objective yet. Tell the Agent what to work on first.':
      '目標はまだありません。先に Agent へ作業内容を入力してください。',
  'Overall Progress Summary': '全体の進捗の要約',
  'No overall progress summary yet. You can create one from the retained work reports.':
      '全体の進捗の要約はまだありません。保持されている作業レポートから作成できます。',
  'Generate Overall Summary': '全体の要約を生成',
  'Regenerate Overall Summary': '全体の要約を再生成',
  'Latest Work Report (AI Summary)': '最新の作業レポート（AI 要約）',
  'Latest Work Report (Original Reply)': '最新の作業レポート（元の返信）',
  'Latest Work Report': '最新の作業レポート',
  'Loading work reports…': '作業レポートを読み込んでいます…',
  'No work report yet.': '作業レポートはまだありません。',
  'Generate Summary': '要約を生成',
  'Regenerate Summary': '要約を再生成',
  'Manual summaries use the model and custom instructions of Settings → AI Assist → Agent Work Reports and work without automatic summaries. Turn on Auto-Summarize Agent Work Reports to summarize later reports automatically.': '手動の要約には「設定 → AI Assist → Agent Work Reports」のモデルとカスタム指示を使います。自動要約を有効にする必要はありません。「Agent 作業レポートの自動要約」を有効にすると、以後のレポートを自動で要約します。',
  'Timeline (Newest First)': 'タイムライン（新しい順）',
  'No progress recorded yet.': '進捗の記録はまだありません。',
  'Agent Report (AI Summary)': 'Agent レポート（AI 要約）',
  'Agent Report (Original Reply)': 'Agent レポート（元の返信）',
  'Expand Objective': '目標を展開',
  'Collapse Objective': '目標を折りたたむ',
  'Expand Overall Summary': '全体の要約を展開',
  'Collapse Overall Summary': '全体の要約を折りたたむ',
  'Expand Summary': '要約を展開',
  'Collapse Summary': '要約を折りたたむ',
  'Expand Reply': '返信を展開',
  'Collapse Reply': '返信を折りたたむ',
  'Summary updated': '要約を更新しました',
  'Could not generate the summary: {error}': '要約を生成できませんでした：{error}',
  'Summarizing…': '要約しています…',
  'Summary Failed, Retry': '要約に失敗、再試行',
};
