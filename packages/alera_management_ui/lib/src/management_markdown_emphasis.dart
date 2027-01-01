import 'package:markdown/markdown.dart' as md;

/// `*`, `**` and `~~` also open or close right beside Chinese, Japanese or
/// Korean words and their full-width signs.
///
/// CommonMark reads `**標題：**內容` as plain stars: a run behind a sign and
/// before a letter cannot close. These languages put no space there. Text
/// without such characters is read as before. The GPUI app does the same in
/// `desktop_gpui/src/cjk_emphasis.rs`; both are held to
/// `test/fixtures/cjk_emphasis.json`.
final List<md.InlineSyntax> managementCjkEmphasisSyntaxes = List.unmodifiable([
  _CjkDelimiterSyntax(r'\*+', 0x2a, [
    md.DelimiterTag('em', 1),
    md.DelimiterTag('strong', 2),
  ]),
  _CjkDelimiterSyntax('~+', 0x7e, [
    md.DelimiterTag('del', 1),
    md.DelimiterTag('del', 2),
  ]),
]);

class _CjkDelimiterSyntax extends md.DelimiterSyntax {
  _CjkDelimiterSyntax(
    super.pattern,
    int startCharacter,
    List<md.DelimiterTag> tags,
  ) : super(
        requiresDelimiterRun: true,
        allowIntraWord: true,
        startCharacter: startCharacter,
        tags: tags,
      );

  @override
  bool onMatch(md.InlineParser parser, Match match) {
    final start = parser.pos;
    final end = start + match[0]!.length;
    final text = md.Text(parser.source.substring(start, end));
    final run = md.DelimiterRun.tryParse(
      parser,
      start,
      end,
      syntax: this,
      node: text,
      allowIntraWord: true,
      tags: tags!,
    )!;
    parser
      ..pushDelimiter(_relaxed(run, parser.source, start, end))
      ..addNode(text);
    return true;
  }
}

md.DelimiterRun _relaxed(
  md.DelimiterRun run,
  String source,
  int start,
  int end,
) {
  final before = _runeBefore(source, start);
  final after = end < source.length ? source.substring(end).runes.first : null;
  if (!_isCjk(before) && !_isCjk(after)) return run;
  // A slash or a file ending beside the stars is a glob, such as `**/*.dart`.
  final globAfter =
      _isSlash(after) ||
      after == 0x2e &&
          end + 1 < source.length &&
          _asciiWord.hasMatch(source[end + 1]);
  return _Run(
    run,
    canOpen: run.canOpen || !_isSpace(after) && !globAfter,
    canClose: run.canClose || !_isSpace(before) && !_isSlash(before),
  );
}

final _asciiWord = RegExp('[A-Za-z0-9]');

int? _runeBefore(String source, int at) {
  if (at == 0) return null;
  final last = source.codeUnitAt(at - 1);
  if (last >= 0xdc00 && last <= 0xdfff && at > 1) {
    return source.substring(at - 2, at).runes.first;
  }
  return last;
}

bool _isSpace(int? rune) =>
    rune == null ||
    md.DelimiterRun.unicodeWhitespace.contains(String.fromCharCode(rune));

bool _isSlash(int? rune) => rune == 0x2f || rune == 0x5c;

bool _isCjk(int? rune) =>
    rune != null &&
    (rune >= 0x3001 && rune <= 0x30ff ||
        rune >= 0x3400 && rune <= 0x4dbf ||
        rune >= 0x4e00 && rune <= 0x9fff ||
        rune >= 0xac00 && rune <= 0xd7af ||
        rune >= 0xf900 && rune <= 0xfaff ||
        rune >= 0xff00 && rune <= 0xffef ||
        rune >= 0x20000 && rune <= 0x3ffff);

class _Run implements md.DelimiterRun {
  _Run(this._run, {required this.canOpen, required this.canClose});

  final md.DelimiterRun _run;

  @override
  final bool canOpen;

  @override
  final bool canClose;

  @override
  md.Text get node => _run.node;

  @override
  set node(md.Text value) => _run.node = value;

  @override
  bool get isActive => _run.isActive;

  @override
  set isActive(bool value) => _run.isActive = value;

  @override
  int get char => _run.char;

  @override
  int get length => _run.length;

  @override
  md.DelimiterSyntax get syntax => _run.syntax;

  @override
  bool get allowIntraWord => _run.allowIntraWord;

  @override
  List<md.DelimiterTag> get tags => _run.tags;
}
