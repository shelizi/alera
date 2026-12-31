part of 'workbench_tab_layout_owner.dart';

/// Opening and pinning file-backed tabs, including shared preview replacement.
extension WorkbenchTabLayoutOwnerFileTabs on WorkbenchTabLayoutOwner {
  Future<WorkspaceTabRecord> openEditorTab({
    required Workspace workspace,
    required String relativePath,
    String? targetGroupId,
    bool preview = false,
    bool forceNew = false,
  }) {
    return _openReplaceableTab(
      workspace: workspace,
      targetGroupId: targetGroupId,
      preview: preview,
      createTab:
          ({required workspaceId, required preview, replacePreviewTabId}) {
            return _host.workspaceTabService.openOrCreateEditorTab(
              workspaceId: workspaceId,
              relativePath: relativePath,
              preview: preview,
              forceNew: forceNew,
              replacePreviewTabId: replacePreviewTabId,
            );
          },
    );
  }

  Future<WorkspaceTabRecord> openMarkdownViewerTab({
    required Workspace workspace,
    required String relativePath,
    String? fragment,
    String? targetGroupId,
    bool preview = false,
  }) {
    return _openReplaceableTab(
      workspace: workspace,
      targetGroupId: targetGroupId,
      preview: preview,
      createTab:
          ({required workspaceId, required preview, replacePreviewTabId}) {
            return _host.workspaceTabService.openOrCreateMarkdownViewerTab(
              workspaceId: workspaceId,
              relativePath: relativePath,
              fragment: fragment,
              preview: preview,
              replacePreviewTabId: replacePreviewTabId,
            );
          },
    );
  }

  Future<WorkspaceTabRecord> openPdfTab({
    required Workspace workspace,
    required String relativePath,
    String? targetGroupId,
    bool preview = false,
  }) {
    return _openReplaceableTab(
      workspace: workspace,
      targetGroupId: targetGroupId,
      preview: preview,
      createTab:
          ({required workspaceId, required preview, replacePreviewTabId}) {
            return _host.workspaceTabService.openOrCreatePdfTab(
              workspaceId: workspaceId,
              relativePath: relativePath,
              preview: preview,
              replacePreviewTabId: replacePreviewTabId,
            );
          },
    );
  }

  Future<WorkspaceTabRecord> openFileTab({
    required Workspace workspace,
    required String relativePath,
    String? targetGroupId,
    bool preview = false,
  }) {
    if (isWorkspaceMarkdownFilePath(relativePath)) {
      return openMarkdownViewerTab(
        workspace: workspace,
        relativePath: relativePath,
        targetGroupId: targetGroupId,
        preview: preview,
      );
    }
    return isWorkspacePdfFilePath(relativePath)
        ? openPdfTab(
            workspace: workspace,
            relativePath: relativePath,
            targetGroupId: targetGroupId,
            preview: preview,
          )
        : openEditorTab(
            workspace: workspace,
            relativePath: relativePath,
            targetGroupId: targetGroupId,
            preview: preview,
          );
  }

  Future<WorkspaceTabRecord> openExternalFileTab({
    required Workspace workspace,
    required String absolutePath,
    String? targetGroupId,
  }) => _openReplaceableTab(
    workspace: workspace,
    targetGroupId: targetGroupId,
    preview: false,
    createTab:
        ({required workspaceId, required preview, replacePreviewTabId}) =>
            _host.workspaceTabService.openOrCreateExternalFileTab(
              workspaceId: workspaceId,
              absolutePath: absolutePath,
            ),
  );

  Future<WorkspaceTabRecord> openWebPreviewTab({
    required Workspace workspace,
    required WebPreviewTarget target,
    String? targetGroupId,
  }) => _openReplaceableTab(
    workspace: workspace,
    targetGroupId: targetGroupId,
    preview: false,
    createTab:
        ({required workspaceId, required preview, replacePreviewTabId}) =>
            _host.workspaceTabService.openOrCreateWebPreviewTab(
              workspaceId: workspaceId,
              target: target,
            ),
  );

  Future<WorkspaceTabRecord> retargetWebPreviewTab({
    required String tabId,
    required WebPreviewTarget target,
  }) => _fileTabMutations.run(() async {
    final tab = await _host.workspaceTabService.retargetWebPreviewTab(
      tabId: tabId,
      target: target,
    );
    _host.emitState(
      applyWorkbenchTabUpdateState(
        state: _host.readState(),
        tab: tab,
      ).copyWith(error: null),
    );
    return tab;
  });

