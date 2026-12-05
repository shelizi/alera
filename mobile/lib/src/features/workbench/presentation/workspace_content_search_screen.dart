import 'dart:async';
import 'dart:collection';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_content_groups.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_replace_preview.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_replace_preview_screen.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart'
    show MobileRuntimeConflictException;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

typedef MobileContentSearch =
    Future<MobileWorkspaceContentSearchResult> Function(
      String query,
      bool caseSensitive,
    );

class WorkspaceContentSearchScreen extends StatefulWidget {
  const WorkspaceContentSearchScreen({
    super.key,
    required this.search,
    required this.openHit,
    required this.quickOpen,
    this.workspaceId,
    this.cursorClient,
    this.readForReplace,
    this.writeForReplace,
  }) : assert(cursorClient == null || workspaceId != null);

  final String? workspaceId;
  final MobileWorkspaceContentCursorClient? cursorClient;
  final MobileReplaceSnapshotReader? readForReplace;
  final MobileReplaceFileWriter? writeForReplace;
  final MobileContentSearch search;
  final Future<void> Function(MobileWorkspaceContentHit hit) openHit;
  final Future<void> Function() quickOpen;

  @override
  State<WorkspaceContentSearchScreen> createState() =>
      _WorkspaceContentSearchScreenState();
}

