import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:flutter/material.dart';

enum _Mode { history, blame }

/// Reads committed objects from the selected nested HEAD only.
class WorkspaceNestedGitFileScreen extends StatefulWidget {
  const WorkspaceNestedGitFileScreen({
    super.key,
    required this.anchor,
    required this.path,
    required this.client,
    required this.isCurrent,
  });
  final MobileNestedGitHistoryPage anchor;
  final String path;
  final MobileRuntimeClient client;
  final bool Function() isCurrent;

  @override
  State<WorkspaceNestedGitFileScreen> createState() =>
      _WorkspaceNestedGitFileScreenState();
}

class _WorkspaceNestedGitFileScreenState
    extends State<WorkspaceNestedGitFileScreen> {
  final _pages = <MobileNestedGitFileHistoryPage>[];
  final _lines = <MobileNestedGitBlameLine>[];
  final _seen = <String>{};
  _Mode _mode = _Mode.history;
  int? _next = 0;
  int? _totalLines;
  int _scanned = 0;
  int _epoch = 0;
  bool _busy = false;
  bool _retired = false;
  bool _truncated = false;
  String? _error;
  Timer? _guard;

  bool get _current => mounted && !_retired && widget.isCurrent();

  @override
  void initState() {
    super.initState();
    _guard = Timer.periodic(const Duration(milliseconds: 400), (_) {
      if (!mounted || _retired || widget.isCurrent()) return;
      setState(() {
        _retired = true;
        _epoch++;
        _pages.clear();
        _lines.clear();
        _seen.clear();
        _busy = false;
      });
      _guard?.cancel();
    });
    unawaited(_load());
  }

  @override
  void dispose() {
    _guard?.cancel();
    super.dispose();
  }

  void _switchMode(_Mode mode) {
    if (!_current || mode == _mode || _busy) return;
    setState(() {
      _epoch++;
      _mode = mode;
      _pages.clear();
      _lines.clear();
      _seen.clear();
      _next = 0;
      _totalLines = null;
      _scanned = 0;
      _truncated = false;
      _error = null;
    });
    unawaited(_load());
  }

  Future<void> _load() async {
    final offset = _next;
    if (!_current || _busy || offset == null) return;
    final epoch = _epoch;
    setState(() {
      _busy = true;
      _error = null;
    });
    bool current() => _current && epoch == _epoch;
    try {
      if (_mode == _Mode.history) {
        final page = await widget.client.loadNestedGitFileHistory(
          widget.anchor,
          widget.path,
          offset: offset,
        );
        if (!current()) return;
        if (!identical(page.anchor, widget.anchor) ||
            page.path != widget.path ||
            page.offset != offset ||
            page.items.any((item) => _seen.contains(item.commit.oid))) {
          throw const FormatException('Unexpected file history page.');
        }
        setState(() {
          _pages.add(page);
          _seen.addAll(page.items.map((item) => item.commit.oid));
          _scanned += page.scanned;
          _next = page.nextOffset;
          _truncated = page.truncated;
        });
      } else {
        final page = await widget.client.loadNestedGitBlame(
          widget.anchor,
          widget.path,
          offset: offset,
        );
        if (!current()) return;
        if (!identical(page.anchor, widget.anchor) ||
            page.path != widget.path ||
            page.offset != offset ||
            offset != _lines.length ||
            (_totalLines != null && page.totalLines != _totalLines)) {
          throw const FormatException('Unexpected blame page.');
        }
        setState(() {
          _lines.addAll(page.lines);
          _totalLines = page.totalLines;
          _next = page.nextOffset;
        });
      }
    } on Object {
      if (current()) {
        setState(() {
          _pages.clear();
          _lines.clear();
          _seen.clear();
          _next = null;
          _error = _mode == _Mode.blame
              ? 'Cannot inspect HEAD blame. The file may be absent, binary, oversized, or the repository changed.'
              : 'Cannot inspect file history. Return to Source Control and refresh.';
        });
      }
    } finally {
      if (current()) setState(() => _busy = false);
    }
  }

  Future<void> _openPatch(
    MobileNestedGitFileHistoryPage page,
    MobileNestedGitFileCommit item,
  ) async {
    if (!_current || _busy || !_pages.contains(page)) return;
    final epoch = _epoch;
    bool current() => _current && epoch == _epoch && _pages.contains(page);
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => _FileCommitPatchScreen(
          selection: MobileNestedGitRevisionSelection.fileCommit(page, item),
          path: widget.path,
          client: widget.client,
          isCurrent: current,
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final rows = [
      for (final page in _pages)
        for (final item in page.items) (page, item),
    ];
    return Scaffold(
      appBar: AppBar(title: const MobileText('File history / blame')),
      body: SafeArea(
        child: !_current
            ? const Center(
                child: MobileText(
                  'Repository scope changed. Return to Source Control.',
                ),
              )
            : Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Padding(
                    padding: const EdgeInsets.fromLTRB(12, 8, 12, 4),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          '/${widget.anchor.scope.gitRoot}/${widget.path}',
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                        Text(
                          'HEAD ${widget.anchor.scope.localBranches!.headOid!.substring(0, 12)}',
                        ),
                        Wrap(
                          spacing: 8,
                          children: [
                            ChoiceChip(
                              key: const ValueKey('nested-file-history-mode'),
                              label: const MobileText('File history'),
                              selected: _mode == _Mode.history,
                              onSelected: _busy
                                  ? null
                                  : (_) => _switchMode(_Mode.history),
                            ),
                            ChoiceChip(
                              key: const ValueKey('nested-file-blame-mode'),
                              label: const MobileText('HEAD blame'),
                              selected: _mode == _Mode.blame,
                              onSelected: _busy
                                  ? null
                                  : (_) => _switchMode(_Mode.blame),
                            ),
                          ],
                        ),
                        if (_mode == _Mode.history)
                          Text(
                            mobileText(
                              context,
                              'First-parent changes · {count} commits scanned',
                              {'count': _scanned},
                            ),
                          )
                        else
                          Text(
                            mobileText(
                              context,
                              'Committed text only · {count}/{total} lines',
                              {
                                'count': _lines.length,
                                'total': _totalLines ?? 0,
                              },
                            ),
                          ),
                      ],
                    ),
                  ),
                  if (_busy) const LinearProgressIndicator(),
                  Expanded(
                    child: _error != null
                        ? Center(
                            child: Padding(
                              padding: const EdgeInsets.all(16),
                              child: MobileText(_error!),
                            ),
                          )
                        : _mode == _Mode.history
                        ? rows.isEmpty && !_busy
                              ? Center(
                                  child: Text(
                                    _next == null
                                        ? mobileText(
                                            context,
                                            'No matching file changes.',
                                          )
                                        : mobileText(
                                            context,
                                            'No changes in this page. Load more commits.',
                                          ),
                                  ),
                                )
                              : ListView.builder(
                                  itemCount: rows.length,
                                  itemBuilder: (_, i) {
                                    final (page, item) = rows[i];
                                    return ListTile(
                                      key: ValueKey(
                                        'nested-file-commit-${item.commit.oid}',
                                      ),
                                      leading: const Icon(Icons.commit),
                                      title: Text(
                                        item.commit.summary.isEmpty
                                            ? mobileText(
                                                context,
                                                '(No commit message)',
                                              )
                                            : item.commit.summary,
                                        maxLines: 2,
                                        overflow: TextOverflow.ellipsis,
                                      ),
                                      subtitle: Text(
                                        '${mobileText(context, item.status)} · ${item.commit.oid.substring(0, 12)} · ${item.commit.author}',
                                        maxLines: 2,
                                        overflow: TextOverflow.ellipsis,
                                      ),
                                      trailing: const Icon(Icons.chevron_right),
                                      onTap: _busy
                                          ? null
                                          : () => _openPatch(page, item),
                                    );
                                  },
                                )
                        : _lines.isEmpty && !_busy
                        ? const Center(child: MobileText('No committed lines.'))
                        : ListView.builder(
                            itemCount: _lines.length,
                            itemBuilder: (_, i) {
                              final line = _lines[i];
                              return Padding(
                                key: ValueKey('nested-blame-line-${line.line}'),
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 12,
                                  vertical: 6,
                                ),
                                child: Column(
                                  crossAxisAlignment: CrossAxisAlignment.start,
                                  children: [
                                    Text(
                                      '${line.line} · ${line.commitId.substring(0, 12)} · ${line.author}',
                                      style: Theme.of(context)
                                          .textTheme
                                          .labelSmall,
                                      maxLines: 2,
                                      overflow: TextOverflow.ellipsis,
                                    ),
                                    Text(
                                      line.summary,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                    ),
                                    SelectableText(
                                      line.text +
                                          (line.textTruncated ? '…' : ''),
                                      style: const TextStyle(
                                        fontFamily: 'monospace',
                                      ),
                                    ),
                                    const Divider(),
                                  ],
                                ),
                              );
                            },
                          ),
                  ),
                  if (_truncated)
                    const Padding(
                      padding: EdgeInsets.all(8),
                      child: MobileText('First 2,000 commits only.'),
                    ),
                  if (_next != null && _next != 0)
                    Padding(
                      padding: const EdgeInsets.all(12),
                      child: OutlinedButton(
                        key: const ValueKey('nested-file-load-more'),
                        onPressed: _busy ? null : _load,
                        child: Text(
                          _mode == _Mode.history
                              ? mobileText(context, 'Load more commits')
                              : mobileText(context, 'Load more lines'),
                        ),
                      ),
                    ),
                ],
              ),
      ),
    );
  }
}

