import 'dart:async';
import 'dart:convert';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

bool supportsNativeDocumentSearch(String path) {
  final lower = path.toLowerCase();
  return lower.endsWith('.docx') || lower.endsWith('.xlsx');
}

class WorkspaceDocumentSearch extends StatefulWidget {
  const WorkspaceDocumentSearch({
    super.key,
    required this.root,
    required this.path,
    required this.channel,
    this.previewId,
  });
  final String root, path;
  final MethodChannel channel;
  final int? previewId;
  @override
  WorkspaceDocumentSearchState createState() => WorkspaceDocumentSearchState();
}

class _Hit {
  const _Hit(this.location, this.before, this.matched, this.after);
  factory _Hit.fromJson(Map<String, dynamic> v) => _Hit(
    v['location'] as String,
    v['before'] as String,
    v['matched'] as String,
    v['after'] as String,
  );
  final String location, before, matched, after;
}

String _errorMessage(Object? code) => switch (code) {
  'unsupported_format' => 'Search is available for DOCX and XLSX documents.',
  'invalid_query' => 'Enter a search term (up to 256 characters).',
  'invalid_source' =>
    'The document is missing, unreadable, or outside the workspace.',
  'untrusted_source' =>
    'Search is blocked for an untrusted, protected, or non-local document.',
  'invalid_document' => 'This document is encrypted, damaged, or has an unsupported package structure.',
  'resource_limit' => 'Document search reached its safety limit. Open the document in Office to search the full content.',
  'timed_out' =>
    'Document search timed out. Try again or open the document in Office.',
  'canceled' => 'Document search canceled.',
  _ => 'The document search worker is unavailable.',
};

/// Owns a single leased, cancellable native search. Stale replies never
/// survive a query edit, close, tab switch, or disposal.
class WorkspaceDocumentSearchState extends State<WorkspaceDocumentSearch> {
  final _query = TextEditingController();
  final _focus = FocusNode();
  bool _visible = false,
      _caseSensitive = false,
      _busy = false,
      _polling = false;
  int _generation = 0, _index = 0;
  int? _id, _total;
  Timer? _timer;
  List<_Hit> _hits = const [];
  String? _error;
  int _navGeneration = 0;
  int? _navToken;
  int _navStatus = 0;
  Timer? _navTimer;
  bool _navPolling = false;

  bool get _canNavigate => widget.path.toLowerCase().endsWith('.docx');

  void _cancelNavigation([MethodChannel? oldChannel]) {
    _navGeneration++;
    _navTimer?.cancel();
    _navTimer = null;
    final token = _navToken;
    _navToken = null;
    _navStatus = 0;
    if (token != null) {
      unawaited(_sendNavigationCancel(oldChannel ?? widget.channel, token));
    }
  }

  static Future<void> _sendNavigationCancel(
    MethodChannel channel,
    int token,
  ) async {
    try {
      await channel.invokeMethod<void>('navigationCancel', {'id': token});
    } catch (_) {
      /* The preview's lease and cancellation guard also apply. */
    }
  }

  Future<void> _locate() async {
    if (!_canNavigate || _hits.isEmpty || !_visible || !mounted) return;
    _cancelNavigation();
    final token = widget.previewId;
    if (token == null) {
      setState(() => _navStatus = 3);
      return;
    }
    final generation = _navGeneration;
    final channel = widget.channel;
    final hit = _hits[_index];
    _navToken = token;
    setState(() => _navStatus = 1);
    try {
      final status = await channel.invokeMethod<int>('navigate', {
        'id': token,
        'request': jsonEncode({
          'location': hit.location,
          'before': hit.before,
          'matched': hit.matched,
          'after': hit.after,
        }),
      });
      if (!mounted || generation != _navGeneration) return;
      setState(() => _navStatus = status ?? 3);
      if (_navStatus == 1) {
        _navTimer = Timer.periodic(
          const Duration(milliseconds: 100),
          (_) => unawaited(_pollNavigation(generation, channel, token)),
        );
      }
    } catch (_) {
      if (mounted && generation == _navGeneration)
        setState(() => _navStatus = 3);
    }
  }

  Future<void> _pollNavigation(
    int generation,
    MethodChannel channel,
    int token,
  ) async {
    if (!mounted || generation != _navGeneration || _navPolling) return;
    _navPolling = true;
    try {
      final status = await channel.invokeMethod<int>('navigationStatus', {
        'id': token,
      });
      if (!mounted || generation != _navGeneration) return;
      if (status != 1) {
        _navTimer?.cancel();
        _navTimer = null;
        setState(() => _navStatus = status == null || status == 0 ? 3 : status);
      }
    } catch (_) {
      if (mounted && generation == _navGeneration) {
        _navTimer?.cancel();
        _navTimer = null;
        setState(() => _navStatus = 3);
      }
    } finally {
      _navPolling = false;
    }
  }

