/// Which differences in white space count as changes.
enum DiffWhitespace(final String label) {
  normal('Normal'),
  ignoreEol('Ignore End-of-Line Whitespace'),
  ignoreChanges('Ignore Whitespace Changes'),
  ignoreAll('Ignore All Whitespace');

  static final _spaces = RegExp(r'\s+');

  /// What is left of [line] to compare.
  String compared(String line) => switch (this) {
    .normal => line,
    .ignoreEol => line.trimRight(),
    .ignoreChanges => line.trimRight().replaceAll(_spaces, ' '),
    .ignoreAll => line.replaceAll(_spaces, ''),
  };
}

/// How changes are shown. Kept for every file and the next visit.
class const DiffOptions({
  final bool sideBySide = true,
  final bool wholeFile = false,
  final bool wordWrap = false,
  final DiffWhitespace whitespace = DiffWhitespace.normal,
}) {
  factory fromJson(Map<String, Object?> json) => DiffOptions(
    sideBySide: json['sideBySide'] != false,
    wholeFile: json['wholeFile'] == true,
    wordWrap: json['wordWrap'] == true,
    whitespace:
        DiffWhitespace.values.asNameMap()[json['whitespace']] ?? .normal,
  );

  Map<String, Object?> toJson() => {
    'sideBySide': sideBySide,
    'wholeFile': wholeFile,
    'wordWrap': wordWrap,
    'whitespace': whitespace.name,
  };

  DiffOptions copyWith({
    bool? sideBySide,
    bool? wholeFile,
    bool? wordWrap,
    DiffWhitespace? whitespace,
  }) => DiffOptions(
    sideBySide: sideBySide ?? this.sideBySide,
    wholeFile: wholeFile ?? this.wholeFile,
    wordWrap: wordWrap ?? this.wordWrap,
    whitespace: whitespace ?? this.whitespace,
  );
}
