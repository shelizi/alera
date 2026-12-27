import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/features/workbench/domain/syntax_line.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/domain/workspace_text_format.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

/// Numbered, colored, read-only text. Only visible lines are laid out.
class const DocumentTextView({
  super.key,
  required final MobileWorkspaceTextPreview preview,

  /// Where to start reading. Opening the same line again scrolls back to it.
  final WorkbenchDocument? document,
}) extends StatefulWidget {
  @override
  State<DocumentTextView> createState() => _DocumentTextViewState();
}

class _DocumentTextViewState extends State<DocumentTextView> {
  static const _gutterWidth = 56.0;
  // Laying out one enormous line, as in minified files, would freeze the page.
  static const _maxLineLength = 5000;
  // Lines shown above the one that was asked for.
  static const _linesAbove = 4;

  final _firstLine = GlobalKey();

  late String _text;
  late List<int> _starts;
  List<MobileSyntaxToken> _tokens = const [];

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void didUpdateWidget(DocumentTextView old) {
    super.didUpdateWidget(old);
    if (old.preview.text != widget.preview.text) _load();
  }

  Future<void> _load() async {
    final text = _text = WorkspaceTextFormat.normalize(widget.preview.text);
    _starts = MobileWorkspaceLineIndex(text).starts;
    _tokens = const [];
    final language = mobileWorkspaceSyntaxLanguage(widget.preview.relativePath);
    if (language == null || !mobileWorkspaceSyntaxFits(text)) return;
    // Without workers on the web this blocks, so let the plain text show first.
    await WidgetsBinding.instance.endOfFrame;
    if (!mounted || text != _text) return;
    final tokens = await compute(highlightMobileWorkspaceSyntax, (
      text: text,
      language: language,
    ));
    if (mounted && text == _text) setState(() => _tokens = tokens);
  }

  /// A final line break ends the last line instead of starting another.
  int get _lineCount => _text.isEmpty || _text.endsWith('\n')
      ? _starts.length - 1
      : _starts.length;

  TextSpan _line(int index, Brightness brightness) {
    final start = _starts[index];
    final next = index + 1 < _starts.length
        ? _starts[index + 1] - 1
        : _text.length;
    final long = next - start > _maxLineLength;
    final end = long ? start + _maxLineLength : next;
    return TextSpan(
      children: [
        for (final (part, kind) in syntaxLine(_text, start, end, _tokens))
          TextSpan(
            text: part,
            style: TextStyle(color: mobileSyntaxKindColor(kind, brightness)),
          ),
        if (long) const TextSpan(text: '...'),
      ],
    );
  }

  Widget _row(int index, int? target, TextStyle gutter, Brightness brightness) {
    final row = Row(
      crossAxisAlignment: .start,
      children: [
        SizedBox(
          width: _gutterWidth,
          child: SelectionContainer.disabled(
            child: Text('${index + 1}', style: gutter, textAlign: .right),
          ),
        ),
        const SizedBox(width: AleraTokens.space12),
        Expanded(
          child: Text.rich(
            _line(index, brightness),
            style: AleraTokens.monoStyle,
          ),
        ),
      ],
    );
    return index == target
        ? ColoredBox(color: AleraTokens.accentSubtle, child: row)
        : row;
  }

  @override
  Widget build(BuildContext context) {
    final target = switch (widget.document?.line) {
      final line? when line <= _lineCount => line - 1,
      _ => null,
    };
    final first = target == null || target < _linesAbove
        ? 0
        : target - _linesAbove;
    final gutter = AleraTokens.monoStyle.copyWith(
      color: AleraTokens.foregroundFaint,
    );
    final brightness = Theme.of(context).brightness;
    return Column(
      children: [
        if (widget.preview.truncated)
          const Padding(
            padding: EdgeInsets.all(AleraTokens.space8),
            child: Tr('Only the beginning of this large file is shown.'),
          ),
        Expanded(
          child: SelectionArea(
            // Lines wrap, so only a list that starts there can find a line.
            child: CustomScrollView(
              key: target == null ? null : ObjectKey(widget.document),
              center: _firstLine,
              slivers: [
                SliverList.builder(
                  itemCount: first,
                  itemBuilder: (_, index) =>
                      _row(first - 1 - index, target, gutter, brightness),
                ),
                SliverPadding(
                  key: _firstLine,
                  padding: first == 0
                      ? const EdgeInsets.symmetric(vertical: AleraTokens.space8)
                      : const EdgeInsets.only(bottom: AleraTokens.space8),
                  sliver: SliverList.builder(
                    itemCount: _lineCount - first,
                    itemBuilder: (_, index) =>
                        _row(first + index, target, gutter, brightness),
                  ),
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}
