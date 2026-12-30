part of 'alera_localizations.dart';

// Text shown in Classic branch/commit comparisons, diff toolbar actions, and
// AI Code Review dialogs across all supported languages.

const Map<String, String> _traditionalChineseCodeReview = <String, String>{
  'AI Code Review': 'AI 程式碼審查',
  'Code Review': '程式碼審查',
  'All changes': '全部',
  'All changed files': '所有變更檔案',
  'Update Comparison': '更新比較',
  'Comparison unavailable.': '無法取得比較結果。',
  'No changes in this comparison.': '此比較沒有變更。',
  'Select a changed file.': '請選擇變更檔案。',
  'Filter changed files': '篩選變更檔案',
  '{count} files': '{count} 個檔案',
  'Review uses the original committed diff, not the current working tree or condensed preview. '
      'The selected Agent receives the diff only. It does not modify code. '
      'Binary and metadata-only changes are not reviewed, and findings require human verification.':
      '審查會使用原始 Commit 差異，而非目前工作目錄或精簡預覽。'
      '所選 Agent 只會收到差異內容，不會修改程式碼。'
      '二進位與僅中繼資料的變更不會進行審查，所有結果皆須人工確認。',
  'Agent default': 'Agent 預設值',
  'Preparing committed diff...': '正在準備 Commit 差異...',
  'Canceling...': '正在取消...',
  'Reviewed {completed} / {total} chunks': '已審查 {completed} / {total} 個區塊',
  'Select Run review to send the diff to the configured Agent.':
      '請選擇「執行審查」以將差異傳送給設定的 Agent。',
  '{count} findings': '{count} 項審查結果',
  'Cached': '已快取',
  '{count} chunks without textual changes were skipped.':
      '已略過 {count} 個沒有文字變更的區塊。',
  'No actionable findings were returned for the reviewed textual diff. '
      'This is not a guarantee that the changes are defect-free.':
      '此文字差異未回報需要處理的問題。這不代表變更完全沒有缺陷。',
  'Review summaries': '審查摘要',
  'Cancel review': '取消審查',
  'Retry preparation': '重試準備',
  'Run review': '執行審查',
  'Run again': '重新執行',
  'Suggested fix': '建議修正',
  'Critical': '嚴重',
  'before': '變更前',
  'after': '變更後',
  'Code Review canceled.': '已取消程式碼審查。',
  'Could not prepare or generate Code Review.': '無法準備或產生程式碼審查。',
  'Cancel Reading Diff': '取消精簡差異',
  'Show Original Diff': '顯示原始差異',
  'Show Reading Diff': '顯示精簡差異',
  'Regenerate Reading Diff': '重新產生精簡差異',
  'Previous Difference': '上一個差異',
  'Next Difference': '下一個差異',
  'Open file': '開啟檔案',
  'File is not available in working tree': '檔案不在目前工作目錄中',
  'chunks': '個區塊',
};

const Map<String, String> _simplifiedChineseCodeReview = <String, String>{
  'AI Code Review': 'AI 代码审查',
  'Code Review': '代码审查',
  'All changes': '全部',
  'All changed files': '所有变更文件',
  'Update Comparison': '更新比较',
  'Comparison unavailable.': '无法获取比较结果。',
  'No changes in this comparison.': '此比较没有变更。',
  'Select a changed file.': '请选择变更文件。',
  'Filter changed files': '筛选变更文件',
  '{count} files': '{count} 个文件',
  'Review uses the original committed diff, not the current working tree or condensed preview. '
      'The selected Agent receives the diff only. It does not modify code. '
      'Binary and metadata-only changes are not reviewed, and findings require human verification.':
      '审查使用原始已提交差异，而非当前工作目录或精简预览。'
      '所选 Agent 只会收到差异内容，不会修改代码。'
      '二进制和仅元数据的变更不会被审查，所有结果均需人工确认。',
  'Agent default': 'Agent 默认值',
  'Preparing committed diff...': '正在准备已提交差异...',
  'Canceling...': '正在取消...',
  'Reviewed {completed} / {total} chunks': '已审查 {completed} / {total} 个分块',
  'Select Run review to send the diff to the configured Agent.':
      '请选择“运行审查”以将差异发送给配置的 Agent。',
  '{count} findings': '{count} 项审查结果',
  'Cached': '已缓存',
  '{count} chunks without textual changes were skipped.':
      '已跳过 {count} 个没有文本变更的分块。',
  'No actionable findings were returned for the reviewed textual diff. '
      'This is not a guarantee that the changes are defect-free.':
      '此文本差异未报告需要处理的问题。这不代表变更完全没有缺陷。',
  'Review summaries': '审查摘要',
  'Cancel review': '取消审查',
  'Retry preparation': '重试准备',
  'Run review': '运行审查',
  'Run again': '重新运行',
  'Suggested fix': '建议修复',
  'Critical': '严重',
  'before': '变更前',
  'after': '变更后',
  'Code Review canceled.': '已取消代码审查。',
  'Could not prepare or generate Code Review.': '无法准备或生成代码审查。',
  'Cancel Reading Diff': '取消精简差异',
  'Show Original Diff': '显示原始差异',
  'Show Reading Diff': '显示精简差异',
  'Regenerate Reading Diff': '重新生成精简差异',
  'Previous Difference': '上一个差异',
  'Next Difference': '下一个差异',
  'Open file': '打开文件',
  'File is not available in working tree': '文件不在当前工作目录中',
  'chunks': '个分块',
};

