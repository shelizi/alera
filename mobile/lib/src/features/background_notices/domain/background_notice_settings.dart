import 'package:alera_mobile/src/features/background_notices/domain/room_notice.dart';

/// What this phone tells its user while the app is in the background.
class const BackgroundNoticeSettings({
  final bool enabled = false,

  /// Work that ended, well or not.
  final bool work = true,
  final bool questions = true,
  final bool replies = true,

  /// Whether a locked phone shows what a message says.
  final bool textWhenLocked = false,
}) {
  factory fromJson(Map<String, Object?> json) => BackgroundNoticeSettings(
    enabled: json['enabled'] == true,
    work: json['work'] != false,
    questions: json['questions'] != false,
    replies: json['replies'] != false,
    textWhenLocked: json['textWhenLocked'] == true,
  );

  Map<String, Object?> toJson() => {
    'enabled': enabled,
    'work': work,
    'questions': questions,
    'replies': replies,
    'textWhenLocked': textWhenLocked,
  };

  bool wants(RoomNoticeKind kind) => switch (kind) {
    .done || .failed => work,
    .question => questions,
    .reply => replies,
  };

  BackgroundNoticeSettings copyWith({
    bool? enabled,
    bool? work,
    bool? questions,
    bool? replies,
    bool? textWhenLocked,
  }) => BackgroundNoticeSettings(
    enabled: enabled ?? this.enabled,
    work: work ?? this.work,
    questions: questions ?? this.questions,
    replies: replies ?? this.replies,
    textWhenLocked: textWhenLocked ?? this.textWhenLocked,
  );
}
