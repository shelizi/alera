const mobileEditorAutosaveKey = 'alera.mobile.editor.autosave';

class MobileEditorAutosavePrefs {
  const MobileEditorAutosavePrefs({
    this.enabled = false,
    this.delaySeconds = 1,
  });

  static const defaults = MobileEditorAutosavePrefs();
  static const minDelaySeconds = 1;
  static const maxDelaySeconds = 60;

  final bool enabled;
  final int delaySeconds;

  factory MobileEditorAutosavePrefs.fromJson(Map<String, Object?> json) =>
      MobileEditorAutosavePrefs(
        enabled: json['enabled'] == true,
        delaySeconds: json['delaySeconds'] is int
            ? (json['delaySeconds'] as int).clamp(
                minDelaySeconds,
                maxDelaySeconds,
              )
            : defaults.delaySeconds,
      );

  Map<String, Object?> toJson() => {
    'enabled': enabled,
    'delaySeconds': delaySeconds,
  };

  MobileEditorAutosavePrefs copyWith({bool? enabled, int? delaySeconds}) =>
      MobileEditorAutosavePrefs.fromJson({
        'enabled': enabled ?? this.enabled,
        'delaySeconds': delaySeconds ?? this.delaySeconds,
      });
}
