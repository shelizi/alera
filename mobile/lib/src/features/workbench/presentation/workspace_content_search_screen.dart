import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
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
  });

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
  bool _caseSensitive = false;
  bool _loading = false;
  bool _opening = false;
  int _generation = 0;
  MobileWorkspaceContentSearchResult? _result;
  String? _error;

  @override
  void dispose() {
    _query.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _invalidate() {
    _generation++;
    setState(() {
      _result = null;
      _error = null;
    });
  }

  bool get _validQuery =>
      _query.text.isNotEmpty &&
      _query.text.length <= 256 &&
      !_query.text.contains('\n') &&
      !_query.text.contains('\r') &&
      !_query.text.contains('\u0000');

  Future<void> _run() async {
    if (_loading || !_validQuery) return;
    _focus.unfocus();
    final generation = ++_generation;
    final query = _query.text;
    final caseSensitive = _caseSensitive;
    setState(() {
      _loading = true;
      _result = null;
      _error = null;
    });
    try {
      final result = await widget.search(query, caseSensitive);
      if (mounted && generation == _generation) {
        setState(() => _result = result);
      }
    } on Object {
      if (mounted && generation == _generation) {
        setState(
          () => _error = 'Search failed. Retry when the host is available.',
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
                  _loading
                      ? 'Searching on host…'
                      : _error ??
                            (result == null
                                ? 'Literal search in UTF-8 files up to 512 KiB. Ignored files and build directories are excluded.'
                                : '${result.items.length}${result.limited ? '+' : ''} matches · ${result.scannedFiles} text files searched · ${result.skippedFiles} skipped${result.limited ? '. Search limit reached; refine your query.' : ''}'),
                  key: const ValueKey('workspace-content-search-status'),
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
          ],
        ),
      ),
    );
  }
}
