part of 'alera_localizations.dart';

// Text shown before and after a workspace is removed. The worktree folder goes
// for good, so what is deleted and what is kept is spelled out. Placeholders in
// {braces} are filled after lookup.

/// Reasons the runtime host gives for refusing a removal. They arrive in
/// English, also inside a longer error.
const List<String> workspaceRemovalReasons = <String>[
  'The main workspace is a source repository',
  'The main workspace cannot be removed',
  'Workspace is active in the workbench',
  'Workspace has a live terminal session or process',
  'Workspace is owned by an active automation',
  'Workspace is not owned by the local host',
  'Workspace path is the project source repository',
  'Workspace path is a symlink',
  'Workspace path is outside Alera-managed storage',
  'Workspace path is registered as a project source repository',
  'Workspace path has another runtime owner',
  'Workspace path is not a registered Git worktree',
  'Worktree contains the running Runtime Host or its working directory',
  'Another program still uses the worktree folder',
  'Worktree is locked by Git',
  // Hosts from before 1.10.0 do not say how many files there are.
  'Worktree has uncommitted or untracked files',
];

const String _unsavedWorktreeFiles =
    'Worktree has uncommitted or untracked files ({count}). '
    'Commit or discard them, then remove it again.';
final RegExp _unsavedWorktreeFilesPattern = RegExp(
  RegExp.escape(_unsavedWorktreeFiles).replaceFirst(r'\{count\}', r'(\d+)'),
);

extension WorkspaceRemovalReasonLocalization on AleraLocalizations {
  /// Translates every reason inside [text], which may be a longer error.
  String translateWorkspaceRemovalReason(String text) =>
      workspaceRemovalReasons.fold(
        text.replaceAllMapped(
          _unsavedWorktreeFilesPattern,
          (match) => translateTemplate(_unsavedWorktreeFiles, <String, String>{
            'count': match.group(1)!,
          }),
        ),
        (text, reason) => text.replaceAll(reason, translate(reason)),
      );
}

