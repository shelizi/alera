import 'package:alera_mobile/src/core/json_payload_fields.dart';

class const AgentProfileSummary({
  required final String id,
  required final String name,
  required final String agentType,
}) {
  factory fromJson(Map<String, Object?> json) {
    return AgentProfileSummary(
      id: json.requiredString('id'),
      name: json.requiredString('name'),
      agentType: json.requiredString('agentType'),
    );
  }
}

class const GeneratedWorkspaceIdentity({
  required final String workspaceName,
  required final String branchName,
});

class const AgentProfileLaunchResult({
  required final String tabId,
  required final String agentType,
});

enum MobileAgentTerminalKind { installed, profile }

/// Identity only: executables, launch commands and account settings stay
/// on the paired Host, not in the mobile new-tab menu.
class MobileAgentTerminalChoice {
  const MobileAgentTerminalChoice({
    required this.id,
    required this.name,
    required this.agentType,
    required this.kind,
  });

  final String id;
  final String name;
  final String agentType;
  final MobileAgentTerminalKind kind;
}

class MobileAgentTerminalCatalog {
  const MobileAgentTerminalCatalog({
    this.installed = const [],
    this.profiles = const [],
  });

  final List<MobileAgentTerminalChoice> installed;
  final List<MobileAgentTerminalChoice> profiles;

  factory MobileAgentTerminalCatalog.fromJson(Map<String, Object?> json) {
    List<MobileAgentTerminalChoice> parse(
      String key,
      MobileAgentTerminalKind kind,
    ) {
      final values = json[key];
      if (values is! List) {
        throw FormatException('Invalid Agent catalog.');
      }
      final seen = <String>{};
      final result = <MobileAgentTerminalChoice>[];
      for (final value in values) {
        if (value is! Map) throw FormatException('Invalid Agent identity.');
        final item = Map<String, Object?>.from(value);
        final id = item.requiredString('id');
        final name = item.requiredString('name');
        final type = kind == MobileAgentTerminalKind.installed
            ? id
            : item.requiredString('agentType');
        if (id.isEmpty || name.isEmpty || type.isEmpty || !seen.add(id)) {
          throw FormatException('Invalid or duplicate Agent catalog identity.');
        }
        result.add(
          MobileAgentTerminalChoice(
            id: id,
            name: name,
            agentType: type,
            kind: kind,
          ),
        );
      }
      return List.unmodifiable(result);
    }

    return MobileAgentTerminalCatalog(
      installed: parse('installed', MobileAgentTerminalKind.installed),
      profiles: parse('profiles', MobileAgentTerminalKind.profile),
    );
  }
}
