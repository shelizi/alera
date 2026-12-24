import 'package:alera_mobile/src/features/management_agent/application/mobile_management_memories.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('unsent text outlives a page, not its pairing', () {
    final memories = MobileManagementMemories();
    final first = memories.of('host', 'pairing one');
    first.bots.saveDraft('chat', 'Not sent yet');
    expect(memories.of('host', 'pairing one').bots.draft('chat'), isNotEmpty);
    expect(memories.of('host', 'pairing one').agent.draft('chat'), isEmpty);
    expect(memories.of('other', 'pairing one').bots.draft('chat'), isEmpty);

    expect(memories.of('host', 'pairing two').bots.draft('chat'), isEmpty);
    expect(first.bots.draft('chat'), isEmpty);

    memories.of('host', 'pairing two').bots.saveDraft('chat', 'Again');
    memories.forget('host');
    expect(memories.of('host', 'pairing two').bots.draft('chat'), isEmpty);
  });
}
