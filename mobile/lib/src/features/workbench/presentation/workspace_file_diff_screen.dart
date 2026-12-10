import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_file_history_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_file_compare_screen.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_file_history.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// Read-only scoped or legacy HEAD-to-worktree diff. Git stays on the paired runtime; only a
/// bounded patch for the requested path is sent over the authenticated socket.
class const WorkspaceFileDiffScreen({
  super.key,
  required final String hostId,
  required final String workspaceId,
  required final String relativePath,
  final MobileGitDiffArea? area,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceFileDiffScreen> createState() =>
      _WorkspaceFileDiffScreenState();
}

class _WorkspaceFileDiffScreenState
    extends ConsumerState<WorkspaceFileDiffScreen> {
  static final Logger _logger = Logger('WorkspaceFileDiffScreen');
  late Future<MobileWorkspaceFileDiff> _diff;
  bool _fullContext = false;

  @override
  void initState() {
    super.initState();
    _diff = _startDiff(fullContext: false);
  }

  Future<MobileWorkspaceFileDiff> _startDiff({required bool fullContext}) {
    final future = _loadDiff(fullContext: fullContext);
    // Observe immediate failure before FutureBuilder mounts.
    future.then<void>((_) {}, onError: (Object _, StackTrace _) {});
    return future;
  }

  Future<MobileWorkspaceFileDiff> _loadDiff({required bool fullContext}) async {
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      final area = widget.area;
      if (area != null && !client.supportsWorkspaceGitDiffArea) {
        throw StateError('Update the Host to view this exact change area.');
      }
      final result = area != null
          ? await client.diffWorkspaceFileArea(
              workspaceId: widget.workspaceId,
              relativePath: widget.relativePath,
              area: area,
              fullContext: fullContext,
            )
          : fullContext
          ? await client.diffWorkspaceFileFullContext(
              workspaceId: widget.workspaceId,
              relativePath: widget.relativePath,
            )
          : await client.diffWorkspaceFile(
              workspaceId: widget.workspaceId,
              relativePath: widget.relativePath,
            );
      if (result.relativePath != widget.relativePath ||
          result.fullContext != fullContext ||
          (area != null && result.area != area.name)) {
        throw StateError('Git diff identity or context mode changed.');
      }
      return result;
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not load mobile Git diff', error, stackTrace);
      rethrow;
    }
  }

  void _selectContext(bool fullContext) {
    setState(() {
      _fullContext = fullContext;
      _diff = _startDiff(fullContext: fullContext);
    });
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      title: Text(
        '${widget.area?.label ?? 'Changes'}: ${workspaceFileBaseName(widget.relativePath)}',
        overflow: TextOverflow.ellipsis,
      ),
      actions: [
        if (ref
                    .watch(hostConnectionControllerProvider(widget.hostId))
                    .value
                    ?.supportsWorkspaceGitFileCompare ==
                true &&
            isMobileGitFileHistoryPath(widget.relativePath))
          IconButton(
            tooltip: 'Compare With Branch',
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
            tooltip: 'View File History',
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
            tooltip: _fullContext ? 'Show patch context' : 'Show full file',
            icon: Icon(_fullContext ? Icons.unfold_less : Icons.unfold_more),
            onPressed: () => _selectContext(!_fullContext),
          ),
        IconButton(
          tooltip: 'Refresh diff',
          icon: const Icon(Icons.refresh),
          onPressed: () => _selectContext(_fullContext),
        ),
      ],
    ),
    body: SafeArea(
      child: FutureBuilder<MobileWorkspaceFileDiff>(
        future: _diff,
        builder: (context, snapshot) {
          if (snapshot.connectionState != ConnectionState.done) {
            return const Center(child: CircularProgressIndicator());
          }
          if (snapshot.hasError) {
            return Center(
              child: Text('Unable to load Git diff: ${snapshot.error}'),
            );
          }
          final diff = snapshot.data;
          if (diff == null) {
            return const Center(child: CircularProgressIndicator());
          }
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: 12,
                  vertical: 6,
                ),
                child: Text(
                  widget.area?.label ?? 'Combined diff · HEAD vs working tree',
                  style: Theme.of(context).textTheme.labelMedium,
                ),
              ),
              Expanded(
                child: MobileGitPatchView(
                  patch: diff.patch,
                  snapshot: diff,
                  truncated: diff.truncated,
                  fullContext: diff.fullContext,
                  emptyMessage: widget.area == null
                      ? 'No tracked changes from HEAD.'
                      : 'No ${widget.area!.name} changes for this file.',
                ),
              ),
            ],
          );
        },
      ),
    ),
  );
}
