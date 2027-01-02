part of 'alera_shell_page.dart';

/// UI operations from the Alera MCP Host. Only the registered primary Shell
/// consumes its window-specific events, and the Host sees `applied` only after
/// the Workbench has actually selected the target Tab/Explorer row.
extension _AleraShellMcpUi on _AleraShellPageBodyState {
  void _startMcpUiBridge() {
    if (_mcpUiSubscription != null) return;
    final host = ref.read(runtimeHostClientProvider);
    _mcpUiSubscription = host.runtimeEvents.listen((event) {
      if (!mounted) return;
      if (event.name == aleraRuntimeHostConnectedEvent) {
        _registerMcpUiWindow();
        return;
      }
      if (event.name == aleraRuntimeHostDisconnectedEvent) {
        _mcpUiConnectionGeneration++;
        _scheduleMcpUiRegistrationRetry();
        return;
      }
      if (event.name != 'mcpUiCommand' ||
          event.payload['windowId'] != _mcpWindowId) {
        return;
      }
      // Only one command per window at a time. The Host imposes an independent
      // deadline, so a queued command cannot imply successful visual control.
      _mcpUiQueue = _mcpUiQueue
          .catchError((Object _, StackTrace _) {})
          .then((_) => _handleMcpUiCommand(event.payload));
    });
    // The Host opens what an Agent shows in the window used last.
    _mcpUiFront = AppLifecycleListener(onResume: _registerMcpUiWindow);
    _registerMcpUiWindow();
  }

  void _registerMcpUiWindow() {
    if (!mounted ||
        _mcpUiSubscription == null ||
        _mcpUiRegistrationInFlight != null) {
      return;
    }
    _mcpUiRegistrationRetry?.cancel();
    _mcpUiRegistrationRetry = null;
    final generation = _mcpUiConnectionGeneration;
    // The initial request can itself emit runtimeHostConnected. Publish the
    // single-flight guard before starting it, so that event cannot register
    // the same window twice.
    _mcpUiRegistrationInFlight = Future<void>.microtask(() async {
      var retry = false;
      try {
        if (!mounted || _mcpUiSubscription == null) return;
        await _mcpRuntimeHostClient.runtimeRequest(
          'uiControl.register',
          <String, Object?>{
            'windowId': _mcpWindowId,
            'focused':
                WidgetsBinding.instance.lifecycleState ==
                AppLifecycleState.resumed,
          },
        );
        if (_mcpUiRegistrationFailures > 0) {
          Logger('AleraMcpUi').info('MCP UI registration recovered.');
        }
        _mcpUiRegistrationFailures = 0;
      } catch (error) {
        // Transport failures are recoverable; a semantic refusal (including
        // an older Host without this command) must not cause a retry loop.
        retry =
            error is TerminalHostConnectionClosedException ||
            error is TerminalHostStartupException ||
            error is TerminalHostRequestTimeoutException ||
            error is ProcessException ||
            error is SocketException ||
            error is TimeoutException;
        final logger = Logger('AleraMcpUi');
        if (retry && _mcpUiRegistrationFailures == 0) {
          logger.warning('MCP UI registration deferred: ${error.runtimeType}');
        } else {
          logger.fine('MCP UI registration unavailable: ${error.runtimeType}');
        }
      } finally {
        _mcpUiRegistrationInFlight = null;
        if (retry || generation != _mcpUiConnectionGeneration) {
          _scheduleMcpUiRegistrationRetry();
        }
      }
    });
  }

  void _scheduleMcpUiRegistrationRetry() {
    if (!mounted ||
        _mcpUiSubscription == null ||
        _mcpUiRegistrationRetry != null ||
        _mcpUiRegistrationInFlight != null) {
      return;
    }
    final seconds = (2 << _mcpUiRegistrationFailures.clamp(0, 4).toInt())
        .clamp(2, 30)
        .toInt();
    _mcpUiRegistrationFailures = (_mcpUiRegistrationFailures + 1)
        .clamp(0, 5)
        .toInt();
    _mcpUiRegistrationRetry = Timer(Duration(seconds: seconds), () {
      _mcpUiRegistrationRetry = null;
      _registerMcpUiWindow();
    });
  }

  void _stopMcpUiBridge() {
    _mcpUiRegistrationRetry?.cancel();
    _mcpUiRegistrationRetry = null;
    _mcpUiFront?.dispose();
    _mcpUiFront = null;
    final subscription = _mcpUiSubscription;
    _mcpUiSubscription = null;
    if (subscription == null) return;
    unawaited(subscription.cancel());
    // The Host may outlive the window. Wait for any pending registration
    // before unregistering, otherwise a late register can resurrect a
    // disposed window.
    unawaited(
      (_mcpUiRegistrationInFlight ?? Future<void>.value()).then((_) async {
        try {
          await _mcpRuntimeHostClient.runtimeRequest(
            'uiControl.unregister',
            <String, Object?>{'windowId': _mcpWindowId},
          );
        } catch (_) {
          // A disconnected or unsupported Host has no live window to remove.
        }
      }),
    );
  }

