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
  'This worktree has no branch to delete',
  // Hosts from before 1.10.0 do not say how many files there are.
  'Worktree has uncommitted or untracked files',
];

/// The same with values that the host fills in.
const List<String> _filledRemovalReasons = <String>[
  'Worktree has uncommitted or untracked files ({count}). Commit or discard them, then remove it again.',
  'Branch "{branch}" is the default branch of the project and cannot be deleted. Keep it, then remove the worktree again.',
  'Branch "{branch}" is also used by another worktree ({path}). Keep it, then remove the worktree again.',
  'The worktree folder is removed, but branch "{branch}" has changed and was kept. Remove the worktree again.',
  'The worktree folder is removed, but branch "{branch}" could not be deleted. Remove the worktree again',
];
final RegExp _placeholder = RegExp(r'\{(\w+)\}');
final List<(String, RegExp)> _filledRemovalPatterns = <(String, RegExp)>[
  for (final reason in _filledRemovalReasons)
    (
      reason,
      RegExp(
        reason.splitMapJoin(
          _placeholder,
          onMatch: (match) => '(?<${match.group(1)}>.+?)',
          onNonMatch: RegExp.escape,
        ),
      ),
    ),
];

extension WorkspaceRemovalReasonLocalization on AleraLocalizations {
  /// Translates every reason inside [text], which may be a longer error.
  String translateWorkspaceRemovalReason(String text) {
    final filled = _filledRemovalPatterns.fold(
      text,
      (text, entry) => text.replaceAllMapped(entry.$2, (match) {
        final values = match as RegExpMatch;
        return translateTemplate(entry.$1, <String, String>{
          for (final name in values.groupNames) name: values.namedGroup(name)!,
        });
      }),
    );
    return workspaceRemovalReasons.fold(
      filled,
      (text, reason) => text.replaceAll(reason, translate(reason)),
    );
  }
}

