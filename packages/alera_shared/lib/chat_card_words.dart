/// What a message says where no card is drawn: notices, lists, quotes and
/// copies show the title and the text of an `alera-card` block in place of its
/// JSON. The Host does the same; `chat_card/words.json` of alera-core holds both
/// to it.
library;

import 'dart:convert';

const _language = 'alera-card';
const _levels = 127;

/// The object in [source], read as strictly as the Host reads it: nothing
/// nested deeper, no half of a surrogate pair and no number without a value.
/// Null when it is no such object.
Map<String, Object?>? readCardObject(String source) {
  try {
    final value = jsonDecode(source);
    return value is Map<String, Object?> && _sound(value, 0) ? value : null;
  } on FormatException {
    return null;
  }
}

bool _sound(Object? value, int depth) => switch (value) {
  String() => _paired(value),
  num() => value.isFinite,
  List() =>
    depth < _levels && value.every((one) => _sound(one, depth + 1)),
  Map() =>
    depth < _levels &&
        value.entries.every(
          (one) => _sound(one.key, depth) && _sound(one.value, depth + 1),
        ),
  _ => true,
};

bool _paired(String text) {
  var high = false;
  for (final unit in text.codeUnits) {
    final low = unit >= 0xDC00 && unit <= 0xDFFF;
    if (low != high) return false;
    high = unit >= 0xD800 && unit <= 0xDBFF;
  }
  return !high;
}

final _fence = RegExp(
  r'^([ \t>]*(?:(?:[-*+]|\d+[.)])[ \t]+)?)(`{3,}|~{3,})(.*)$',
);
final _quoted = RegExp(r'^[ \t>]+');

/// [source] with each `alera-card` block replaced by its words. A block that is
/// not JSON stays, and one that was cut off keeps what can be read of it.
String chatCardWords(String source) {
  if (!source.toLowerCase().contains(_language)) return source;
  final lines = source.split('\n');
  final out = <String>[];
  for (var at = 0; at < lines.length; at++) {
    final open = _fence.firstMatch(lines[at].trimRight());
    if (open == null) {
      out.add(lines[at]);
      continue;
    }
    final start = at;
    final marks = open[2]!;
    final quoted = open[1]!.contains('>');
    final body = <String>[];
    var closed = false;
    while (++at < lines.length) {
      final end = _fence.firstMatch(lines[at].trimRight());
      if (end != null &&
          end[2]![0] == marks[0] &&
          end[2]!.length >= marks.length &&
          end[3]!.trim().isEmpty) {
        closed = true;
        break;
      }
      body.add(quoted ? lines[at].replaceFirst(_quoted, '') : lines[at]);
    }
    String? said;
    if (open[3]!.trim().toLowerCase() == _language) {
      final text = body.join('\n');
      said = _ofCard(text) ?? (closed ? null : _ofCut(text));
    }
    if (said == null) {
      out.addAll(lines.sublist(start, at < lines.length ? at + 1 : at));
    } else if (said.isNotEmpty) {
      out.addAll(said.split('\n').map((line) => quoted ? '> $line' : line));
    }
  }
  return out.join('\n');
}

String _joined(String? title, String? text) =>
    [?title, ?text].join('\n').trim();

String? _ofCard(String body) {
  final card = readCardObject(body);
  if (card == null) return null;
  final title = card['title'];
  final text = card['text'];
  return _joined(
    title is String ? title : null,
    text is String ? text : null,
  );
}

/// The title and the text of a card whose end is missing.
String _ofCut(String body) =>
    _joined(_cutString(body, 'title'), _cutString(body, 'text'));

String? _cutString(String body, String key) {
  final found = RegExp('"$key"\\s*:\\s*"((?:\\\\.|[^"\\\\])*)').firstMatch(body);
  if (found == null) return null;
  var value = found[1]!;
  // A cut may fall within an escape, which is at most six characters long.
  for (var tries = 0; tries < 6; tries++) {
    try {
      return jsonDecode('"$value"') as String;
    } on FormatException {
      if (value.isEmpty) break;
      value = value.substring(0, value.length - 1);
    }
  }
  return null;
}