  Future<void> _handleMcpUiCommand(Map<String, Object?> command) async {
    final id = command['requestId'];
    if (id is! String || id.isEmpty || !mounted) return;
    String? tabId;
    String? createdWorkspaceId;
    String? errorCode;
    Object? settingValue;
    Map<String, Object?>? editorResult;
    try {
      if (command['action'] == 'read_editor_tab' ||
          command['action'] == 'search_editor_tab') {
        editorResult = await _mcpInspectEditorTab(command);
        tabId = (command['arguments'] as Map)['tabId'] as String;
      } else if (command['action'] == 'get_setting' ||
          command['action'] == 'update_setting') {
        settingValue = await _applyMcpSettingCommand(command);
      } else if (command['action'] == 'open_settings') {
        await _mcpOpenSettingsDialog(command);
      } else if (command['action'] == 'create_workspace') {
        createdWorkspaceId = await _mcpCreateWorkspace(command);
      } else {
        tabId = await _applyMcpUiCommand(command);
      }
    } on _McpUiFailure catch (error) {
      errorCode = error.code;
    } catch (_) {
      errorCode = 'ui_operation_failed';
    }
    if (!mounted) return;
    try {
      await ref.read(runtimeHostClientProvider).runtimeRequest(
        'uiControl.complete',
        <String, Object?>{
          'requestId': id,
          'applied': errorCode == null,
          if (tabId != null && errorCode == null) 'tabId': tabId,
          if (createdWorkspaceId != null && errorCode == null)
            'createdWorkspaceId': createdWorkspaceId,
          if (settingValue != null && errorCode == null)
            'settingValue': settingValue,
          if (editorResult != null && errorCode == null)
            'editorResult': editorResult,
          'errorCode': ?errorCode,
        },
      );
    } catch (_) {
      // A disconnected Host or expired request must not be reported as
      // complete by the UI. The MCP caller will receive its Host-side error.
      Logger('AleraMcpUi').fine('MCP UI command receipt could not be sent.');
    }
  }