class _FileCommitPatchScreen extends StatefulWidget {
  const _FileCommitPatchScreen({
    required this.selection,
    required this.path,
    required this.client,
    required this.isCurrent,
  });
  final MobileNestedGitRevisionSelection selection;
  final String path;
  final MobileRuntimeClient client;
  final bool Function() isCurrent;

  @override
  State<_FileCommitPatchScreen> createState() => _FileCommitPatchScreenState();
}

class _FileCommitPatchScreenState extends State<_FileCommitPatchScreen> {
  Timer? _guard;
  bool _retired = false;
  bool _failed = false;
  MobileNestedGitRevisionPatch? _patch;
  bool get _current => mounted && !_retired && widget.isCurrent();

  @override
  void initState() {
    super.initState();
    _guard = Timer.periodic(const Duration(milliseconds: 400), (_) {
      if (!mounted || _retired || widget.isCurrent()) return;
      setState(() {
        _retired = true;
        _patch = null;
      });
      _guard?.cancel();
    });
    unawaited(_load());
  }

  @override
  void dispose() {
    _guard?.cancel();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final files = await widget.client.loadNestedGitRevision(widget.selection);
      if (!_current) return;
      if (!identical(files.selection, widget.selection) ||
          !files.items.any((item) => item.path == widget.path)) {
        throw const FormatException(
          'File was not in the bounded revision list.',
        );
      }
      final patch = await widget.client.loadNestedGitRevisionPatch(
        files,
        widget.path,
      );
      if (_current) setState(() => _patch = patch);
    } on Object {
      if (_current) setState(() => _failed = true);
    }
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      title: Text(widget.path, maxLines: 1, overflow: TextOverflow.ellipsis),
    ),
    body: SafeArea(
      child: !_current
          ? const Center(
              child: MobileText(
                'Repository scope changed. Return to Source Control.',
              ),
            )
          : _failed
          ? const Center(child: MobileText('Exact file patch is unavailable.'))
          : _patch == null
          ? const Center(child: CircularProgressIndicator())
          : MobileGitPatchView(
              patch: _patch!.patch,
              truncated: _patch!.truncated,
            ),
    ),
  );
}
