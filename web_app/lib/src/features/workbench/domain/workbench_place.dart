/// What the workbench is showing. A deeper level is empty until it is chosen.
class const WorkbenchPlace({
  required final String runtimeId,
  final String? workspaceId,
  final String? tabId,
}) {
  factory fromJson(Map<String, Object?> json) => WorkbenchPlace(
    runtimeId: json['runtimeId']! as String,
    workspaceId: json['workspaceId'] as String?,
    tabId: json['tabId'] as String?,
  );

  Map<String, Object?> toJson() => {
    'runtimeId': runtimeId,
    'workspaceId': ?workspaceId,
    'tabId': ?tabId,
  };
}

/// Keeps the place across a page reload.
abstract interface class WorkbenchPlaceStore {
  String? read();

  /// Null removes the saved place.
  void write(String? place);
}