  Future<Map<String, Object?>> _mcpInspectEditorTab(
    Map<String, Object?> command,
  ) async {
    final args = command['arguments'];
    final workspaceId = command['workspaceId'];
    final action = command['action'];
    if (!mounted ||
        command['windowId'] != _mcpWindowId ||
        args is! Map ||
        workspaceId is! String ||
        action is! String ||
        args['tabId'] is! String ||
        args['workspaceId'] != workspaceId ||
        args['projectId'] is! String) {
      throw const _McpUiFailure('ui_not_ready');
    }
    final tabId = args['tabId'] as String;
    final state = ref.read(workbenchControllerProvider);
    final workspaces =
        state.workspacesByProject[args['projectId']] ?? const <Workspace>[];
    final owners = workspaces.where(
      (workspace) =>
          workspace.id == workspaceId &&
          workspace.isActive &&
          !workspace.isArchived,
    );
    if (owners.length != 1) {
      throw const _McpUiFailure('workspace_missing');
    }
    final tabs =
        state.tabsByWorkspace[workspaceId] ?? const <WorkspaceTabRecord>[];
    final candidates = tabs.where((tab) => tab.id == tabId);
    if (candidates.length != 1) throw const _McpUiFailure('tab_missing');
    final tab = candidates.single;
    if (tab.kind == WorkspaceTabKind.editor) {
      final source = mcpEditorSource(owners.single, tab);
      if (source == null) throw const _McpUiFailure('ui_not_ready');
      final editors = ref.read(editorSessionRegistryProvider);
      final probe = editors.probeMcpEditorTab(
        tabId: tabId,
        workspacePath: source.workspacePath,
        relativePath: source.relativePath,
      );
      if (args['previewFallback'] == true) {
        if (!probe.mayReadSource) throw const _McpUiFailure('ui_not_ready');
        final tabSize = ref.read(settingsControllerProvider).editor.tabSize;
        bool live() {
          if (!mounted ||
              command['windowId'] != _mcpWindowId ||
              ref.read(settingsControllerProvider).editor.tabSize != tabSize)
            return false;
          final fresh = ref.read(workbenchControllerProvider);
          final liveOwners =
              (fresh.workspacesByProject[args['projectId']] ??
                      const <Workspace>[])
                  .where(
                    (workspace) =>
                        workspace.id == workspaceId &&
                        workspace.isActive &&
                        !workspace.isArchived &&
                        workspace.path == owners.single.path,
                  );
          final liveTabs =
              (fresh.tabsByWorkspace[workspaceId] ??
                      const <WorkspaceTabRecord>[])
                  .where(
                    (item) =>
                        item.id == tabId &&
                        item.kind == tab.kind &&
                        item.workspaceId == workspaceId &&
                        item.createdAt == tab.createdAt &&
                        item.filePath == tab.filePath &&
                        item.externalFilePath == tab.externalFilePath &&
                        item.isUntitled == tab.isUntitled &&
                        item.isMermanPreview == tab.isMermanPreview,
                  );
          return liveOwners.length == 1 && liveTabs.length == 1;
        }

        final snapshot = await readUnmountedEditorSnapshot(
          workspace: owners.single,
          tab: tab,
          files: ref.read(workspaceFileServiceProvider),
          editors: editors,
          drafts: UntitledDraftStore.shared,
          tabSize: tabSize,
          isCurrent: live,
        );
        if (snapshot == null || !live())
          throw const _McpUiFailure('ui_not_ready');
        final result = inspectMcpEditorText(
          text: snapshot.text,
          dirty: snapshot.dirty,
          action: action,
          arguments: args,
        );
        if (result == null) throw const _McpUiFailure('ui_not_ready');
        return result;
      }
      if (probe.mayReadSource) throw const _McpUiFailure('preview_unmounted');
      final text = probe.text;
      if (text == null) throw const _McpUiFailure('ui_not_ready');
      final result = inspectMcpEditorText(
        text: text,
        dirty: probe.dirty,
        action: action,
        arguments: args,
      );
      if (result == null) throw const _McpUiFailure('ui_not_ready');
      return result;
    } else if (tab.kind == WorkspaceTabKind.gitHistory ||
        tab.kind == WorkspaceTabKind.gitDiff) {
      final previews = ref.read(mcpPreviewRegistryProvider);
      final diffs = ref.read(mcpGitDiffRegistryProvider);
      bool hasOwner() => tab.kind == WorkspaceTabKind.gitDiff
          ? diffs.hasRegistration(workspaceId, tabId)
          : previews.hasRegistration(owners.single, tab);
      if (args['previewFallback'] == true) {
        final identity = mcpGitTabIdentity(tab);
        bool live() {
          if (!mounted || command['windowId'] != _mcpWindowId || hasOwner())
            return false;
          final fresh = ref.read(workbenchControllerProvider);
          final liveOwners =
              (fresh.workspacesByProject[args['projectId']] ??
                      const <Workspace>[])
                  .where(
                    (workspace) =>
                        workspace.id == workspaceId &&
                        workspace.isActive &&
                        !workspace.isArchived &&
                        workspace.path == owners.single.path,
                  );
          final liveTabs =
              (fresh.tabsByWorkspace[workspaceId] ??
                      const <WorkspaceTabRecord>[])
                  .where((item) => mcpGitTabIdentity(item) == identity);
          return liveOwners.length == 1 &&
              liveTabs.length == 1 &&
              fresh.viewPrefs == state.viewPrefs;
        }

        if (args.containsKey('gitDiffCursor')) {
          if (tab.kind != WorkspaceTabKind.gitDiff ||
              action != 'search_editor_tab' ||
              args['gitDiffCursor'] is! String ||
              args['query'] is! String) {
            throw const _McpUiFailure('ui_not_ready');
          }
          final result = await searchUnmountedGitDiffBatch(
            workspace: owners.single,
            tab: tab,
            backend: ref.read(gitBackendProvider),
            prefs: state.viewPrefs,
            isCurrent: live,
            windowId: _mcpWindowId,
            query: args['query'] as String,
            cursor: args['gitDiffCursor'] as String,
          );
          if (result == null || !live())
            throw const _McpUiFailure('ui_not_ready');
          return result;
        }
        if (args.containsKey('gitCursor')) {
          if (tab.kind != WorkspaceTabKind.gitHistory ||
              action != 'search_editor_tab' ||
              args['gitCursor'] is! String ||
              args['query'] is! String) {
            throw const _McpUiFailure('ui_not_ready');
          }
          final result = await searchUnmountedGitHistoryBatch(
            workspace: owners.single,
            tab: tab,
            backend: ref.read(gitBackendProvider),
            prefs: state.viewPrefs,
            isCurrent: live,
            windowId: _mcpWindowId,
            query: args['query'] as String,
            cursor: args['gitCursor'] as String,
          );
          if (result == null || !live())
            throw const _McpUiFailure('ui_not_ready');
          return result;
        }
        final text = await readUnmountedGitSnapshot(
          workspace: owners.single,
          tab: tab,
          backend: ref.read(gitBackendProvider),
          prefs: state.viewPrefs,
          isCurrent: live,
        );
        if (text == null || !live()) throw const _McpUiFailure('ui_not_ready');
        final result = inspectMcpEditorText(
          text: text,
          dirty: false,
          action: action,
          arguments: args,
        );
        if (result == null) throw const _McpUiFailure('ui_not_ready');
        return result;
      }
      if (!hasOwner()) throw const _McpUiFailure('preview_unmounted');
      if (args.containsKey('gitCursor') || args.containsKey('gitDiffCursor'))
        throw const _McpUiFailure('ui_not_ready');
    } else if (tab.kind == WorkspaceTabKind.markdownViewer ||
        tab.kind == WorkspaceTabKind.pdf) {
      final registry = ref.read(mcpPreviewRegistryProvider);
      if (args['previewFallback'] == true) {
        bool live() {
          if (!mounted || command['windowId'] != _mcpWindowId) return false;
          final fresh = ref.read(workbenchControllerProvider);
          final liveOwners =
              (fresh.workspacesByProject[args['projectId']] ??
                      const <Workspace>[])
                  .where(
                    (workspace) =>
                        workspace.id == workspaceId &&
                        workspace.isActive &&
                        !workspace.isArchived &&
                        workspace.path == owners.single.path,
                  );
          final liveTabs =
              (fresh.tabsByWorkspace[workspaceId] ??
                      const <WorkspaceTabRecord>[])
                  .where(
                    (item) =>
                        item.id == tab.id &&
                        item.kind == tab.kind &&
                        item.workspaceId == workspaceId &&
                        item.filePath == tab.filePath &&
                        item.createdAt == tab.createdAt,
                  );
          return liveOwners.length == 1 &&
              liveTabs.length == 1 &&
              !registry.hasRegistration(liveOwners.single, liveTabs.single);
        }

        if (tab.kind == WorkspaceTabKind.pdf) {
          final result = await inspectUnmountedPdf(
            workspace: owners.single,
            tab: tab,
            files: ref.read(workspaceFileServiceProvider),
            windowId: _mcpWindowId,
            action: action,
            arguments: args,
            isCurrent: live,
          );
          if (result == null || !live())
            throw const _McpUiFailure('ui_not_ready');
          return result;
        }
        final snapshot = await readUnmountedMarkdownSnapshot(
          workspace: owners.single,
          tab: tab,
          files: ref.read(workspaceFileServiceProvider),
          editors: ref.read(editorSessionRegistryProvider),
          isCurrent: live,
        );
        if (snapshot == null || !live())
          throw const _McpUiFailure('ui_not_ready');
        final result = inspectMcpEditorText(
          text: snapshot.text,
          dirty: snapshot.dirty,
          action: action,
          arguments: args,
        );
        if (result == null) throw const _McpUiFailure('ui_not_ready');
        return result;
      }
      if (!registry.hasRegistration(owners.single, tab)) {
        throw const _McpUiFailure('preview_unmounted');
      }
    } else if (args.containsKey('previewFallback')) {
      throw const _McpUiFailure('ui_not_ready');
    }
    if (args.containsKey('pdfCursor')) {
      if (tab.kind != WorkspaceTabKind.pdf || action != 'search_editor_tab') {
        throw const _McpUiFailure('ui_not_ready');
      }
      final inspection = await ref
          .read(mcpPreviewRegistryProvider)
          .searchPdf(owners.single, tab, args);
      if (!mounted ||
          inspection == null ||
          command['windowId'] != _mcpWindowId ||
          !inspection.isCurrent()) {
        throw const _McpUiFailure('ui_not_ready');
      }
      final fresh = ref.read(workbenchControllerProvider);
      final liveOwners =
          (fresh.workspacesByProject[args['projectId']] ?? const <Workspace>[])
              .where(
                (workspace) =>
                    workspace.id == workspaceId &&
                    workspace.isActive &&
                    !workspace.isArchived &&
                    workspace.path == owners.single.path,
              );
      final liveTabs =
          (fresh.tabsByWorkspace[workspaceId] ?? const <WorkspaceTabRecord>[])
              .where(
                (item) =>
                    item.id == tab.id &&
                    item.kind == tab.kind &&
                    item.workspaceId == workspaceId &&
                    item.filePath == tab.filePath,
              );
      if (liveOwners.length != 1 ||
          liveTabs.length != 1 ||
          !inspection.isCurrent()) {
        throw const _McpUiFailure('ui_not_ready');
      }
      return inspection.result;
    }
    final snapshot = switch (tab.kind) {
      WorkspaceTabKind.editor =>
        ref.read(editorSessionRegistryProvider).snapshotForMcp(tabId),
      WorkspaceTabKind.gitDiff =>
        ref.read(mcpGitDiffRegistryProvider).snapshot(workspaceId, tabId),
      WorkspaceTabKind.markdownViewer || WorkspaceTabKind.gitHistory =>
        ref.read(mcpPreviewRegistryProvider).snapshot(owners.single, tab),
      WorkspaceTabKind.pdf =>
        await ref
            .read(mcpPreviewRegistryProvider)
            .snapshotAsync(owners.single, tab),
      _ => null,
    };
    if (!mounted || snapshot == null || command['windowId'] != _mcpWindowId) {
      throw const _McpUiFailure('ui_not_ready');
    }
    if (tab.kind == WorkspaceTabKind.pdf) {
      // A native extraction can yield while the workspace or Tab closes.
      final fresh = ref.read(workbenchControllerProvider);
      final liveOwners =
          (fresh.workspacesByProject[args['projectId']] ?? const <Workspace>[])
              .where(
                (workspace) =>
                    workspace.id == workspaceId &&
                    workspace.isActive &&
                    !workspace.isArchived &&
                    workspace.path == owners.single.path,
              );
      final liveTabs =
          (fresh.tabsByWorkspace[workspaceId] ?? const <WorkspaceTabRecord>[])
              .where(
                (item) =>
                    item.id == tab.id &&
                    item.kind == tab.kind &&
                    item.workspaceId == workspaceId &&
                    item.filePath == tab.filePath,
              );
      if (liveOwners.length != 1 ||
          liveTabs.length != 1 ||
          ref
                  .read(mcpPreviewRegistryProvider)
                  .snapshot(liveOwners.single, liveTabs.single) !=
              snapshot) {
        throw const _McpUiFailure('ui_not_ready');
      }
    }
    final result = inspectMcpEditorText(
      text: snapshot.text,
      dirty: snapshot.dirty,
      action: action,
      arguments: args,
    );
    if (result == null) throw const _McpUiFailure('ui_not_ready');
    return result;
  }

