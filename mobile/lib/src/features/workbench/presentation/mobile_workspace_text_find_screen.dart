import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_search.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

/// Searches the raw local preview, not formatted Markdown or remote files.
class MobileWorkspaceTextFindScreen extends StatefulWidget {
  const MobileWorkspaceTextFindScreen({
    super.key,
    required this.relativePath,
    required this.text,
    required this.truncated,
  });

  final String relativePath;
  final String text;
  final bool truncated;

  @override
  State<MobileWorkspaceTextFindScreen> createState() =>
      _MobileWorkspaceTextFindScreenState();
}

class _MobileWorkspaceTextFindScreenState
    extends State<MobileWorkspaceTextFindScreen> {
  final _query = TextEditingController();
  final _focus = FocusNode();
  final _scroll = ScrollController();
  MobileWorkspaceTextSearchResult _result =
      const MobileWorkspaceTextSearchResult(hits: [], limited: false);
  bool _caseSensitive = false;
  int _selected = 0;
  double _rowHeight = 92;

  @override
  void dispose() {
    _query.dispose();
    _focus.dispose();
    _scroll.dispose();
    super.dispose();
  }

  void _search() {
    setState(() {
      _result = searchMobileWorkspaceText(
        widget.text,
        _query.text,
        caseSensitive: _caseSensitive,
      );
      _selected = 0;
    });
    _jump();
  }

  void _jump() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_scroll.hasClients) return;
      final offset = _selected * _rowHeight;
      _scroll.jumpTo(offset.clamp(0.0, _scroll.position.maxScrollExtent));
    });
  }

  void _move(int step) {
    if (_result.hits.isEmpty) return;
    _focus.unfocus();
    setState(() => _selected = (_selected + step) % _result.hits.length);
    _jump();
  }

  TextSpan _span(
    BuildContext context,
    MobileWorkspaceTextHit hit, {
    required int contextLength,
  }) {
    final excerpt = mobileWorkspaceTextExcerpt(
      widget.text,
      hit,
      contextLength: contextLength,
    );
    final colors = Theme.of(context).colorScheme;
    return TextSpan(
      children: [
        TextSpan(text: '${excerpt.leadingOmitted ? '…' : ''}${excerpt.before}'),
        TextSpan(
          text: excerpt.matched,
          style: TextStyle(
            backgroundColor: colors.primaryContainer,
            color: colors.onPrimaryContainer,
            fontWeight: FontWeight.bold,
          ),
        ),
        TextSpan(text: '${excerpt.after}${excerpt.trailingOmitted ? '…' : ''}'),
      ],
    );
  }

  Future<void> _openHit(int index) async {
    _focus.unfocus();
    setState(() => _selected = index);
    final hit = _result.hits[index];
    await showDialog<void>(
      context: context,
      builder: (context) => AlertDialog(
        title: MobileText(
          'Line {line}, column {column}',
          values: {'line': hit.lineNumber, 'column': hit.column},
        ),
        content: SingleChildScrollView(
          child: SelectableText.rich(
            _span(context, hit, contextLength: 512),
            style: Theme.of(context).textTheme.bodySmall
                ?.copyWith(fontFamily: AleraTokens.monoFontFamily),
          ),
        ),
        actions: [
          TextButton(
            onPressed: () async {
              await Clipboard.setData(
                ClipboardData(
                  text: widget.text.substring(hit.lineStart, hit.lineEnd),
                ),
              );
              if (context.mounted) Navigator.pop(context);
            },
            child: const MobileText('Copy line'),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const MobileText('Close'),
          ),
        ],
      ),
    );
  }

  String get _count {
    if (_query.text.isEmpty) return mobileText(context, 'Enter text to find');
    if (!isValidMobileWorkspaceTextQuery(_query.text)) {
      return mobileText(context, 'Enter at most 256 code units on one line');
    }
    if (_result.hits.isEmpty) return mobileText(context, 'No matches');
    final suffix = _result.limited ? '+' : '';
    return '${_selected + 1} / ${_result.hits.length}$suffix';
  }

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final style = Theme.of(context).textTheme.bodySmall;
    final scale = MediaQuery.textScalerOf(context).scale(14) / 14;
    _rowHeight = 92 * scale.clamp(1.0, 4.0);
    return Scaffold(
      appBar: AppBar(title: const MobileText('Find in file')),
      body: SafeArea(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: AleraTokens.contentPadding,
              child: Text(
                widget.relativePath,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: style,
              ),
            ),
            if (widget.truncated)
              const Padding(
                padding: EdgeInsets.symmetric(horizontal: 12, vertical: 4),
                child: MobileText(
                  'Search covers only the first 512 KiB of this file.',
                ),
              ),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 12),
              child: Row(
                children: [
                  Expanded(
                    child: AleraSearchField(
                      controller: _query,
                      focusNode: _focus,
                      hintText: mobileText(context, 'Find text'),
                      autofocus: true,
                      onChanged: (_) => _search(),
                    ),
                  ),
                  IconButton(
                    tooltip: mobileText(context, 'Match case'),
                    isSelected: _caseSensitive,
                    icon: const Icon(Icons.text_fields),
                    onPressed: () {
                      _caseSensitive = !_caseSensitive;
                      _search();
                    },
                  ),
                ],
              ),
            ),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 12),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      _count,
                      key: const ValueKey('file-find-count'),
                      style: style,
                    ),
                  ),
                  IconButton(
                    tooltip: mobileText(context, 'Previous match'),
                    icon: const Icon(Icons.keyboard_arrow_up),
                    onPressed: _result.hits.isEmpty ? null : () => _move(-1),
                  ),
                  IconButton(
                    tooltip: mobileText(context, 'Next match'),
                    icon: const Icon(Icons.keyboard_arrow_down),
                    onPressed: _result.hits.isEmpty ? null : () => _move(1),
                  ),
                ],
              ),
            ),
            if (_result.limited)
              const Padding(
                padding: EdgeInsets.symmetric(horizontal: 12, vertical: 4),
                child: MobileText(
                  'Only the first 5,000 matches are shown. Refine your search.',
                ),
              ),
            const Divider(height: 1),
            Expanded(
              child: ListView.builder(
                controller: _scroll,
                itemExtent: _rowHeight,
                itemCount: _result.hits.length,
                itemBuilder: (context, index) {
                  final hit = _result.hits[index];
                  final active = index == _selected;
                  return Semantics(
                    selected: active,
                    child: InkWell(
                      key: ValueKey('file-find-hit-$index'),
                      onTap: () => _openHit(index),
                      child: ColoredBox(
                        color: active
                            ? colors.secondaryContainer.withValues(alpha: .48)
                            : Colors.transparent,
                        child: Padding(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 12,
                            vertical: 8,
                          ),
                          child: Column(
                            mainAxisAlignment: MainAxisAlignment.center,
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                mobileText(
                                  context,
                                  'Line {line} · Column {column}',
                                  {
                                    'line': hit.lineNumber,
                                    'column': hit.column,
                                  },
                                ),
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: style,
                              ),
                              const SizedBox(height: 4),
                              Text.rich(
                                _span(context, hit, contextLength: 24),
                                maxLines: 2,
                                overflow: TextOverflow.ellipsis,
                                style: style?.copyWith(
                                  fontFamily: AleraTokens.monoFontFamily,
                                ),
                              ),
                            ],
                          ),
                        ),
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