  String get _navigationMessage => switch (_navStatus) {
    1 => 'Locating in Word preview…',
    2 => 'Located in Word preview.',
    3 => 'Native location is unavailable for this match.',
    4 => 'Could not uniquely verify the rendered match.',
    5 => 'Native location failed; use the search result above.',
    6 => 'Native location timed out; use the search result above.',
    _ => 'Word navigation is available for uniquely verified body text.',
  };

  void open() {
    if (!mounted) return;
    setState(() => _visible = true);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _visible) {
        _focus.requestFocus();
        _query.selection = TextSelection(
          baseOffset: 0,
          extentOffset: _query.text.length,
        );
      }
    });
  }

  static Future<void> _cancel(MethodChannel channel, int id) async {
    try {
      await channel.invokeMethod<void>('searchCancel', {'id': id});
    } catch (_) {
      // The native lease also retires an unreachable job.
    }
  }

  void _invalidate([MethodChannel? previousChannel]) {
    _cancelNavigation(previousChannel);
    _generation++;
    _timer?.cancel();
    _timer = null;
    final id = _id;
    _id = null;
    _busy = false;
    if (id != null) unawaited(_cancel(previousChannel ?? widget.channel, id));
  }

  void _clearResults() {
    _total = null;
    _hits = const [];
    _index = 0;
    _error = null;
  }

  @override
  void didUpdateWidget(covariant WorkspaceDocumentSearch oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.root != widget.root ||
        oldWidget.path != widget.path ||
        oldWidget.channel != widget.channel) {
      _invalidate(oldWidget.channel);
      _clearResults();
      _query.clear();
      _visible = false;
    } else if (oldWidget.previewId != widget.previewId) {
      _cancelNavigation(oldWidget.channel);
      if (widget.previewId != null && _hits.isNotEmpty) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted) unawaited(_locate());
        });
      }
    }
  }

  @override
  void dispose() {
    _invalidate();
    _query.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _close() {
    _invalidate();
    setState(() {
      _visible = false;
      _clearResults();
    });
    _focus.unfocus();
  }

  void _changed(String _) {
    _invalidate();
    setState(_clearResults);
  }

  Future<void> _start() async {
    if (_busy || !_visible || !_query.value.composing.isCollapsed) return;
    final query = _query.text;
    if (query.trim().isEmpty || query.runes.length > 256) {
      setState(() => _error = _errorMessage('invalid_query'));
      return;
    }
    _invalidate();
    final generation = _generation;
    final channel = widget.channel;
    setState(() {
      _clearResults();
      _busy = true;
    });
    try {
      final id = await channel.invokeMethod<int>('searchStart', {
        'root': widget.root,
        'path': widget.path,
        'request': jsonEncode({
          'query': query,
          'case_sensitive': _caseSensitive,
        }),
      });
      if (!mounted || generation != _generation) {
        if (id != null && id > 0) await _cancel(channel, id);
        return;
      }
      if (id == null || id <= 0) throw StateError('search unavailable');
      _id = id;
      _timer = Timer.periodic(
        const Duration(milliseconds: 100),
        (_) => unawaited(_poll(generation, channel, id)),
      );
      unawaited(_poll(generation, channel, id));
    } catch (_) {
      if (mounted && generation == _generation) {
        _invalidate();
        setState(() => _error = _errorMessage(null));
      }
    }
  }

  Future<void> _poll(int generation, MethodChannel channel, int id) async {
    if (!mounted || generation != _generation || _polling) return;
    _polling = true;
    try {
      final raw = await channel.invokeMethod<String>('searchPoll', {'id': id});
      if (!mounted || generation != _generation || raw == null) return;
      final response = jsonDecode(raw) as Map<String, dynamic>;
      final result = response['result'] as Map<String, dynamic>?;
      final error = response['error'];
      if ((result == null) == (error == null)) throw const FormatException();
      final hits = result == null
          ? <_Hit>[]
          : (result['hits'] as List)
                .map((v) => _Hit.fromJson(v as Map<String, dynamic>))
                .toList(growable: false);
      final total = result == null ? null : result['total'] as int;
      if (hits.length > 300 || (total != null && total < hits.length)) {
        throw const FormatException();
      }
      _timer?.cancel();
      _timer = null;
      _id = null; // Native poll consumed this result.
      setState(() {
        _busy = false;
        _hits = hits;
        _total = total;
        _index = 0;
        _error = error == null ? null : _errorMessage(error);
      });
      if (hits.isNotEmpty) unawaited(_locate());
    } catch (_) {
      if (mounted && generation == _generation) {
        _invalidate();
        setState(() => _error = _errorMessage(null));
      }
    } finally {
      _polling = false;
    }
  }

  void _move(int delta) {
    if (_hits.isEmpty) return;
    setState(() => _index = (_index + delta) % _hits.length);
    unawaited(_locate());
  }

  @override
  Widget build(BuildContext context) {
    if (!_visible) {
      return Align(
        alignment: Alignment.centerRight,
        child: TextButton.icon(
          onPressed: open,
          icon: const Icon(Icons.search, size: 16),
          label: Text(context.tr('Find in document (Ctrl+F)')),
        ),
      );
    }
    final hit = _hits.isEmpty ? null : _hits[_index];
    final theme = Theme.of(context);
    final total = _total;
    final status = _busy
        ? context.tr('Searching document…')
        : total == null
        ? ''
        : total == 0
        ? context.tr('No matches')
        : '${_index + 1}/${_hits.length} · $total ${context.tr('matches')}';
    return CallbackShortcuts(
      bindings: <ShortcutActivator, VoidCallback>{
        const SingleActivator(LogicalKeyboardKey.escape): _close,
        const SingleActivator(LogicalKeyboardKey.f3): () => _move(1),
        const SingleActivator(LogicalKeyboardKey.f3, shift: true): () =>
            _move(-1),
      },
      child: Padding(
        padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            Row(
              children: [
                Expanded(
                  child: TextField(
                    key: const ValueKey('document-search-input'),
                    controller: _query,
                    focusNode: _focus,
                    maxLength: 256,
                    textInputAction: TextInputAction.search,
                    onChanged: _changed,
                    onSubmitted: (_) => unawaited(_start()),
                    decoration: InputDecoration(
                      isDense: true,
                      counterText: '',
                      hintText: context.tr('Find in document'),
                      prefixIcon: const Icon(Icons.search, size: 18),
                      border: const OutlineInputBorder(),
                    ),
                  ),
                ),
                IconButton(
                  tooltip: context.tr('Match case'),
                  isSelected: _caseSensitive,
                  onPressed: () {
                    _invalidate();
                    setState(() {
                      _caseSensitive = !_caseSensitive;
                      _clearResults();
                    });
                  },
                  icon: Text(
                    'Aa',
                    style: TextStyle(
                      fontWeight: FontWeight.bold,
                      color: _caseSensitive ? theme.colorScheme.primary : null,
                    ),
                  ),
                ),
                TextButton(
                  onPressed: _busy
                      ? () {
                          _invalidate();
                          setState(() => _error = _errorMessage('canceled'));
                        }
                      : () => unawaited(_start()),
                  child: Text(context.tr(_busy ? 'Cancel search' : 'Find')),
                ),
                IconButton(
                  tooltip: context.tr('Close search'),
                  onPressed: _close,
                  icon: const Icon(Icons.close, size: 18),
                ),
              ],
            ),
            if (_busy) const LinearProgressIndicator(minHeight: 2),
            if (status.isNotEmpty || _error != null)
              Row(
                children: [
                  Expanded(
                    child: Text(
                      _error == null ? status : context.tr(_error!),
                      style: theme.textTheme.bodySmall,
                    ),
                  ),
                  if (hit != null) ...[
                    IconButton(
                      tooltip: context.tr('Previous match'),
                      onPressed: () => _move(-1),
                      icon: const Icon(Icons.keyboard_arrow_up, size: 20),
                    ),
                    IconButton(
                      tooltip: context.tr('Next match'),
                      onPressed: () => _move(1),
                      icon: const Icon(Icons.keyboard_arrow_down, size: 20),
                    ),
                    IconButton(
                      tooltip: context.tr('Copy match'),
                      onPressed: () => unawaited(
                        Clipboard.setData(
                          ClipboardData(
                            text:
                                '${hit.location}\n${hit.before}${hit.matched}${hit.after}',
                          ),
                        ),
                      ),
                      icon: const Icon(Icons.copy, size: 16),
                    ),
                  ],
                ],
              ),
            if (hit != null) ...[
              Text(
                hit.location,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.labelMedium,
              ),
              Text.rich(
                TextSpan(
                  children: [
                    TextSpan(text: hit.before),
                    TextSpan(
                      text: hit.matched,
                      style: TextStyle(
                        backgroundColor: theme.colorScheme.primaryContainer,
                        color: theme.colorScheme.onPrimaryContainer,
                        fontWeight: FontWeight.bold,
                      ),
                    ),
                    TextSpan(text: hit.after),
                  ],
                ),
                maxLines: 3,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.bodySmall,
              ),
              if (total != null && total > _hits.length)
                Text(
                  context.tr('Showing the first 300 matches.'),
                  style: theme.textTheme.bodySmall,
                ),
              if (_canNavigate)
                Row(
                  children: [
                    Expanded(
                      child: Text(
                        context.tr(_navigationMessage),
                        style: theme.textTheme.bodySmall,
                      ),
                    ),
                    TextButton(
                      onPressed: _navStatus == 1
                          ? null
                          : () => unawaited(_locate()),
                      child: Text(context.tr('Locate')),
                    ),
                  ],
                )
              else
                Text(
                  context.tr(
                    'Match locations are shown here; the Office preview itself is not repositioned.',
                  ),
                  style: theme.textTheme.bodySmall,
                ),
            ],
          ],
        ),
      ),
    );
  }
}
