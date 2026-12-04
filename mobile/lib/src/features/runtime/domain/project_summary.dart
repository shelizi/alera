import 'dart:convert';

import 'package:alera_mobile/src/core/json_payload_fields.dart';

class const ProjectSummary({
  required final String id,
  required final String name,
  required final String repoPath,
  final String kind = 'gitRepository',
  final DateTime? updatedAt,
}) {
  bool get supportsLinkedWorkspaces => kind == 'gitRepository';

  factory fromJson(Map<String, Object?> json) {
    return ProjectSummary(
      id: json.requiredString('id'),
      name: json.requiredString('name'),
      repoPath: json.requiredString('repoPath'),
      kind: json.optionalString('kind') ?? 'gitRepository',
      updatedAt: json.optionalDateTime('updatedAt'),
    );
  }
}

/// The exact project-root scope used by the shared desktop Host store.
class const MobileProjectBranchFavorites({
  required final String scopeKey,
  required final List<String> branches,
}) {
  factory fromJson(Map<String, Object?> json, String projectId) {
    final scope = json.requiredString('scopeKey');
    final raw = json['branches'];
    if (scope != jsonEncode([projectId, null]) ||
        raw is! List ||
        raw.any((value) => value is! String || value.isEmpty) ||
        raw.length > 80 ||
        raw.toSet().length != raw.length) {
      throw const FormatException('Invalid project Git favorites response.');
    }
    return MobileProjectBranchFavorites(
      scopeKey: scope,
      branches: List<String>.unmodifiable(raw.cast<String>()),
    );
  }
}

class const ProjectBranches({
  required final String projectId,
  required final List<String> branches,
  required final List<String> localBranches,
}) {
  factory fromJson(Map<String, Object?> json) {
    return ProjectBranches(
      projectId: json.requiredString('projectId'),
      branches: json.stringList('branches'),
      localBranches: json.stringList('localBranches'),
    );
  }
}
