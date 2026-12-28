import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/domain/file_diff.dart';
import 'package:alera_web/src/features/workbench/domain/syntax_line.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The syntax colors of both versions of a file, as far as a patch has them.
class DiffColors extends ChangeNotifier {
  DiffColors(FileDiff diff, String path) {
    final rows = diff.sideBySide.whereType<DiffPair>();
    _load(path, rows.map((row) => row.left), old: true);
    _load(path, rows.map((row) => row.right), old: false);
  }

  final _offsets = {true: <int, int>{}, false: <int, int>{}};
  final _texts = {true: '', false: ''};
  final _tokens = {
    true: const <MobileSyntaxToken>[],
    false: const <MobileSyntaxToken>[],
  };
  bool _disposed = false;

  Future<void> _load(
    String path,
    Iterable<DiffLine?> lines, {
    required bool old,
  }) async {
    final language = mobileWorkspaceSyntaxLanguage(path);
    if (language == null) return;
    final text = StringBuffer();
    for (final line in lines) {
      if (line == null) continue;
      _offsets[old]![(old ? line.oldNumber : line.newNumber)!] = text.length;
      text.writeln(line.text);
    }
    final source = _texts[old] = text.toString();
    if (!mobileWorkspaceSyntaxFits(source)) return;
    // Without workers on the web this blocks, so let the plain text show first.
    await WidgetsBinding.instance.endOfFrame;
    if (_disposed) return;
    final tokens = await compute(highlightMobileWorkspaceSyntax, (
      text: source,
      language: language,
    ));
    if (_disposed) return;
    _tokens[old] = tokens;
    notifyListeners();
  }

  List<(String, MobileSyntaxKind?)> line(DiffLine line, {required bool old}) {
    final offset = _offsets[old]![old ? line.oldNumber : line.newNumber];
    final tokens = _tokens[old]!;
    if (offset == null || tokens.isEmpty) return [(line.text, null)];
    return syntaxLine(_texts[old]!, offset, offset + line.text.length, tokens);
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}

abstract final class DiffLineText {
  static const style = TextStyle(
    fontFamily: AleraTokens.monoFontFamily,
    fontSize: 12,
    height: 20 / 12,
  );

  // Laying out one enormous line, as in minified files, would freeze the page.
  static const maxLength = 5000;

  /// How wide [text] is in columns, where East Asian characters take two.
  static int columns(String text) {
    var count = 0;
    for (final rune in text.runes.take(maxLength)) {
      count += rune == 9
          ? 4
          : rune > 0x2e80
          ? 2
          : 1;
    }
    return count;
  }

  /// [line] with its syntax colors and the changed words marked.
  static TextSpan span(
    DiffLine line,
    List<(String, MobileSyntaxKind?)> parts,
    Brightness brightness,
  ) {
    final mark = _color(line.kind)?.withValues(alpha: .45);
    final spans = <TextSpan>[];
    var offset = 0;
    var next = 0;
    for (final (text, kind) in parts) {
      final color = mobileSyntaxKindColor(kind, brightness);
      final end = offset + text.length;
      for (var at = offset; at < end && at < maxLength;) {
        while (next < line.changed.length && line.changed[next].end <= at) {
          next++;
        }
        final range = next < line.changed.length ? line.changed[next] : null;
        final inside = range != null && range.start <= at;
        final limit = range == null
            ? end
            : inside
            ? range.end
            : range.start;
        final to = limit < end ? limit : end;
        spans.add(
          TextSpan(
            text: text
                .substring(at - offset, to - offset)
                .replaceAll('\t', '    '),
            style: TextStyle(
              color: color,
              backgroundColor: inside ? mark : null,
            ),
          ),
        );
        at = to;
      }
      offset = end;
    }
    if (line.text.length > maxLength) spans.add(const TextSpan(text: '...'));
    return TextSpan(style: style, children: spans);
  }
}

Color? _color(DiffLineKind kind) => switch (kind) {
  .added => AleraTokens.success,
  .removed => AleraTokens.error,
  .context => null,
};

/// The line numbers and the text of one side.
class const DiffCell({
  super.key,
  required final DiffLine? line,
  required final List<int?> numbers,
  required final double gutter,
  required final DiffColors colors,

  /// Which version's colors to use.
  required final bool old,

  /// How far long lines are moved. Null wraps them instead.
  required final ScrollController? across,
  required final double textWidth,

  /// Whether this is the change the user moved to.
  required final bool marked,

  /// Whether a change starts here, which shows that its lines can be chosen.
  final bool starts = false,

  /// The numbers of the line were clicked, at a global position.
  final ValueChanged<Offset>? onTap,
}) extends StatelessWidget {
  Widget _gutter(Widget child) => onTap == null
      ? child
      : MouseRegion(
          cursor: SystemMouseCursors.click,
          child: GestureDetector(
            behavior: .opaque,
            onTapUp: (tap) => onTap!(tap.globalPosition),
            onSecondaryTapUp: (tap) => onTap!(tap.globalPosition),
            child: child,
          ),
        );

  @override
  Widget build(BuildContext context) {
    final line = this.line;
    if (line == null) {
      return const ColoredBox(color: AleraTokens.surfaceElevated);
    }
    final color = _color(line.kind);
    final number = DiffLineText.style.copyWith(
      color: color ?? AleraTokens.foregroundFaint,
    );
    final text = ListenableBuilder(
      listenable: colors,
      builder: (context, _) => Text.rich(
        DiffLineText.span(
          line,
          colors.line(line, old: old),
          Theme.of(context).brightness,
        ),
        softWrap: across == null,
      ),
    );
    return Container(
      foregroundDecoration: marked
          ? const BoxDecoration(
              border: Border(
                left: BorderSide(color: AleraTokens.accent, width: 2),
              ),
            )
          : null,
      color: color?.withValues(alpha: .08),
      child: Row(
        crossAxisAlignment: .start,
        children: [
          SelectionContainer.disabled(
            child: _gutter(
              Row(
                children: [
                  for (final value in numbers)
                    Container(
                      width: gutter,
                      padding: const EdgeInsets.only(right: AleraTokens.space6),
                      child: Text(
                        value == null ? '' : '$value',
                        textAlign: .right,
                        style: number,
                      ),
                    ),
                  SizedBox(
                    width: AleraTokens.space12,
                    child: starts && onTap != null
                        ? Icon(
                            LucideIcons.squareCheck,
                            size: AleraTokens.space12,
                            color: number.color,
                          )
                        : Text(switch (line.kind) {
                            .added => '+',
                            .removed => '-',
                            .context => '',
                          }, style: number),
                  ),
                ],
              ),
            ),
          ),
          Expanded(
            child: across == null
                ? text
                : ClipRect(
                    child: ListenableBuilder(
                      listenable: across!,
                      builder: (_, child) => Transform.translate(
                        offset: Offset(
                          across!.hasClients ? -across!.offset : 0,
                          0,
                        ),
                        child: child,
                      ),
                      child: SizedBox(
                        height: AleraTokens.space20,
                        child: OverflowBox(
                          alignment: .topLeft,
                          minWidth: 0,
                          maxWidth: double.infinity,
                          child: text,
                        ),
                      ),
                    ),
                  ),
          ),
        ],
      ),
    );
  }
}