  Future<String> _mcpCreateWorkspace(Map<String, Object?> command) async {
    if (!mounted || command['windowId'] != _mcpWindowId) {
      throw const _McpUiFailure('ui_not_ready');
    }
    final args = command['arguments'];
    if (args is! Map ||
        args['projectId'] is! String ||
        args['sourceBranch'] is! String ||
        args['newBranchName'] is! String) {
      throw const _McpUiFailure('workspace_create_failed');
    }
    final projectId = args['projectId'] as String;
    final source = args['sourceBranch'] as String;
    final branch = args['newBranchName'] as String;
    if (source.isEmpty || branch.isEmpty) {
      throw const _McpUiFailure('workspace_create_failed');
    }
    try {
      final controller = ref.read(workbenchControllerProvider.notifier);
      final before = ref.read(workbenchControllerProvider);
      final callerId = command['workspaceId'];
      final showCreated =
          callerId is String && before.activeWorkspaceId == callerId;
      var projects = before.projects;
      if (!projects.any((project) => project.id == projectId)) {
        // The authorized Project may not have reached this window's watcher.
        await controller.refreshProjectCatalog();
        if (!mounted) throw const _McpUiFailure('ui_not_ready');
        projects = ref.read(workbenchControllerProvider).projects;
      }
      final matching = projects.where((project) => project.id == projectId);
      if (matching.length != 1) {
        throw const _McpUiFailure('workspace_missing');
      }
      // Existing Workbench workflow owns Git worktree creation, the catalog,
      // initial tabs and deferred setup. Do not recreate it in the MCP bridge.
      var selectionRequested = false;
      final result = await controller.createWorkspace(
        project: matching.single,
        sourceBranch: source,
        newBranchName: branch,
        reuseExistingBranch: args['reuseExistingBranch'] == true,
        name: args['name'] as String?,
        parentWorkspaceId: args['parentWorkspaceId'] as String?,
        shouldSelect: () {
          selectionRequested =
              showCreated &&
              mounted &&
              ref.read(workbenchControllerProvider).activeWorkspaceId ==
                  callerId;
          return selectionRequested;
        },
      );
      if (!mounted) throw const _McpUiFailure('ui_not_ready');
      final current = ref.read(workbenchControllerProvider);
      if (result.workspace.projectId != projectId ||
          (selectionRequested &&
              current.activeWorkspaceId != result.workspace.id) ||
          !result.workspace.isActive ||
          result.workspace.isArchived ||
          !(current.workspacesByProject[projectId] ?? const <Workspace>[]).any(
            (workspace) => workspace.id == result.workspace.id,
          )) {
        throw const _McpUiFailure('ui_not_ready');
      }
      return result.workspace.id;
    } on _McpUiFailure {
      rethrow;
    } catch (_) {
      throw const _McpUiFailure('workspace_create_failed');
    }
  }