  /// Open into the next pane in layout order, or the previous pane at
  /// the last edge. Plan a new right split only if there is one occupied pane.
  Future<WorkspaceTabRecord> openFileTabBeside({
    required Workspace workspace,
    required String relativePath,
    bool preview = false,
    String? originTabId,
  }) => _openReplaceableTabBeside(
    workspace: workspace,
    preview: preview,
    originTabId: originTabId,
    createTab:
        ({
          required workspaceId,
          required preview,
          replacePreviewTabId,
          reuseTabIds,
        }) {
          final service = _host.workspaceTabService;
          if (isWorkspaceMarkdownFilePath(relativePath)) {
            return service.openOrCreateMarkdownViewerTab(
              workspaceId: workspaceId,
              relativePath: relativePath,
              preview: preview,
              replacePreviewTabId: replacePreviewTabId,
              reuseTabIds: reuseTabIds,
            );
          }
          return isWorkspacePdfFilePath(relativePath)
              ? service.openOrCreatePdfTab(
                  workspaceId: workspaceId,
                  relativePath: relativePath,
                  preview: preview,
                  replacePreviewTabId: replacePreviewTabId,
                  reuseTabIds: reuseTabIds,
                )
              : service.openOrCreateEditorTab(
                  workspaceId: workspaceId,
                  relativePath: relativePath,
                  preview: preview,
                  replacePreviewTabId: replacePreviewTabId,
                  reuseTabIds: reuseTabIds,
                );
        },
  );

  Future<WorkspaceTabRecord> openMarkdownViewerTabBeside({
    required Workspace workspace,
    required String relativePath,
    String? fragment,
    String? originTabId,
    bool preview = false,
  }) => _openReplaceableTabBeside(
    workspace: workspace,
    preview: preview,
    originTabId: originTabId,
    createTab:
        ({
          required workspaceId,
          required preview,
          replacePreviewTabId,
          reuseTabIds,
        }) => _host.workspaceTabService.openOrCreateMarkdownViewerTab(
          workspaceId: workspaceId,
          relativePath: relativePath,
          fragment: fragment,
          preview: preview,
          replacePreviewTabId: replacePreviewTabId,
          reuseTabIds: reuseTabIds,
        ),
  );

  /// Text navigation needs an editor even for Markdown matches.
  Future<WorkspaceTabRecord> openEditorTabBeside({
    required Workspace workspace,
    required String relativePath,
    bool preview = false,
    String? originTabId,
  }) => _openReplaceableTabBeside(
    workspace: workspace,
    preview: preview,
    originTabId: originTabId,
    createTab:
        ({
          required workspaceId,
          required preview,
          replacePreviewTabId,
          reuseTabIds,
        }) => _host.workspaceTabService.openOrCreateEditorTab(
          workspaceId: workspaceId,
          relativePath: relativePath,
          preview: preview,
          replacePreviewTabId: replacePreviewTabId,
          reuseTabIds: reuseTabIds,
        ),
  );

  ({WorkbenchLayout layout, String destination, Set<String> reuseTabIds})
  _planBeside(WorkbenchLayout initialLayout, {String? originTabId}) {
    var layout = initialLayout;
    final groups = layout.paneGroupIds;
    final origin = originTabId == null
        ? layout.activeGroupId
        : layout.groupIdForTab(originTabId);
    if (origin == null) {
      throw StateError('The source pane is no longer available.');
    }
    final originIndex = groups.indexOf(origin);
    var destination = origin;
    if (groups.length > 1) {
      destination = originIndex < groups.length - 1
          ? groups[originIndex + 1]
          : groups[originIndex - 1];
    } else if (layout.groups[origin]?.tabIds.isNotEmpty ?? false) {
      destination = _newPaneGroupId();
      layout = layout.splitWithGroup(
        targetGroupId: origin,
        zone: .right,
        newGroup: WorkbenchPaneGroup(
          id: destination,
          tabIds: const [],
          activeTabId: null,
        ),
      );
    }
    return (
      layout: layout,
      destination: destination,
      reuseTabIds: layout.groups[destination]!.tabIds.toSet(),
    );
  }

