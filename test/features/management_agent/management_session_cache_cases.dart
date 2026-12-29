// Pure Dart cases: can also run directly in a checkout without Flutter
// package resolution. The Flutter test entry point calls the same cases.
import '../../../packages/alera_management/lib/alera_management.dart';

void check(bool value, String message) {
  if (!value) throw StateError(message);
}

void rejects(void Function() fn, String message) {
  try {
    fn();
  } on FormatException {
    return;
  }
  throw StateError(message);
}

ManagementJson message(String text) => {
  'kind': 'update',
  'update': {
    'sessionUpdate': 'agent_message_chunk',
    'content': {'type': 'text', 'text': text},
  },
};
ManagementJson stored(
  int seq,
  String generation,
  int cursor,
  ManagementJson event,
) => {
  'sequence': seq,
  'generation': generation,
  'cursor': cursor,
  'event': event,
};
ManagementJson tail(
  String id,
  List<ManagementJson> items, {
  bool older = false,
}) => {
  'managementSessionId': id,
  'items': items,
  'nextBeforeSequence': items.isEmpty ? null : items.first['sequence'],
  'latestSequence': items.isEmpty ? null : items.last['sequence'],
  'hasOlder': older,
  'historyPruned': false,
};
ManagementJson forward(
  String id,
  int after,
  List<ManagementJson> items, {
  bool more = false,
}) => {
  'managementSessionId': id,
  'items': items,
  'nextSequence': items.isEmpty ? after : items.last['sequence'],
  'hasMore': more,
  'historyPruned': false,
};
ManagementJson live(
  String generation,
  int after,
  List<ManagementJson> events, {
  int? first,
}) {
  final start = (first ?? 1) > after + 1 ? (first! - 1) : after;
  return {
    'generation': generation,
    'firstCursor': first ?? 1,
    'historyGap': start > after,
    'nextCursor': start + events.length,
    'latestCursor': start + events.length,
    'hasMore': false,
    'items': [
      for (var i = 0; i < events.length; i++)
        {'cursor': start + i + 1, 'event': events[i]},
    ],
  };
}

void runManagementSessionCacheCases() {
  final cache = ManagementSessionCache('a');
  cache.appendTail(
    tail('a', [stored(20, 'g1', 4, message('middle'))], older: true),
  );
  check(cache.messages.single.text == 'middle', 'latest retained page first');
  final middleKey = cache.messages.single.key;
  check(middleKey == 'g1:4', 'message identity comes from first event');
  cache.appendTail(
    tail('a', [stored(2, 'g0', 1, message('older'))]),
    before: 20,
  );
  check(
    cache.messages.map((m) => m.text).join('|') == 'older|middle',
    'older page prepended',
  );
  check(cache.messages.last.key == middleKey, 'prepend retains row identity');
  check(cache.afterSequence == 20, 'older page cannot rewind forward cursor');
  cache.selectGeneration('g1');
  check(cache.liveCursor == 4, 'resume live cursor from durable history');
  cache.appendLive(
    live('g1', 4, [
      message(' end'),
      {
        'kind': 'permission',
        'params': {'secret': 'x'},
      },
    ]),
    after: 4,
  );
  check(cache.messages.last.text == 'middle end', 'streamed chunks merge');
  check(cache.messages.last.key == middleKey, 'streaming retains row identity');
  check(cache.eventCount == 3, 'permission payload is not cached');
  cache.appendForward(
    forward('a', 20, [stored(25, 'g1', 5, message(' end'))]),
    after: 20,
  );
  check(cache.eventCount == 3, 'durable/live deduplication');
  check(
    cache.messages.last.key == middleKey,
    'durable replacement retains row identity',
  );
  check(
    cache.messages.last.text == 'middle end',
    'no duplicate assistant chunks',
  );
  check(cache.liveCursor == 6, 'durable catchup cannot rewind live cursor');
  cache.appendLive(
    live('g1', 6, [
      {'kind': 'update', 'replay': true, 'update': message('replay')['update']},
      message('!'),
    ]),
    after: 6,
  );
  check(cache.messages.last.text == 'middle end!', 'native replay excluded');
  rejects(
    () => cache.appendLive(live('g2', 8, [message('wrong')]), after: 8),
    'wrong generation admitted',
  );
  rejects(
    () => cache.appendForward(
      forward('b', 25, [stored(26, 'g1', 8, message('bad'))]),
      after: 25,
    ),
    'wrong session admitted',
  );
  final malformed = live('g1', 8, [message('partial'), message('broken')]);
  (malformed['items'] as List).last['cursor'] = 99;
  rejects(
    () => cache.appendLive(malformed, after: 8),
    'partial malformed page admitted',
  );
  check(
    cache.liveCursor == 8 && cache.messages.last.text == 'middle end!',
    'malformed page must be atomic',
  );
  cache.appendForward(
    forward('a', 25, [stored(30, 'g1', 8, message('!'))]),
    after: 25,
  );
  cache.selectGeneration('g2');
  check(cache.liveCursor == 0 && !cache.historyGap, 'clean generation change');
  cache.appendLive(live('g2', 0, [message('new')]), after: 0);
  check(
    cache.messages.last.text == 'new',
    'chunks cannot merge across generations',
  );
  cache.selectGeneration('g3');
  check(cache.historyGap, 'uncommitted history gap exposed');
  check(
    cache.messages.last.text == 'middle end!',
    'old durable conversation retained',
  );

  final gap = ManagementSessionCache('a');
  gap.appendTail(tail('a', []));
  gap.selectGeneration('g');
  gap.appendLive(live('g', 0, [message('available')], first: 4), after: 0);
  check(gap.historyGap && gap.liveCursor == 4, 'live retention gap indicated');

  final bounded = ManagementSessionCache('a', maxEvents: 2, maxChars: 1024);
  bounded.appendTail(
    tail('a', [
      stored(1, 'g', 1, message('a')),
      stored(2, 'g', 2, message('b')),
    ]),
  );
  bounded.appendForward(
    forward('a', 2, [stored(3, 'g', 3, message('c'))]),
    after: 2,
  );
  check(bounded.eventCount == 2 && bounded.localLimit, 'bounded cache');
  check(bounded.messages.single.text == 'bc', 'newest suffix kept');

  final memory = ManagementSessionMemory(maxCachedSessions: 2);
  memory.selectedId = 'a';
  memory.saveDraft('a', 'first draft');
  memory.saveDraft('b', 'second draft');
  final first = memory.cache('a');
  memory.saveHistoryOrigin('a', 'g1:4');
  memory.cache('b');
  memory.saveHistoryOrigin('b', 'g2:1');
  const place = (
    message: 'm',
    bottom: -18.0,
    last: 'n',
    length: 3,
    ended: false,
  );
  memory.places.setChat('b', place);
  check(identical(first, memory.cache('a')), 'cache reused after switch');
  memory.cache('c');
  check(
    memory.historyOrigin('a') == 'g1:4',
    'retained cache keeps center identity',
  );
  check(memory.historyOrigin('b') == null, 'evicted history origin is removed');
  check(memory.places.chat('b') == place, 'the place survives cache eviction');
  check(
    memory.draft('a') == 'first draft' && memory.draft('b') == 'second draft',
    'independent drafts',
  );
  check(memory.places.chat('a') == null, 'independent places');
  check(identical(first, memory.cache('a')), 'recent cache retained');
  final pending = memory.beginPrompt(
    const ManagementScope('a', 'g1'),
    'first draft',
  )!;
  check(
    memory.beginPrompt(const ManagementScope('a', 'g1'), 'duplicate') == null,
    'inflight prompt cannot duplicate',
  );
  check(
    memory.beginPrompt(const ManagementScope('b', 'g2'), 'second draft') !=
        null,
    'other session can submit independently',
  );
  memory.finishPrompt(pending, accepted: false);
  check(
    memory.pendingPrompt('a')?.uncertain == true,
    'unknown outcome retained',
  );
  check(
    memory.draft('a') == 'first draft',
    'uncertain submission retains draft',
  );
  memory.acknowledgeUnknownPrompt('a');
  final retried = memory.beginPrompt(
    const ManagementScope('a', 'g1'),
    'first draft',
  )!;
  memory.saveDraft('a', 'changed while submitting');
  memory.finishPrompt(retried, accepted: true);
  check(
    memory.draft('a') == 'changed while submitting',
    'acknowledgement never clears edited draft',
  );
  memory.clear();
  check(
    memory.selectedId == null && memory.draft('a').isEmpty,
    'Host reset clears previous data',
  );
}

