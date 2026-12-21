import 'dart:convert';
import 'dart:io';

import 'package:alera/src/features/management_agent/application/management_bot_navigation.dart';
import 'package:alera/src/features/management_agent/application/management_bots_store.dart';
import 'package:alera/src/features/management_agent/presentation/management_bots_pane.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

const botId = '00000000-0000-4000-8000-000000000001';
const oldId = '00000000-0000-4000-8000-000000000011';
const otherId = '00000000-0000-4000-8000-000000000012';
const bot = ManagementBot(
  id: botId,
  name: 'Release helper',
  purpose: 'Local note',
  sessionIds: [oldId],
);

final class _MemoryStore implements ManagementBotsRepository {
  List<ManagementBot> bots = [bot];
  @override
  Future<List<ManagementBot>> load() async => bots;
  @override
  Future<void> save(List<ManagementBot> bots) async {
    this.bots = List.of(bots);
  }
}

final class _Host implements RuntimeHostClient {
  final requests = <String>[];
  final records = <Map<String, Object?>>[
    {'id': oldId, 'title': 'Existing', 'provider': 'codex'},
    {'id': otherId, 'title': 'Unlinked', 'provider': 'claude'},
  ];
  Map<String, Object?>? created;

  @override
  Stream<RuntimeHostEvent> get runtimeEvents => const Stream.empty();

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async {
    requests.add(type);
    switch (type) {
      case 'managementAgent.sessions':
        return {
          'items': [
            for (final row in records) {'record': row},
          ],
        };
      case 'managementAgent.providers':
        return {
          'items': [
            {'provider': 'codex', 'available': true},
          ],
        };
      case 'managementAgent.createSession':
        created = Map.of(payload);
        final row = {
          'id': payload['managementSessionId'],
          'provider': payload['provider'],
          'title': payload['title'],
        };
        records.add(row);
        return {'record': row};
      default:
        throw StateError('Unexpected Host call: $type');
    }
  }
}

void main() {
  test(
    'local metadata survives reopen and archive, isolated per Host',
    () async {
      final temp = await Directory.systemTemp.createTemp('alera-bots-test');
      addTearDown(() => temp.delete(recursive: true));
      final hostA = Directory('${temp.path}/a');
      final hostB = Directory('${temp.path}/b');
      final store = ManagementBotsStore(() async => hostA);
      expect(await store.load(), isEmpty);
      await store.save([bot]);
      final reopened = ManagementBotsStore(() async => hostA);
      expect((await reopened.load()).single.toJson(), bot.toJson());
      final archived = bot.copyWith(archived: true, purpose: 'Changed');
      await reopened.save([archived]);
      expect((await store.load()).single.toJson(), archived.toJson());
      expect(await ManagementBotsStore(() async => hostB).load(), isEmpty);
    },
  );

  test('the same Host conversation cannot be linked to two Bots', () {
    const duplicate = ManagementBot(
      id: '00000000-0000-4000-8000-000000000002',
      name: 'Other Bot',
      purpose: '',
      sessionIds: [oldId],
    );
    expect(
      () => ManagementBotsStore.decode(
        jsonEncode({
          'version': 1,
          'bots': [bot.toJson(), duplicate.toJson()],
        }),
      ),
      throwsFormatException,
    );
  });

  testWidgets('Bots links, opens and creates exact stopped Host sessions', (
    tester,
  ) async {
    final host = _Host();
    final store = _MemoryStore();
    final navigation = ManagementBotNavigation();
    final container = ProviderContainer(
      overrides: [runtimeHostClientProvider.overrideWithValue(host)],
    );
    addTearDown(container.dispose);
    addTearDown(navigation.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(
          home: Scaffold(
            body: ManagementBotsPane(store: store, navigation: navigation),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Existing'));
    await tester.pump();
    final original = navigation.value;
    expect(original?.sessionId, oldId);
    expect(original?.host, same(host));

    await tester.tap(find.text('Link existing session'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Unlinked'));
    await tester.pumpAndSettle();
    expect(store.bots.single.sessionIds, [oldId, otherId]);

    await tester.tap(find.byKey(const Key('management-bot-new-session')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('management-bot-session-provider')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('codex').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Create session'));
    await tester.pumpAndSettle();

    expect(host.created!['mcpEnabled'], false);
    final newId = host.created!['managementSessionId'];
    expect(store.bots.single.sessionIds, [oldId, otherId, newId]);
    expect(navigation.value?.sessionId, newId);
    expect(host.requests, [
      'managementAgent.sessions',
      'managementAgent.sessions',
      'managementAgent.providers',
      'managementAgent.createSession',
    ]);
  });
}
