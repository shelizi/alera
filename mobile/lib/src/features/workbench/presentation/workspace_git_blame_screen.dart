import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_file_history_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class WorkspaceGitBlameScreen extends ConsumerStatefulWidget {
  const WorkspaceGitBlameScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.relativePath,
  });
  final String hostId;
  final String workspaceId;
  final String relativePath;

  @override
  ConsumerState<WorkspaceGitBlameScreen> createState() =>
      _WorkspaceGitBlameScreenState();
}

class _WorkspaceGitBlameScreenState
    extends ConsumerState<WorkspaceGitBlameScreen> {
  MobileRuntimeClient? _source;
  MobileGitBlameVersion _version = MobileGitBlameVersion.saved;
  MobileGitBlamePage? _page;
  bool _loading = true;
  bool _opening = false;
  int _generation = 0;
  String? _error;

  MobileRuntimeClient? _currentSource() {
    final state = ref.read(hostConnectionControllerProvider(widget.hostId));
    return state is AsyncData && !state.isLoading ? state.value : null;
  }

  bool _current(MobileRuntimeClient source, int generation) =>
      mounted &&
      _generation == generation &&
      identical(_source, source) &&
      identical(_currentSource(), source);

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _load(reset: true);
    });
  }

  @override
  void dispose() {
    _generation++;
    super.dispose();
  }

  Future<void> _load({required bool reset}) async {
    if (!reset && (_loading || _page?.nextCursor == null || _error != null)) {
      return;
    }
    final previous = reset ? null : _page;
    final version = _version;
    final generation = ++_generation;
    setState(() {
      _loading = true;
      _opening = false;
      _error = null;
      if (reset) _page = null;
    });
    try {
      final source = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!mounted ||
          generation != _generation ||
          !identical(_currentSource(), source)) {
        return;
      }
      if (!source.supportsWorkspaceGitBlame) {
        throw UnsupportedError('Host update required.');
      }
      if (!reset && !identical(_source, source)) {
        throw StateError('Host changed.');
      }
      _source = source;
      final next = await source.loadWorkspaceGitBlame(
        widget.workspaceId,
        relativePath: widget.relativePath,
        version: version,
        cursor: previous?.nextCursor,
      );
      if (!_current(source, generation)) return;
      if (next.workspaceId != widget.workspaceId ||
          next.relativePath != widget.relativePath ||
          next.version != version) {
        throw StateError('Blame scope changed.');
      }
      setState(() => _page = previous?.append(next) ?? next);
    } on Object {
      if (mounted && generation == _generation) {
        setState(
          () => _error = reset
              ? 'Unable to load blame. Check the selected file version and Host.'
              : 'File or HEAD changed, or the next page is unavailable. Refresh blame.',
        );
      }
    } finally {
      if (mounted && generation == _generation) {
        setState(() => _loading = false);
      }
    }
  }

  void _selectVersion(MobileGitBlameVersion version) {
    if (version == _version) return;
    setState(() => _version = version);
    _load(reset: true);
  }

  Future<void> _openCommit(MobileGitBlameLine line) async {
    final page = _page;
    final source = _source;
    final generation = _generation;
    if (_opening ||
        _loading ||
        _error != null ||
        source == null ||
        page == null ||
        !line.canOpenCommit ||
        !page.lines.contains(line) ||
        !_current(source, generation)) {
      return;
    }
    setState(() => _opening = true);
    try {
      final entry = await source.loadWorkspaceGitBlameCommit(page, line);
      if (!mounted ||
          !_current(source, generation) ||
          !identical(_page, page)) {
        return;
      }
      if (entry.commit.id != line.commitId || entry.changesAgainst.isEmpty) {
        throw StateError('Attribution commit changed.');
      }
      await Navigator.of(context).push<void>(
        MaterialPageRoute<void>(
          builder: (_) => WorkspaceGitFileHistoryCommitScreen(
            hostId: widget.hostId,
            workspaceId: widget.workspaceId,
            relativePath: line.originPath!,
            source: source,
            entry: entry,
          ),
        ),
      );
    } on Object {
      if (mounted && _current(source, generation)) {
        ScaffoldMessenger.of(context)
          ..clearSnackBars()
          ..showSnackBar(
            const SnackBar(
              content: MobileText(
                'Commit change unavailable. Refresh blame and try again.',
              ),
            ),
          );
      }
    } finally {
      if (mounted && generation == _generation) {
        setState(() => _opening = false);
      }
    }
  }

  String _date(int? seconds) {
    if (seconds == null || seconds == 0) {
      return mobileText(context, 'Unknown date');
    }
    final date = DateTime.fromMillisecondsSinceEpoch(
      seconds.clamp(-8640000000000, 8640000000000) * 1000,
      isUtc: true,
    ).toLocal();
    return '${date.year}-${date.month.toString().padLeft(2, '0')}-${date.day.toString().padLeft(2, '0')}';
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
        _page = null;
        _loading = false;
        _opening = false;
        _error = 'Host connection changed. Refresh blame.';
      }
    });
    final page = _page;
    final theme = Theme.of(context);
    return Scaffold(
      appBar: AppBar(
        title: Text(
          mobileText(context, 'Blame: {file}', {
            'file': workspaceFileBaseName(widget.relativePath),
          }),
          overflow: TextOverflow.ellipsis,
        ),
        actions: [
          IconButton(
            tooltip: mobileText(context, 'Refresh blame'),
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
              padding: const EdgeInsets.fromLTRB(12, 8, 12, 8),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    widget.relativePath,
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                  ),
                  const SizedBox(height: 8),
                  SizedBox(
                    width: double.infinity,
                    child: SegmentedButton<MobileGitBlameVersion>(
                      segments: const [
                        ButtonSegment(
                          value: MobileGitBlameVersion.saved,
                          label: MobileText('Saved file'),
                        ),
                        ButtonSegment(
                          value: MobileGitBlameVersion.head,
                          label: Text('HEAD'),
                        ),
                      ],
                      selected: {_version},
                      onSelectionChanged: (values) =>
                          _selectVersion(values.single),
                      showSelectedIcon: false,
                    ),
                  ),
                  const SizedBox(height: 4),
                  Text(
                    _version == MobileGitBlameVersion.saved
                        ? mobileText(
                            context,
                            'Saved content · uncommitted lines marked separately',
                          )
                        : mobileText(context, 'Committed content at HEAD'),
                    style: theme.textTheme.labelMedium,
                  ),
                  if (page != null)
                    Text(
                      mobileText(
                        context,
                        '{count} / {total} lines · HEAD {head}',
                        {
                          'count': page.lines.length,
                          'total': page.totalLines,
                          'head': page.headOid.substring(0, 8),
                        },
                      ),
                      style: theme.textTheme.labelMedium,
                    ),
                ],
              ),
            ),
            const Divider(height: 1),
            if (_loading || _opening)
              const LinearProgressIndicator(minHeight: 2),
            Expanded(
              child: page == null
                  ? Center(
                      child: Padding(
                        padding: const EdgeInsets.all(16),
                        child: _loading || connection.isLoading
                            ? const CircularProgressIndicator()
                            : Column(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  MobileText(_error ?? 'No blame available.'),
                                  TextButton(
                                    onPressed: () => _load(reset: true),
                                    child: const MobileText('Retry'),
                                  ),
                                ],
                              ),
                      ),
                    )
                  : ListView.builder(
                      itemCount: page.lines.length + 1,
                      itemBuilder: (context, index) {
                        if (index == page.lines.length) {
                          if (_error != null) {
                            return ListTile(
                              title: MobileText(_error!),
                              trailing: const Icon(Icons.refresh),
                              onTap: () => _load(reset: true),
                            );
                          }
                          if (page.nextCursor != null) {
                            return Padding(
                              padding: const EdgeInsets.all(12),
                              child: OutlinedButton.icon(
                                onPressed: _loading || _opening
                                    ? null
                                    : () => _load(reset: false),
                                icon: const Icon(Icons.expand_more),
                                label: const MobileText('Load more lines'),
                              ),
                            );
                          }
                          return ListTile(
                            title: Text(
                              page.lines.isEmpty
                                  ? mobileText(context, 'Empty file.')
                                  : mobileText(context, 'End of file'),
                            ),
                          );
                        }
                        final line = page.lines[index];
                        final canOpen =
                            line.canOpenCommit &&
                            !_loading &&
                            !_opening &&
                            _error == null;
                        return InkWell(
                          key: ValueKey('blame-line-${line.line}'),
                          onTap: canOpen ? () => _openCommit(line) : null,
                          child: Padding(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 12,
                              vertical: 8,
                            ),
                            child: Row(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                SizedBox(
                                  width: 40,
                                  child: Text(
                                    '${line.line}',
                                    style: theme.textTheme.labelMedium,
                                  ),
                                ),
                                Expanded(
                                  child: Column(
                                    crossAxisAlignment:
                                        CrossAxisAlignment.start,
                                    children: [
                                      Text(
                                        line.committed
                                            ? '${line.author?.isNotEmpty == true ? line.author : mobileText(context, 'Unknown author')} · ${line.commitId!.substring(0, 8)} · ${_date(line.timestamp)}'
                                            : mobileText(
                                                context,
                                                'Uncommitted changes',
                                              ),
                                        maxLines: 2,
                                        overflow: TextOverflow.ellipsis,
                                        style: theme.textTheme.labelMedium
                                            ?.copyWith(
                                              color: line.committed
                                                  ? theme.colorScheme.secondary
                                                  : theme.colorScheme.primary,
                                            ),
                                      ),
                                      if (line.committed &&
                                          line.summary?.isNotEmpty == true)
                                        Text(
                                          line.summary!,
                                          maxLines: 1,
                                          overflow: TextOverflow.ellipsis,
                                          style: theme.textTheme.labelSmall,
                                        ),
                                      if (line.originPath != null &&
                                          line.originPath !=
                                              widget.relativePath)
                                        Text(
                                          mobileText(
                                            context,
                                            'From {path}:{line}',
                                            {
                                              'path': line.originPath,
                                              'line': line.originLine,
                                            },
                                          ),
                                          maxLines: 1,
                                          overflow: TextOverflow.ellipsis,
                                          style: theme.textTheme.labelSmall,
                                        ),
                                      Text(
                                        line.text.isEmpty ? ' ' : line.text,
                                        style: const TextStyle(
                                          fontFamily: 'monospace',
                                          fontSize: 12,
                                        ),
                                      ),
                                      if (line.textTruncated)
                                        const MobileText(
                                          'Line preview truncated',
                                        ),
                                    ],
                                  ),
                                ),
                                if (line.canOpenCommit)
                                  const Padding(
                                    padding: EdgeInsets.only(left: 4),
                                    child: Icon(Icons.chevron_right, size: 18),
                                  ),
                              ],
                            ),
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
