part of 'alera_localizations.dart';

// Pattern-based Traditional Chinese translations for strings that embed
// runtime values. Lookup order: static table first, then these rules.
String? _translateDynamicTraditionalChinese(String source) {
  final age = RegExp(r'^(\d+)([mhd]) ago$').firstMatch(source);
  if (age != null) {
    final unit = switch (age.group(2)) {
      'm' => '分鐘前',
      'h' => '小時前',
      _ => '天前',
    };
    return '${age.group(1)} $unit';
  }
  if (source.contains('Alera can install ') &&
      source.contains('then choose Check Again.')) {
    final server = RegExp(r'Alera can install (.+?) automatically after')
        .firstMatch(source)
        ?.group(1);
    if (source.contains('Node.js and npm are available')) {
      final prefix = source.startsWith('Node.js was found but')
          ? '已找到 Node.js，但無法執行 `node --version`。'
          : source.startsWith('npm was found but')
          ? '已找到 npm，但無法執行 `npm --version`。'
          : '找不到可用的 Node.js／npm 環境。';
      return '$prefix Alera 可在 Node.js 與 npm 可用後自動安裝 '
          '${server ?? '語意伺服器'}。請先安裝 Node.js，確認 `node --version` '
          '與 `npm --version` 可從 PATH 執行，再按「重新檢查」。';
    }
    if (source.contains('the Go toolchain is available')) {
      final prefix = source.startsWith('Go was found but')
          ? '已找到 Go，但無法執行 `go version`。'
          : '找不到可用的 Go 工具鏈。';
      return '$prefix Alera 可在 Go 工具鏈可用後自動安裝 '
          '${server ?? '語意伺服器'}。請先安裝 Go，確認 `go version` 可從 '
          'PATH 執行，再按「重新檢查」。';
    }
    if (source.contains('a .NET SDK is available')) {
      final prefix = source.startsWith('dotnet was found')
          ? '已找到 dotnet，但沒有偵測到可用的 .NET SDK。'
          : '找不到可用的 .NET SDK。';
      return '$prefix Alera 可在 .NET SDK 可用後自動安裝 '
          '${server ?? '語意伺服器'}。請安裝 .NET SDK（只有 Runtime 不足），'
          '確認 `dotnet --list-sdks` 能列出 SDK，再按「重新檢查」。';
    }
    if (source.contains('after rustup is available')) {
      final prefix = source.startsWith('rustup was found but')
          ? '已找到 rustup，但無法執行 `rustup --version`。'
          : '找不到可用的 rustup。';
      return '$prefix Alera 可在 rustup 可用後自動安裝 '
          '${server ?? '語意伺服器'}。請先安裝 rustup，確認 `rustup --version` '
          '可從 PATH 執行，再按「重新檢查」。';
    }
  }
  final sleepProject = RegExp(
    r'^This closes all tabs and terminal sessions for all (\d+) workspaces in "(.+)"\. Worktrees, branches, and files will be preserved\.(.*)$',
  ).firstMatch(source);
  if (sleepProject != null) {
    final suffix = sleepProject.group(3)!;
    var dirtyWarning = '';
    if (suffix == ' One editor has unsaved changes that will be discarded.') {
      dirtyWarning = ' 有 1 個編輯器包含尚未儲存的變更，將會捨棄。';
    } else {
      final dirtyEditors = RegExp(
        r'^ (\d+) editors have unsaved changes that will be discarded\.$',
      ).firstMatch(suffix);
      if (dirtyEditors != null) {
        dirtyWarning = ' 有 ${dirtyEditors.group(1)} 個編輯器包含尚未儲存的變更，將會捨棄。';
      }
    }
    return '這會關閉「${sleepProject.group(2)}」全部 ${sleepProject.group(1)} 個工作區中的分頁與終端機工作階段。Worktree、分支與檔案會保留。$dirtyWarning';
  }
  final sleepProjectFailed = RegExp(r'^Could not sleep project: (.+)$')
      .firstMatch(source);
  if (sleepProjectFailed != null) {
    return '無法讓專案休眠：${sleepProjectFailed.group(1)}';
  }
  final diffOverview = RegExp(r'^Diff overview, (\d+) removed, (\d+) added$')
      .firstMatch(source);
  if (diffOverview != null) {
    return '差異總覽，移除 ${diffOverview.group(1)} 行，新增 ${diffOverview.group(2)} 行';
  }
  final requiredField = RegExp(r'^(.+) is required$').firstMatch(source);
  if (requiredField != null) {
    final label = AleraLocalizations._lookupTraditionalChinese(
      requiredField.group(1)!,
    );
    return '${label}為必填';
  }
  final agentGroupDescription = RegExp(
    r'^(.+) · (Waiting for input|Needs Confirmation|Blocked|Interrupted|Done \(Unread\)|Done|Status unknown)$',
  ).firstMatch(source);
  if (agentGroupDescription != null) {
    final state = AleraLocalizations._lookupTraditionalChinese(
      agentGroupDescription.group(2)!,
    );
    return '${agentGroupDescription.group(1)} · $state';
  }
  final rebaseCurrentBranchOnto = RegExp(r'^Rebase Current Branch onto (.+)$')
      .firstMatch(source);
  if (rebaseCurrentBranchOnto != null) {
    return '將目前 Branch Rebase 到 ${rebaseCurrentBranchOnto.group(1)}';
  }
  final autosavePaused = RegExp(r'^Autosave paused: (.+)$').firstMatch(source);
  if (autosavePaused != null) {
    final detail = AleraLocalizations._lookupTraditionalChinese(
      autosavePaused.group(1)!,
    );
    return '自動儲存已暫停：$detail';
  }
  final dropCommitMessage = RegExp(
    r'^Removes (.+) "(.+)" from the current branch\. This cannot be undone\.$',
  ).firstMatch(source);
  if (dropCommitMessage != null) {
    return '這會從目前分支移除 ${dropCommitMessage.group(1)}「${dropCommitMessage.group(2)}」，且無法復原。';
  }
  final mergeCommitMessage = RegExp(r'^Merge (.+) into (.+)\?$')
      .firstMatch(source);
  if (mergeCommitMessage != null) {
    return '要將 ${mergeCommitMessage.group(1)} 合併到 ${mergeCommitMessage.group(2)} 嗎？';
  }
  final rebaseCommitMessage = RegExp(
    r'^Rebase (.+) onto (.+) "(.+)"\. This rewrites the current branch history\.$',
  ).firstMatch(source);
  if (rebaseCommitMessage != null) {
    return '要將 ${rebaseCommitMessage.group(1)} Rebase 到 ${rebaseCommitMessage.group(2)}「${rebaseCommitMessage.group(3)}」。這會重寫目前分支的歷史紀錄。';
  }
  final singleDirty = RegExp(r'^(.+) has unsaved changes\.$')
      .firstMatch(source);
  if (singleDirty != null) {
    return '「${singleDirty.group(1)}」有尚未儲存的變更。';
  }
  final multipleDirty = RegExp(r'^(\d+) editor tabs have unsaved changes\.$')
      .firstMatch(source);
  if (multipleDirty != null) {
    return '有 ${multipleDirty.group(1)} 個編輯器分頁包含尚未儲存的變更。';
  }
  final activeAgent = RegExp(
    r'^An agent is actively working in "(.+)"\. Closing will terminate the session\.$',
  ).firstMatch(source);
  if (activeAgent != null) {
    return '代理程式正在「${activeAgent.group(1)}」中執行工作。關閉後將終止此工作階段。';
  }
  final runningProcess = RegExp(
    r'^The process "(.+)" is still running in "(.+)"\. Closing will terminate it\.$',
  ).firstMatch(source);
  if (runningProcess != null) {
    return '程序「${runningProcess.group(1)}」仍在「${runningProcess.group(2)}」中執行。關閉後將終止該程序。';
  }
  final runningCommand = RegExp(
    r'^A command is still running in "(.+)"\. Closing will terminate it\.$',
  ).firstMatch(source);
  if (runningCommand != null) {
    return '「${runningCommand.group(1)}」中仍有命令正在執行。關閉後將終止該命令。';
  }
  final busyTerminals = RegExp(
    r'^(\d+) terminal tabs have running processes or active agents\. Closing will terminate them\.$',
  ).firstMatch(source);
  if (busyTerminals != null) {
    return '有 ${busyTerminals.group(1)} 個終端機分頁仍有執行中程序或作用中代理程式。關閉後將終止它們。';
  }
  final preservedAttachments = RegExp(
    r'^(\d+) attached (?:item|items) will be preserved\.$',
  ).firstMatch(source);
  if (preservedAttachments != null) {
    return '將保留 ${preservedAttachments.group(1)} 個附件。';
  }

  final gitAreaChanges = RegExp(r'^(Staged|Unstaged|Untracked) changes$')
      .firstMatch(source);
  if (gitAreaChanges != null) {
    return switch (gitAreaChanges.group(1)) {
      'Staged' => '已暫存變更',
      'Unstaged' => '未暫存變更',
      _ => '未追蹤變更',
    };
  }

  final mobileGatewayRunning = RegExp(r'^Running · (.+)$').firstMatch(source);
  if (mobileGatewayRunning != null) {
    return '執行中 · ${mobileGatewayRunning.group(1)}';
  }
  final mobileGatewayConnected = RegExp(r'^Connected - (.+)$')
      .firstMatch(source);
  if (mobileGatewayConnected != null) {
    return '已連線 - ${mobileGatewayConnected.group(1)}';
  }
  final mobileGatewayInterface = RegExp(r'^Interface \((.+)\)$')
      .firstMatch(source);
  if (mobileGatewayInterface != null) {
    return '介面（${mobileGatewayInterface.group(1)}）';
  }
  final netbirdConnection = RegExp(
    r'^Devices connected to the same NetBird network can pair and connect\. DNS: (.+); interface: (.+)\.$',
  ).firstMatch(source);
  if (netbirdConnection != null) {
    return '連線到相同 NetBird 網路的裝置可以配對並連線。DNS：${netbirdConnection.group(1)}；介面：${netbirdConnection.group(2)}。';
  }

  final effortLabel = RegExp(r'^(.+) Effort$').firstMatch(source);
  if (effortLabel != null) {
    return '推理強度：${effortLabel.group(1)}';
  }
  final chunkCount = RegExp(r'^(\d+) (?:Chunk|Chunks)$').firstMatch(source);
  if (chunkCount != null) {
    return '${chunkCount.group(1)} 個區塊';
  }
  final retainedLines = RegExp(r'^Kept (\d+)/(\d+) Changed Lines$')
      .firstMatch(source);
  if (retainedLines != null) {
    return '保留 ${retainedLines.group(1)}/${retainedLines.group(2)} 行變更';
  }
  final chunkPosition = RegExp(r'^Chunk (\d+) of (\d+)$').firstMatch(source);
  if (chunkPosition != null) {
    return '區塊 ${chunkPosition.group(1)}/${chunkPosition.group(2)}';
  }
  final generatingChunk = RegExp(r'^Generating chunk (\d+) of (\d+)$')
      .firstMatch(source);
  if (generatingChunk != null) {
    return '正在產生區塊 ${generatingChunk.group(1)}/${generatingChunk.group(2)}';
  }
  final repairingChunk = RegExp(r'^Repairing chunk (\d+) of (\d+)$')
      .firstMatch(source);
  if (repairingChunk != null) {
    return '正在修復區塊 ${repairingChunk.group(1)}/${repairingChunk.group(2)}';
  }
  final combiningChunks = RegExp(r'^Combining (\d+) (?:chunk|chunks)$')
      .firstMatch(source);
  if (combiningChunks != null) {
    return '正在合併 ${combiningChunks.group(1)} 個區塊';
  }

  final shortcutConflict = RegExp(
    r'^(.+) is assigned to "(.+)"\. Reassign it to "(.+)"\?$',
  ).firstMatch(source);
  if (shortcutConflict != null) {
    final conflictLabel = AleraLocalizations._lookupTraditionalChinese(
      shortcutConflict.group(2)!,
    );
    final targetLabel = AleraLocalizations._lookupTraditionalChinese(
      shortcutConflict.group(3)!,
    );
    return '${shortcutConflict.group(1)} 已指派給「$conflictLabel」。要重新指派給「$targetLabel」嗎？';
  }
  final unsupportedKey = RegExp(r'^Unsupported key: (.+)\.$')
      .firstMatch(source);
  if (unsupportedKey != null) {
    return '不支援的按鍵：${unsupportedKey.group(1)}。';
  }

  final sortBy = RegExp(r'^Sort By (.+)$').firstMatch(source);
  if (sortBy != null) {
    final label = AleraLocalizations._lookupTraditionalChinese(
      sortBy.group(1)!,
    );
    return '依 $label 排序';
  }
  final orphanTerminals = RegExp(r'^(\d+) orphan terminal(?:s)?$')
      .firstMatch(source);
  if (orphanTerminals != null) {
    return '${orphanTerminals.group(1)} 個孤立終端機';
  }
  final forceQuitTerminal = RegExp(
    r'^Force-quits (.+)\. Anything running in that terminal is lost\.$',
  ).firstMatch(source);
  if (forceQuitTerminal != null) {
    return '將強制關閉「${forceQuitTerminal.group(1)}」。該終端機中正在執行的所有工作都會遺失。';
  }

  final usageCount = RegExp(
    r'^(\d+) (assistant responses|transcript sources|unpriced responses)$',
  ).firstMatch(source);
  if (usageCount != null) {
    final noun = switch (usageCount.group(2)) {
      'assistant responses' => '則 Assistant 回覆',
      'transcript sources' => '個逐字稿來源',
      _ => '則未計價回覆',
    };
    return '${usageCount.group(1)} $noun';
  }
  final usageInputShare = RegExp(r'^([0-9.]+%) of input$').firstMatch(source);
  if (usageInputShare != null) {
    return '占輸入 ${usageInputShare.group(1)}';
  }
  final usageScanSummary = RegExp(
    r'^Scanned (\d+) files in (\d+) ms\. Transcript content stays on this host\.$',
  ).firstMatch(source);
  if (usageScanSummary != null) {
    return '已掃描 ${usageScanSummary.group(1)} 個檔案，耗時 ${usageScanSummary.group(2)} ms。逐字稿內容會保留在此 Host。';
  }
  final usagePartial = RegExp(r'^(.+) (.+) is partial\.$').firstMatch(source);
  if (usagePartial != null) {
    return '${usagePartial.group(1)} ${usagePartial.group(2)} 的資料不完整。';
  }
  final dailyUsageSemantics = RegExp(
    r'^Daily Claude Code, Codex, and Grok Build token usage\. (.+)$',
  ).firstMatch(source);
  if (dailyUsageSemantics != null) {
    return 'Claude Code、Codex 與 Grok Build 每日 Token 用量。${dailyUsageSemantics.group(1)}';
  }

  final pullRequestCount = RegExp(r'^(Checks|Comments) \((\d+)\)$')
      .firstMatch(source);
  if (pullRequestCount != null) {
    final label = pullRequestCount.group(1) == 'Checks' ? '檢查' : '留言';
    return '$label（${pullRequestCount.group(2)}）';
  }
  final checkGroup = RegExp(r'^(\d+) (failing|in progress|successful) Checks?$')
      .firstMatch(source);
  if (checkGroup != null) {
    final state = switch (checkGroup.group(2)) {
      'failing' => '失敗',
      'in progress' => '進行中',
      _ => '成功',
    };
    return '${checkGroup.group(1)} 個$state檢查';
  }

  final reviewActionTitle = RegExp(
    r'^(Merge Using Project Settings|Create Merge Commit|Squash and Merge|Rebase and Merge|Convert To Draft|Mark Ready For Review) PR #(\d+)\?$',
  ).firstMatch(source);
  if (reviewActionTitle != null) {
    final action =
        AleraLocalizations._traditionalChinese[reviewActionTitle.group(1)!] ??
        reviewActionTitle.group(1)!;
    return '$action PR #${reviewActionTitle.group(2)}？';
  }
  final reviewStackActionTitle = RegExp(
    r'^(Merge Using Project Settings|Create Merge Commit|Squash and Merge|Rebase and Merge) Stack Through #(\d+)\?$',
  ).firstMatch(source);
  if (reviewStackActionTitle != null) {
    final action =
        AleraLocalizations._traditionalChinese[reviewStackActionTitle.group(
          1,
        )!] ??
        reviewStackActionTitle.group(1)!;
    return '$action Stack 至 #${reviewStackActionTitle.group(2)}？';
  }
  final reviewStackActionLabel = RegExp(
    r'^(Merge Using Project Settings|Create Merge Commit|Squash and Merge|Rebase and Merge) Stack$',
  ).firstMatch(source);
  if (reviewStackActionLabel != null) {
    final action =
        AleraLocalizations._traditionalChinese[reviewStackActionLabel.group(
          1,
        )!] ??
        reviewStackActionLabel.group(1)!;
    return '$action Stack';
  }
  final reviewLinkActionTitle = RegExp(
    r'^(Close|Unlink) Pull Request #(\d+)\?$',
  ).firstMatch(source);
  if (reviewLinkActionTitle != null) {
    final actionSource = '${reviewLinkActionTitle.group(1)} Pull Request';
    final action =
        AleraLocalizations._traditionalChinese[actionSource] ?? actionSource;
    return '$action #${reviewLinkActionTitle.group(2)}？';
  }
  final updatePullRequest = RegExp(
    r'^This will update the pull request on (.+)\.$',
  ).firstMatch(source);
  if (updatePullRequest != null) {
    return '這會更新 ${updatePullRequest.group(1)} 上的 Pull Request。';
  }
  final mergePullRequestStack = RegExp(
    r'^This will merge (\d+) pull (?:request|requests) atomically through #(\d+)\. Pull requests above it will remain open\.$',
  ).firstMatch(source);
  if (mergePullRequestStack != null) {
    return '這會以原子方式合併至 #${mergePullRequestStack.group(2)} 的 ${mergePullRequestStack.group(1)} 個 Pull Request；其上的 Pull Request 會維持開啟。';
  }
  final unlinkPullRequest = RegExp(
    r'^This will remove the pull request link from this workspace\. The pull request on (.+) will not be changed\.$',
  ).firstMatch(source);
  if (unlinkPullRequest != null) {
    return '這會從此工作區移除 Pull Request 連結；${unlinkPullRequest.group(1)} 上的 Pull Request 不會變更。';
  }
  final draftPullRequest = RegExp(
    r'^This will convert the pull request to draft on (.+)\.$',
  ).firstMatch(source);
  if (draftPullRequest != null) {
    return '這會將 ${draftPullRequest.group(1)} 上的 Pull Request 轉為草稿。';
  }
  final readyPullRequest = RegExp(
    r'^This will mark the pull request as ready for review on (.+)\.$',
  ).firstMatch(source);
  if (readyPullRequest != null) {
    return '這會將 ${readyPullRequest.group(1)} 上的 Pull Request 標記為可供 Review。';
  }

  final installProviderCli = RegExp(
    r'^Install `(.+)` and ensure it is on your PATH\.$',
  ).firstMatch(source);
  if (installProviderCli != null) {
    return '請安裝 `${installProviderCli.group(1)}`，並確認它位於 PATH 中。';
  }
  final runProviderAuth = RegExp(r'^Run `(.+)` to sign in, then refresh\.$')
      .firstMatch(source);
  if (runProviderAuth != null) {
    return '請執行 `${runProviderAuth.group(1)}` 登入，然後重新整理。';
  }

  final accountRuntime = RegExp(r'^Runtime (.+)$').firstMatch(source);
  if (accountRuntime != null) {
    return '執行環境 ${accountRuntime.group(1)}';
  }
  final linkIdentityProvider = RegExp(r'^Link (Google|GitHub)$')
      .firstMatch(source);
  if (linkIdentityProvider != null) {
    return '連結 ${linkIdentityProvider.group(1)}';
  }
  final activeMobileSubscriptions = RegExp(
    r'^(\d+) active mobile subscription\(s\)\.$',
  ).firstMatch(source);
  if (activeMobileSubscriptions != null) {
    return '${activeMobileSubscriptions.group(1)} 個作用中的行動裝置訂閱。';
  }
  final transferRuntimeAccount = RegExp(
    r'^Transfer this runtime and its mobile subscriptions to account (.+)\? This installation will sign out\.$',
  ).firstMatch(source);
  if (transferRuntimeAccount != null) {
    return '要將此執行環境及其行動裝置訂閱移轉到帳號 ${transferRuntimeAccount.group(1)} 嗎？此安裝將會登出。';
  }
  final signInFailure = RegExp(r'^Sign in failed: (.+)$').firstMatch(source);
  if (signInFailure != null) {
    return '登入失敗：${signInFailure.group(1)}';
  }

  final resizeMasterList = RegExp(r'^Resize (.+) List$').firstMatch(source);
  if (resizeMasterList != null) {
    final label = AleraLocalizations._lookupTraditionalChinese(
      resizeMasterList.group(1)!,
    );
    return '調整$label清單大小';
  }

  final allAutomationFilter = RegExp(r'^All (State|Project|Profile|Tag)$')
      .firstMatch(source);
  if (allAutomationFilter != null) {
    final label = AleraLocalizations._lookupTraditionalChinese(
      allAutomationFilter.group(1)!,
    );
    // An English term such as Profile needs a space after the Chinese word.
    final gap = label.startsWith(RegExp('[A-Za-z]')) ? ' ' : '';
    return '所有$gap$label';
  }

  final unknownPromptVariable = RegExp(r'^Unknown prompt variable: (.+)$')
      .firstMatch(source);
  if (unknownPromptVariable != null) {
    return '未知的提示詞變數：${unknownPromptVariable.group(1)}';
  }

  final dictationDownloadProgress = RegExp(
    r'^(\d+(?:\.\d+)? (?:KiB|MiB)) of (\d+(?:\.\d+)? (?:KiB|MiB))$',
  ).firstMatch(source);
  if (dictationDownloadProgress != null) {
    return '${dictationDownloadProgress.group(1)} / ${dictationDownloadProgress.group(2)}';
  }
  final dictationInterrupted = RegExp(
    r'^Download interrupted at (.+)\. Resume when ready\.$',
  ).firstMatch(source);
  if (dictationInterrupted != null) {
    return '下載在 ${dictationInterrupted.group(1)} 時中斷，可在準備好後繼續。';
  }
  final dictationDownloadSize = RegExp(
    r'^Download size (\d+(?:\.\d+)? (?:KiB|MiB))\.$',
  ).firstMatch(source);
  if (dictationDownloadSize != null) {
    return '下載大小 ${dictationDownloadSize.group(1)}。';
  }
  final systemRecognitionFailed = RegExp(
    r'^System speech recognition failed: (.+)$',
  ).firstMatch(source);
  if (systemRecognitionFailed != null) {
    return '系統語音辨識失敗：${systemRecognitionFailed.group(1)}';
  }
  final systemRecognitionStartFailed = RegExp(
    r'^System speech recognition could not start: (.+)$',
  ).firstMatch(source);
  if (systemRecognitionStartFailed != null) {
    return '無法啟動系統語音辨識：${systemRecognitionStartFailed.group(1)}';
  }
  final speechProcessingFallback = RegExp(
    r'^The transcript was inserted without speech processing: (.+)$',
  ).firstMatch(source);
  if (speechProcessingFallback != null) {
    return '語音處理失敗，已插入原始轉錄內容：${speechProcessingFallback.group(1)}';
  }

  final originalPath = RegExp(r'^Original \((.+)\)$').firstMatch(source);
  if (originalPath != null) {
    return '原始（${originalPath.group(1)}）';
  }

  final runtimeBusyWithSuffix = RegExp(
    r'^The runtime has (.+)\. (Force stop terminates them\.|You can quit and leave the runtime running, or force stop it\.)$',
  ).firstMatch(source);
  if (runtimeBusyWithSuffix != null) {
    final details = _translateRuntimeBusyItems(runtimeBusyWithSuffix.group(1)!);
    final suffix = runtimeBusyWithSuffix.group(2)!;
    final translatedSuffix = switch (suffix) {
      'Force stop terminates them.' => '強制停止會終止這些工作。',
      _ => '你可以結束 Alera 並讓執行環境保持運作，或強制停止它。',
    };
    return '執行環境目前有 $details。$translatedSuffix';
  }

  final runtimeBusy = RegExp(r'^The runtime has (.+)\.$').firstMatch(source);
  if (runtimeBusy != null) {
    final details = _translateRuntimeBusyItems(runtimeBusy.group(1)!);
    return '執行環境目前有 $details。';
  }

  final generatedBranchExists = RegExp(
    r'^(?:Bad state: )?The generated branch "(.+)" already exists\.$',
  ).firstMatch(source);
  if (generatedBranchExists != null) {
    return '產生的 Branch「${generatedBranchExists.group(1)}」已存在。';
  }
  final workspaceIdentityUnavailable = RegExp(
    r'^(?:Bad state: )?AI Assist could not generate an available workspace identity\.$',
  ).firstMatch(source);
  if (workspaceIdentityUnavailable != null) {
    return 'AI Assist 無法產生可用的工作區識別。';
  }
  final retryAgentRequiresUpdate = RegExp(
    r'^(?:Unsupported operation: )?Update Alera on this host before retrying agent launch safely\.$',
  ).firstMatch(source);
  if (retryAgentRequiresUpdate != null) {
    return '請先更新此 Host 上的 Alera，再安全重試啟動 Agent。';
  }
  final originalAgentLaunchUnavailable = RegExp(
    r'^(?:Bad state: )?The original agent launch identity is unavailable\.$',
  ).firstMatch(source);
  if (originalAgentLaunchUnavailable != null) {
    return '原始 Agent 啟動識別無法使用。';
  }

  final globalValue = RegExp(r'^Global \((.+)\)$').firstMatch(source);
  if (globalValue != null) {
    final value = globalValue.group(1)!;
    final translatedValue = AleraLocalizations._lookupTraditionalChinese(value);
    return '全域（$translatedValue）';
  }
  final runningTextAction = RegExp(r'^Running (.+)\.$').firstMatch(source);
  if (runningTextAction != null) {
    return '正在執行「${runningTextAction.group(1)}」。';
  }
  final textActionFailed = RegExp(r'^Text action failed: (.+)$')
      .firstMatch(source);
  if (textActionFailed != null) {
    return '文字操作失敗：${textActionFailed.group(1)}';
  }

  final editorAvailable = RegExp(
    r'^(Zed|VS Code|Visual Studio Code) is available(?:: (.+))?\.?$',
  ).firstMatch(source);
  if (editorAvailable != null) {
    final version = editorAvailable.group(2);
    return version == null
        ? '${editorAvailable.group(1)} 可使用。'
        : '${editorAvailable.group(1)} 可使用：$version';
  }
  final editorUnavailable = RegExp(
    r'^(Zed|VS Code|Visual Studio Code) is not available\.$',
  ).firstMatch(source);
  if (editorUnavailable != null) {
    return '${editorUnavailable.group(1)} 無法使用。';
  }
  final editorNotFound = RegExp(
    r'^(.+) was not found\. Check Settings > Editor\.$',
  ).firstMatch(source);
  if (editorNotFound != null) {
    return '找不到 ${editorNotFound.group(1)}。請檢查設定 > 編輯器。';
  }
  final editorVersionFailed = RegExp(
    r'^(.+) was found but its version check failed\.$',
  ).firstMatch(source);
  if (editorVersionFailed != null) {
    return '找到 ${editorVersionFailed.group(1)}，但版本檢查失敗。';
  }
  final editorNotStartable = RegExp(
    r'^(.+) could not be started\. Check Settings > Editor\.$',
  ).firstMatch(source);
  if (editorNotStartable != null) {
    return '無法啟動 ${editorNotStartable.group(1)}。請檢查設定 > 編輯器。';
  }
  final editorStartFailed = RegExp(
    r'^Could not start (.+)\. Configure the executable in Settings > Editor\.$',
  ).firstMatch(source);
  if (editorStartFailed != null) {
    return '無法啟動 ${editorStartFailed.group(1)}。請在設定 > 編輯器中設定執行檔。';
  }
  final openPathFailed = RegExp(
    r'^Could not open the requested path in (.+)\. Check Settings > Editor and try again\.$',
  ).firstMatch(source);
  if (openPathFailed != null) {
    return '無法在 ${openPathFailed.group(1)} 中開啟要求的路徑。請檢查設定 > 編輯器後再試。';
  }
  final openTargetMissing = RegExp(
    r'^The requested (.+) file target does not exist\.$',
  ).firstMatch(source);
  if (openTargetMissing != null) {
    return '要求的 ${openTargetMissing.group(1)} 檔案目標不存在。';
  }
  final openTargetOutside = RegExp(
    r'^The requested (.+) file target is outside the active Alera workspace\.$',
  ).firstMatch(source);
  if (openTargetOutside != null) {
    return '要求的 ${openTargetOutside.group(1)} 檔案目標不在使用中的 Alera 工作區內。';
  }
  final openTargetsInvalid = RegExp(
    r'^(?:The|A) requested (.+) file targets? (?:are invalid|is missing or outside the active Alera workspace)\.$',
  ).firstMatch(source);
  if (openTargetsInvalid != null) {
    return '要求的 ${openTargetsInvalid.group(1)} 檔案目標無效或不在使用中的 Alera 工作區內。';
  }
  final editorPositionInvalid = RegExp(
    r'^(.+) line and column values must be positive\.$',
  ).firstMatch(source);
  if (editorPositionInvalid != null) {
    return '${editorPositionInvalid.group(1)} 的行與欄值必須為正數。';
  }
  final openInEditor = RegExp(r'^Open in (.+)$').firstMatch(source);
  if (openInEditor != null) {
    return '在 ${openInEditor.group(1)} 中開啟';
  }
  final openChangesInEditor = RegExp(r'^Open Changes in (.+)$')
      .firstMatch(source);
  if (openChangesInEditor != null) {
    return '在 ${openChangesInEditor.group(1)} 中開啟變更';
  }
  final couldNotOpenIn = RegExp(
    r'^Could not open (file|item|changed files|workspace) in (.+)\.$',
  ).firstMatch(source);
  if (couldNotOpenIn != null) {
    final noun = switch (couldNotOpenIn.group(1)) {
      'file' => '檔案',
      'item' => '項目',
      'changed files' => '變更檔案',
      _ => '工作區',
    };
    return '無法在 ${couldNotOpenIn.group(2)} 中開啟$noun。';
  }
  final workspaceCreatedNoEditor = RegExp(
    r'^Workspace created, but (.+) could not be opened\.$',
  ).firstMatch(source);
  if (workspaceCreatedNoEditor != null) {
    return '工作區已建立，但無法開啟 ${workspaceCreatedNoEditor.group(1)}。';
  }
  final customExecutable = RegExp(r'^Custom (.+) Executable$')
      .firstMatch(source);
  if (customExecutable != null) {
    return '自訂 ${customExecutable.group(1)} 執行檔';
  }
  final customValue = RegExp(r'^Custom: (.+)$').firstMatch(source);
  if (customValue != null) {
    return '自訂：${customValue.group(1)}';
  }
  final rebaseCurrentBranch = RegExp(r'^Rebase Current Branch onto (.+)$')
      .firstMatch(source);
  if (rebaseCurrentBranch != null) {
    return '將目前 Branch Rebase 到 ${rebaseCurrentBranch.group(1)}';
  }
  final commandEnvironment = RegExp(
    r'^Off uses the (.+) command from the local command environment\.$',
  ).firstMatch(source);
  if (commandEnvironment != null) {
    return '關閉時會使用本機命令環境中的 ${commandEnvironment.group(1)} 指令。';
  }
  final executableTitle = RegExp(r'^(.+) Executable$').firstMatch(source);
  if (executableTitle != null) {
    return '${executableTitle.group(1)} 執行檔';
  }
  final executablePathDefault = RegExp(
    r'^Full path to the (.+) executable\. Default: (.+)$',
  ).firstMatch(source);
  if (executablePathDefault != null) {
    return '${executablePathDefault.group(1)} 執行檔完整路徑。預設：${executablePathDefault.group(2)}';
  }
  final executablePathDescription = RegExp(
    r'^Full path to the (.+) executable on this machine\.$',
  ).firstMatch(source);
  if (executablePathDescription != null) {
    return '此機器上 ${executablePathDescription.group(1)} 執行檔的完整路徑。';
  }
  final executablePathHint = RegExp(r'^Path to (.+) or its executable$')
      .firstMatch(source);
  if (executablePathHint != null) {
    return '${executablePathHint.group(1)} 或其執行檔的路徑';
  }
  final newWindowPerWorktree = RegExp(
    r'^Open each Alera worktree as a separate (.+) window instead of reusing the last one\.$',
  ).firstMatch(source);
  if (newWindowPerWorktree != null) {
    return '將每個 Alera worktree 開啟為獨立的 ${newWindowPerWorktree.group(1)} 視窗，而非沿用上一個視窗。';
  }
  final autoOpenInEditor = RegExp(
    r'^After Alera creates a linked workspace, open that workspace in (.+) automatically\.$',
  ).firstMatch(source);
  if (autoOpenInEditor != null) {
    return 'Alera 建立連結工作區後，自動在 ${autoOpenInEditor.group(1)} 中開啟該工作區。';
  }
  final checkEditor = RegExp(r'^Check (Zed|VS Code)$').firstMatch(source);
  if (checkEditor != null) {
    return '檢查 ${checkEditor.group(1)}';
  }

  final workspaceArchiveFailure = RegExp(
    r'^Could not (archive|restore) workspace: (.+)$',
  ).firstMatch(source);
  if (workspaceArchiveFailure != null) {
    final action = workspaceArchiveFailure.group(1) == 'archive' ? '封存' : '還原';
    return '無法$action工作區：${workspaceArchiveFailure.group(2)}';
  }
  final checkedOut = RegExp(r'^Checked out (.+)$').firstMatch(source);
  if (checkedOut != null) {
    return '已 Checkout ${checkedOut.group(1)}';
  }
  final reverted = RegExp(r'^Reverted (.+)$').firstMatch(source);
  if (reverted != null) {
    return '已 Revert ${reverted.group(1)}';
  }
  final resetTo = RegExp(r'^Reset to (.+)$').firstMatch(source);
  if (resetTo != null) {
    return '已重設至 ${resetTo.group(1)}';
  }
  final switchedTo = RegExp(r'^Switched to (.+)$').firstMatch(source);
  if (switchedTo != null) {
    return '已切換至 ${switchedTo.group(1)}';
  }
  final createdWorkspace = RegExp(r'^Created workspace (.+)$')
      .firstMatch(source);
  if (createdWorkspace != null) {
    return '已建立工作區 ${createdWorkspace.group(1)}';
  }

  final revokeNamedItem = RegExp(r'^Revoke (.+)$').firstMatch(source);
  if (revokeNamedItem != null) {
    return '撤銷「${revokeNamedItem.group(1)}」';
  }
  final deleteNamedItem = RegExp(r'^Delete (.+)$').firstMatch(source);
  if (deleteNamedItem != null) {
    return '刪除「${deleteNamedItem.group(1)}」';
  }

  final profileNoReferences = RegExp(
    r'^(.+) has no references\. Deleting it cannot be undone\.$',
  ).firstMatch(source);
  if (profileNoReferences != null) {
    return '「${profileNoReferences.group(1)}」沒有任何參照。刪除後無法復原。';
  }
  final profileBlockingReferences = RegExp(
    r'^(.+) is referenced by (.+)\. Remove its automation and tab references before deleting it\.$',
  ).firstMatch(source);
  if (profileBlockingReferences != null) {
    return '「${profileBlockingReferences.group(1)}」正被 ${_translateAgentProfileReferences(profileBlockingReferences.group(2)!)}參照。請先移除相關的自動化與分頁參照再刪除。';
  }
  final profileClearedReferences = RegExp(
    r'^(.+) is referenced by (.+)\. These references will be cleared atomically when the profile is deleted\.$',
  ).firstMatch(source);
  if (profileClearedReferences != null) {
    return '「${profileClearedReferences.group(1)}」正被 ${_translateAgentProfileReferences(profileClearedReferences.group(2)!)}參照。刪除 Profile 時會以原子方式一併清除這些參照。';
  }

  final moveEarlier = RegExp(r'^Move (.+) Earlier$').firstMatch(source);
  if (moveEarlier != null) {
    return '將 ${moveEarlier.group(1)} 往前移';
  }
  final moveLater = RegExp(r'^Move (.+) Later$').firstMatch(source);
  if (moveLater != null) {
    return '將 ${moveLater.group(1)} 往後移';
  }
  final usageLabel = RegExp(r'^Usage: (.+)$').firstMatch(source);
  if (usageLabel != null) {
    return '用量：${usageLabel.group(1)}';
  }
  final quotaLabel = RegExp(r'^(.+) Quotas$').firstMatch(source);
  if (quotaLabel != null) {
    return '${quotaLabel.group(1)} 配額';
  }
  final registrationCheckFailed = RegExp(r'^Registration check failed: (.+)$')
      .firstMatch(source);
  if (registrationCheckFailed != null) {
    return '註冊狀態檢查失敗：${registrationCheckFailed.group(1)}';
  }
  final installFailed = RegExp(r'^Install failed: (.+)$').firstMatch(source);
  if (installFailed != null) {
    return '安裝失敗：${installFailed.group(1)}';
  }
  final registeredNeedsPath = RegExp(
    r'^Registered at (.+?)\. Add (.+) to PATH\.$',
  ).firstMatch(source);
  if (registeredNeedsPath != null) {
    return '已註冊於 ${registeredNeedsPath.group(1)}。請將 ${registeredNeedsPath.group(2)} 加入 PATH。';
  }
  final registeredAt = RegExp(r'^Registered at (.+)\.$').firstMatch(source);
  if (registeredAt != null) {
    return '已註冊於 ${registeredAt.group(1)}。';
  }
  final registeredNotExecutable = RegExp(
    r'^(.+) is registered but is not executable\. Update registration to repair permissions\.$',
  ).firstMatch(source);
  if (registeredNotExecutable != null) {
    return '${registeredNotExecutable.group(1)} 已註冊但無法執行。請更新註冊以修復權限。';
  }
  final earlierOnPath = RegExp(r'^(.+) is earlier on PATH than (.+)\.$')
      .firstMatch(source);
  if (earlierOnPath != null) {
    return '${earlierOnPath.group(1)} 在 PATH 中的順序早於 ${earlierOnPath.group(2)}。';
  }
  final olderLauncher = RegExp(r'^(.+) points to an older Alera launcher\.$')
      .firstMatch(source);
  if (olderLauncher != null) {
    return '${olderLauncher.group(1)} 指向舊版 Alera 啟動程式。';
  }
  final notManaged = RegExp(r'^(.+) exists but is not managed by Alera\.$')
      .firstMatch(source);
  if (notManaged != null) {
    return '${notManaged.group(1)} 已存在，但不是由 Alera 管理。';
  }
  final notText = RegExp(r'^(.+) exists but is not readable as text\.$')
      .firstMatch(source);
  if (notText != null) {
    return '${notText.group(1)} 已存在，但無法以文字讀取。';
  }
  final permissionsFailed = RegExp(
    r'^Registered file was written, but permissions update failed: (.+)$',
  ).firstMatch(source);
  if (permissionsFailed != null) {
    return '已寫入註冊檔案，但更新權限失敗：${permissionsFailed.group(1)}';
  }
  final registrationFailed = RegExp(r'^Registration failed: (.+)$')
      .firstMatch(source);
  if (registrationFailed != null) {
    return '註冊失敗：${registrationFailed.group(1)}';
  }
  final modelPassedTo = RegExp(r'^Model passed to (.+)\.$').firstMatch(source);
  if (modelPassedTo != null) {
    return '傳給 ${modelPassedTo.group(1)} 的模型。';
  }
  final revokedAt = RegExp(r'^Revoked (.+)$').firstMatch(source);
  if (revokedAt != null) {
    return '已撤銷：${revokedAt.group(1)}';
  }
  final pairedAt = RegExp(r'^Paired (.+)$').firstMatch(source);
  if (pairedAt != null) {
    return '已配對：${pairedAt.group(1)}';
  }
  final lastSeenAt = RegExp(r'^Last seen (.+)$').firstMatch(source);
  if (lastSeenAt != null) {
    return '最後出現：${lastSeenAt.group(1)}';
  }
  final expiresMinutesSeconds = RegExp(r'^Expires in (\d+)m (\d+)s$')
      .firstMatch(source);
  if (expiresMinutesSeconds != null) {
    return '${expiresMinutesSeconds.group(1)} 分 ${expiresMinutesSeconds.group(2)} 秒後到期';
  }
  final expiresMinutes = RegExp(r'^Expires in (\d+)m$').firstMatch(source);
  if (expiresMinutes != null) {
    return '${expiresMinutes.group(1)} 分鐘後到期';
  }
  final expiresSeconds = RegExp(r'^Expires in (\d+)s$').firstMatch(source);
  if (expiresSeconds != null) {
    return '${expiresSeconds.group(1)} 秒後到期';
  }

  final mobileDriver = RegExp(r'^(.+) is driving this terminal$')
      .firstMatch(source);
  if (mobileDriver != null) {
    return '${mobileDriver.group(1)!} 正在操作此終端機';
  }

  final selectedValue = RegExp(r'^Selected: (.+)$').firstMatch(source);
  if (selectedValue != null) {
    return '已選取：${selectedValue.group(1)}';
  }
  final showingCount = RegExp(r'^Showing (\d+) of (\d+)$').firstMatch(source);
  if (showingCount != null) {
    return '顯示 ${showingCount.group(1)} / ${showingCount.group(2)}';
  }

  final interfaceLabel = RegExp(r'^Interface \((.+)\)$').firstMatch(source);
  if (interfaceLabel != null) {
    return '網路介面（${interfaceLabel.group(1)}）';
  }
  final mobileTimestamp = RegExp(r'^(Revoked|Paired|Last seen) (.+)$')
      .firstMatch(source);
  if (mobileTimestamp != null) {
    final label = switch (mobileTimestamp.group(1)) {
      'Revoked' => '已撤銷',
      'Paired' => '已配對',
      _ => '最後上線',
    };
    return '$label ${mobileTimestamp.group(2)}';
  }
  if (source == 'Connected through relay') {
    return '透過 Relay 連線';
  }
  final versionLabel = RegExp(
    r'^(Current version|Update version) (.+?)(?: \(build (.+)\))?$',
  ).firstMatch(source);
  if (versionLabel != null) {
    final prefix = versionLabel.group(1) == 'Current version' ? '目前版本' : '更新版本';
    final build = versionLabel.group(3);
    return build == null
        ? '$prefix ${versionLabel.group(2)}'
        : '$prefix ${versionLabel.group(2)}（Build $build）';
  }
  final globalSettingValue = RegExp(r'^Global \((.+)\)$').firstMatch(source);
  if (globalSettingValue != null) {
    return '全域（${globalSettingValue.group(1)}）';
  }
  final downloadingUpdate = RegExp(r'^Downloading update (.+)\.$')
      .firstMatch(source);
  if (downloadingUpdate != null) {
    return '正在下載更新 ${downloadingUpdate.group(1)}。';
  }
  final installingUpdate = RegExp(
    r'^Installing update (.+)\. Alera will restart\.$',
  ).firstMatch(source);
  if (installingUpdate != null) {
    return '正在安裝更新 ${installingUpdate.group(1)}。Alera 將重新啟動。';
  }
  final updateReady = RegExp(r'^Update (.+) is ready to install\.$')
      .firstMatch(source);
  if (updateReady != null) {
    return '更新 ${updateReady.group(1)} 已可安裝。';
  }
  final upgradingThrough = RegExp(
    r'^Upgrading through (.+)\. Alera will close and reopen\.$',
  ).firstMatch(source);
  if (upgradingThrough != null) {
    return '正在透過 ${upgradingThrough.group(1)} 更新。Alera 將關閉後重新開啟。';
  }
  final packageManagerClose = RegExp(
    r'^Alera will close, let (.+) install the update, and open again\.$',
  ).firstMatch(source);
  if (packageManagerClose != null) {
    return 'Alera 將關閉，交由 ${packageManagerClose.group(1)} 安裝更新後再重新開啟。';
  }
  final updateNotInstalled = RegExp(r'^Update (.+) was not installed\.$')
      .firstMatch(source);
  if (updateNotInstalled != null) {
    return '更新 ${updateNotInstalled.group(1)} 沒有安裝成功。';
  }
  // The reason comes from the system and may span lines.
  final updateInstallFailed = RegExp(
    r'^Update installation failed: (.+?)( Alera is still running\. Try again\.)?$',
    dotAll: true,
  ).firstMatch(source);
  if (updateInstallFailed != null) {
    final again = updateInstallFailed.group(2) == null
        ? ''
        : '\nAlera 仍在執行，請再試一次。';
    return '更新安裝失敗：${updateInstallFailed.group(1)}$again';
  }
  final updateCheckFailed = RegExp(
    r'^Update check failed: (.+)$',
    dotAll: true,
  ).firstMatch(source);
  if (updateCheckFailed != null) {
    return '檢查更新失敗：${updateCheckFailed.group(1)}';
  }
  final packageUpgradeFailed = RegExp(
    r'^The (.+) upgrade could not be started: (.+)$',
  ).firstMatch(source);
  if (packageUpgradeFailed != null) {
    return '無法啟動 ${packageUpgradeFailed.group(1)} 更新：${packageUpgradeFailed.group(2)}';
  }
  final restartFailed = RegExp(r'^Alera could not restart: (.+)$')
      .firstMatch(source);
  if (restartFailed != null) {
    return 'Alera 無法重新啟動：${restartFailed.group(1)}';
  }
  final workspaceBranch = RegExp(
    r'^Branch "(.+)" (does not exist|already exists)$',
  ).firstMatch(source);
  if (workspaceBranch != null) {
    final state = workspaceBranch.group(2) == 'does not exist'
        ? '」不存在'
        : '」已經存在';
    return '分支「${workspaceBranch.group(1)}$state';
  }
  final desktopUpdateUnavailable = RegExp(
    r'^Desktop updates are not available on (.+)\.$',
  ).firstMatch(source);
  if (desktopUpdateUnavailable != null) {
    return '${desktopUpdateUnavailable.group(1)} 目前不支援桌面版自動更新。';
  }

  return null;
}

