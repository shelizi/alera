import 'package:alera_mobile/remote_client.dart';

/// What the workbench is showing. A deeper level is empty until it is chosen.
class const WorkbenchPlace({
  required final String runtimeId,
  final String? workspaceId,
  final String? tabId,

  /// Files opened beside the terminals, in tab order.
  final List<WorkbenchDocument> documents = const [],

  /// The open file used last. It covers the terminal while [showDocument].
  final WorkbenchDocument? document,
  final bool showDocument = false,
}) {
  factory fromJson(Map<String, Object?> json) => WorkbenchPlace(
    runtimeId: json['runtimeId']! as String,
    workspaceId: json['workspaceId'] as String?,
    tabId: json['tabId'] as String?,
    documents: [
      for (final document in json['documents'] as List<Object?>? ?? const [])
        .fromJson(document! as Map<String, Object?>),
    ],
    document: switch (json['document']) {
      final Map<String, Object?> document => .fromJson(document),
      _ => null,
    },
    showDocument: json['showDocument'] == true,
  );

  Map<String, Object?> toJson() => {
    'runtimeId': runtimeId,
    'workspaceId': ?workspaceId,
    'tabId': ?tabId,
    if (documents.isNotEmpty)
      'documents': [for (final document in documents) document.toJson()],
    'document': ?document?.toJson(),
    if (showDocument) 'showDocument': true,
  };
}

/// A file opened beside the terminals: its text, or its changes in one area.
class const WorkbenchDocument({
  required final String path,
  final MobileGitDiffArea? area,
}) {
  factory fromJson(Map<String, Object?> json) => WorkbenchDocument(
    path: json['path']! as String,
    area: switch (json['area']) {
      final String name => MobileGitDiffArea.values.byName(name),
      _ => null,
    },
  );

  Map<String, Object?> toJson() => {'path': path, 'area': ?area?.name};

  String get name => path.split('/').last;

  @override
  bool operator ==(Object other) =>
      other is WorkbenchDocument && other.path == path && other.area == area;

  @override
  int get hashCode => Object.hash(path, area);
}

/// Keeps the place across a page reload.
abstract interface class WorkbenchPlaceStore {
  String? read();

  /// Null removes the saved place.
  void write(String? place);
}
