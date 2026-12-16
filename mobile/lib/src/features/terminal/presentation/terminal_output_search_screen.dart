import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_terminal_output_search.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

typedef TerminalOutputSearch = MobileTerminalOutputSearchResult Function(
  String query, {
  required bool caseSensitive,
});

/// Dedicated read-only search route: no PTY writes and no keyboard routing to
/// the terminal. Results are observations, not live row indices.
class TerminalOutputSearchScreen extends StatefulWidget {
  const TerminalOutputSearchScreen({super.key, required this.search});
  final TerminalOutputSearch search;

  @override
  State<TerminalOutputSearchScreen> createState() =>
      _TerminalOutputSearchScreenState();
}

class _TerminalOutputSearchScreenState
    extends State<TerminalOutputSearchScreen> {
  final _query = TextEditingController();
  MobileTerminalOutputSearchResult? _result;
  bool _caseSensitive = false;
  bool _searching = false;
  bool _failed = false;
  int _generation = 0;
  int _index = 0;

  @override
  void dispose() {
    _generation++;
    _query.dispose();
    super.dispose();
  }

  void _invalidate() {
    setState(() {
      _generation++;
      _result = null;
      _searching = false;
      _failed = false;
      _index = 0;
    });
  }

  Future<void> _search() async {
    if (_searching || _query.text.isEmpty) return;
    final query = _query.text;
    final caseSensitive = _caseSensitive;
    final generation = ++_generation;
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _searching = true;
      _result = null;
      _failed = false;
      _index = 0;
    });
    // Give the loading state a frame before scanning the retained buffer.
    await WidgetsBinding.instance.endOfFrame;
    if (!mounted || _generation != generation) return;
    try {
      final result = widget.search(query, caseSensitive: caseSensitive);
      if (!mounted || _generation != generation) return;
      setState(() {
        _result = result;
        // Terminal users normally want the most recent match in scrollback.
        _index = result.hits.isEmpty ? 0 : result.hits.length - 1;
      });
    } on Object {
      if (mounted && _generation == generation) {
        setState(() => _failed = true);
      }
    } finally {
      if (mounted && _generation == generation) {
        setState(() => _searching = false);
      }
    }
  }

  Future<void> _copy(MobileTerminalOutputHit hit) async {
    try {
      await Clipboard.setData(ClipboardData(text: hit.text));
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(const SnackBar(content: MobileText('Match copied')));
      }
    } on Object {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: MobileText('Could not copy match')),
        );
      }
    }
  }

  Future<void> _chooseResult(MobileTerminalOutputSearchResult result) async {
    final index = await showModalBottomSheet<int>(
      context: context,
      useSafeArea: true,
      isScrollControlled: true,
      showDragHandle: true,
      builder: (context) => SizedBox(
        height: MediaQuery.sizeOf(context).height * .7,
        child: ListView.builder(
          itemCount: result.hits.length,
          itemBuilder: (context, index) {
            final hit = result.hits[index];
            return ListTile(
              selected: index == _index,
              title: Text(
                hit.text,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
              ),
              subtitle: Text(
                mobileText(context, 'Captured line {line} · {preview}', {
                  'line': hit.observedLine,
                  'preview': hit.preview,
                }),
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
              ),
              onTap: () => Navigator.pop(context, index),
            );
          },
        ),
      ),
    );
    if (mounted && identical(result, _result) && index != null) {
      setState(() => _index = index);
    }
  }

  @override
  Widget build(BuildContext context) {
    final result = _result;
    final hit = result != null && result.hits.isNotEmpty
        ? result.hits[_index]
        : null;
    final theme = Theme.of(context);
    return Scaffold(
      appBar: AppBar(title: const MobileText('Search terminal output')),
      body: SafeArea(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(12, 8, 12, 0),
              child: TextField(
                controller: _query,
                autofocus: true,
                maxLength: mobileTerminalSearchQueryLimit,
                textInputAction: TextInputAction.search,
                autocorrect: false,
                enableSuggestions: false,
                onChanged: (_) => _invalidate(),
                onSubmitted: (_) => _search(),
                decoration: InputDecoration(
                  hintText: mobileText(context, 'Find in terminal'),
                  prefixIcon: const Icon(Icons.search),
                  counterText: '',
                  suffixIcon: _query.text.isEmpty
                      ? null
                      : IconButton(
                          tooltip: mobileText(context, 'Clear terminal query'),
                          icon: const Icon(Icons.close),
                          onPressed: () {
                            _query.clear();
                            _invalidate();
                          },
                        ),
                ),
              ),
            ),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 12),
              child: Wrap(
                spacing: 8,
                crossAxisAlignment: WrapCrossAlignment.center,
                alignment: WrapAlignment.spaceBetween,
                children: [
                  FilterChip(
                    label: const MobileText('Match case'),
                    selected: _caseSensitive,
                    onSelected: (value) {
                      _caseSensitive = value;
                      _invalidate();
                    },
                  ),
                  FilledButton.icon(
                    icon: Icon(result == null ? Icons.search : Icons.refresh),
                    label: MobileText(result == null ? 'Search' : 'Refresh'),
                    onPressed: _searching || _query.text.isEmpty
                        ? null
                        : _search,
                  ),
                ],
              ),
            ),
            if (_searching) const LinearProgressIndicator(minHeight: 2),
            Expanded(
              child: hit == null
                  ? Center(
                      child: Padding(
                        padding: const EdgeInsets.all(16),
                        child: Text(
                          _searching
                              ? 'Searching loaded output…'
                              : _failed
                              ? 'Terminal output is not available. Return or try again.'
                              : result != null
                              ? (result.limited
                                    ? 'No visible matches within the result limit. Try a more specific query.'
                                    : 'No visible matches')
                              : 'Search the currently loaded terminal buffer. This does not read shell history or send input.',
                          textAlign: TextAlign.center,
                        ),
                      ),
                    )
                  : ListView(
                      key: ValueKey(_index),
                      padding: const EdgeInsets.all(12),
                      keyboardDismissBehavior:
                          ScrollViewKeyboardDismissBehavior.onDrag,
                      children: [
                        Text(
                          mobileText(context, '{scope} · {count} loaded rows', {
                            'scope': mobileText(
                              context,
                              result!.alternateScreen
                                  ? 'Alternate screen'
                                  : 'Scrollback and screen',
                            ),
                            'count': result.lineCount,
                          }),
                          style: theme.textTheme.bodySmall,
                        ),
                        if (result.limited)
                          Padding(
                            padding: const EdgeInsets.only(top: 4),
                            child: MobileText(
                              'Result limit reached. Refine the query for more matches.',
                              style: theme.textTheme.bodySmall,
                            ),
                          ),
                        const SizedBox(height: 12),
                        Text(
                          mobileText(context, 'Captured line {line}', {
                            'line': hit.observedLine,
                          }),
                          style: theme.textTheme.titleSmall,
                        ),
                        const SizedBox(height: 6),
                        SelectableText(
                          hit.text,
                          key: const ValueKey('terminal-search-matched-text'),
                          style: theme.textTheme.titleMedium?.copyWith(
                            fontFamily: 'monospace',
                          ),
                        ),
                        const Divider(),
                        SelectableText(
                          hit.preview,
                          style: const TextStyle(fontFamily: 'monospace'),
                        ),
                        const SizedBox(height: 8),
                        MobileText(
                          'Captured result · refreshed on request. Location is verified again before jumping.',
                          style: theme.textTheme.bodySmall,
                        ),
                      ],
                    ),
            ),
            if (hit != null && result != null)
              Material(
                color: theme.colorScheme.surfaceContainerLow,
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(8, 2, 8, 8),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Row(
                        children: [
                          IconButton(
                            tooltip: mobileText(
                              context,
                              'Previous output match',
                            ),
                            icon: const Icon(Icons.keyboard_arrow_up),
                            onPressed: _index > 0
                                ? () => setState(() => _index--)
                                : null,
                          ),
                          Expanded(
                            child: TextButton(
                              onPressed: () => _chooseResult(result),
                              child: Text(
                                mobileText(context, 'Match {index} / {total}', {
                                  'index': _index + 1,
                                  'total': result.hits.length,
                                }),
                                textAlign: TextAlign.center,
                              ),
                            ),
                          ),
                          IconButton(
                            tooltip: mobileText(context, 'Next output match'),
                            icon: const Icon(Icons.keyboard_arrow_down),
                            onPressed: _index < result.hits.length - 1
                                ? () => setState(() => _index++)
                                : null,
                          ),
                        ],
                      ),
                      Row(
                        children: [
                          IconButton(
                            tooltip: mobileText(context, 'Copy output match'),
                            icon: const Icon(Icons.copy),
                            onPressed: () => _copy(hit),
                          ),
                          const SizedBox(width: 8),
                          Expanded(
                            child: FilledButton.icon(
                              onPressed: () => Navigator.pop(context, hit),
                              icon: const Icon(Icons.my_location),
                              label: const MobileText('Show in terminal'),
                            ),
                          ),
                        ],
                      ),
                    ],
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
