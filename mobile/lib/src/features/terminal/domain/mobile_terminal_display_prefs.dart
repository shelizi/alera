/// Device-local display preferences. No Host setting or runtime mutation.
class MobileTerminalDisplayPrefs {
  const MobileTerminalDisplayPrefs({
    this.fontSize = 13,
    this.lineHeight = 1.2,
    this.compactPadding = false,
    this.cursorBlink = false,
  });

  static const defaults = MobileTerminalDisplayPrefs();
  static const minFontSize = 9.0;
  static const maxFontSize = 22.0;
  static const minLineHeight = 1.0;
  static const maxLineHeight = 1.6;

  final double fontSize;
  final double lineHeight;
  final bool compactPadding;
  final bool cursorBlink;

  static double _number(
    Object? value,
    double fallback,
    double min,
    double max,
  ) => value is num && value.isFinite
      ? value.toDouble().clamp(min, max)
      : fallback;

  factory MobileTerminalDisplayPrefs.fromJson(Map<String, Object?> data) =>
      MobileTerminalDisplayPrefs(
        fontSize: _number(
          data['fontSize'],
          defaults.fontSize,
          minFontSize,
          maxFontSize,
        ),
        lineHeight: _number(
          data['lineHeight'],
          defaults.lineHeight,
          minLineHeight,
          maxLineHeight,
        ),
        compactPadding: data['compactPadding'] == true,
        cursorBlink: data['cursorBlink'] == true,
      );

  MobileTerminalDisplayPrefs copyWith({
    double? fontSize,
    double? lineHeight,
    bool? compactPadding,
    bool? cursorBlink,
  }) => MobileTerminalDisplayPrefs.fromJson({
    'fontSize': fontSize ?? this.fontSize,
    'lineHeight': lineHeight ?? this.lineHeight,
    'compactPadding': compactPadding ?? this.compactPadding,
    'cursorBlink': cursorBlink ?? this.cursorBlink,
  });

  Map<String, Object?> toJson() => {
    'fontSize': fontSize,
    'lineHeight': lineHeight,
    'compactPadding': compactPadding,
    'cursorBlink': cursorBlink,
  };

  @override
  bool operator ==(Object other) =>
      other is MobileTerminalDisplayPrefs &&
      fontSize == other.fontSize &&
      lineHeight == other.lineHeight &&
      compactPadding == other.compactPadding &&
      cursorBlink == other.cursorBlink;

  @override
  int get hashCode =>
      Object.hash(fontSize, lineHeight, compactPadding, cursorBlink);
}