  Future<Object> _applyMcpSettingCommand(Map<String, Object?> command) async {
    if (!mounted || command['windowId'] != _mcpWindowId) {
      throw const _McpUiFailure('ui_not_ready');
    }
    final args = command['arguments'];
    if (args is! Map || args['path'] is! String) {
      throw const _McpUiFailure('setting_invalid');
    }
    final path = args['path'] as String;
    final controller = ref.read(settingsControllerProvider.notifier);
    try {
      if (command['action'] == 'get_setting') {
        // The MCP caller needs the committed Host value, not this window's
        // potentially stale in-memory snapshot from an async event watcher.
        return await controller.readMcpSettingFresh(path);
      }
      if (!args.containsKey('expectedValue') || !args.containsKey('value')) {
        throw const _McpUiFailure('setting_invalid');
      }
      final actual = await controller.updateMcpSetting(
        path: path,
        expectedValue: args['expectedValue'],
        value: args['value'],
      );
      if (!mounted ||
          mcpSettingValue(ref.read(settingsControllerProvider), path) !=
              actual) {
        throw const _McpUiFailure('ui_not_ready');
      }
      return actual;
    } on ArgumentError {
      throw const _McpUiFailure('setting_invalid');
    } on StateError catch (error) {
      if (error.toString().contains('mcp_setting_conflict')) {
        throw const _McpUiFailure('setting_conflict');
      }
      rethrow;
    }
  }

