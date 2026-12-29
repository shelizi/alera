import 'package:alera_mobile/src/features/management_agent/application/mobile_management_memories.dart';
import 'package:alera_mobile/src/features/management_agent/infra/mobile_management_places.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:shared_preferences_platform_interface/in_memory_shared_preferences_async.dart';
import 'package:shared_preferences_platform_interface/shared_preferences_async_platform_interface.dart';

void main() {
  setUp(() {
    SharedPreferencesAsyncPlatform.instance =
        InMemorySharedPreferencesAsync.empty();
  });

  MobileManagementMemories start() =>
      MobileManagementMemories(placesOf: MobileManagementPlaces.new);

  test('the place in a chat survives a restart, not its Host', () async {
    const place = (id: 'm20', bottom: 14.0);
    final before = start().of('host', 'pairing').agent.places;
    await before.ready;
    before.setRoom('|', place);
    await before.save();

    final memories = start();
    final after = memories.of('host', 'pairing').agent.places;
    await after.ready;
    expect(after.room('|'), place);
    final other = memories.of('other', 'pairing').agent.places;
    await other.ready;
    expect(other.room('|'), isNull);

    memories.forget('host');
    await pumpEventQueue();
    expect(await SharedPreferencesAsync().getKeys(), isEmpty);
  });
}
