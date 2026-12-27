import 'package:alera_mobile/remote_client.dart';
import 'package:flutter/material.dart';

/// The text being edited. Paints what Find found itself, because a text field
/// hides its selection while the focus is in the search field.
class DocumentTextController extends MobileWorkspaceSyntaxController {
  DocumentTextController({required super.path, required super.text});

  static const _matchAlpha = 0.25;
  static const _currentAlpha = 0.6;

  List<MobileWorkspaceTextHit> _hits = const [];
  int _current = -1;

  void showMatches(List<MobileWorkspaceTextHit> hits, int current) {
    if (identical(hits, _hits) && current == _current) return;
    _hits = hits;
    _current = current;
    notifyListeners();
  }

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    final span = super.buildTextSpan(
      context: context,
      style: style,
      withComposing: withComposing,
    );
    // Hits of an older text would mark the wrong places.
    if (_hits.isEmpty || _hits.last.end > text.length) return span;
    return TextSpan(
      style: span.style,
      children: _marked(span.children ?? [TextSpan(text: span.text)]),
    );
  }

  List<InlineSpan> _marked(List<InlineSpan> spans) {
    final marked = <InlineSpan>[];
    var start = 0;
    var hit = 0;
    for (final span in spans) {
      final part = span as TextSpan;
      final source = part.text ?? '';
      final end = start + source.length;
      var at = start;
      while (at < end) {
        while (hit < _hits.length && _hits[hit].end <= at) {
          hit++;
        }
        final next = hit < _hits.length ? _hits[hit] : null;
        final inside = next != null && next.start <= at;
        final stop =
            (next == null
                    ? end
                    : inside
                    ? next.end
                    : next.start)
                .clamp(at, end);
        final style = part.style ?? const TextStyle();
        marked.add(
          TextSpan(
            text: source.substring(at - start, stop - start),
            style: inside
                ? style.copyWith(
                    backgroundColor: AleraTokens.warning.withValues(
                      alpha: hit == _current ? _currentAlpha : _matchAlpha,
                    ),
                  )
                : part.style,
          ),
        );
        at = stop;
      }
      start = end;
    }
    return marked;
  }
}
