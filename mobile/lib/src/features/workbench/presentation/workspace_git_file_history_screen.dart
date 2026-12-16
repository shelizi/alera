import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// The file-history list deliberately keeps actual commit parents, not graph
/// ancestry with unrelated commits removed. All actions are read-only.
class WorkspaceGitFileHistoryScreen extends ConsumerStatefulWidget {
  const WorkspaceGitFileHistoryScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.relativePath,
  });

  final String hostId;
  final String workspaceId;
  final String relativePath;

  @override
  ConsumerState<WorkspaceGitFileHistoryScreen> createState() =>
      _WorkspaceGitFileHistoryScreenState();
}

class _WorkspaceGitFileHistoryScreenState
    extends ConsumerState<WorkspaceGitFileHistoryScreen> {
  static final _logger = Logger('WorkspaceGitFileHistoryScreen');
  MobileRuntimeClient? _source;
  MobileGitFileHistoryPage? _page;
  bool _loading = false;
  bool _opening = false;
  int _generation = 0;
  String? _error;

  MobileRuntimeClient? _currentSource() {
    final state = ref.read(hostConnectionControllerProvider(widget.hostId));
    return state is AsyncData && !state.isLoading ? state.value : null;
  }

  bool _isCurrent(MobileRuntimeClient source, int generation) =>
      mounted &&
      _generation == generation &&
      identical(source, _source) &&
      identical(source, _currentSource());

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) unawaited(_load(reset: true));
    });
  }

  @override
  void dispose() {
    _generation++;
    super.dispose();
  }

  Future<void> _load({required bool reset}) async {
    if (!reset && (_loading || _page?.nextCursor == null)) return;
    final previous = reset ? null : _page;
    final generation = ++_generation;
    setState(() {
      _loading = true;
      _error = null;
      if (reset) _page = null;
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
      if (!source.supportsWorkspaceGitFileHistory) {
        throw UnsupportedError('Update the paired Host to view file history.');
      }
      if (!reset && !identical(_source, source)) {
        throw StateError('Host connection changed. Refresh history.');
      }
      _source = source;
      final next = await source.loadWorkspaceGitFileHistory(
        widget.workspaceId,
        relativePath: widget.relativePath,
        cursor: previous?.nextCursor,
      );
      if (!_isCurrent(source, generation)) return;
      if (next.workspaceId != widget.workspaceId ||
          next.relativePath != widget.relativePath) {
        throw StateError('File history identity changed.');
      }
      final combined = previous?.append(next) ?? next;
      setState(() => _page = combined);
    } on Object catch (error, trace) {
      _logger.warning('File history unavailable', error, trace);
      if (mounted && _generation == generation) {
        setState(
          () => _error = reset
              ? 'Unable to load file history. Check the Host and retry.'
              : 'History changed or the next page is unavailable. Refresh to review the file again.',
        );
      }
    } finally {
      if (mounted && _generation == generation) {
        setState(() => _loading = false);
      }
    }
  }

  Future<void> _openEntry(MobileGitFileHistoryEntry entry) async {
    final page = _page;
    final source = _source;
    final generation = _generation;
    if (_opening ||
        _loading ||
        _error != null ||
        page == null ||
        source == null ||
        !_isCurrent(source, generation) ||
        !page.commits.contains(entry)) {
      return;
    }
    _opening = true;
    try {
      await Navigator.of(context).push<void>(
        MaterialPageRoute<void>(
          builder: (_) => WorkspaceGitFileHistoryCommitScreen(
            hostId: widget.hostId,
            workspaceId: widget.workspaceId,
            relativePath: widget.relativePath,
            source: source,
            entry: entry,
          ),
        ),
      );
    } finally {
      _opening = false;
    }
  }

  @override
  Widget build(BuildContext context) {
    final provider = hostConnectionControllerProvider(widget.hostId);
    final connection = ref.watch(provider);
    ref.listen(provider, (before, after) {
      final next = after is AsyncData && !after.isLoading ? after.value : null;
      if (next == null || (_source != null && !identical(next, _source))) {
        _generation++;
        _source = null;
        _page = null;
        _loading = false;
        _error = 'Host connection changed. Refresh history.';
      }
      if (next != null && _source == null && !_loading) {
        unawaited(_load(reset: true));
      }
    });
    final page = _page;
    final available =
        connection is AsyncData &&
        !connection.isLoading &&
        identical(connection.value, _source);
    return Scaffold(
      appBar: AppBar(
        title: Text(
          mobileText(context, 'History: {file}', {
            'file': workspaceFileBaseName(widget.relativePath),
          }),
          overflow: TextOverflow.ellipsis,
        ),
        actions: [
          IconButton(
            tooltip: mobileText(context, 'Refresh file history'),
            onPressed: _loading ? null : () => _load(reset: true),
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(12, 8, 12, 6),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    widget.relativePath,
                    maxLines: 3,
                    overflow: TextOverflow.ellipsis,
                  ),
                  Text(
                    mobileText(
                      context,
                      'All branches · exact path · read-only',
                    ),
                    style: Theme.of(context).textTheme.labelMedium,
                  ),
                ],
              ),
            ),
            const Divider(height: 1),
            if (_loading) const LinearProgressIndicator(minHeight: 2),
            Expanded(
              child: page == null || !available
                  ? Center(
                      child: Padding(
                        padding: const EdgeInsets.all(16),
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            if (_loading || connection.isLoading)
                              const CircularProgressIndicator()
                            else ...[
                              MobileText(_error ?? 'File history unavailable.'),
                              TextButton(
                                onPressed: () => _load(reset: true),
                                child: const MobileText('Retry'),
                              ),
                            ],
                          ],
                        ),
                      ),
                    )
                  : ListView.builder(
                      itemCount: page.commits.length + 1,
                      itemBuilder: (context, index) {
                        if (index < page.commits.length) {
                          final entry = page.commits[index];
                          final commit = entry.commit;
                          final date = DateTime.fromMillisecondsSinceEpoch(
                            commit.timestamp.clamp(
                                  -8640000000000,
                                  8640000000000,
                                ) *
                                1000,
                            isUtc: true,
                          ).toLocal();
                          final stamp =
                              '${date.year}-${date.month.toString().padLeft(2, '0')}-${date.day.toString().padLeft(2, '0')}';
                          return ListTile(
                            key: ValueKey(commit.id),
                            title: Text(
                              commit.summary.isEmpty
                                  ? mobileText(context, '(No commit message)')
                                  : commit.summary,
                              maxLines: 3,
                              overflow: TextOverflow.ellipsis,
                            ),
                            subtitle: Text(
                              '${commit.id.substring(0, 8)} · ${commit.author}\n$stamp${commit.parents.length > 1 ? ' · ${mobileText(context, 'Merge')}' : ''}',
                            ),
                            trailing: const Icon(Icons.chevron_right),
                            enabled: !_loading && _error == null,
                            onTap: () => _openEntry(entry),
                          );
                        }
                        if (_error != null) {
                          return ListTile(
                            title: MobileText(_error!),
                            trailing: const Icon(Icons.refresh),
                            onTap: () => _load(reset: true),
                          );
                        }
                        if (page.limitReason != null) {
                          return ListTile(
                            title: Text(
                              page.limitReason == 'scan'
                                  ? mobileText(
                                      context,
                                      'Search limit reached (20,000 commits). History may be incomplete.',
                                    )
                                  : mobileText(
                                      context,
                                      'Mobile limit reached (1,000 matching commits).',
                                    ),
                            ),
                          );
                        }
                        if (page.nextCursor != null) {
                          return Padding(
                            padding: const EdgeInsets.all(12),
                            child: OutlinedButton.icon(
                              onPressed: _loading
                                  ? null
                                  : () => _load(reset: false),
                              icon: const Icon(Icons.expand_more),
                              label: const MobileText('Load more history'),
                            ),
                          );
                        }
                        if (page.commits.isEmpty) {
                          return const ListTile(
                            title: MobileText('No commits for this file path.'),
                          );
                        }
                        return ListTile(
                          title: Text(
                            mobileText(context, '{count} matching commits', {
                              'count': page.commits.length,
                            }),
                          ),
                        );
                      },
                    ),
            ),
          ],
        ),
      ),
    );
  }
}