class _WorkspaceContentSearchScreenState
    extends State<WorkspaceContentSearchScreen> {
  final _query = TextEditingController();
  final _include = TextEditingController();
  final _exclude = TextEditingController();
  final _focus = FocusNode();
  final _scroll = ScrollController();
  MobileWorkspaceContentCursorSession? _session;
  int _nextPage = 0;
  Future<void>? _closing;
  bool _stopped = false;
  bool _regex = false;
  bool _wholeWord = false;
  bool _showPaths = false;
  bool _tree = false;
  bool _collapsedByDefault = false;
  bool _nearEndScheduled = false;
  final _collapseOverrides = <String>{};
  MobileContentGroups? _groups;
  List<MobileWorkspaceContentHit> _hits = [];
  late List<MobileWorkspaceContentHit> _hitView = UnmodifiableListView(_hits);
  MobileContentRowIndex? _rowIndex;

  bool _isCollapsed(String key) =>
      _collapsedByDefault != _collapseOverrides.contains(key);

  void _refreshRows() {
    _rowIndex = _groups?.indexedRows(tree: _tree, isCollapsed: _isCollapsed);
  }

  void _appendGroups(List<MobileWorkspaceContentHit> items) {
    if (items.isEmpty) return;
    // _hits and its view are replaced, never cleared, on a new generation.
    // An earlier frame can still safely resolve its original hit indexes.
    _hits.addAll(items);
    final groups = _groups;
    if (groups == null) {
      _groups = MobileContentGroups(items);
      _refreshRows();
    } else {
      groups.append(items);
    }
  }

  void _resetGroups() {
    _collapsedByDefault = false;
    _collapseOverrides.clear();
    _hits = [];
    _hitView = UnmodifiableListView(_hits);
    _groups = null;
    _refreshRows();
  }

  void _toggleGroup(String key) => setState(() {
    if (!_collapseOverrides.add(key)) _collapseOverrides.remove(key);
    _rowIndex?.setCollapsed(key, _isCollapsed(key));
  });

  void _setAllCollapsed(bool collapsed) => setState(() {
    _collapsedByDefault = collapsed;
    _collapseOverrides.clear();
    _rowIndex?.refreshCollapseState();
  });

  bool get _paged => widget.cursorClient != null;
  MobileWorkspaceContentOptionsClient? get _advanced {
    final client = widget.cursorClient;
    return client is MobileWorkspaceContentOptionsClient &&
            client.supportsWorkspaceContentOptions
        ? client
        : null;
  }

  MobileWorkspaceContentSearchOptions get _options =>
      MobileWorkspaceContentSearchOptions(
        regex: _regex,
        wholeWord: _wholeWord,
        include: _include.text,
        exclude: _exclude.text,
      );

  @override
  void initState() {
    super.initState();
    _scroll.addListener(_loadNearEnd);
  }

  void _loadNearEnd() {
    if (_nearEndScheduled ||
        _loading ||
        _opening ||
        _session == null ||
        !_scroll.hasClients ||
        _scroll.offset <= 0 ||
        _scroll.position.extentAfter > 240) {
      return;
    }
    final generation = _generation;
    final session = _session;
    _nearEndScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _nearEndScheduled = false;
      if (_current(generation) && !_opening && identical(session, _session)) {
        unawaited(_more());
      }
    });
  }

  bool _caseSensitive = false;
  bool _loading = false;
  bool _opening = false;
  int _generation = 0;
  MobileWorkspaceContentSearchResult? _result;
  String? _error;

  @override
  void dispose() {
    _generation++;
    final session = _session;
    _session = null;
    if (session != null) unawaited(_close(session));
    _query.dispose();
    _include.dispose();
    _exclude.dispose();
    _focus.dispose();
    _scroll.dispose();
    super.dispose();
  }

  Future<void> _close(MobileWorkspaceContentCursorSession session) async {
    try {
      await widget.cursorClient!.cancelWorkspaceContentCursor(session);
    } on Object {
      // Disconnect and idle expiry also release Host cursors. Do not apply
      // an obsolete response or claim a failed cancellation was acknowledged.
    }
  }

  void _stop({required bool clear}) {
    _generation++;
    final session = _session;
    _session = null;
    if (session != null) {
      _closing = _close(session);
    }
    setState(() {
      _stopped = !clear;
      if (clear) {
        _result = null;
        _resetGroups();
      }
      _error = null;
    });
  }

  void _invalidate() => _stop(clear: true);

  bool get _validQuery =>
      _query.text.isNotEmpty &&
      _query.text.length <= 256 &&
      !_query.text.contains('\n') &&
      !_query.text.contains('\r') &&
      !_query.text.contains('\u0000') &&
      _options.validPaths;

  bool _current(int generation) => mounted && generation == _generation;

  Future<void> _loadPages(int generation) async {
    final client = widget.cursorClient!;
    final session = _session!;
    // Empty pages are progress, not completion. Pull until a nonempty page
    // or done; every RPC releases the Host's bulk slot between slices.
    while (_current(generation) && identical(_session, session)) {
      final page = await client.nextWorkspaceContentCursor(session, _nextPage);
      if (!_current(generation) || !identical(_session, session)) return;
      final previous = _result;
      final result = page.result;
      if (page.totalMatches != _hits.length + result.items.length ||
          result.scannedFiles < (previous?.scannedFiles ?? 0) ||
          result.skippedFiles < (previous?.skippedFiles ?? 0) ||
          result.omittedMatches < (previous?.omittedMatches ?? 0) ||
          result.pathFilteredFiles < (previous?.pathFilteredFiles ?? 0) ||
          (previous?.readBytes != null &&
              (result.readBytes == null ||
                  result.readBytes! < previous!.readBytes! ||
                  result.indexSkippedFiles! < previous.indexSkippedFiles!))) {
        throw const FormatException('Workspace search page is inconsistent');
      }
      setState(() {
        _appendGroups(result.items);
        _result = MobileWorkspaceContentSearchResult(
          items: _hitView,
          scannedFiles: result.scannedFiles,
          skippedFiles: result.skippedFiles,
          limited: result.limited,
          readBytes: result.readBytes,
          indexSkippedFiles: result.indexSkippedFiles,
          omittedMatches: result.omittedMatches,
          pathFilteredFiles: result.pathFilteredFiles,
        );
        _nextPage++;
      });
      if (page.done) {
        _session = null;
        await _close(session);
        return;
      }
      if (result.items.isNotEmpty) return;
    }
  }

  Future<void> _run() async {
    if (_loading || !_validQuery) return;
    _focus.unfocus();
    final generation = ++_generation;
    final query = _query.text;
    final caseSensitive = _caseSensitive;
    final options = _options;
    final advanced = _advanced;
    final previous = _session;
    _session = null;
    setState(() {
      _loading = true;
      _stopped = false;
      _result = null;
      _resetGroups();
      _error = null;
    });
    try {
      await _closing;
      if (previous != null) await _close(previous);
      if (!_current(generation)) return;
      if (_paged) {
        final session = advanced != null && !options.isDefault
            ? await advanced.startWorkspaceContentWithOptions(
                workspaceId: widget.workspaceId!,
                query: query,
                caseSensitive: caseSensitive,
                options: options,
              )
            : await widget.cursorClient!.startWorkspaceContentCursor(
                workspaceId: widget.workspaceId!,
                query: query,
                caseSensitive: caseSensitive,
              );
        if (!_current(generation)) {
          await _close(session);
          return;
        }
        _session = session;
        _nextPage = 0;
        await _loadPages(generation);
      } else {
        final result = await widget.search(query, caseSensitive);
        if (_current(generation)) {
          setState(() {
            _result = result;
            _appendGroups(result.items);
          });
        }
      }
    } on Object catch (error) {
      if (_current(generation)) {
        setState(
          () => _error =
              error is MobileRuntimeConflictException &&
                  error.code == 'workspace_content_pattern_invalid'
              ? error.message
              : 'Search failed. Retry when the host is available.',
        );
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _more() async {
    if (_loading || _session == null) return;
    final generation = _generation;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      await _loadPages(generation);
    } on Object {
      if (_current(generation)) {
        setState(
          () => _error = 'Page unavailable. Retry or restart the search.',
        );
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _replacePreview() async {
    final result = _result;
    final read = widget.readForReplace;
    if (_loading ||
        _opening ||
        result == null ||
        result.items.isEmpty ||
        read == null) {
      return;
    }
    final hits = List<MobileWorkspaceContentHit>.unmodifiable(result.items);
    final partial =
        _session != null ||
        _stopped ||
        result.limited ||
        result.skippedFiles > 0 ||
        _error != null;
    _focus.unfocus();
    var writeAttempted = false;
    await _open(
      () => Navigator.of(context).push<void>(
        MaterialPageRoute<void>(
          builder: (_) => WorkspaceReplacePreviewScreen(
            hits: hits,
            read: read,
            partialSearch: partial,
            regexSearch: _regex,
            write: widget.writeForReplace,
            onWriteAttempted: () => writeAttempted = true,
          ),
        ),
      ),
    );
    if (mounted && writeAttempted) {
      _invalidate();
      await _run();
    }
  }

  Future<void> _open(Future<void> Function() action) async {
    if (_opening) return;
    setState(() => _opening = true);
    try {
      await action();
    } on Object {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: Text('Could not open the selected file.')),
        );
      }
    } finally {
      if (mounted) setState(() => _opening = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final result = _result;
    final rows = _rowIndex;
    final colors = Theme.of(context).colorScheme;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Search in workspace'),
        actions: [
          if (widget.readForReplace != null &&
              result != null &&
              result.items.isNotEmpty)
            IconButton(
              tooltip: 'Preview replacements',
              icon: const Icon(Icons.find_replace),
              onPressed: _opening || _loading ? null : _replacePreview,
            ),
          IconButton(
            tooltip: 'Quick Open File',
            icon: const Icon(Icons.insert_drive_file_outlined),
            onPressed: _opening ? null : () => _open(widget.quickOpen),
          ),
        ],
      ),
      body: SafeArea(
        child: CustomScrollView(
          controller: _scroll,
          keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
          slivers: [
            SliverToBoxAdapter(
              child: Padding(
                padding: const EdgeInsets.all(12),
                child: Row(
                  children: [
                    Expanded(
                      child: TextField(
                        controller: _query,
                        focusNode: _focus,
                        autofocus: true,
                        maxLines: 1,
                        textInputAction: TextInputAction.search,
                        onChanged: (_) => _invalidate(),
                        inputFormatters: [
                          LengthLimitingTextInputFormatter(256),
                        ],
                        decoration: const InputDecoration(
                          hintText: 'Find text across files',
                          prefixIcon: Icon(Icons.search),
                        ),
                        onSubmitted: (_) => _run(),
                      ),
                    ),
                    IconButton(
                      tooltip: 'Match case',
                      isSelected: _caseSensitive,
                      icon: const Icon(Icons.text_fields),
                      onPressed: () {
                        _caseSensitive = !_caseSensitive;
                        _invalidate();
                      },
                    ),
                    if (_paged && (_session != null || _loading) && !_stopped)
                      IconButton(
                        tooltip: 'Cancel workspace search',
                        icon: const Icon(Icons.stop_circle_outlined),
                        onPressed: () => _stop(clear: false),
                      ),
                    IconButton(
                      tooltip: 'Search workspace',
                      icon: const Icon(Icons.arrow_forward),
                      onPressed: _loading || !_validQuery ? null : _run,
                    ),
                  ],
                ),
              ),
            ),
            if (_advanced != null)
              SliverToBoxAdapter(
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 12),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Wrap(
                        spacing: 8,
                        runSpacing: 4,
                        children: [
                          FilterChip(
                            label: const Text('Regex (.*)'),
                            selected: _regex,
                            onSelected: (value) {
                              _regex = value;
                              _invalidate();
                            },
                          ),
                          FilterChip(
                            label: const Text('Whole word'),
                            selected: _wholeWord,
                            onSelected: (value) {
                              _wholeWord = value;
                              _invalidate();
                            },
                          ),
                          FilterChip(
                            label: Text(
                              _include.text.isNotEmpty ||
                                      _exclude.text.isNotEmpty
                                  ? 'Path filters (active)'
                                  : 'Path filters',
                            ),
                            selected: _showPaths,
                            onSelected: (value) =>
                                setState(() => _showPaths = value),
                          ),
                        ],
                      ),
                      if (_showPaths) ...[
                        TextField(
                          key: const ValueKey('workspace-search-include'),
                          controller: _include,
                          maxLines: 1,
                          inputFormatters: [
                            LengthLimitingTextInputFormatter(1024),
                          ],
                          decoration: const InputDecoration(
                            labelText: 'Files to include',
                            hintText: '*.rs, src/**',
                          ),
                          onChanged: (_) => _invalidate(),
                        ),
                        TextField(
                          key: const ValueKey('workspace-search-exclude'),
                          controller: _exclude,
                          maxLines: 1,
                          inputFormatters: [
                            LengthLimitingTextInputFormatter(1024),
                          ],
                          decoration: const InputDecoration(
                            labelText: 'Files to exclude',
                            hintText: '**/generated/**, *.lock',
                          ),
                          onChanged: (_) => _invalidate(),
                        ),
                        const Padding(
                          padding: EdgeInsets.symmetric(vertical: 8),
                          child: Text(
                            'Comma-separated workspace-relative glob patterns. Existing ignore rules still apply.',
                          ),
                        ),
                      ],
                      if (!_options.validPaths)
                        const Text('Invalid path filter length or characters.'),
                      if (_regex)
                        const Padding(
                          padding: EdgeInsets.symmetric(vertical: 4),
                          child: Text(
                            'Rust regex syntax · single-line matches · no look-around or backreferences',
                          ),
                        ),
                    ],
                  ),
                ),
              ),
            if (_loading)
              const SliverToBoxAdapter(child: LinearProgressIndicator()),
            SliverToBoxAdapter(
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: 12,
                  vertical: 8,
                ),
                child: Text(
                  _stopped
                      ? 'Search stopped on device · ${result?.items.length ?? 0} partial matches'
                      : _error ??
                            (result == null
                                ? (_loading
                                      ? 'Searching on host…'
                                      : '${_regex ? 'Regex' : 'Literal'} search in UTF-8 files up to 512 KiB. Ignored files and build directories are excluded.')
                                : '${result.items.length}${result.limited ? '+' : ''} matches · ${result.scannedFiles} text files searched · ${result.skippedFiles} skipped${_loading
                                      ? ' · Searching…'
                                      : _session != null
                                      ? ' · More files to search'
                                      : ''}${result.limited ? '. Search limit reached; refine your query.' : ''}'),
                  key: const ValueKey('workspace-content-search-status'),
                ),
              ),
            ),
            if (result?.readBytes != null)
              SliverToBoxAdapter(
                child: Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 12,
                    vertical: 4,
                  ),
                  child: Text(
                    'Index avoided reading ${result!.indexSkippedFiles} files · ${(result.readBytes! / 1024).toStringAsFixed(1)} KiB read',
                    key: const ValueKey('workspace-content-index-stats'),
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ),
              ),
            if (result != null &&
                (result.pathFilteredFiles > 0 || result.omittedMatches > 0))
              SliverToBoxAdapter(
                child: Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 12,
                    vertical: 4,
                  ),
                  child: Text(
                    '${result.pathFilteredFiles} files filtered by path'
                    '${result.omittedMatches > 0 ? ' · ${result.omittedMatches} matches omitted (empty or over 512 UTF-16 units)' : ''}',
                    key: const ValueKey('workspace-content-filter-stats'),
                  ),
                ),
              ),
            if (result != null && result.items.isNotEmpty)
              SliverToBoxAdapter(
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 12),
                  child: Row(
                    children: [
                      Expanded(
                        child: Text(
                          '${_groups!.fileCount} files',
                          key: const ValueKey('workspace-content-file-count'),
                          style: Theme.of(context).textTheme.bodyMedium,
                        ),
                      ),
                      IconButton(
                        tooltip: _tree ? 'Show list' : 'Show tree',
                        isSelected: _tree,
                        icon: Icon(
                          _tree
                              ? Icons.account_tree_outlined
                              : Icons.view_list_outlined,
                        ),
                        onPressed: () => setState(() {
                          _tree = !_tree;
                          _refreshRows();
                        }),
                      ),
                      IconButton(
                        tooltip: 'Collapse all results',
                        icon: const Icon(Icons.unfold_less),
                        onPressed: () => _setAllCollapsed(true),
                      ),
                      IconButton(
                        tooltip: 'Expand all results',
                        icon: const Icon(Icons.unfold_more),
                        onPressed: () => _setAllCollapsed(false),
                      ),
                    ],
                  ),
                ),
              ),
            if (result != null)
              SliverList.builder(
                itemCount: rows?.length ?? 0,
                findChildIndexCallback: (key) =>
                    key is ValueKey<String> ? rows?.indexOf(key.value) : null,
                itemBuilder: (context, i) {
                  final row = rows!.rowAt(i);
                  // Keep deep paths readable on phones. Full path identity
                  // remains unchanged, even when the indent is capped.
                  final indent = (row.depth.clamp(0, 6) * 12).toDouble();
                  if (row.kind != MobileContentRowKind.match) {
                    return Semantics(
                      key: ValueKey(row.key),
                      button: true,
                      expanded: !row.collapsed,
                      child: InkWell(
                        onTap: () => _toggleGroup(row.key),
                        child: Container(
                          color: colors.surfaceContainerLow,
                          constraints: const BoxConstraints(minHeight: 40),
                          padding: EdgeInsetsDirectional.fromSTEB(
                            8 + indent,
                            4,
                            12,
                            4,
                          ),
                          child: Row(
                            children: [
                              Icon(
                                row.collapsed
                                    ? Icons.chevron_right
                                    : Icons.expand_more,
                                size: 18,
                              ),
                              const SizedBox(width: 4),
                              Icon(
                                row.kind == MobileContentRowKind.directory
                                    ? Icons.folder_outlined
                                    : Icons.insert_drive_file_outlined,
                                size: 18,
                              ),
                              const SizedBox(width: 6),
                              Expanded(
                                child: Tooltip(
                                  message: row.path,
                                  child: Text(
                                    row.label,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: const TextStyle(
                                      fontWeight: FontWeight.w600,
                                    ),
                                  ),
                                ),
                              ),
                              const SizedBox(width: 8),
                              Text(
                                '${row.matchCount}',
                                style: Theme.of(context).textTheme.bodySmall,
                              ),
                            ],
                          ),
                        ),
                      ),
                    );
                  }
                  final hit = result.items[row.hitIndex!];
                  return ListTile(
                    key: ValueKey(row.key),
                    enabled: !_opening,
                    dense: true,
                    contentPadding: EdgeInsetsDirectional.fromSTEB(
                      16 + indent,
                      0,
                      12,
                      0,
                    ),
                    minVerticalPadding: 4,
                    title: Text(
                      'Line ${hit.line} · Column ${hit.column}',
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                    subtitle: Text.rich(
                      TextSpan(
                        children: [
                          TextSpan(text: hit.before),
                          TextSpan(
                            text: hit.matched,
                            style: TextStyle(
                              backgroundColor: colors.primaryContainer,
                              color: colors.onPrimaryContainer,
                              fontWeight: FontWeight.bold,
                            ),
                          ),
                          TextSpan(text: hit.after),
                        ],
                      ),
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                    onTap: () => _open(() => widget.openHit(hit)),
                  );
                },
              ),
            if (_session != null && !_loading)
              SliverToBoxAdapter(
                child: Padding(
                  padding: const EdgeInsets.all(12),
                  child: OutlinedButton(
                    onPressed: _more,
                    child: Text(
                      _error == null ? 'Load more results' : 'Retry page',
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