const Map<String, String>
_traditionalChineseWorkspaceRemoval = <String, String>{
  'Remove Workspace?': '要移除工作區嗎？',
  'Clean Up Workspace?': '要清理工作區嗎？',
  'Remove Worktree': '移除 Worktree',
  'Cleanup Unavailable': '無法清理',
  'Alera measured {size} across {count} entries. Cleanup is blocked:':
      'Alera 量測到 {size}，共 {count} 個項目。無法清理的原因：',
  'Measured size: {size} across {count} entries.': '量測大小：{size}，共 {count} 個項目。',
  'Last activity: {time}.': '最後活動：{time}。',
  'External Git worktree: {path}': '外部 Git Worktree：{path}',
  'This directory is outside Alera-managed storage. Confirm its permanent deletion.':
      '此資料夾不在 Alera 管理的位置。請確認是否要永久刪除。',
  'This permanently deletes the worktree folder of "{name}", including files ignored by Git. A worktree with uncommitted or untracked files is not deleted.':
      '這會永久刪除「{name}」的 Worktree 資料夾，包含被 Git 忽略的檔案。若有未提交或未追蹤的檔案則不會刪除。',
  'The branch "{branch}" and its commits are kept.': '分支「{branch}」與其中的提交會保留。',
  'All tabs will close and running terminals, agents, and their child processes will stop. Unsaved edits will be lost. If removal fails, stopped sessions will not restart automatically.':
      '所有分頁都會關閉，執行中的終端機、Agent 與其子程序都會停止，尚未儲存的編輯內容會遺失。若移除失敗，已停止的工作階段不會自動重新啟動。',
  'Worktree has uncommitted or untracked files ({count}). Commit or discard them, then remove it again.':
      'Worktree 有 {count} 個未提交或未追蹤的檔案。請先提交或捨棄，再重新移除。',
  'Worktree has uncommitted or untracked files': 'Worktree 有未提交的變更或未追蹤的檔案',
  'Worktree is locked by Git': 'Worktree 已被 Git 鎖定',
  'Workspace removed': '已移除工作區',
  'The main workspace is a source repository': '主要工作區是原始儲存庫',
  'The main workspace cannot be removed': '無法移除主要工作區',
  'Workspace is active in the workbench': '此工作區正在使用中',
  'Workspace has a live terminal session or process': '此工作區還有執行中的終端機或程序',
  'Workspace is owned by an active automation': '此工作區正由啟用中的自動化使用',
  'Workspace is not owned by the local host': '此工作區不屬於本機 Host',
  'Workspace path is the project source repository': '此路徑是專案的原始儲存庫',
  'Workspace path is a symlink': '工作區路徑是符號連結',
  'Workspace path is outside Alera-managed storage': '工作區路徑不在 Alera 管理的位置',
  'Workspace path is registered as a project source repository':
      '此路徑已登錄為專案的原始儲存庫',
  'Workspace path has another runtime owner': '此路徑也由另一個工作區使用',
  'Workspace path is not a registered Git worktree': '此路徑不是已登錄的 Git Worktree',
  'Worktree contains the running Runtime Host or its working directory':
      '此 Worktree 包含正在執行的 Host 或它的工作目錄',
  'Removing': '刪除中',
  'Sleeping': '休眠中',
  'Removal Failed': '刪除失敗',
  'Sleep Failed': '休眠失敗',
  'Waiting': '等待中',
  'Closing Sessions': '關閉對話',
  'Removing Folder': '移除資料夾',
  'Updating List': '更新清單',
  'Another Worktree operation is already running': '另一個 Worktree 作業正在執行',
  'Nothing was deleted or closed. You can try again.': '沒有刪除或關閉任何內容，可以重試。',
  'The Host did not report how far it came. Check the folder and its terminals, then try again.':
      'Host 沒有回報進行到哪一步。請檢查資料夾與終端機後再重試。',
  'Stopped while closing sessions: some may already be closed. The folder was not touched. You can try again.':
      '停在「關閉對話」：部分對話可能已關閉，資料夾沒有變更，可以重試。',
  'Stopped while removing the folder: its sessions are closed and part of the folder may already be deleted. Try again to finish.':
      '停在「移除資料夾」：對話已關閉，資料夾可能已刪除一部分。請重試以完成刪除。',
  'The folder is deleted, but the list could not be updated. Refresh the projects.':
      '資料夾已刪除，但清單無法更新，請重新整理專案。',
  'Another program still uses the worktree folder': '還有其他程式正在使用 Worktree 資料夾',
};

