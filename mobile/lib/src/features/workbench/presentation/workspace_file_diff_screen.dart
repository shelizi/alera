import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_working_tree_patch_pane.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_ai_review_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_file_history_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_file_compare_screen.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_file_history.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Read-only scoped or legacy HEAD-to-worktree diff. Git stays on the paired runtime; only a
/// bounded patch for the requested path is sent over the authenticated socket.
class const WorkspaceFileDiffScreen({
  super.key,
  required final String hostId,
  required final String workspaceId,
  required final String relativePath,
  final MobileGitDiffArea? area,
  final bool Function(String path)? editTargetBlocked,

  /// Offers no staging and no editing.
  final bool readOnly = false,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceFileDiffScreen> createState() =>
      _WorkspaceFileDiffScreenState();
}

class _WorkspaceFileDiffScreenState
    extends ConsumerState<WorkspaceFileDiffScreen> {
  bool _fullContext = false;
  int _refreshEpoch = 0;

  void _selectContext(bool fullContext) {
    setState(() {
      _fullContext = fullContext;
      _refreshEpoch++;
    });
  }

  @override
  Widget build(BuildContext context) {
    final connection = ref.watch(
      hostConnectionControllerProvider(widget.hostId),
    );
    final client = connection.asData?.value;
    return Scaffold(
      appBar: AppBar(
        title: Text(
          mobileText(context, '{area}: {path}', {
            'area': mobileText(context, widget.area?.label ?? 'Changes'),
            'path': workspaceFileBaseName(widget.relativePath),
          }),
          overflow: TextOverflow.ellipsis,
        ),
        actions: [
          if (client?.supportsWorkingTreeReadingDiff == true)
            MobileWorkingTreeReadingDiffMenu(
              hostId: widget.hostId,
              workspaceId: widget.workspaceId,
              relativePath: widget.relativePath,
              area: widget.area,
            ),
          if (ref
                      .watch(hostConnectionControllerProvider(widget.hostId))
                      .value
                      ?.supportsWorkspaceGitFileCompare ==
                  true &&
              isMobileGitFileHistoryPath(widget.relativePath))
            IconButton(
              tooltip: mobileText(context, 'Compare With Branch'),
              icon: const Icon(Icons.compare_arrows),
              onPressed: () => Navigator.of(context).push<void>(
                MaterialPageRoute<void>(
                  builder: (_) => WorkspaceGitFileCompareScreen(
                    hostId: widget.hostId,
                    workspaceId: widget.workspaceId,
                    relativePath: widget.relativePath,
                  ),
                ),
              ),
            ),
          if (ref
                      .watch(hostConnectionControllerProvider(widget.hostId))
                      .value
                      ?.supportsWorkspaceGitFileHistory ==
                  true &&
              isMobileGitFileHistoryPath(widget.relativePath))
            IconButton(
              tooltip: mobileText(context, 'View File History'),
              icon: const Icon(Icons.history),
              onPressed: () => Navigator.of(context).push<void>(
                MaterialPageRoute<void>(
                  builder: (_) => WorkspaceGitFileHistoryScreen(
                    hostId: widget.hostId,
                    workspaceId: widget.workspaceId,
                    relativePath: widget.relativePath,
                  ),
                ),
              ),
            ),
          if (ref
                  .watch(hostConnectionControllerProvider(widget.hostId))
                  .value
                  ?.supportsWorkspaceGitFullContext ==
              true)
            IconButton(
              tooltip: mobileText(
                context,
                _fullContext ? 'Show patch context' : 'Show full file',
              ),
              icon: Icon(_fullContext ? Icons.unfold_less : Icons.unfold_more),
              onPressed: () => _selectContext(!_fullContext),
            ),
          IconButton(
            tooltip: mobileText(context, 'Refresh diff'),
            icon: const Icon(Icons.refresh),
            onPressed: () => _selectContext(_fullContext),
          ),
        ],
      ),
      body: SafeArea(
        child: client == null
            ? Center(
                child: connection.hasError
                    ? MobileText(
                        'Unable to load Git diff: {error}',
                        values: {'error': connection.error},
                      )
                    : const CircularProgressIndicator(),
              )
            : Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 12,
                      vertical: 6,
                    ),
                    child: Text(
                      mobileText(
                        context,
                        widget.area?.label ??
                            'Combined diff · HEAD vs working tree',
                      ),
                      style: Theme.of(context).textTheme.labelMedium,
                    ),
                  ),
                  Expanded(
                    child: MobileWorkingTreePatchPane(
                      key: ValueKey((
                        client,
                        widget.hostId,
                        widget.workspaceId,
                        widget.relativePath,
                        widget.area,
                        _fullContext,
                      )),
                      client: client,
                      hostId: widget.hostId,
                      workspaceId: widget.workspaceId,
                      relativePath: widget.relativePath,
                      area: widget.area,
                      fullContext: _fullContext,
                      refreshEpoch: _refreshEpoch,
                      editTargetBlocked: widget.editTargetBlocked,
                      readOnly: widget.readOnly,
                      errorPrefix: 'Unable to load Git diff',
                      emptyMessage: widget.area == null
                          ? 'No tracked changes from HEAD.'
                          : mobileText(
                              context,
                              'No {area} changes for this file.',
                              {'area': mobileText(context, widget.area!.name)},
                            ),
                    ),
                  ),
                ],
              ),
      ),
    );
  }
}