  Future<WorkspaceTabRecord> _openReplaceableTabBeside({
    required Workspace workspace,
    required bool preview,
    String? originTabId,
    required Future<WorkspaceTabRecord> Function({
      required String workspaceId,
      required bool preview,
      String? replacePreviewTabId,
      Set<String>? reuseTabIds,
    })
    createTab,
  }) => _fileTabMutations.run(() {
    final previousTabs = _host.readState().tabsFor(workspace.id);
    final (:layout, :destination, :reuseTabIds) = _planBeside(
      _layoutForMutation(workspace.id, previousTabs),
      originTabId: originTabId,
    );
    return _openReplaceableTabUnlocked(
      workspace: workspace,
      targetGroupId: destination,
      preview: preview,
      plannedLayout: layout,
      createTab:
          ({required workspaceId, required preview, replacePreviewTabId}) {
            return createTab(
              workspaceId: workspaceId,
              preview: preview,
              replacePreviewTabId: replacePreviewTabId,
              reuseTabIds: reuseTabIds,
            );
          },
    );
  });

  Future<WorkspaceTabRecord> openGitDiffTab({
    required Workspace workspace,
    String? relativePath,
    GitChangeArea? area,
    required WorkspaceGitDiffScope scope,
    String? gitDiffRoot,
    String? targetGroupId,
    bool preview = false,
    bool beside = false,
    String? originTabId,
  }) {
    Future<WorkspaceTabRecord> createTab({
      required String workspaceId,
      required bool preview,
      String? replacePreviewTabId,
      Set<String>? reuseTabIds,
    }) => _host.workspaceTabService.openOrCreateGitDiffTab(
      workspaceId: workspaceId,
      relativePath: relativePath,
      area: area,
      scope: scope,
      gitDiffRoot: gitDiffRoot,
      preview: preview,
      replacePreviewTabId: replacePreviewTabId,
      reuseTabIds: reuseTabIds,
    );
    if (beside) {
      return _openReplaceableTabBeside(
        workspace: workspace,
        preview: preview,
        originTabId: originTabId,
        createTab: createTab,
      );
    }
    return _openReplaceableTab(
      workspace: workspace,
      targetGroupId: targetGroupId,
      preview: preview,
      createTab: createTab,
    );
  }

  Future<WorkspaceTabRecord> openGitFileRevisionDiffTab({
    required Workspace workspace,
    required String relativePath,
    String? gitDiffRoot,
    required String revisionOid,
    required String compareRef,
    String? subject,
    String? targetGroupId,
    bool preview = false,
  }) {
    return _openReplaceableTab(
      workspace: workspace,
      targetGroupId: targetGroupId,
      preview: preview,
      createTab:
          ({required workspaceId, required preview, replacePreviewTabId}) {
            return _host.workspaceTabService.openOrCreateGitFileRevisionDiffTab(
              workspaceId: workspaceId,
              relativePath: relativePath,
              gitDiffRoot: gitDiffRoot,
              revisionOid: revisionOid,
              compareRef: compareRef,
              subject: subject,
              preview: preview,
              replacePreviewTabId: replacePreviewTabId,
            );
          },
    );
  }

  Future<WorkspaceTabRecord> openGitBranchCompareTab({
    required Workspace workspace,
    String? gitDiffRoot,
    required String baseRef,
    required String headRef,
    required String headOid,
    required String mergeBaseOid,
    String? targetGroupId,
  }) => _openReplaceableTab(
    workspace: workspace,
    targetGroupId: targetGroupId,
    preview: false,
    createTab:
        ({required workspaceId, required preview, replacePreviewTabId}) =>
            _host.workspaceTabService.openOrCreateGitBranchCompareTab(
              workspaceId: workspaceId,
              gitDiffRoot: gitDiffRoot,
              baseRef: baseRef,
              headRef: headRef,
              headOid: headOid,
              mergeBaseOid: mergeBaseOid,
            ),
  );

  Future<WorkspaceTabRecord> updateGitBranchCompareSnapshot({
    required String tabId,
    required String headOid,
    required String mergeBaseOid,
  }) => _host.workspaceTabService.updateGitBranchCompareSnapshot(
    tabId: tabId,
    headOid: headOid,
    mergeBaseOid: mergeBaseOid,
  );

