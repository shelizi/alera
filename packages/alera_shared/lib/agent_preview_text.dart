import 'chat_card_words.dart';

/// A prompt or message of an Agent as the plain text of a preview.
///
/// A startup command that could not be pasted reaches the Agent with ` ⏎ `
/// for its line breaks, and the Agent reports it that way. Older Hosts wrote
/// `<LF>` and `<TAB>`.
/// Markdown marks are dropped because a preview does not render them. Code keeps
/// what is between its marks.
String agentPreviewText(String source) {
  final lines = <String>[];
  var fenced = false;
  final broken = chatCardWords(
    source
        .replaceAll(' \u23CE ', '\n')
        .replaceAll('<LF>', '\n')
        .replaceAll('<TAB>', ' '),
  );
  for (final raw in broken.split('\n')) {
    if (raw.trimLeft().startsWith('```')) {
      fenced = !fenced;
      continue;
    }
    final line = fenced ? raw.trimRight() : _plain(raw.trim());
    if (line.isNotEmpty) lines.add(line);
  }
  return lines.join('\n');
}

final _codeSpan = RegExp(r'(`+)(.+?)\1');
final _kept = RegExp('\u0000(\\d+)\u0000');
final _blockMark = RegExp(r'^(?:#{1,6}\s+|>\s+)+');
final _link = RegExp(
  r'(?<![\w\]])!?\[([^\]\n]*)\]\((?:[^()\s]|\([^()\s]*\))*\)',
);

// A slash beside the stars is a file pattern such as `src/**/*.dart`.
final _bold = RegExp(r'\*\*(?=[^\s*/])(.+?)(?<=[^\s*/])\*\*');

// A preview cut short can hold an opening mark only.
final _openBold = RegExp(r'(?<=^|\s)\*\*(?=[^\s*/])');

String _plain(String line) {
  final code = <String>[];
  return line
      .replaceAllMapped(_codeSpan, (match) {
        code.add(match.group(2)!);
        return '\u0000${code.length - 1}\u0000';
      })
      .replaceFirst(_blockMark, '')
      .replaceAllMapped(_link, (match) => match.group(1)!)
      .replaceAllMapped(_bold, (match) => match.group(1)!)
      .replaceAll(_openBold, '')
      .replaceAll('`', '')
      .replaceAllMapped(_kept, (match) => code[int.parse(match.group(1)!)]);
}