Future<void> runManagementRpcCases() async {
  final requests = <(String, ManagementJson, Duration)>[];
  final client = ManagementAgentClient((type, payload, timeout) async {
    requests.add((type, payload, timeout));
    return <String, Object?>{'accepted': true, 'items': []};
  });
  const a = ManagementScope('session-a', 'generation-a');
  const b = ManagementScope('session-b', 'generation-b');
  await client.sessions(includeArchived: true);
  await client.createSession(
    id: a.sessionId,
    provider: 'claude',
    title: 'Daily',
    mcpEnabled: true,
  );
  await client.start(a.sessionId);
  await client.history(a.sessionId);
  await client.history(a.sessionId, after: 12);
  await client.history(a.sessionId, before: 8);
  await client.prompt(a, 'first');
  await client.prompt(b, 'second');
  await client.events(a, 4);
  await client.cancel(b, 'turn-b');
  await client.permission(a, 'turn-a', 'permission-a', null);
  await client.decide(b, 'turn-b', 'action-b', false);
  await client.stop(a);
  check(
    requests[1].$2['managementSessionId'] == a.sessionId,
    'creation keeps caller identity',
  );
  check(
    requests[2].$1 == 'managementAgent.startSession' &&
        requests[2].$2.length == 1,
    'saved start cannot override provider',
  );
  check(
    requests[3].$2['afterSequence'] == null &&
        requests[3].$2['beforeSequence'] == null,
    'default newest history',
  );
  check(
    requests[4].$2['afterSequence'] == 12 &&
        requests[5].$2['beforeSequence'] == 8,
    'history cursor direction',
  );
  for (final (type, payload, timeout) in requests.skip(6)) {
    final expected =
        type == 'managementAgent.cancel' ||
            type == 'managementAgent.actionDecision' ||
            payload['text'] == 'second'
        ? b
        : a;
    check(
      payload['managementSessionId'] == expected.sessionId &&
          payload['generation'] == expected.generation,
      'scope mismatch: $type',
    );
    if (type == 'managementAgent.actionDecision')
      check(timeout == const Duration(seconds: 180), 'action timeout');
  }
  check(requests.last.$1 == 'managementAgent.stop', 'explicit stop only');
  try {
    await client.history(a.sessionId, after: 1, before: 2);
    throw StateError('ambiguous cursor accepted');
  } on ArgumentError {}
}

Future<void> main() async {
  runManagementSessionCacheCases();
  await runManagementRpcCases();
  print('Management session cache and RPC cases passed.');
}