  Future<WorkspaceTabRecord> openGitCommitDiffTab({
    required Workspace workspace,
    String? relativePath,
    String? oldPath,
    required WorkspaceGitDiffScope scope,
    String? gitDiffRoot,
    required String commitOid,
    String? parentOid,
    required String compareRef,
    String? subject,
    String? message,
    String? targetGroupId,
    bool preview = false,
    bool beside = false,
    String? originTabId,
  }) {
    Future<WorkspaceTabRecord> createTab({
      required String workspaceId,
      required bool preview,
      String? replacePreviewTabId,
      Set<String>? reuseTabIds,
    }) => _host.workspaceTabService.openOrCreateGitCommitDiffTab(
      workspaceId: workspaceId,
      relativePath: relativePath,
      oldPath: oldPath,
      scope: scope,
      gitDiffRoot: gitDiffRoot,
      commitOid: commitOid,
      parentOid: parentOid,
      compareRef: compareRef,
      subject: subject,
      message: message,
      preview: preview,
      replacePreviewTabId: replacePreviewTabId,
      reuseTabIds: reuseTabIds,
    );
    if (beside) {
      return _openReplaceableTabBeside(
        workspace: workspace,
        preview: preview,
        originTabId: originTabId,
        createTab: createTab,
      );
    }
    return _openReplaceableTab(
      workspace: workspace,
      targetGroupId: targetGroupId,
      preview: preview,
      createTab: createTab,
    );
  }

  Future<WorkspaceTabRecord> keepPreviewTab(String tabId) {
    return _fileTabMutations.run(() => _keepPreviewTabUnlocked(tabId));
  }

  Future<WorkspaceTabRecord> _openReplaceableTab({
    required Workspace workspace,
    String? targetGroupId,
    required bool preview,
    required Future<WorkspaceTabRecord> Function({
      required String workspaceId,
      required bool preview,
      String? replacePreviewTabId,
    })
    createTab,
  }) {
    return _fileTabMutations.run(
      () => _openReplaceableTabUnlocked(
        workspace: workspace,
        targetGroupId: targetGroupId,
        preview: preview,
        createTab: createTab,
      ),
    );
  }

  Future<WorkspaceTabRecord> _keepPreviewTabUnlocked(String tabId) async {
    try {
      final tab = await _host.workspaceTabService.keepPreviewTab(tabId);
      _host.emitState(
        applyWorkbenchTabUpdateState(
          state: _host.readState(),
          tab: tab,
        ).copyWith(error: null),
      );
      return tab;
    } catch (error) {
      _host.emitState(_host.readState().copyWith(error: error.toString()));
      rethrow;
    }
  }

  Future<WorkspaceTabRecord> _openReplaceableTabUnlocked({
    required Workspace workspace,
    String? targetGroupId,
    required bool preview,
    WorkbenchLayout? plannedLayout,
    required Future<WorkspaceTabRecord> Function({
      required String workspaceId,
      required bool preview,
      String? replacePreviewTabId,
    })
    createTab,
  }) async {
    try {
      final previousTabs = _host.readState().tabsFor(workspace.id);
      final layout =
          plannedLayout ?? _layoutForMutation(workspace.id, previousTabs);
      final groupId = targetGroupId ?? layout.activeGroupId;
      final result =
          await WorkbenchReplaceableTabOpenCoordinator(
            editorSessions: _host.replaceableTabEditorSessions,
          ).open(
            workspaceId: workspace.id,
            previousTabs: previousTabs,
            layout: layout,
            targetGroupId: groupId,
            preview: preview,
            keepPreviewTab: _host.workspaceTabService.keepPreviewTab,
            onPreviewPinned: (tab) {
              _host.emitState(
                applyWorkbenchTabUpdateState(
                  state: _host.readState(),
                  tab: tab,
                ).copyWith(error: null),
              );
              return _host.readState().tabsFor(workspace.id);
            },
            createTab: createTab,
            applyTabs: (tabs) => applyWorkspaceTabs(workspace.id, tabs),
            applyLayout: (layout) =>
                applyWorkspaceLayout(layout, persist: true),
          );
      _host.emitState(_host.readState().copyWith(error: null).shown());
      return result.tab;
    } catch (error) {
      _host.emitState(_host.readState().copyWith(error: error.toString()));
      rethrow;
    }
  }
}