const Map<String, String>
_traditionalChineseWorkspaceRemoval = <String, String>{
  'Also Delete Local Branch': '同時刪除本機分支',
  'Remove with Branch': '連同分支移除',
  'Delete Unmerged Branch?': '要刪除尚未合併的分支嗎？',
  'The local branch "{branch}" is deleted too. Branches on a remote stay.':
      '本機分支「{branch}」也會刪除，遠端的分支會保留。',
  'This branch was not created together with the worktree.':
      '這個分支不是隨 Worktree 一起建立的。',
  'Commits of branch "{branch}" that are neither in the default branch nor pushed: {count}. They are lost when it is deleted.':
      '分支「{branch}」有 {count} 個 commit 尚未合併到預設分支，也沒有推送。刪除分支後會遺失這些內容。',
  'Alera cannot tell whether branch "{branch}" is merged. Commits that exist only there are lost when it is deleted.':
      'Alera 無法判斷分支「{branch}」是否已合併。只存在於這個分支的 commit 會在刪除後遺失。',
  'Nothing has been closed or deleted yet. Cancel keeps everything as it is.':
      '目前還沒有關閉或刪除任何內容。選「取消」會維持原狀。',
  'This worktree has no branch to delete': '此 Worktree 沒有可刪除的分支',
  'Branch "{branch}" is the default branch of the project and cannot be deleted. Keep it, then remove the worktree again.':
      '分支「{branch}」是專案的預設分支，不能刪除。請取消刪除分支，再重新移除 Worktree。',
  'Branch "{branch}" is also used by another worktree ({path}). Keep it, then remove the worktree again.':
      '分支「{branch}」也由另一個 Worktree 使用（{path}）。請取消刪除分支，再重新移除 Worktree。',
  'The worktree folder is removed, but branch "{branch}" has changed and was kept. Remove the worktree again.':
      'Worktree 資料夾已移除，但分支「{branch}」有新的變更，因此保留。請再移除一次 Worktree。',
  'The worktree folder is removed, but branch "{branch}" could not be deleted. Remove the worktree again':
      'Worktree 資料夾已移除，但無法刪除分支「{branch}」。請再移除一次 Worktree',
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
  'The branch "{branch}" and its commits are kept.':
      '分支「{branch}」與其中的 Commit 會保留。',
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
  'Also Delete Local Branch': '同时删除本地分支',
  'Remove with Branch': '连同分支移除',
  'Delete Unmerged Branch?': '要删除尚未合并的分支吗？',
  'The local branch "{branch}" is deleted too. Branches on a remote stay.':
      '本地分支“{branch}”也会删除，远端的分支会保留。',
  'This branch was not created together with the worktree.':
      '这个分支不是随 Worktree 一起创建的。',
  'Commits of branch "{branch}" that are neither in the default branch nor pushed: {count}. They are lost when it is deleted.':
      '分支“{branch}”有 {count} 个 commit 尚未合并到默认分支，也没有推送。删除分支后会丢失这些内容。',
  'Alera cannot tell whether branch "{branch}" is merged. Commits that exist only there are lost when it is deleted.':
      'Alera 无法判断分支“{branch}”是否已合并。只存在于这个分支的 commit 会在删除后丢失。',
  'Nothing has been closed or deleted yet. Cancel keeps everything as it is.':
      '目前还没有关闭或删除任何内容。选择“取消”会保持原状。',
  'This worktree has no branch to delete': '此 Worktree 没有可删除的分支',
  'Branch "{branch}" is the default branch of the project and cannot be deleted. Keep it, then remove the worktree again.':
      '分支“{branch}”是项目的默认分支，不能删除。请取消删除分支，再重新移除 Worktree。',
  'Branch "{branch}" is also used by another worktree ({path}). Keep it, then remove the worktree again.':
      '分支“{branch}”也由另一个 Worktree 使用（{path}）。请取消删除分支，再重新移除 Worktree。',
  'The worktree folder is removed, but branch "{branch}" has changed and was kept. Remove the worktree again.':
      'Worktree 文件夹已移除，但分支“{branch}”有新的更改，因此保留。请再移除一次 Worktree。',
  'The worktree folder is removed, but branch "{branch}" could not be deleted. Remove the worktree again':
      'Worktree 文件夹已移除，但无法删除分支“{branch}”。请再移除一次 Worktree',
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
  'Also Delete Local Branch': 'ローカルブランチも削除',
  'Remove with Branch': 'ブランチごと削除',
  'Delete Unmerged Branch?': '未マージのブランチを削除しますか？',
  'The local branch "{branch}" is deleted too. Branches on a remote stay.':
      'ローカルブランチ「{branch}」も削除されます。リモートのブランチは残ります。',
  'This branch was not created together with the worktree.':
      'このブランチは Worktree と一緒に作成されたものではありません。',
  'Commits of branch "{branch}" that are neither in the default branch nor pushed: {count}. They are lost when it is deleted.': 'ブランチ「{branch}」には、デフォルトブランチに未マージで、プッシュもされていないコミットが {count} 件あります。削除すると失われます。',
  'Alera cannot tell whether branch "{branch}" is merged. Commits that exist only there are lost when it is deleted.':
      'ブランチ「{branch}」がマージ済みか判断できません。このブランチにしかないコミットは、削除すると失われます。',
  'Nothing has been closed or deleted yet. Cancel keeps everything as it is.':
      'まだ何も閉じたり削除したりしていません。キャンセルすると現状のままです。',
  'This worktree has no branch to delete': 'この Worktree には削除できるブランチがありません',
  'Branch "{branch}" is the default branch of the project and cannot be deleted. Keep it, then remove the worktree again.': 'ブランチ「{branch}」はプロジェクトのデフォルトブランチのため削除できません。ブランチを残して、Worktree をもう一度削除してください。',
  'Branch "{branch}" is also used by another worktree ({path}). Keep it, then remove the worktree again.': 'ブランチ「{branch}」は別の Worktree（{path}）でも使用中です。ブランチを残して、Worktree をもう一度削除してください。',
  'The worktree folder is removed, but branch "{branch}" has changed and was kept. Remove the worktree again.': 'Worktree フォルダーは削除しましたが、ブランチ「{branch}」が変更されたため残しました。Worktree をもう一度削除してください。',
  'The worktree folder is removed, but branch "{branch}" could not be deleted. Remove the worktree again':
      'Worktree フォルダーは削除しましたが、ブランチ「{branch}」を削除できませんでした。Worktree をもう一度削除してください',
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
