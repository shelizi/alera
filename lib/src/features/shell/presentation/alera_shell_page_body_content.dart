part of 'alera_shell_page.dart';

extension _AleraShellPageBodyContent on _AleraShellPageBodyState {
  Widget _buildContent({
    required bool bootstrapped,
    required bool hasProjects,
    required Project? project,
    required Workspace? workspace,
    required WorkspaceSourceControlScope? sourceControlScope,
    required List<WorkspaceTabRecord> tabs,
    required WorkbenchLayout? layout,
  }) {
    if (!hasProjects || project == null || workspace == null) {
      // There are no tabs, but the chat is still at its place.
      return Column(
        crossAxisAlignment: .stretch,
        children: [
          const _PinnedChatBar(),
          const Divider(height: 1, color: AleraTokens.borderSubtle),
          Expanded(
            child: WorkbenchCoveredContent(
              child: !bootstrapped && !hasProjects
                  ? const Center(child: CircularProgressIndicator())
                  : const WelcomeDashboard(),
            ),
          ),
        ],
      );
    }
    final controller = ref.read(workbenchControllerProvider.notifier);
    detachedTabWindows.onOpenFile = (descriptor, relativePath) =>
        controller.openEditorTab(
          workspace: descriptor.workspace,
          relativePath: relativePath,
        );
    detachedTabWindows.canDockAtPointer = (_) async {
      try {
        // Use Win32 WindowFromPoint in the primary HWND; bounding rectangles
        // alone would accept drops on an overlapping detached child window.
        return await const MethodChannel('dev.leynier.alera/detached_tabs')
                .invokeMethod<bool>('isCursorOverWindow') ??
            false;
      } catch (_) {
        return false;
      }
    };
    final terminalRuntime = ref.read(terminalRuntimeProvider);
    return Consumer(
      builder: (context, ref, _) {
        // Agent attention is subscribed to by individual tab dots.
        // Never rebuild the editor, terminal or layout for a hook event.
        final mobileDrivers = ref.watch(
          terminalDriverPresenceControllerProvider,
        );
        final driverPresence = ref.read(
          terminalDriverPresenceControllerProvider.notifier,
        );
        return WorkspaceWorkbenchView(
          project: project,
          workspace: workspace,
          sourceControlScope: sourceControlScope,
          tabs: tabs,
          layout: layout,
          terminalRuntime: terminalRuntime,
          mobileDriverPresence: WorkbenchMobileDriverPresence(
            drivers: mobileDrivers,
            onReclaim: (sessionId) =>
                unawaited(driverPresence.reclaim(sessionId)),
            onReclaimAll: () => unawaited(driverPresence.reclaimAll()),
          ),
          onCreateTab: ({targetGroupId}) async {
            final tab = await controller.createTerminalTab(
              workspace,
              targetGroupId: targetGroupId,
            );
            terminalRuntime
                .sessionFor(workspace: workspace, tab: tab)
                .requestFocus();
          },
          onCreateUntitledTab: ({targetGroupId}) async {
            await controller.createUntitledEditorTab(
              workspace,
              targetGroupId: targetGroupId,
            );
          },
          onOpenDroppedFiles: (paths, {required targetGroupId}) => unawaited(
            openDroppedFiles(
              context,
              workspacePath: workspace.path,
              paths: paths,
              open: (file) async {
                if (file.relativePath case final relativePath?) {
                  await controller.openFileTab(
                    workspace: workspace,
                    relativePath: relativePath,
                    targetGroupId: targetGroupId,
                  );
                } else {
                  await controller.openExternalFileTab(
                    workspace: workspace,
                    absolutePath: file.path,
                    targetGroupId: targetGroupId,
                  );
                }
              },
            ),
          ),
          onCreateAgentTab: ({required agentType, targetGroupId}) async {
            final executablePath = ref
                .read(settingsControllerProvider)
                .agents
                .executablePathFor(agentType.key);
            final tab = await controller.createAgentTab(
              workspace,
              agentType: agentType,
              targetGroupId: targetGroupId,
              executablePath: executablePath,
            );
            final session = terminalRuntime.sessionFor(
              workspace: workspace,
              tab: tab,
            );
            // Opening an agent tab always stays inside Alera. Users can opt
            // into a native terminal via the tab's context menu.
            session.requestFocus();
          },
          onOpenEditorTab: ({required relativePath, targetGroupId}) async {
            await controller.openEditorTab(
              workspace: workspace,
              relativePath: relativePath,
              targetGroupId: targetGroupId,
            );
          },
          onOpenMarkdownViewerTab:
              ({required relativePath, targetGroupId, fragment}) async {
                await controller.openMarkdownViewerTab(
                  workspace: workspace,
                  relativePath: relativePath,
                  fragment: fragment,
                  targetGroupId: targetGroupId,
                );
              },
          onOpenFileBeside:
              ({
                required relativePath,
                required originTabId,
                required kind,
                fragment,
              }) async {
                switch (kind) {
                  case WorkbenchBesideFileKind.editor:
                    await controller.openEditorTabBeside(
                      workspace: workspace,
                      relativePath: relativePath,
                      originTabId: originTabId,
                    );
                  case WorkbenchBesideFileKind.markdown:
                    await controller.openMarkdownViewerTabBeside(
                      workspace: workspace,
                      relativePath: relativePath,
                      originTabId: originTabId,
                      fragment: fragment,
                    );
                  case WorkbenchBesideFileKind.merman:
                    await controller.openMermanPreviewTab(
                      workspace: workspace,
                      relativePath: relativePath,
                      beside: true,
                      originTabId: originTabId,
                    );
                }
              },
          onKeepPreviewTab: (tabId) {
            unawaited(controller.keepPreviewTab(tabId));
          },
          onSelectTab: ({required groupId, required tabId}) {
            controller.setActiveWorkspaceTab(
              workspaceId: workspace.id,
              groupId: groupId,
              tabId: tabId,
            );
          },
          onCloseTab: (tabId) async {
            if (!await _confirmCloseTabs(tabs, <String>[tabId])) {
              return;
            }
            // The controller disposes the terminal handle and editor document.
            await controller.closeWorkspaceTab(
              workspace: workspace,
              tabId: tabId,
            );
            if (tabs.any((tab) => tab.id == tabId && tab.isUntitled)) {
              unawaited(UntitledDraftStore.shared.delete(tabId));
            }
          },
          onCloseTabs: (tabIds) async {
            if (!await _confirmCloseTabs(tabs, tabIds)) {
              return;
            }
            // The controller disposes the terminal handles and editor
            // documents.
            await controller.closeWorkspaceTabs(
              workspace: workspace,
              tabIds: tabIds,
            );
            for (final tab in tabs) {
              if (tab.isUntitled && tabIds.contains(tab.id)) {
                unawaited(UntitledDraftStore.shared.delete(tab.id));
              }
            }
          },
          onRenameTab: ({required tabId, required title}) async {
            await controller.renameWorkspaceTab(tabId: tabId, title: title);
          },
          onOpenExternalTerminal: (tab) async {
            final result = await ref
                .read(externalTerminalLauncherProvider)
                .open(
                  ExternalTerminalOpenRequest(
                    workspacePath: workspace.path,
                    terminalSessionId: tab.terminalSessionId,
                    title: tab.title,
                  ),
                );
            if (!result.ok) {
              AleraToast.publish(
                message:
                    result.message ?? 'Could not open the terminal externally.',
                tone: AleraToastTone.error,
                duration: const Duration(seconds: 6),
              );
            }
          },
          onOpenEditor: (relativePath) async {
            await controller.openEditorTab(
              workspace: workspace,
              relativePath: relativePath,
            );
          },
          onOpenMermanPreview: (relativePath) async {
            await controller.openMermanPreviewTab(
              workspace: workspace,
              relativePath: relativePath,
            );
          },
          onMoveTab:
              ({
                required tabId,
                required targetGroupId,
                required zone,
                int? index,
              }) async {
                await controller.moveWorkspaceTab(
                  workspaceId: workspace.id,
                  tabId: tabId,
                  targetGroupId: targetGroupId,
                  zone: zone,
                  index: index,
                );
              },
          onSplitGroup: ({required groupId, required zone}) async {
            final tab = await controller.splitWorkbenchGroupWithTerminal(
              workspace: workspace,
              groupId: groupId,
              zone: zone,
            );
            terminalRuntime
                .sessionFor(workspace: workspace, tab: tab)
                .requestFocus();
          },
          onMergeGroup: ({required groupId}) async {
            await controller.mergeWorkbenchGroupIntoSibling(
              workspaceId: workspace.id,
              groupId: groupId,
            );
          },
          onActivateGroup: ({required groupId}) {
            controller.focusWorkbenchGroup(
              workspaceId: workspace.id,
              groupId: groupId,
            );
          },
          onUpdateSplitRatio: ({required nodePath, required ratio}) {
            controller.updateWorkbenchSplitRatio(
              workspaceId: workspace.id,
              nodePath: nodePath,
              ratio: ratio,
            );
          },
        );
      },
    );
  }
}

class const _PinnedChatBar() extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ColoredBox(
    color: AleraTokens.surface,
    child: SizedBox(
      height: AleraTokens.sidebarHeaderHeight,
      child: Row(children: [?WorkbenchCoverScope.pinnedOf(context)]),
    ),
  );
}
