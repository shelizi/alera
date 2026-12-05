import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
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
  }) : assert(cursorClient == null || workspaceId != null);

  final String? workspaceId;
  final MobileWorkspaceContentCursorClient? cursorClient;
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
  final _focus = FocusNode();
  final _scroll = ScrollController();
  MobileWorkspaceContentCursorSession? _session;
  int _nextPage = 0;
  Future<void>? _closing;
  bool _stopped = false;

  bool get _paged => widget.cursorClient != null;

  @override
  void initState() {
    super.initState();
    _scroll.addListener(_loadNearEnd);
  }

  void _loadNearEnd() {
    if (_loading ||
        _session == null ||
        !_scroll.hasClients ||
        _scroll.offset <= 0 ||
        _scroll.position.extentAfter > 240) {
      return;
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) unawaited(_more());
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
      if (clear) _result = null;
      _error = null;
    });
  }

  void _invalidate() => _stop(clear: true);

  bool get _validQuery =>
      _query.text.isNotEmpty &&
      _query.text.length <= 256 &&
      !_query.text.contains('\n') &&
      !_query.text.contains('\r') &&
      !_query.text.contains('\u0000');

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
      final oldItems = previous?.items ?? const <MobileWorkspaceContentHit>[];
      final result = page.result;
      if (page.totalMatches != oldItems.length + result.items.length ||
          result.scannedFiles < (previous?.scannedFiles ?? 0) ||
          result.skippedFiles < (previous?.skippedFiles ?? 0) ||
          (previous?.readBytes != null &&
              (result.readBytes == null ||
                  result.readBytes! < previous!.readBytes! ||
                  result.indexSkippedFiles! < previous.indexSkippedFiles!))) {
        throw const FormatException('Workspace search page is inconsistent');
      }
      setState(() {
        _result = MobileWorkspaceContentSearchResult(
          items: List.unmodifiable([...oldItems, ...result.items]),
          scannedFiles: result.scannedFiles,
          skippedFiles: result.skippedFiles,
          limited: result.limited,
          readBytes: result.readBytes,
          indexSkippedFiles: result.indexSkippedFiles,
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
    final previous = _session;
    _session = null;
    setState(() {
      _loading = true;
      _stopped = false;
      _result = null;
      _error = null;
    });
    try {
      await _closing;
      if (previous != null) await _close(previous);
      if (!_current(generation)) return;
      if (_paged) {
        final session = await widget.cursorClient!.startWorkspaceContentCursor(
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
        if (_current(generation)) setState(() => _result = result);
      }
    } on Object {
      if (_current(generation)) {
        setState(
          () => _error = 'Search failed. Retry when the host is available.',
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
    final colors = Theme.of(context).colorScheme;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Search in workspace'),
        actions: [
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
                                      : 'Literal search in UTF-8 files up to 512 KiB. Ignored files and build directories are excluded.')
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
            if (result != null)
              SliverList.builder(
                itemCount: result.items.length,
                itemBuilder: (context, i) {
                  final hit = result.items[i];
                  return ListTile(
                    key: ValueKey('workspace-content-hit-$i'),
                    enabled: !_opening,
                    title: Text(
                      hit.relativePath,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                    subtitle: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text('Line ${hit.line} · Column ${hit.column}'),
                        Text.rich(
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
                      ],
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
