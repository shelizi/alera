import 'package:alera_management/alera_management.dart';

/// Sorted, but the default Agent of the user comes first when it can be used.
List<String> managementAgentsInOrder(Iterable<String> ids, Object? chosen) {
  final agents = ids.toSet().toList()..sort();
  if (agents.remove(chosen)) agents.insert(0, chosen! as String);
  return agents;
}

/// Agents that can be used on the computer of [client].
Future<List<String>> managementAvailableAgents(
  ManagementAgentClient client,
) async {
  final rows = await client.providers();
  final preferences = (await client.preferences())['preferences'];
  return managementAgentsInOrder([
    for (final row in rows)
      if (row case {'available': true, 'provider': final String id}) id,
  ], preferences is Map ? preferences['defaultProvider'] : null);
}
