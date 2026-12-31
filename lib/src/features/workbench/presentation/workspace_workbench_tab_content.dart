part of 'workspace_workbench_view.dart';

class const _WorkspaceTabContent({
  required final Workspace workspace,
  required final WorkspaceSourceControlScope? sourceControlScope,
  required final WorkspaceTabRecord tab,
  required final bool autofocus,
  required final TerminalRuntime terminalRuntime,
  required final WorkbenchMobileDriverPresence? mobileDriverPresence,
  required final ValueChanged<String> onOpenEditorTab,
  required final void Function(String relativePath, String? fragment)
  onOpenMarkdownViewerTab,
  required final ValueChanged<String> onOpenMermanPreview,
}) extends StatelessWidget {
  Widget _buildTerminal() {
    final surface = TerminalSurface(
      session: terminalRuntime.sessionFor(workspace: workspace, tab: tab),
      autofocus: autofocus,
    );
    final presence = mobileDriverPresence;
    final driver = presence?.drivers[tab.terminalSessionId];
    if (presence == null || driver == null) {
      return surface;
    }
    // The phone drives this viewport: block desktop interaction but keep the
    // output visible under the overlay banner.
    return Stack(
      fit: .expand,
      children: <Widget>[
        IgnorePointer(child: surface),
        MobileDriverOverlay(
          deviceName: driver.deviceName ?? 'A Phone',
          drivenCount: presence.drivers.length,
          onTakeBack: () => presence.onReclaim(tab.terminalSessionId),
          onTakeBackAll: presence.onReclaimAll,
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    return switch (tab.kind) {
      WorkspaceTabKind.terminal => Consumer(
        builder: (context, ref, _) {
          final borrowed = ref.watch(
            globalAgentInspectionOpenProvider.select(
              (sessionId) => sessionId == tab.terminalSessionId,
            ),
          );
          return borrowed
              ? const SizedBox.expand()
              : ManagementAgentLinkNotice(
                  tabId: tab.id,
                  child: _buildTerminal(),
                );
        },
      ),
      WorkspaceTabKind.editor => _WorkspaceFileTabContent(
        workspace: workspace,
        sourceControlScope: sourceControlScope,
        tab: tab,
        autofocus: autofocus,
        onOpenEditor: onOpenEditorTab,
        onOpenMermanPreview: onOpenMermanPreview,
        onOpenMarkdownViewerTab: (relativePath) =>
            onOpenMarkdownViewerTab(relativePath, null),
      ),
      WorkspaceTabKind.markdownViewer => WorkspaceMarkdownViewerSurface(
        workspace: workspace,
        tab: tab,
        onOpenEditorTab: onOpenEditorTab,
        onOpenMarkdownReference: onOpenMarkdownViewerTab,
      ),
      WorkspaceTabKind.pdf => WorkspacePdfViewerSurface(
        workspace: workspace,
        tab: tab,
        autofocus: autofocus,
      ),
      WorkspaceTabKind.gitDiff =>
        usesCommittedFileNavigator(tab)
            ? WorkspaceGitBranchCompareSurface(workspace: workspace, tab: tab)
            : WorkspaceGitDiffSurface(workspace: workspace, tab: tab),
      WorkspaceTabKind.webPreview => WorkspaceWebPreviewSurface(
        key: ValueKey(('web-preview', tab.id)),
        workspace: workspace,
        tab: tab,
        onOpenEditorTab: onOpenEditorTab,
      ),
      WorkspaceTabKind.gitHistory => WorkspaceGitHistorySurface(
        key: ValueKey((
          workspace.id,
          workspace.path,
          tab.id,
          tab.gitDiffRoot,
          tab.gitHistoryFilePath,
        )),
        workspace: workspace,
        tab: tab,
      ),
    };
  }
}

class const _WorkspaceFileTabContent({
  required final Workspace workspace,
  required final WorkspaceSourceControlScope? sourceControlScope,
  required final WorkspaceTabRecord tab,
  required final bool autofocus,
  required final ValueChanged<String> onOpenEditor,
  required final ValueChanged<String> onOpenMermanPreview,
  required final ValueChanged<String> onOpenMarkdownViewerTab,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final filePath = tab.filePath;
    final shownPath = filePath ?? tab.externalFilePath;
    if (shownPath != null && isWorkspaceImageFilePath(shownPath)) {
      return WorkspaceImagePreviewSurface(
        workspace: workspace,
        tab: tab,
        autofocus: autofocus,
      );
    }
    if (filePath != null &&
        tab.isMermanPreview &&
        isWorkspaceMermanFilePath(filePath)) {
      return WorkspaceMermanViewerSurface(
        workspace: workspace,
        tab: tab,
        autofocus: autofocus,
        onOpenEditor: onOpenEditor,
      );
    }
    return WorkspaceEditorSurface(
      workspace: workspace,
      sourceControlScope: sourceControlScope,
      tab: tab,
      autofocus: autofocus,
      onOpenMermanPreview: onOpenMermanPreview,
      onOpenMarkdownViewerTab: onOpenMarkdownViewerTab,
      onKeepPreview: tab.isPreview
          ? () => _KeepPreviewTabScope.maybeOf(context)?.call(tab.id)
          : null,
    );
  }
}