const Map<String, String> _simplifiedChineseWorkspaceRemoval = <String, String>{
  'Remove Workspace?': '要移除工作区吗？',
  'Clean Up Workspace?': '要清理工作区吗？',
  'Remove Worktree': '移除 Worktree',
  'Cleanup Unavailable': '无法清理',
  'Alera measured {size} across {count} entries. Cleanup is blocked:':
      'Alera 测得 {size}，共 {count} 个项目。无法清理的原因：',
  'Measured size: {size} across {count} entries.': '测量大小：{size}，共 {count} 个项目。',
  'Last activity: {time}.': '最后活动：{time}。',
  'External Git worktree: {path}': '外部 Git Worktree：{path}',
  'This directory is outside Alera-managed storage. Confirm its permanent deletion.':
      '此文件夹不在 Alera 管理的位置。请确认是否要永久删除。',
  'This permanently deletes the worktree folder of "{name}", including files ignored by Git. A worktree with uncommitted or untracked files is not deleted.':
      '这会永久删除“{name}”的 Worktree 文件夹，包含被 Git 忽略的文件。若有未提交或未跟踪的文件则不会删除。',
  'The branch "{branch}" and its commits are kept.': '分支“{branch}”与其中的提交会保留。',
  'All tabs will close and running terminals, agents, and their child processes will stop. Unsaved edits will be lost. If removal fails, stopped sessions will not restart automatically.':
      '所有标签页都会关闭，运行中的终端、Agent 与其子进程都会停止，尚未保存的编辑内容会丢失。若移除失败，已停止的会话不会自动重新启动。',
  'Worktree has uncommitted or untracked files ({count}). Commit or discard them, then remove it again.':
      'Worktree 有 {count} 个未提交或未跟踪的文件。请先提交或放弃，再重新移除。',
  'Worktree has uncommitted or untracked files': 'Worktree 有未提交的更改或未跟踪的文件',
  'Worktree is locked by Git': 'Worktree 已被 Git 锁定',
  'Workspace removed': '已移除工作区',
  'The main workspace is a source repository': '主要工作区是原始仓库',
  'The main workspace cannot be removed': '无法移除主要工作区',
  'Workspace is active in the workbench': '此工作区正在使用中',
  'Workspace has a live terminal session or process': '此工作区还有运行中的终端或进程',
  'Workspace is owned by an active automation': '此工作区正由启用中的自动化使用',
  'Workspace is not owned by the local host': '此工作区不属于本地 Host',
  'Workspace path is the project source repository': '此路径是项目的原始仓库',
  'Workspace path is a symlink': '工作区路径是符号链接',
  'Workspace path is outside Alera-managed storage': '工作区路径不在 Alera 管理的位置',
  'Workspace path is registered as a project source repository':
      '此路径已注册为项目的原始仓库',
  'Workspace path has another runtime owner': '此路径也由另一个工作区使用',
  'Workspace path is not a registered Git worktree': '此路径不是已注册的 Git Worktree',
  'Worktree contains the running Runtime Host or its working directory':
      '此 Worktree 包含正在运行的 Host 或它的工作目录',
  'Removing': '删除中',
  'Sleeping': '休眠中',
  'Removal Failed': '删除失败',
  'Sleep Failed': '休眠失败',
  'Waiting': '等待中',
  'Closing Sessions': '关闭对话',
  'Removing Folder': '移除文件夹',
  'Updating List': '更新列表',
  'Another Worktree operation is already running': '另一个 Worktree 操作正在运行',
  'Nothing was deleted or closed. You can try again.': '没有删除或关闭任何内容，可以重试。',
  'The Host did not report how far it came. Check the folder and its terminals, then try again.':
      'Host 没有回报进行到哪一步。请检查文件夹与终端后再重试。',
  'Stopped while closing sessions: some may already be closed. The folder was not touched. You can try again.':
      '停在“关闭对话”：部分对话可能已关闭，文件夹没有更改，可以重试。',
  'Stopped while removing the folder: its sessions are closed and part of the folder may already be deleted. Try again to finish.':
      '停在“移除文件夹”：对话已关闭，文件夹可能已删除一部分。请重试以完成删除。',
  'The folder is deleted, but the list could not be updated. Refresh the projects.':
      '文件夹已删除，但列表无法更新，请刷新项目。',
  'Another program still uses the worktree folder': '还有其他程序正在使用 Worktree 文件夹',
};