const Map<String, String> _japaneseCodeReview = <String, String>{
  'AI Code Review': 'AI コードレビュー',
  'Code Review': 'コードレビュー',
  'All changes': 'すべて',
  'All changed files': 'すべての変更ファイル',
  'Update Comparison': '比較を更新',
  'Comparison unavailable.': '比較結果を利用できません。',
  'No changes in this comparison.': 'この比較には変更がありません。',
  'Select a changed file.': '変更されたファイルを選択してください。',
  'Filter changed files': '変更ファイルを絞り込み',
  '{count} files': '{count} 件のファイル',
  'Review uses the original committed diff, not the current working tree or condensed preview. '
      'The selected Agent receives the diff only. It does not modify code. '
      'Binary and metadata-only changes are not reviewed, and findings require human verification.':
      'レビューには現在の作業ツリーや要約プレビューではなく、元のコミット差分を使用します。'
      '選択された Agent には差分のみが渡され、コードは変更されません。'
      'バイナリやメタデータのみの変更は対象外で、指摘事項は人の確認が必要です。',
  'Agent default': 'Agent の既定値',
  'Preparing committed diff...': 'コミット差分を準備中...',
  'Canceling...': 'キャンセル中...',
  'Reviewed {completed} / {total} chunks': '{completed} / {total} チャンクをレビュー済み',
  'Select Run review to send the diff to the configured Agent.':
      '設定した Agent に差分を送信するには「レビューを実行」を選択してください。',
  '{count} findings': '{count} 件の指摘事項',
  'Cached': 'キャッシュ済み',
  '{count} chunks without textual changes were skipped.':
      'テキスト変更のない {count} チャンクをスキップしました。',
  'No actionable findings were returned for the reviewed textual diff. '
      'This is not a guarantee that the changes are defect-free.':
      'レビューしたテキスト差分では対応が必要な指摘は見つかりませんでした。変更に欠陥がないことを保証するものではありません。',
  'Review summaries': 'レビュー要約',
  'Cancel review': 'レビューをキャンセル',
  'Retry preparation': '準備を再試行',
  'Run review': 'レビューを実行',
  'Run again': '再実行',
  'Suggested fix': '修正案',
  'Critical': '重大',
  'before': '変更前',
  'after': '変更後',
  'Code Review canceled.': 'コードレビューをキャンセルしました。',
  'Could not prepare or generate Code Review.': 'コードレビューの準備または生成に失敗しました。',
  'Cancel Reading Diff': '要約差分をキャンセル',
  'Show Original Diff': '元の差分を表示',
  'Show Reading Diff': '要約差分を表示',
  'Regenerate Reading Diff': '要約差分を再生成',
  'Previous Difference': '前の差分',
  'Next Difference': '次の差分',
  'Open file': 'ファイルを開く',
  'File is not available in working tree': '作業ツリーにファイルが存在しません',
  'chunks': 'チャンク',
};