class WorkspaceGitFileHistoryCommitScreen extends ConsumerStatefulWidget {
  const WorkspaceGitFileHistoryCommitScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.relativePath,
    required this.source,
    required this.entry,
  });

  final String hostId;
  final String workspaceId;
  final String relativePath;
  final MobileRuntimeClient source;
  final MobileGitFileHistoryEntry entry;

  @override
  ConsumerState<WorkspaceGitFileHistoryCommitScreen> createState() =>
      _FileHistoryCommitScreenState();
}

class _FileHistoryCommitScreenState
    extends ConsumerState<WorkspaceGitFileHistoryCommitScreen> {
  late String? _parent = widget.entry.changesAgainst.first;
  late Future<MobileWorkspaceGitRevisionPatch> _patch;

  bool _current() {
    final state = ref.read(hostConnectionControllerProvider(widget.hostId));
    return mounted &&
        state is AsyncData &&
        !state.isLoading &&
        identical(state.value, widget.source);
  }

  @override
  void initState() {
    super.initState();
    _patch = _load();
  }

  Future<MobileWorkspaceGitRevisionPatch> _load() {
    final parent = _parent;
    final result = () async {
      if (!_current()) throw StateError('Host connection changed.');
      final patch = await widget.source.loadWorkspaceGitFileHistoryPatch(
        workspaceId: widget.workspaceId,
        relativePath: widget.relativePath,
        baseCommit: parent,
        targetCommit: widget.entry.commit.id,
      );
      if (!_current() ||
          patch.relativePath != widget.relativePath ||
          patch.targetCommit != widget.entry.commit.id ||
          patch.baseCommit != parent ||
          !patch.includeBranches ||
          patch.fullContext ||
          patch.selectedTag != null) {
        throw StateError('File patch identity changed.');
      }
      return patch;
    }();
    result.then<void>((_) {}, onError: (Object _, StackTrace _) {});
    return result;
  }

  void _selectParent(String? parent) {
    if (!_current() || !widget.entry.changesAgainst.contains(parent)) return;
    setState(() {
      _parent = parent;
      _patch = _load();
    });
  }

  @override
  Widget build(BuildContext context) {
    final state = ref.watch(hostConnectionControllerProvider(widget.hostId));
    final valid =
        state is AsyncData &&
        !state.isLoading &&
        identical(state.value, widget.source);
    final commit = widget.entry.commit;
    return Scaffold(
      appBar: AppBar(
        title: Text(
          mobileText(context, 'File change · {id}', {
            'id': commit.id.substring(0, 8),
          }),
        ),
        actions: [
          IconButton(
            tooltip: mobileText(context, 'Copy commit SHA'),
            icon: const Icon(Icons.copy),
            onPressed: valid
                ? () => Clipboard.setData(ClipboardData(text: commit.id))
                : null,
          ),
        ],
      ),
      body: SafeArea(
        child: valid
            ? Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  ExpansionTile(
                    title: Text(
                      commit.summary.isEmpty
                          ? mobileText(context, '(No commit message)')
                          : commit.summary,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                    subtitle: Text(
                      commit.author,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                    children: [
                      Padding(
                        padding: const EdgeInsets.all(12),
                        child: SelectableText(
                          '${commit.id}\n\n${commit.message}',
                        ),
                      ),
                    ],
                  ),
                  if (widget.entry.changesAgainst.length > 1)
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 12),
                      child: DropdownButton<String>(
                        isExpanded: true,
                        value: _parent!,
                        items: [
                          for (final parent in widget.entry.changesAgainst)
                            DropdownMenuItem(
                              value: parent!,
                              child: Text(
                                mobileText(
                                  context,
                                  'Compare parent {index} · {id}',
                                  {
                                    'index': commit.parents.indexOf(parent) + 1,
                                    'id': parent.substring(0, 8),
                                  },
                                ),
                              ),
                            ),
                        ],
                        onChanged: (parent) {
                          if (parent != null) _selectParent(parent);
                        },
                      ),
                    )
                  else
                    Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 12,
                        vertical: 6,
                      ),
                      child: Text(
                        _parent == null
                            ? mobileText(context, 'Root commit · new file')
                            : mobileText(
                                context,
                                'Compared with parent {index} · {id}',
                                {
                                  'index': commit.parents.indexOf(_parent!) + 1,
                                  'id': _parent!.substring(0, 8),
                                },
                              ),
                      ),
                    ),
                  const Divider(height: 1),
                  Expanded(
                    child: FutureBuilder<MobileWorkspaceGitRevisionPatch>(
                      future: _patch,
                      builder: (context, snapshot) {
                        if (snapshot.connectionState != ConnectionState.done) {
                          return const Center(
                            child: CircularProgressIndicator(),
                          );
                        }
                        if (snapshot.hasError || snapshot.data == null) {
                          return Center(
                            child: Column(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                const MobileText(
                                  'Unable to load this file revision.',
                                ),
                                TextButton(
                                  onPressed: () => _selectParent(_parent),
                                  child: const MobileText('Retry'),
                                ),
                              ],
                            ),
                          );
                        }
                        final patch = snapshot.data!;
                        return MobileGitPatchView(
                          key: ValueKey(_parent ?? 'root'),
                          patch: patch.patch,
                          truncated: patch.truncated,
                        );
                      },
                    ),
                  ),
                ],
              )
            : const Center(
                child: MobileText(
                  'Host connection changed. Return to file history.',
                ),
              ),
      ),
    );
  }
}