String _translateAgentProfileReferences(String source) {
  return source
      .split(', ')
      .map((part) {
        final automations = RegExp(r'^(\d+) automations?$').firstMatch(part);
        if (automations != null) {
          return '${automations.group(1)} 個自動化';
        }
        final tabs = RegExp(r'^(\d+) tabs?$').firstMatch(part);
        if (tabs != null) {
          return '${tabs.group(1)} 個分頁';
        }
        final policies = RegExp(r'^(\d+) active execution (?:policy|policies)$')
            .firstMatch(part);
        if (policies != null) {
          return '${policies.group(1)} 個作用中的執行政策';
        }
        if (part == 'the default profile setting') {
          return '預設 Profile 設定';
        }
        if (part == 'an automation policy') {
          return '自動化政策';
        }
        return part;
      })
      .join('、');
}

String _translateRuntimeBusyItems(String source) {
  return source
      .replaceAllMapped(
        RegExp(r'(\d+) open agent\(s\)'),
        (match) => '${match.group(1)} 個開啟中的代理程式',
      )
      .replaceAllMapped(
        RegExp(r'(\d+) active terminal session\(s\)'),
        (match) => '${match.group(1)} 個作用中的終端機工作階段',
      )
      .replaceAllMapped(
        RegExp(r'(\d+) active background job\(s\)'),
        (match) => '${match.group(1)} 個作用中的背景工作',
      )
      .replaceAllMapped(
        RegExp(r'(\d+) active push subscription\(s\)'),
        (match) => '${match.group(1)} 個作用中的推播訂閱',
      )
      .replaceAll(', and ', '、')
      .replaceAll(' and ', '、')
      .replaceAll(', ', '、');
}
