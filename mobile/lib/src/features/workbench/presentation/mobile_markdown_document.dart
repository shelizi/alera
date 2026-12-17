import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_markdown_preview.dart';
import 'package:flutter/material.dart';

/// Native, selectable, passive Markdown. No image fetches, link launches or
/// HTML execution. The saved desktop fragment is revealed by its actual layout.
class MobileMarkdownDocument extends StatefulWidget {
  const MobileMarkdownDocument({
    super.key,
    required this.source,
    required this.fragment,
    required this.truncated,
  });

  final String source;
  final String? fragment;
  final bool truncated;

  @override
  State<MobileMarkdownDocument> createState() => _MobileMarkdownDocumentState();
}

class _MobileMarkdownDocumentState extends State<MobileMarkdownDocument> {
  final _anchorKey = GlobalKey();
  late List<MobileMarkdownLine> _lines;
  int? _anchor;
  int _revision = 0;

  @override
  void initState() {
    super.initState();
    _resolve();
  }

  @override
  void didUpdateWidget(covariant MobileMarkdownDocument oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.source != widget.source ||
        oldWidget.fragment != widget.fragment) {
      _resolve();
    }
  }

  void _resolve() {
    _lines = parsePassiveMarkdown(widget.source);
    final fragment = widget.fragment;
    _anchor = fragment == null
        ? null
        : mobileMarkdownHeadingIndex(_lines, fragment);
    final revision = ++_revision;
    if (_anchor == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || revision != _revision) return;
      final anchor = _anchorKey.currentContext;
      if (anchor != null) {
        Scrollable.ensureVisible(anchor, alignment: 0, duration: Duration.zero);
      }
    });
  }

  TextSpan _span(Iterable<MobileMarkdownLine> lines) => TextSpan(
    children: [
      for (final line in lines)
        TextSpan(
          text: '${line.text}\n',
          style: TextStyle(
            fontWeight: line.kind == .heading
                ? FontWeight.bold
                : FontWeight.normal,
            fontStyle: line.kind == .quote
                ? FontStyle.italic
                : FontStyle.normal,
            fontSize: line.kind == .heading ? (line.level <= 2 ? 19 : 15) : 13,
            fontFamily: line.kind == .code ? AleraTokens.monoFontFamily : null,
            color: line.kind == .code
                ? Theme.of(context).colorScheme.primary
                : null,
          ),
        ),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final anchor = _anchor;
    final style = Theme.of(context).textTheme.bodySmall;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (widget.fragment?.trim().isNotEmpty == true && anchor == null)
          Padding(
            padding: const EdgeInsets.only(bottom: AleraTokens.space8),
            child: MobileText(
              widget.truncated
                  ? 'Saved heading is not present in the loaded preview.'
                  : 'Saved heading is not present in this document.',
            ),
          ),
        if (anchor == null)
          SelectableText.rich(_span(_lines), style: style)
        else
          SelectionArea(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (anchor > 0)
                  Text.rich(_span(_lines.take(anchor)), style: style),
                KeyedSubtree(
                  key: _anchorKey,
                  child: Text.rich(
                    _span([_lines[anchor]]),
                    key: const ValueKey('markdown-saved-heading'),
                    style: style,
                  ),
                ),
                if (anchor + 1 < _lines.length)
                  Text.rich(_span(_lines.skip(anchor + 1)), style: style),
              ],
            ),
          ),
      ],
    );
  }
}