const Map<String, String> _japaneseWorkspaceRemoval = <String, String>{
  'Remove Workspace?': 'ワークスペースを削除しますか？',
  'Clean Up Workspace?': 'ワークスペースをクリーンアップしますか？',
  'Remove Worktree': 'Worktree を削除',
  'Cleanup Unavailable': 'クリーンアップできません',
  'Alera measured {size} across {count} entries. Cleanup is blocked:':
      'サイズは {size}、項目は {count} 件です。クリーンアップできない理由:',
  'Measured size: {size} across {count} entries.': 'サイズ: {size}、{count} 件。',
  'Last activity: {time}.': '最終アクティビティ: {time}。',
  'External Git worktree: {path}': '外部の Git Worktree: {path}',
  'This directory is outside Alera-managed storage. Confirm its permanent deletion.':
      'このフォルダーは Alera が管理する保存先の外にあります。完全に削除してよいか確認してください。',
  'This permanently deletes the worktree folder of "{name}", including files ignored by Git. A worktree with uncommitted or untracked files is not deleted.': '「{name}」の Worktree フォルダーを、Git が無視するファイルも含めて完全に削除します。未コミットまたは未追跡のファイルがある場合は削除されません。',
  'The branch "{branch}" and its commits are kept.':
      'ブランチ「{branch}」とそのコミットは残ります。',
  'All tabs will close and running terminals, agents, and their child processes will stop. Unsaved edits will be lost. If removal fails, stopped sessions will not restart automatically.': 'すべてのタブが閉じ、実行中のターミナル、Agent、その子プロセスは停止します。未保存の編集内容は失われます。削除に失敗しても、停止したセッションは自動では再開されません。',
  'Worktree has uncommitted or untracked files ({count}). Commit or discard them, then remove it again.':
      'Worktree に未コミットまたは未追跡のファイルが {count} 個あります。コミットするか破棄してから、もう一度削除してください。',
  'Worktree has uncommitted or untracked files':
      'Worktree に未コミットの変更または未追跡のファイルがあります',
  'Worktree is locked by Git': 'Worktree は Git によってロックされています',
  'Workspace removed': 'ワークスペースを削除しました',
  'The main workspace is a source repository': 'メインワークスペースは元のリポジトリです',
  'The main workspace cannot be removed': 'メインワークスペースは削除できません',
  'Workspace is active in the workbench': 'このワークスペースは使用中です',
  'Workspace has a live terminal session or process':
      'このワークスペースには実行中のターミナルまたはプロセスがあります',
  'Workspace is owned by an active automation': 'このワークスペースは有効な自動化で使用中です',
  'Workspace is not owned by the local host': 'このワークスペースはローカル Host のものではありません',
  'Workspace path is the project source repository': 'このパスはプロジェクトの元のリポジトリです',
  'Workspace path is a symlink': 'ワークスペースのパスはシンボリックリンクです',
  'Workspace path is outside Alera-managed storage':
      'ワークスペースのパスは Alera が管理する保存先の外にあります',
  'Workspace path is registered as a project source repository':
      'このパスはプロジェクトの元のリポジトリとして登録されています',
  'Workspace path has another runtime owner': 'このパスは別のワークスペースでも使用されています',
  'Workspace path is not a registered Git worktree':
      'このパスは登録済みの Git Worktree ではありません',
  'Worktree contains the running Runtime Host or its working directory':
      'この Worktree には実行中の Host またはその作業ディレクトリが含まれています',
  'Removing': '削除中',
  'Sleeping': 'スリープ中',
  'Removal Failed': '削除に失敗',
  'Sleep Failed': 'スリープに失敗',
  'Waiting': '待機中',
  'Closing Sessions': 'セッションを閉じています',
  'Removing Folder': 'フォルダーを削除しています',
  'Updating List': '一覧を更新しています',
  'Another Worktree operation is already running': '別の Worktree 操作を実行中です',
  'Nothing was deleted or closed. You can try again.':
      '何も削除も終了もしていません。もう一度試せます。',
  'The Host did not report how far it came. Check the folder and its terminals, then try again.':
      'Host から進み具合の報告がありません。フォルダーとターミナルを確認してからもう一度試してください。',
  'Stopped while closing sessions: some may already be closed. The folder was not touched. You can try again.':
      '「セッションを閉じる」で停止しました。一部は既に閉じている可能性があります。フォルダーは変更していません。もう一度試せます。',
  'Stopped while removing the folder: its sessions are closed and part of the folder may already be deleted. Try again to finish.': '「フォルダーの削除」で停止しました。セッションは閉じており、フォルダーの一部は既に削除されている可能性があります。もう一度試して完了してください。',
  'The folder is deleted, but the list could not be updated. Refresh the projects.':
      'フォルダーは削除しましたが、一覧を更新できませんでした。プロジェクトを更新してください。',
  'Another program still uses the worktree folder':
      '別のプログラムが Worktree フォルダーを使用中です',
};
