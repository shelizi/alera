import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_content_groups.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_replace_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

typedef MobileReplaceSnapshotReader =
    Future<MobileWorkspaceTextPreview> Function(String path);

/// Select search matches, review immutable plans, then explicitly apply them.
class WorkspaceReplacePreviewScreen extends StatefulWidget {
  const WorkspaceReplacePreviewScreen({
    super.key,
    required this.hits,
    required this.read,
    required this.partialSearch,
    this.write,
    this.regexSearch = false,
    this.onWriteAttempted,
  });

  final List<MobileWorkspaceContentHit> hits;
  final MobileReplaceSnapshotReader read;
  final bool partialSearch;
  final bool regexSearch;
  final MobileReplaceFileWriter? write;
  final VoidCallback? onWriteAttempted;

  @override
  State<WorkspaceReplacePreviewScreen> createState() =>
      _WorkspaceReplacePreviewScreenState();
}

class _WorkspaceReplacePreviewScreenState
    extends State<WorkspaceReplacePreviewScreen> {
  final _replacement = TextEditingController();
  late final bool _captureAvailable =
      widget.regexSearch && widget.hits.every((hit) => hit.captures != null);
  late bool _expandCaptures = _captureAvailable;
  final _scroll = ScrollController();
  final _selected = <int>{};
  final _counts = <String, int>{};
  final _expanded = <String>{};
  late final _hits = List<MobileWorkspaceContentHit>.unmodifiable(widget.hits);
  late final _groups = MobileContentGroups(_hits);
  late final Map<String, List<int>> _byPath = _groupIndexes();
  late List<MobileContentResultRow> _rows = _groups.rows(
    tree: false,
    isCollapsed: (key) => !_expanded.contains(key),
  );
  MobileWorkspaceReplacePreview? _preview;
  bool _working = false;
  bool _cancelled = false;
  int _generation = 0;
  int _completed = 0;
  String? _error;
  bool _applying = false;
  bool _confirming = false;
  bool _stopWrites = false;
  List<MobileReplaceWriteOutcome>? _outcomes;
  List<MobileReplaceWriteOutcome>? _undoOutcomes;
  bool _undoing = false;
  int _writeCompleted = 0;
  int get _savedCount =>
      _outcomes
          ?.where((outcome) => outcome.status == MobileReplaceWriteStatus.saved)
          .length ??
      0;
  int get _writeTotal => _undoing
      ? _savedCount
      : _preview?.files.where((f) => f.changedCount > 0).length ?? 0;

  Map<String, List<int>> _groupIndexes() {
    final grouped = <String, List<int>>{};
    for (var i = 0; i < _hits.length; i++) {
      grouped.putIfAbsent(_hits[i].relativePath, () => []).add(i);
    }
    return grouped;
  }

  @override
  void dispose() {
    _generation++;
    _replacement.dispose();
    _scroll.dispose();
    super.dispose();
  }

  void _setSelected(int index, bool selected) {
    final path = _hits[index].relativePath;
    if (selected && _selected.add(index)) {
      _counts[path] = (_counts[path] ?? 0) + 1;
    } else if (!selected && _selected.remove(index)) {
      final count = _counts[path]! - 1;
      if (count == 0) {
        _counts.remove(path);
      } else {
        _counts[path] = count;
      }
    }
  }

  bool get _valid =>
      _selected.isNotEmpty &&
      _counts.length <= maxMobileReplacePreviewFiles &&
      _selected.length <= maxMobileReplacePreviewMatches &&
      validMobileReplaceLiteral(_replacement.text);

  Future<void> _prepare() async {
    if (_working || !_valid) return;
    FocusScope.of(context).unfocus();
    final generation = ++_generation;
    final hits = <MobileWorkspaceContentHit>[
      for (var i = 0; i < _hits.length; i++)
        if (_selected.contains(i)) _hits[i],
    ];
    final replacement = _replacement.text;
    bool current() => mounted && generation == _generation;
    setState(() {
      _working = true;
      _cancelled = false;
      _completed = 0;
      _error = null;
    });
    try {
      final result = await prepareMobileWorkspaceReplacePreview(
        hits: hits,
        replacement: replacement,
        expandCaptures: _expandCaptures,
        read: widget.read,
        isCurrent: current,
        progress: (completed, _) {
          if (current()) setState(() => _completed = completed);
        },
      );
      if (!current() || result == null) return;
      if (_scroll.hasClients) _scroll.jumpTo(0);
      setState(() => _preview = result);
    } on Object {
      if (current()) {
        setState(
          () => _error = mobileText(context, 'Could not prepare replacements.'),
        );
      }
    } finally {
      if (mounted) setState(() => _working = false);
    }
  }

  void _cancel() {
    _generation++;
    setState(() => _cancelled = true);
  }

  Future<void> _apply() async {
    final preview = _preview;
    final writer = widget.write;
    if (preview == null ||
        writer == null ||
        preview.changedCount == 0 ||
        _applying ||
        _confirming ||
        _outcomes != null) {
      return;
    }
    _confirming = true;
    bool? confirmed;
    try {
      confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: const MobileText('Apply verified replacements?'),
          content: Text(
            mobileText(
              context,
              'Write {count} changes in {total} files. Files changed since preview will be skipped. {issues} unverified files are excluded. Cancellation stops after the current file; saved files are not rolled back.',
              {
                'count': preview.changedCount,
                'total': _writeTotal,
                'issues': preview.issues.length,
              },
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: const MobileText('Apply'),
            ),
          ],
        ),
      );
    } finally {
      _confirming = false;
    }
    if (!mounted || confirmed != true || !identical(preview, _preview)) return;
    setState(() {
      _applying = true;
      _stopWrites = false;
      _writeCompleted = 0;
      _error = null;
    });
    try {
      final outcomes = await applyMobileWorkspaceReplacement(
        preview: preview,
        write: (file) {
          widget.onWriteAttempted?.call();
          return writer(file);
        },
        shouldContinue: () => mounted && !_stopWrites,
        progress: (_) {
          if (mounted) setState(() => _writeCompleted++);
        },
      );
      if (mounted) setState(() => _outcomes = outcomes);
    } on FormatException catch (_) {
      if (mounted) {
        setState(
          () => _error = mobileText(
            context,
            'Could not write replacement files.',
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _applying = false);
    }
  }

  Future<void> _undo() async {
    final applied = _outcomes;
    final writer = widget.write;
    if (applied == null ||
        writer == null ||
        _savedCount == 0 ||
        _applying ||
        _confirming ||
        _undoOutcomes != null) {
      return;
    }
    _confirming = true;
    bool? confirmed;
    try {
      confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: const MobileText('Undo saved replacements?'),
          content: Text(
            mobileText(
              context,
              'Restore {count} confirmed saved files. Files edited since replacement are skipped. Unconfirmed writes are not undone. Cancel stops after the current restore.',
              {'count': _savedCount},
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: const MobileText('Undo'),
            ),
          ],
        ),
      );
    } finally {
      _confirming = false;
    }
    if (!mounted || confirmed != true || !identical(applied, _outcomes)) {
      return;
    }
    setState(() {
      _applying = true;
      _undoing = true;
      _stopWrites = false;
      _writeCompleted = 0;
      _error = null;
    });
    try {
      final outcomes = await undoMobileWorkspaceReplacement(
        applied: applied,
        write: (file) {
          widget.onWriteAttempted?.call();
          return writer(file);
        },
        shouldContinue: () => mounted && !_stopWrites,
        progress: (_) {
          if (mounted) setState(() => _writeCompleted++);
        },
      );
      if (mounted) setState(() => _undoOutcomes = outcomes);
    } on FormatException catch (_) {
      if (mounted) {
        setState(
          () => _error = mobileText(context, 'Could not restore saved files.'),
        );
      }
    } finally {
      if (mounted) {
        setState(() {
          _applying = false;
          _undoing = false;
        });
      }
    }
  }

  String _outcomeLabel(MobileReplaceWriteStatus status) => switch (status) {
    MobileReplaceWriteStatus.saved => mobileText(context, 'Saved'),
    MobileReplaceWriteStatus.conflict => mobileText(
      context,
      'Conflict — file changed, skipped',
    ),
    MobileReplaceWriteStatus.unconfirmed => mobileText(
      context,
      'Write unconfirmed — search again before retrying',
    ),
    MobileReplaceWriteStatus.notAttempted => mobileText(
      context,
      'Not attempted',
    ),
  };

  Widget _writeSummary() {
    final outcomes = _outcomes!;
    int count(MobileReplaceWriteStatus status) =>
        outcomes.where((item) => item.status == status).length;
    return Text(
      '${mobileText(context, '{saved} saved · {conflicts} conflicts · {unconfirmed} unconfirmed · {notAttempted} not attempted.', {'saved': count(MobileReplaceWriteStatus.saved), 'conflicts': count(MobileReplaceWriteStatus.conflict), 'unconfirmed': count(MobileReplaceWriteStatus.unconfirmed), 'notAttempted': count(MobileReplaceWriteStatus.notAttempted)})} ${mobileText(context, 'Return to search for fresh results.')}',
      key: const ValueKey('workspace-replace-write-summary'),
    );
  }

  Widget _undoSummary() {
    final outcomes = _undoOutcomes!;
    int count(MobileReplaceWriteStatus status) =>
        outcomes.where((item) => item.status == status).length;
    return Text(
      mobileText(
        context,
        '{restored} restored · {conflicts} conflicts · {unconfirmed} unconfirmed · {notAttempted} not attempted.',
        {
          'restored': count(MobileReplaceWriteStatus.saved),
          'conflicts': count(MobileReplaceWriteStatus.conflict),
          'unconfirmed': count(MobileReplaceWriteStatus.unconfirmed),
          'notAttempted': count(MobileReplaceWriteStatus.notAttempted),
        },
      ),
      key: const ValueKey('workspace-replace-undo-summary'),
    );
  }

  void _backToSelection() {
    if (_scroll.hasClients) _scroll.jumpTo(0);
    setState(() {
      _preview = null;
      _error = null;
    });
  }

  Widget _header(BuildContext context) => Padding(
    padding: const EdgeInsets.all(12),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        MobileText(
          widget.partialSearch
              ? 'Only loaded matches are available. Search is partial; more matches may exist.'
              : 'Select loaded matches or entire file groups.',
        ),
        const SizedBox(height: 6),
        MobileText(
          widget.write == null
              ? 'Preview only — no files are written.'
              : 'Review before writing.',
        ),
        if (widget.regexSearch && _captureAvailable)
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            title: const MobileText('Expand regex captures'),
            subtitle: const MobileText(
              '{whole} whole match · {group} group · {named} named group · {dollar} literal dollar',
              values: {
                'whole': r'$0',
                'group': r'$1',
                'named': r'${name}',
                'dollar': r'$$',
              },
            ),
            value: _expandCaptures,
            onChanged: _working
                ? null
                : (value) => setState(() {
                    _expandCaptures = value;
                    _error = null;
                  }),
          )
        else if (widget.regexSearch)
          const MobileText(
            'Capture metadata unavailable for these results. Update the Host or use literal replacement.',
          )
        else
          const MobileText('Replacement is literal.'),
        const SizedBox(height: 6),
        const MobileText('Only the reviewed match ranges will be replaced.'),
        const SizedBox(height: 12),
        TextField(
          key: const ValueKey('workspace-replace-literal'),
          controller: _replacement,
          enabled: !_working,
          maxLines: 1,
          inputFormatters: [LengthLimitingTextInputFormatter(512)],
          decoration: InputDecoration(
            labelText: mobileText(context, 'Replace with'),
            hintText: mobileText(
              context,
              'Empty text deletes selected matches',
            ),
          ),
          onChanged: (_) => setState(() => _error = null),
        ),
        const SizedBox(height: 8),
        Wrap(
          spacing: 8,
          children: [
            TextButton(
              onPressed:
                  _working || _byPath.length > maxMobileReplacePreviewFiles
                  ? null
                  : () => setState(() {
                      for (var i = 0; i < _hits.length; i++) {
                        _setSelected(i, true);
                      }
                    }),
              child: const MobileText('Select all loaded'),
            ),
            TextButton(
              onPressed: _working || _selected.isEmpty
                  ? null
                  : () => setState(() {
                      _selected.clear();
                      _counts.clear();
                    }),
              child: const MobileText('Clear selection'),
            ),
          ],
        ),
        Text(
          mobileText(context, '{matches} matches in {files} files selected', {
            'matches': _selected.length,
            'files': _counts.length,
          }),
          key: const ValueKey('workspace-replace-selected-count'),
        ),
        if (_counts.length > maxMobileReplacePreviewFiles)
          const MobileText('Select at most 32 files per preview.'),
        if (!validMobileReplaceLiteral(_replacement.text))
          const MobileText(
            'Use single-line UTF-8 replacement text up to 512 bytes.',
          ),
        if (_error != null) Text(_error!),
        if (_working) ...[
          const SizedBox(height: 8),
          LinearProgressIndicator(
            value: _counts.isEmpty ? null : _completed / _counts.length,
          ),
          Text(
            _cancelled
                ? mobileText(
                    context,
                    'Preview cancelled. Finishing current read…',
                  )
                : mobileText(
                    context,
                    'Checking file snapshots ({completed}/{total})',
                    {'completed': _completed, 'total': _counts.length},
                  ),
          ),
        ],
        const SizedBox(height: 8),
        FilledButton(
          onPressed: _working
              ? (_cancelled ? null : _cancel)
              : (_valid ? _prepare : null),
          child: MobileText(
            _working ? 'Cancel preview' : 'Preview selected replacements',
          ),
        ),
      ],
    ),
  );

  Widget _selectionRow(MobileContentResultRow row) {
    if (row.kind == MobileContentRowKind.file) {
      final indexes = _byPath[row.path]!;
      final count = _counts[row.path] ?? 0;
      final bool? value = count == 0
          ? false
          : count == indexes.length
          ? true
          : null;
      return Row(
        key: ValueKey('replace-file-${row.path}'),
        children: [
          Checkbox(
            key: ValueKey('replace-select-file-${row.path}'),
            tristate: true,
            value: value,
            onChanged: _working
                ? null
                : (_) => setState(() {
                    final select = count != indexes.length;
                    for (final index in indexes) {
                      _setSelected(index, select);
                    }
                  }),
          ),
          Expanded(
            child: InkWell(
              onTap: _working
                  ? null
                  : () => setState(() {
                      if (!_expanded.add(row.key)) _expanded.remove(row.key);
                      _rows = _groups.rows(
                        tree: false,
                        isCollapsed: (key) => !_expanded.contains(key),
                      );
                    }),
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  vertical: 12,
                  horizontal: 4,
                ),
                child: Row(
                  children: [
                    Icon(
                      row.collapsed ? Icons.chevron_right : Icons.expand_more,
                      size: 18,
                    ),
                    const SizedBox(width: 4),
                    Expanded(
                      child: Text(
                        row.path,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    Text(' $count/${indexes.length}'),
                  ],
                ),
              ),
            ),
          ),
          const SizedBox(width: 8),
        ],
      );
    }
    final index = row.hitIndex!;
    final hit = _hits[index];
    return CheckboxListTile(
      key: ValueKey('replace-select-hit-$index'),
      dense: true,
      controlAffinity: ListTileControlAffinity.leading,
      contentPadding: const EdgeInsetsDirectional.fromSTEB(24, 0, 12, 0),
      value: _selected.contains(index),
      onChanged: _working
          ? null
          : (value) => setState(() => _setSelected(index, value == true)),
      title: Text(
        mobileText(context, 'Line {line} · Column {column}', {
          'line': hit.line,
          'column': hit.column,
        }),
      ),
      subtitle: Text(
        '${hit.before}${hit.matched}${hit.after}',
        maxLines: 2,
        overflow: TextOverflow.ellipsis,
      ),
    );
  }

  Widget _changeRow(BuildContext context, MobileWorkspaceReplaceChange change) {
    final excerpt = change.excerpt;
    final colors = Theme.of(context).colorScheme;
    final prefix = excerpt.leadingOmitted
        ? '…${excerpt.before}'
        : excerpt.before;
    final suffix = excerpt.trailingOmitted
        ? '${excerpt.after}…'
        : excerpt.after;
    Widget line(String label, String text, Color color) => Padding(
      padding: const EdgeInsets.only(top: 4),
      child: Text.rich(
        TextSpan(
          children: [
            TextSpan(
              text: label,
              style: TextStyle(color: color, fontWeight: FontWeight.bold),
            ),
            TextSpan(text: prefix),
            TextSpan(
              text: text,
              style: TextStyle(color: color, fontWeight: FontWeight.bold),
            ),
            TextSpan(text: suffix),
          ],
        ),
      ),
    );
    return Padding(
      padding: const EdgeInsets.fromLTRB(20, 8, 12, 8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            change.changed
                ? mobileText(context, 'Line {line} · Column {column}', {
                    'line': change.hit.line,
                    'column': change.hit.column,
                  })
                : mobileText(
                    context,
                    'Line {line} · Column {column} · Unchanged',
                    {'line': change.hit.line, 'column': change.hit.column},
                  ),
            style: Theme.of(context).textTheme.bodySmall,
          ),
          line('− ', excerpt.matched, colors.error),
          line(
            '+ ',
            change.replacement.isEmpty
                ? mobileText(context, '(delete)')
                : change.replacement,
            colors.primary,
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final preview = _preview;
    final changes = preview == null
        ? const <
            (MobileWorkspaceReplaceFilePlan, MobileWorkspaceReplaceChange?)
          >[]
        : <(MobileWorkspaceReplaceFilePlan, MobileWorkspaceReplaceChange?)>[
            for (final file in preview.files) ...[
              (file, null),
              for (final change in file.changes) (file, change),
            ],
          ];
    return PopScope(
      canPop: !_applying,
      child: Scaffold(
        appBar: AppBar(title: const MobileText('Replace preview')),
        body: SafeArea(
          child: CustomScrollView(
            controller: _scroll,
            keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
            slivers: [
              if (preview == null) ...[
                SliverToBoxAdapter(child: _header(context)),
                SliverList.builder(
                  itemCount: _rows.length,
                  itemBuilder: (_, index) => _selectionRow(_rows[index]),
                ),
              ] else ...[
                SliverToBoxAdapter(
                  child: Padding(
                    padding: const EdgeInsets.all(12),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          mobileText(
                            context,
                            '{changes} changes in {files} verified files',
                            {
                              'changes': preview.changedCount,
                              'files': preview.files.length,
                            },
                          ),
                          key: const ValueKey(
                            'workspace-replace-preview-count',
                          ),
                        ),
                        if (!_applying && _outcomes == null)
                          MobileText(
                            preview.complete
                                ? 'Selected snapshots verified. No files written.'
                                : mobileText(
                                    context,
                                    '{files} files could not be verified. Preview is incomplete; no files written.',
                                    {'files': preview.issues.length},
                                  ),
                          ),
                        if (_outcomes != null) _writeSummary(),
                        if (_undoOutcomes != null) _undoSummary(),
                        if (_error != null) Text(_error!),
                        if (_applying) ...[
                          LinearProgressIndicator(
                            value: _writeCompleted / _writeTotal,
                          ),
                          Text(
                            _stopWrites
                                ? mobileText(
                                    context,
                                    'Stopping after current write…',
                                  )
                                : _undoing
                                ? mobileText(
                                    context,
                                    'Restoring ({completed}/{total})',
                                    {
                                      'completed': _writeCompleted,
                                      'total': _writeTotal,
                                    },
                                  )
                                : mobileText(
                                    context,
                                    'Applying ({completed}/{total})',
                                    {
                                      'completed': _writeCompleted,
                                      'total': _writeTotal,
                                    },
                                  ),
                          ),
                          TextButton(
                            onPressed: _stopWrites
                                ? null
                                : () => setState(() => _stopWrites = true),
                            child: MobileText(
                              _undoing
                                  ? 'Cancel remaining restores'
                                  : 'Cancel remaining writes',
                            ),
                          ),
                        ],
                        if (widget.partialSearch)
                          const MobileText(
                            'Only the selected loaded search results were checked.',
                          ),
                        const MobileText(
                          'Before/after fragments show each selected change independently.',
                        ),
                        if (!_applying &&
                            _savedCount > 0 &&
                            _undoOutcomes == null) ...[
                          OutlinedButton(
                            onPressed: _undo,
                            child: const MobileText('Undo saved files'),
                          ),
                          const MobileText(
                            'Undo is available while this preview is open.',
                          ),
                        ],
                        if (!_applying && _outcomes == null) ...[
                          if (widget.write != null)
                            FilledButton(
                              onPressed: preview.changedCount > 0
                                  ? _apply
                                  : null,
                              child: const MobileText(
                                'Apply verified replacements',
                              ),
                            ),
                          TextButton(
                            onPressed: _backToSelection,
                            child: const MobileText('Back to selection'),
                          ),
                        ],
                      ],
                    ),
                  ),
                ),
                SliverList.builder(
                  itemCount: preview.issues.length,
                  itemBuilder: (_, index) {
                    final issue = preview.issues[index];
                    return ListTile(
                      leading: const Icon(Icons.warning_amber_outlined),
                      title: Text(issue.relativePath),
                      subtitle: Text(issue.message),
                    );
                  },
                ),
                if (_outcomes != null)
                  SliverList.builder(
                    itemCount: _outcomes!.length,
                    itemBuilder: (_, index) {
                      final outcome = _outcomes![index];
                      return ListTile(
                        title: Text(outcome.file.relativePath),
                        subtitle: Text(_outcomeLabel(outcome.status)),
                      );
                    },
                  ),
                if (_undoOutcomes != null)
                  SliverList.builder(
                    itemCount: _undoOutcomes!.length,
                    itemBuilder: (_, index) {
                      final outcome = _undoOutcomes![index];
                      return ListTile(
                        title: Text(outcome.file.relativePath),
                        subtitle: Text(
                          outcome.status == MobileReplaceWriteStatus.saved
                              ? mobileText(context, 'Restored')
                              : _outcomeLabel(outcome.status),
                        ),
                      );
                    },
                  ),
                SliverList.builder(
                  itemCount: changes.length,
                  itemBuilder: (context, index) {
                    final (file, change) = changes[index];
                    if (change == null) {
                      return ListTile(
                        tileColor: Theme.of(context)
                            .colorScheme
                            .surfaceContainerLow,
                        title: Text(file.relativePath),
                        subtitle: Text(
                          mobileText(
                            context,
                            '{changed}/{total} changes · {original} → {new} bytes',
                            {
                              'changed': file.changedCount,
                              'total': file.changes.length,
                              'original': file.originalBytes,
                              'new': file.newBytes,
                            },
                          ),
                        ),
                      );
                    }
                    return _changeRow(context, change);
                  },
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}