  Future<void> _mcpOpenSettingsDialog(Map<String, Object?> command) async {
    if (!mounted || command['windowId'] != _mcpWindowId) {
      throw const _McpUiFailure('ui_not_ready');
    }
    final args = command['arguments'];
    final section = args is Map ? args['sectionId'] : null;
    if (section is! String ||
        !<String>{
          'application',
          'terminal',
          'editor',
          'agents',
          'agentProfiles',
        }.contains(section)) {
      throw const _McpUiFailure('setting_invalid');
    }
    unawaited(openSettingsDialog(context, initialSectionId: section));
    await WidgetsBinding.instance.endOfFrame;
    if (!mounted) throw const _McpUiFailure('ui_not_ready');
  }

  Future<String?> _applyMcpUiCommand(Map<String, Object?> command) async {
    if (command['windowId'] != _mcpWindowId) {
      throw const _McpUiFailure('ui_not_ready');
    }
    final workspaceId = command['workspaceId'];
    final action = command['action'];
    final args = command['arguments'];
    if (workspaceId is! String || action is! String || args is! Map) {
      throw const _McpUiFailure('ui_operation_failed');
    }
    final arguments = Map<String, Object?>.from(args);
    final controller = ref.read(workbenchControllerProvider.notifier);
    final before = ref.read(workbenchControllerProvider);
    final workspaces = before.workspacesByProject.values.expand(
      (items) => items,
    );
    Workspace? workspace;
    for (final item in workspaces) {
      if (item.id == workspaceId) {
        workspace = item;
        break;
      }
    }
    if (workspace == null) {
      throw const _McpUiFailure('workspace_missing');
    }
    // The Host has already validated the durable target; the App checks that
    // the target is still visible in this window's current project catalog.
    final requestedProjectId = arguments['projectId'];
    if (!workspace.isActive ||
        workspace.isArchived ||
        (requestedProjectId != null &&
            requestedProjectId != workspace.projectId)) {
      throw const _McpUiFailure('workspace_missing');
    }
    final matchingProject = before.projects.where(
      (item) => item.id == workspace!.projectId,
    );
    if (matchingProject.isEmpty) {
      throw const _McpUiFailure('workspace_missing');
    }
    final project = matchingProject.first;
    // Explicit external opens do not change Alera's selected Workspace or Tab.
    if (action == 'open_file' &&
        arguments['editor'] != null &&
        arguments['editor'] != 'alera') {
      await _mcpOpenFileExternally(workspace, arguments);
      return null;
    }
    if (before.activeWorkspaceId != workspaceId) {
      await controller.selectWorkspaceWithoutTerminal(
        project: project,
        workspace: workspace,
      );
      if (ref.read(workbenchControllerProvider).activeWorkspaceId !=
          workspaceId) {
        throw const _McpUiFailure('ui_not_ready');
      }
    }
    if (!mounted) throw const _McpUiFailure('ui_not_ready');
    switch (action) {
      case 'focus_workspace':
        await WidgetsBinding.instance.endOfFrame;
        if (!mounted ||
            ref.read(workbenchControllerProvider).activeWorkspaceId !=
                workspaceId) {
          throw const _McpUiFailure('not_visible');
        }
        // Deliberately do not create a Terminal or change a PTY ownership.
        return null;
      case 'select_tab':
        final tabId = arguments['tabId'];
        if (tabId is! String ||
            !(ref
                        .read(workbenchControllerProvider)
                        .tabsByWorkspace[workspaceId] ??
                    const <WorkspaceTabRecord>[])
                .any((tab) => tab.id == tabId)) {
          throw const _McpUiFailure('tab_missing');
        }
        // This is view-only, even when the target is a Terminal Tab.
        await _mcpSelectAndVerifyTab(workspaceId, tabId);
        return tabId;
      case 'focus_agent':
        final handle = arguments['handle'];
        final tabId = arguments['tabId'];
        if (handle is! String || tabId is! String) {
          throw const _McpUiFailure('agent_missing');
        }
        final tabs =
            ref
                .read(workbenchControllerProvider)
                .tabsByWorkspace[workspaceId] ??
            const <WorkspaceTabRecord>[];
        final targets = tabs.where(
          (tab) =>
              tab.id == tabId &&
              tab.kind == WorkspaceTabKind.terminal &&
              tab.payload[workspaceTabTerminalSessionIdPayloadKey] == handle,
        );
        if (targets.length != 1) {
          throw const _McpUiFailure('agent_missing');
        }
        // This only selects the existing Tab; no PTY is created or restarted.
        await _mcpSelectAndVerifyTab(workspaceId, tabId);
        return tabId;
      case 'open_file':
        final position = _mcpFilePosition(arguments);
        final path = await _mcpExistingWorkspacePath(
          workspace,
          arguments['relativePath'],
        );
        final tab = await controller.openEditorTab(
          workspace: workspace,
          relativePath: path,
          forceNew: arguments['openMode'] == 'new',
        );
        await _mcpSelectAndVerifyTab(workspaceId, tab.id);
        if (position.line != null) {
          final navigated = await ref
              .read(editorSessionRegistryProvider)
              .revealAndWait(
                tab.id,
                WorkspaceEditorRevealTarget(
                  line: position.line!,
                  column: position.column ?? 1,
                  matchLength: 0,
                ),
              );
          if (!navigated || !mounted) {
            throw const _McpUiFailure('not_visible');
          }
          final active = ref.read(workbenchControllerProvider);
          if (active.activeWorkspaceId != workspaceId ||
              active.activeWorkspaceTab?.id != tab.id) {
            throw const _McpUiFailure('not_visible');
          }
        }
        return tab.id;
      case 'reveal_file':
        final path = await _mcpExistingWorkspacePath(
          workspace,
          arguments['relativePath'],
        );
        controller.revealInExplorer(workspace: workspace, relativePath: path);
        final request = ref.read(workspaceExplorerRevealControllerProvider);
        if (request == null ||
            request.workspaceId != workspaceId ||
            request.relativePath != path) {
          throw const _McpUiFailure('ui_not_ready');
        }
        final revealed = await ref
            .read(workspaceExplorerRevealControllerProvider.notifier)
            .waitForConsumed(request, timeout: const Duration(seconds: 8));
        if (!revealed ||
            !mounted ||
            ref.read(workbenchControllerProvider).activeWorkspaceId !=
                workspaceId) {
          throw const _McpUiFailure('not_visible');
        }
        return null;
      case 'open_git_graph':
        final scope = await _mcpGitScope(project, workspace, arguments);
        final file = arguments['filePath'] is String
            ? await _mcpExistingWorkspacePath(workspace, arguments['filePath'])
            : null;
        final tab = await controller.openGitHistoryTab(
          workspace: workspace,
          gitDiffRoot: scope.relativeRoot,
          filePath: file,
        );
        if (arguments.containsKey('allBranches') ||
            arguments.containsKey('favoritesOnly') ||
            arguments.containsKey('selectedRef')) {
          await controller.setGitHistoryAllBranches(
            tabId: tab.id,
            allBranches: arguments['allBranches'] == true,
            favoritesOnly: arguments['favoritesOnly'] == true,
            selectedRef: arguments['selectedRef'] as String?,
          );
        }
        await _mcpSelectAndVerifyTab(workspaceId, tab.id);
        return tab.id;
      case 'compare_branches':
        final scope = await _mcpGitScope(project, workspace, arguments);
        final baseRef = arguments['baseRef'];
        final headRef = arguments['headRef'];
        if (baseRef is! String || headRef is! String) {
          throw const _McpUiFailure('git_compare_failed');
        }
        final comparison = await ref
            .read(gitBackendProvider)
            .compareRange(path: scope.path, baseRef: baseRef, headRef: headRef);
        final summary = comparison.summary;
        final mergeBase = summary.parentOid;
        if (summary.status != GitCommitCompareStatus.ready ||
            mergeBase == null) {
          throw const _McpUiFailure('git_compare_failed');
        }
        final tab = await controller.openGitBranchCompareTab(
          workspace: workspace,
          gitDiffRoot: scope.relativeRoot,
          baseRef: baseRef,
          headRef: headRef,
          headOid: summary.commitOid,
          mergeBaseOid: mergeBase,
        );
        await _mcpSelectAndVerifyTab(workspaceId, tab.id);
        return tab.id;
      default:
        throw const _McpUiFailure('ui_operation_failed');
    }
  }

