import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Direct Classic "Compare With Latest Git Revision" action, with no branch
/// picker. A context toggle retains the observed HEAD and file revision;
/// an explicit refresh resolves the latest version again.
class WorkspaceGitFileLatestScreen extends ConsumerStatefulWidget {
  const WorkspaceGitFileLatestScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.relativePath,
  });

  final String hostId;
  final String workspaceId;
  final String relativePath;

  @override
  ConsumerState<WorkspaceGitFileLatestScreen> createState() =>
      _WorkspaceGitFileLatestScreenState();
}

class _WorkspaceGitFileLatestScreenState
    extends ConsumerState<WorkspaceGitFileLatestScreen> {
  MobileRuntimeClient? _source;
  MobileGitFileLatestComparison? _result;
  bool _fullContext = false;
  bool _busy = true;
  String? _error;
  int _generation = 0;

  MobileRuntimeClient? _currentSource() {
    final state = ref.read(hostConnectionControllerProvider(widget.hostId));
    return state is AsyncData && !state.isLoading ? state.value : null;
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _load();
    });
  }

  @override
  void dispose() {
    _generation++;
    super.dispose();
  }

  Future<void> _load({bool? fullContext}) async {
    final expected = fullContext == null ? null : _result;
    final previousSource = _source;
    final full = fullContext ?? _fullContext;
    if (fullContext != null && (expected == null || previousSource == null)) {
      return;
    }
    final generation = ++_generation;
    setState(() {
      _busy = true;
      _error = null;
      _result = null;
      _fullContext = full;
    });
    try {
      final source = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!mounted ||
          generation != _generation ||
          !identical(source, _currentSource())) {
        return;
      }
      if (!source.supportsWorkspaceGitFileLatest ||
          (expected != null && !identical(previousSource, source))) {
        throw StateError('Host changed or does not support latest revision.');
      }
      _source = source;
      final result = await source.compareWorkspaceGitFileLatest(
        widget.workspaceId,
        relativePath: widget.relativePath,
        fullContext: full,
        expected: expected,
      );
      if (!mounted ||
          generation != _generation ||
          !identical(source, _currentSource())) {
        return;
      }
      if (result.workspaceId != widget.workspaceId ||
          result.relativePath != widget.relativePath ||
          result.diff.fullContext != full ||
          (expected != null &&
              (result.instanceId != expected.instanceId ||
                  result.headOid != expected.headOid ||
                  result.revisionOid != expected.revisionOid))) {
        throw StateError('Latest revision identity changed.');
      }
      setState(() => _result = result);
    } on Object {
      if (mounted && generation == _generation) {
        setState(
          () => _error = 'Latest revision unavailable. The file may have no revision at HEAD, the Host may have changed, or the file is not supported. Refresh to compare again.',
        );
      }
    } finally {
      if (mounted && generation == _generation) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final provider = hostConnectionControllerProvider(widget.hostId);
    final connection = ref.watch(provider);
    ref.listen(provider, (_, next) {
      final client = next is AsyncData && !next.isLoading ? next.value : null;
      if (_source != null && !identical(client, _source)) {
        _generation++;
        _source = null;
        _result = null;
        _busy = false;
        _error = 'Host connection changed. Refresh latest revision.';
      }
    });
    final result = _result;
    final theme = Theme.of(context);
    return Scaffold(
      appBar: AppBar(
        title: Text(
          mobileText(context, 'Latest: {file}', {
            'file': workspaceFileBaseName(widget.relativePath),
          }),
          overflow: TextOverflow.ellipsis,
        ),
        actions: [
          IconButton(
            tooltip: _fullContext
                ? mobileText(context, 'Show patch context')
                : mobileText(context, 'Show full file'),
            onPressed: _busy || result == null
                ? null
                : () => _load(fullContext: !_fullContext),
            icon: Icon(_fullContext ? Icons.unfold_less : Icons.unfold_more),
          ),
          IconButton(
            tooltip: mobileText(context, 'Refresh latest revision'),
            onPressed: _busy ? null : () => _load(),
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(12, 8, 12, 8),
              child: Text(
                widget.relativePath,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
              ),
            ),
            if (_busy || connection.isLoading)
              const LinearProgressIndicator(minHeight: 2),
            Expanded(
              child: result == null
                  ? Center(
                      child: Padding(
                        padding: const EdgeInsets.all(16),
                        child: _busy || connection.isLoading
                            ? const CircularProgressIndicator()
                            : Column(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  MobileText(
                                    _error ?? 'Latest revision unavailable.',
                                  ),
                                  TextButton(
                                    onPressed: () => _load(),
                                    child: const MobileText('Retry'),
                                  ),
                                ],
                              ),
                      ),
                    )
                  : Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        Padding(
                          padding: const EdgeInsets.fromLTRB(12, 0, 12, 8),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                result.revisionSubject.isEmpty
                                    ? mobileText(context, '(No commit message)')
                                    : result.revisionSubject,
                                maxLines: 2,
                                overflow: TextOverflow.ellipsis,
                              ),
                              Row(
                                children: [
                                  Expanded(
                                    child: Text(
                                      mobileText(
                                        context,
                                        'Revision {revision} · HEAD {head}',
                                        {
                                          'revision': result.revisionOid
                                              .substring(0, 8),
                                          'head': result.headOid.substring(
                                            0,
                                            8,
                                          ),
                                        },
                                      ),
                                      style: theme.textTheme.labelMedium,
                                    ),
                                  ),
                                  IconButton(
                                    tooltip: mobileText(
                                      context,
                                      'Copy revision SHA',
                                    ),
                                    icon: const Icon(Icons.copy, size: 18),
                                    onPressed: () => Clipboard.setData(
                                      ClipboardData(text: result.revisionOid),
                                    ),
                                  ),
                                ],
                              ),
                              Text(
                                result.diff.status.label,
                                style: theme.textTheme.labelLarge,
                              ),
                              const MobileText(
                                '− Latest revision   + Saved working file',
                              ),
                            ],
                          ),
                        ),
                        const Divider(height: 1),
                        Expanded(
                          child: MobileGitPatchView(
                            key: ValueKey((result.revisionOid, _fullContext)),
                            patch: result.diff.patch,
                            truncated: result.diff.truncated,
                            fullContext: result.diff.fullContext,
                            emptyMessage: result.diff.status.label,
                          ),
                        ),
                      ],
                    ),
            ),
          ],
        ),
      ),
    );
  }
}
