import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/design_system/layout/workspace_panel_scope.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_browse_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_workspace_search_history_repository.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_content_search_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Uses the same content-search, replacement review and file viewer as the
/// full-screen Explorer. The search session belongs to the authenticated Host.
class WorkspacePanelSearch extends ConsumerWidget {
  const WorkspacePanelSearch({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.onFilesChanged,
  });

  final String hostId;
  final String workspaceId;
  final VoidCallback onFilesChanged;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final connection = ref.watch(hostConnectionControllerProvider(hostId));
    final client = connection is AsyncData && !connection.isLoading
        ? connection.value
        : null;
    if (client == null || !client.supportsWorkspaceContentSearch) {
      return WorkspacePanelNotice(
        title: mobileText(context, 'Search in workspace'),
        child: MobileText(
          connection.isLoading
              ? 'Connecting to Host…'
              : 'Workspace search unavailable',
        ),
      );
    }
    void changed() {
      if (!context.mounted) return;
      ref
          .read(mobileWorkspaceBrowseCacheProvider)
          .invalidateWorkspace(hostId, workspaceId);
      onFilesChanged();
    }

    Future<void> open(String path) async {
      if (!context.mounted ||
          !identical(
            ref.read(hostConnectionControllerProvider(hostId)).value,
            client,
          )) {
        return;
      }
      await Navigator.of(context).push<void>(
        MaterialPageRoute<void>(
          builder: (_) => WorkspaceFileViewerScreen(
            hostId: hostId,
            workspaceId: workspaceId,
            relativePath: path,
            onPotentialChange: changed,
          ),
        ),
      );
    }

    Future<void> quickOpen() async {
      final path = await showWorkspaceFilePickerSheet(
        context,
        watchClient: client,
        workspaceId: workspaceId,
        start: () => client.startWorkspaceQuickOpen(workspaceId),
        search: (session, query) =>
            client.searchWorkspaceQuickOpen(session, query, limit: 100),
        stop: client.stopWorkspaceQuickOpen,
      );
      if (path != null && context.mounted) await open(path);
    }

    return WorkspaceContentSearchScreen(
      key: ObjectKey(client),
      workspaceId: workspaceId,
      historyRepository: LocalWorkspaceSearchHistoryRepository(
        hostId: hostId,
        workspaceId: workspaceId,
      ),
      cursorClient: client.supportsWorkspaceContentCursor ? client : null,
      changeSource: client,
      readForReplace: (path) => loadWorkspaceTextPreview(
        (offset, length) => client.readWorkspaceFile(
          workspaceId: workspaceId,
          relativePath: path,
          offset: offset,
          length: length,
        ),
        maxBytes: maxMobileWorkspaceTextEditBytes,
      ),
      writeForReplace: client.supportsWorkspaceTextEdit
          ? (file) async {
              if (!context.mounted ||
                  !identical(
                    ref.read(hostConnectionControllerProvider(hostId)).value,
                    client,
                  )) {
                throw StateError('Workspace connection changed.');
              }
              try {
                return await client.saveWorkspaceText(
                  workspaceId: workspaceId,
                  relativePath: file.relativePath,
                  expectedSha256: file.expectedSha256,
                  text: file.newText,
                );
              } finally {
                changed();
              }
            }
          : null,
      search: (query, caseSensitive) => client.searchWorkspaceContent(
        workspaceId: workspaceId,
        query: query,
        caseSensitive: caseSensitive,
      ),
      openHit: (hit) => open(hit.relativePath),
      resultViewer: (hit, index, navigation, loadingMore) =>
          WorkspaceFileViewerScreen(
            key: ValueKey(index),
            hostId: hostId,
            workspaceId: workspaceId,
            relativePath: hit.relativePath,
            contentHit: hit,
            searchNavigation: navigation,
            searchNavigationBusy: loadingMore,
            onPotentialChange: changed,
          ),
      quickOpen: quickOpen,
    );
  }
}
