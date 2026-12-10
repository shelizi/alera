import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_read_cache.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Shared read-only patch pane. Scope/connection changes replace the entire
/// state; a same-scope refresh retains the viewer until the Host answers.
class MobileWorkingTreePatchPane extends ConsumerStatefulWidget {
  const MobileWorkingTreePatchPane({
    super.key,
    required this.client,
    required this.hostId,
    required this.workspaceId,
    required this.relativePath,
    required this.area,
    required this.fullContext,
    required this.refreshEpoch,
    this.catalogUpdating = false,
    this.visitScope,
    required this.emptyMessage,
    required this.errorPrefix,
  });

  final MobileRuntimeClient client;
  final String hostId;
  final String workspaceId;
  final String relativePath;
  final MobileGitDiffArea? area;
  final bool fullContext;
  final int refreshEpoch;
  final bool catalogUpdating;
  final Object? visitScope;
  final String emptyMessage;
  final String errorPrefix;

  MobileGitReadKey get readKey => (
    host: hostId,
    workspace: workspaceId,
    view: 'workingTreePatch',
    perspective: (relativePath, area, fullContext),
  );

  MobileGitReadKey get viewportKey => (
    host: hostId,
    workspace: workspaceId,
    view: 'workingTreeViewport',
    perspective: (readKey.perspective, visitScope),
  );

  @override
  ConsumerState<MobileWorkingTreePatchPane> createState() => _PaneState();
}

class _PaneState extends ConsumerState<MobileWorkingTreePatchPane> {
  late final _cache = ref.read(mobileGitReadCacheProvider);
  late Future<MobileWorkspaceFileDiff> _read;
  MobileWorkspaceFileDiff? _initial;
  MobileGitPatchViewport? _viewport;

  @override
  void initState() {
    super.initState();
    _start(initial: true);
  }

  @override
  void didUpdateWidget(covariant MobileWorkingTreePatchPane oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.readKey != widget.readKey ||
        oldWidget.viewportKey != widget.viewportKey ||
        !identical(oldWidget.client, widget.client)) {
      _start(initial: true);
    } else if (oldWidget.refreshEpoch != widget.refreshEpoch) {
      _start(initial: false);
    }
  }

  void _start({required bool initial}) {
    final key = widget.readKey;
    final client = widget.client;
    final path = widget.relativePath;
    final area = widget.area;
    final fullContext = widget.fullContext;
    _initial = _cache.peek<MobileWorkspaceFileDiff>(key, client);
    _viewport = _cache.peek<MobileGitPatchViewport>(widget.viewportKey, client);
    _read = _cache.load(
      key,
      client,
      () async {
        if (area != null && !client.supportsWorkspaceGitDiffArea) {
          throw StateError('Update the Host to view this exact change area.');
        }
        final result = area != null
            ? await client.diffWorkspaceFileArea(
                workspaceId: key.workspace,
                relativePath: path,
                area: area,
                fullContext: fullContext,
              )
            : fullContext
            ? await client.diffWorkspaceFileFullContext(
                workspaceId: key.workspace,
                relativePath: path,
              )
            : await client.diffWorkspaceFile(
                workspaceId: key.workspace,
                relativePath: path,
              );
        if (result.relativePath != path ||
            result.area != area?.name ||
            result.fullContext != fullContext) {
          throw StateError(
            'Git patch does not match the selected file and area.',
          );
        }
        return result;
      },
      joinInitial: initial,
      discardOnError: true,
    );
    // Observe a synchronous failure before FutureBuilder subscribes.
    _read.then<void>((_) {}, onError: (Object _, StackTrace _) {});
  }

  @override
  Widget build(BuildContext context) => FutureBuilder<MobileWorkspaceFileDiff>(
    key: ValueKey((widget.viewportKey, widget.client)),
    future: _read,
    initialData: _initial,
    builder: (context, snapshot) {
      final waiting = snapshot.connectionState != ConnectionState.done;
      if (!waiting && snapshot.hasError) {
        return Center(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                '${widget.errorPrefix}: ${snapshot.error}',
                textAlign: TextAlign.center,
              ),
              TextButton.icon(
                icon: const Icon(Icons.refresh),
                label: const Text('Retry'),
                onPressed: () => setState(() => _start(initial: false)),
              ),
            ],
          ),
        );
      }
      final diff = snapshot.data;
      if (diff == null) return const Center(child: CircularProgressIndicator());
      return Column(
        children: [
          if (waiting) ...[
            const LinearProgressIndicator(minHeight: 2),
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 4),
              child: Text(
                'Showing cached diff · Updating…',
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
          ],
          Expanded(
            key: const ValueKey('working-tree-patch-content'),
            child: MobileGitPatchView(
              patch: diff.patch,
              snapshot: diff,
              initialViewport: _viewport,
              onViewportChanged: (viewport) =>
                  _cache.remember(widget.viewportKey, widget.client, viewport),
              truncated: diff.truncated,
              fullContext: diff.fullContext,
              emptyMessage: widget.emptyMessage,
              revalidating: waiting || widget.catalogUpdating,
            ),
          ),
        ],
      );
    },
  );
}