  Future<void> _mcpSelectAndVerifyTab(String workspaceId, String tabId) async {
    final controller = ref.read(workbenchControllerProvider.notifier);
    await controller.selectWorkspaceTab(workspaceId: workspaceId, tabId: tabId);
    if (!mounted) throw const _McpUiFailure('ui_not_ready');
    final current = ref.read(workbenchControllerProvider);
    if (current.activeWorkspaceId != workspaceId ||
        current.activeWorkspaceTab?.id != tabId) {
      throw const _McpUiFailure('not_visible');
    }
    await WidgetsBinding.instance.endOfFrame;
    if (!mounted) throw const _McpUiFailure('ui_not_ready');
    final visible = ref.read(workbenchControllerProvider);
    if (visible.activeWorkspaceId != workspaceId ||
        visible.activeWorkspaceTab?.id != tabId) {
      throw const _McpUiFailure('not_visible');
    }
    final workspace = visible.activeWorkspace;
    final tab = visible.activeWorkspaceTab;
    if (workspace != null &&
        tab != null &&
        tab.kind == WorkspaceTabKind.terminal) {
      // Selecting a tab is not the same as granting its view keyboard focus.
      // Use the same runtime focus port as an explicit sidebar selection.
      // The existing PTY remains alive; no input or command is injected.
      ref
          .read(terminalRuntimeFocusProvider)
          .requestFocus(workspace: workspace, tab: tab);
      // The renderer defers its focus request to the next post-frame callback.
      WidgetsBinding.instance.ensureVisualUpdate();
    }
  }

