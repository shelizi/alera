import 'package:alera_management_ui/alera_management_ui.dart';

class _MemoryAgentTypeFilterStore implements AgentTypeFilterStore {
  Set<String> _saved = const <String>{};

  @override
  Future<Set<String>> load() async => _saved;

  @override
  Future<void> save(Set<String> keys) async => _saved = Set<String>.from(keys);
}

AgentTypeFilterStore createAgentTypeFilterStore() =>
    _MemoryAgentTypeFilterStore();
