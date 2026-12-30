import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_chat_sync_controller.dart';
import 'package:flutter_test/flutter_test.dart';

const id = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa';
const generation = 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb';

ManagementJson view({String liveSession = id, int latestCursor = 1}) => {
  'record': {
    'id': id,
    'title': 'Chat',
    'provider': 'claude',
    'revision': 1,
    'historyEpoch': 0,
  },
  'live': {
    'phase': 'ready',
    'generation': generation,
    'managementSessionId': liveSession,
    'latestCursor': latestCursor,
    'historySavedThroughCursor': 0,
  },
};

void main() {
  ManagementChatSyncController controller(
    ManagementAgentClient client,
    ManagementSessionMemory memory,
  ) => ManagementChatSyncController(
    client: client,
    memory: memory,
    mobile: () => false,
    canRead: () => true,
    refresh: () async {},
  );

  test('session list validation rejects duplicate identities', () async {
    final row = {
      'record': {'id': id, 'revision': 1},
      'live': const <String, Object?>{},
    };
    final client = ManagementAgentClient.mobile((method, payload, _) async {
      if (method.endsWith('.sessions')) {
        return {
          'items': [row, row],
        };
      }
      throw StateError('Unexpected request: $method');
    });
    final memory = ManagementSessionMemory();
    final sync = controller(client, memory);

    await expectLater(
      sync.syncSessionList(isCurrent: () => true, busy: () => false),
      throwsA(isA<FormatException>()),
    );
    expect(sync.listLoaded, isFalse);
    expect(sync.listDirty, isTrue);
  });

  test('a change while the list is read keeps it due', () async {
    late ManagementChatSyncController sync;
    final client = ManagementAgentClient.mobile((method, payload, _) async {
      sync.noteListChange();
      return {'items': <Object?>[]};
    });
    sync = controller(client, ManagementSessionMemory());
    await sync.syncSessionList(isCurrent: () => true, busy: () => false);
    expect(sync.listLoaded, isTrue);
    expect(sync.listDirty, isTrue);
  });

  test('session list synchronization replaces the shared summaries', () async {
    final row = {
      'record': {'id': id, 'revision': 1},
      'live': const <String, Object?>{},
    };
    final client = ManagementAgentClient.mobile((method, payload, _) async {
      if (method.endsWith('.sessions')) {
        return {
          'items': [row],
        };
      }
      throw StateError('Unexpected request: $method');
    });
    final memory = ManagementSessionMemory();
    final sync = controller(client, memory);

    final result = await sync.syncSessionList(
      isCurrent: () => true,
      busy: () => false,
    );

    expect(result, isNotNull);
    expect(result!.ids, {id});
    expect(sync.sessions, [row]);
    expect(memory.sessionSummaries, [row]);
    expect(sync.listLoaded, isTrue);
    expect(sync.listDirty, isFalse);
  });

  test(
    'conversation synchronization reads live events and settles outgoing',
    () async {
      final client = ManagementAgentClient.mobile((method, payload, _) async {
        if (method.endsWith('.sessionStatus')) return view();
        if (method.endsWith('.sessionHistory')) {
          return {
            'managementSessionId': id,
            'items': <Object?>[],
            'nextBeforeSequence': null,
            'latestSequence': null,
            'hasOlder': false,
            'historyPruned': false,
            'nextSequence': payload['afterSequence'] ?? 0,
            'hasMore': false,
          };
        }
        if (method.endsWith('.events')) {
          return {
            'generation': generation,
            'items': [
              {
                'cursor': 1,
                'event': {'kind': 'userPrompt', 'text': 'hello'},
              },
            ],
            'historyGap': false,
            'firstCursor': 1,
            'nextCursor': 1,
            'latestCursor': 1,
            'hasMore': false,
          };
        }
        throw StateError('Unexpected request: $method');
      });
      final memory = ManagementSessionMemory()
        ..setOutgoing(id, ManagementOutgoing('hello', const []));
      final sync = controller(client, memory);
      var statusApplied = false;
      var verified = false;

      final result = await sync.syncConversation(
        id: id,
        isCurrent: () => true,
        busy: () => false,
        drawnCaughtUp: false,
        syncDraft: (_) {},
        forgetTranscript: () {},
        statusApplied: (_) => statusApplied = true,
        markStatusVerified: () => verified = true,
      );

      expect(verified, isTrue);
      expect(statusApplied, isTrue);
      expect(result, isNotNull);
      expect(result!.arrived, isTrue);
      expect(result.cache.messages.single.text, 'hello');
      expect(memory.outgoing(id), isNull);
      expect(sync.historyCaughtUp, isTrue);
      expect(sync.fresh, isTrue);
      expect(sync.refreshAgain, isFalse);
    },
  );

  test('older history pagination appends a whole earlier turn', () async {
    final newer = {
      'sequence': 2,
      'generation': generation,
      'cursor': 2,
      'event': {'kind': 'userPrompt', 'text': 'new'},
    };
    final older = {
      'sequence': 1,
      'generation': generation,
      'cursor': 1,
      'event': {'kind': 'userPrompt', 'text': 'old'},
    };
    final client = ManagementAgentClient.mobile((method, payload, _) async {
      if (method.endsWith('.sessionStatus')) return view(latestCursor: 2);
      if (method.endsWith('.sessionHistory')) {
        final before = payload['beforeSequence'] as int?;
        final items = before == 2 ? [older] : [newer];
        return {
          'managementSessionId': id,
          'items': items,
          'nextBeforeSequence': items.first['sequence'],
          'latestSequence': items.last['sequence'],
          'hasOlder': before == null,
          'historyPruned': false,
          'nextSequence': payload['afterSequence'] ?? items.last['sequence'],
          'hasMore': false,
        };
      }
      if (method.endsWith('.events')) {
        return {
          'generation': generation,
          'items': <Object?>[],
          'historyGap': false,
          'firstCursor': 1,
          'nextCursor': 2,
          'latestCursor': 2,
          'hasMore': false,
        };
      }
      throw StateError('Unexpected request: $method');
    });
    final memory = ManagementSessionMemory();
    final sync = controller(client, memory);
    await sync.syncConversation(
      id: id,
      isCurrent: () => true,
      busy: () => false,
      drawnCaughtUp: false,
      syncDraft: (_) {},
      forgetTranscript: () {},
      statusApplied: (_) {},
      markStatusVerified: () {},
    );

    final admitted = <String>[];
    var notifications = 0;
    await sync.loadOlder(
      id: id,
      isCurrent: () => true,
      busy: () => false,
      notify: () => notifications++,
      admitEarlierAnswers: (messages) =>
          admitted.addAll(messages.map((message) => message.text)),
    );

    expect(memory.cache(id).messages.map((message) => message.text), [
      'old',
      'new',
    ]);
    expect(memory.cache(id).hasOlder, isFalse);
    expect(admitted, ['old', 'new']);
    expect(notifications, 3);
    expect(sync.loadingOlder, isFalse);
  });

  test('conversation synchronization rejects a foreign generation', () async {
    final client = ManagementAgentClient.mobile((method, payload, _) async {
      if (method.endsWith('.sessionStatus')) {
        return view(liveSession: 'cccccccc-cccc-4ccc-8ccc-cccccccccccc');
      }
      throw StateError('Unexpected request: $method');
    });
    final memory = ManagementSessionMemory();
    final sync = controller(client, memory);

    await expectLater(
      sync.syncConversation(
        id: id,
        isCurrent: () => true,
        busy: () => false,
        drawnCaughtUp: false,
        syncDraft: (_) {},
        forgetTranscript: () {},
        statusApplied: (_) {},
        markStatusVerified: () {},
      ),
      throwsA(isA<FormatException>()),
    );
    expect(sync.fresh, isFalse);
    expect(sync.status, isEmpty);
  });
}