  ({int? line, int? column}) _mcpFilePosition(Map<String, Object?> arguments) {
    final line = arguments['line'];
    final column = arguments['column'];
    if ((line != null && (line is! int || line < 1 || line > 1000000000)) ||
        (column != null &&
            (column is! int || column < 1 || column > 1000000000)) ||
        (column != null && line == null)) {
      throw const _McpUiFailure('invalid_position');
    }
    return (line: line as int?, column: column as int?);
  }

  Future<void> _mcpOpenFileExternally(
    Workspace workspace,
    Map<String, Object?> arguments,
  ) async {
    final kind = switch (arguments['editor']) {
      'zed' => ExternalEditorKind.zed,
      'vscode' => ExternalEditorKind.vscode,
      _ => throw const _McpUiFailure('invalid_editor'),
    };
    if (arguments['openMode'] != null && arguments['openMode'] != 'reuse') {
      throw const _McpUiFailure('invalid_editor');
    }
    final position = _mcpFilePosition(arguments);
    final path = await _mcpExistingWorkspacePath(
      workspace,
      arguments['relativePath'],
    );
    final launcher = ref.read(externalEditorLauncherForProvider(kind));
    if (!await launcher.isInstalled()) {
      throw const _McpUiFailure('external_editor_unavailable');
    }
    final result = await launcher.openFile(
      ExternalEditorOpenRequest(
        workspacePath: workspace.path,
        filePath: p.joinAll(<String>[workspace.path, ...path.split('/')]),
        line: position.line,
        column: position.column,
      ),
    );
    if (!result.ok) {
      throw _McpUiFailure(
        result.failureKind == ExternalEditorLaunchFailureKind.unavailable
            ? 'external_editor_unavailable'
            : 'external_editor_failed',
      );
    }
  }

  Future<String> _mcpExistingWorkspacePath(
    Workspace workspace,
    Object? rawPath,
  ) => ref.read(mcpWorkspaceFilePathResolverProvider)(workspace, rawPath);

  Future<WorkspaceSourceControlScope> _mcpGitScope(
    Project project,
    Workspace workspace,
    Map<String, Object?> arguments,
  ) async {
    final explicitRoot = arguments['gitDiffRoot'];
    if (explicitRoot != null) {
      final normalized = explicitRoot is String
          ? normalizeWorkspaceRelativePath(explicitRoot)
          : null;
      if (normalized == null ||
          normalized.contains(':') ||
          normalized.startsWith('/')) {
        throw const _McpUiFailure('invalid_path');
      }
      final nested = Directory(
        p.joinAll(<String>[workspace.path, ...normalized.split('/')]),
      );
      if (!await nested.exists()) {
        throw const _McpUiFailure('invalid_path');
      }
      final root = await Directory(workspace.path).resolveSymbolicLinks();
      if (!p.isWithin(root, await nested.resolveSymbolicLinks())) {
        throw const _McpUiFailure('invalid_path');
      }
      return WorkspaceSourceControlScope(
        workspaceId: workspace.id,
        workspacePath: workspace.path,
        path: nested.path,
        relativeRoot: normalized,
      );
    }
    final state = ref.read(workbenchControllerProvider);
    final scope = WorkspaceSourceControlScope.resolve(
      project: project,
      workspace: workspace,
      prefs: state.viewPrefs,
    );
    if (scope == null) throw const _McpUiFailure('git_compare_failed');
    return scope;
  }
}

final class _McpUiFailure implements Exception {
  const _McpUiFailure(this.code);
  final String code;
}
