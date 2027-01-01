import 'package:alera_management/alera_management.dart';
import 'package:flutter_test/flutter_test.dart';

const _generation = 'g';

Map<String, Object?> _prompt(String text, [int? at]) => {
  'kind': 'userPrompt',
  'text': text,
  'at': ?at,
};

Map<String, Object?> _chunk(String text, [int? at]) => {
  'kind': 'update',
  'at': ?at,
  'update': {
    'sessionUpdate': 'agent_message_chunk',
    'content': {'type': 'text', 'text': text},
  },
};

Map<String, Object?> _stored(List<Map<String, Object?>> events) => {
  'managementSessionId': 's',
  'items': [
    for (final (index, event) in events.indexed)
      {
        'sequence': index + 1,
        'generation': _generation,
        'cursor': index + 1,
        'event': event,
      },
  ],
  'nextBeforeSequence': 1,
  'latestSequence': events.length,
  'hasOlder': false,
};

void _live(ManagementSessionCache cache, List<Map<String, Object?>> events) {
  final after = cache.liveCursor;
  cache.appendLive({
    'generation': _generation,
    'items': [
      for (final (index, event) in events.indexed)
        {'cursor': after + index + 1, 'event': event},
    ],
    'nextCursor': after + events.length,
    'firstCursor': 1,
    'latestCursor': after + events.length,
    'historyGap': false,
    'hasMore': false,
  }, after: after);
}

List<int?> _times(ManagementSessionCache cache) => [
  for (final message in cache.messages) message.at?.millisecondsSinceEpoch,
];

void main() {
  test('old and new messages stand side by side', () {
    final cache = ManagementSessionCache('s')
      ..appendTail(
        _stored([
          _prompt('old'),
          _chunk('older reply'),
          _prompt('new', 1000),
          _chunk('reply', 2000),
        ]),
      );
    expect(_times(cache), [null, null, 1000, 2000]);
  });

  test('a streamed reply keeps the time it began, also once saved', () {
    final events = [
      _prompt('hello', 1000),
      _chunk('one ', 2000),
      _chunk('two', 3000),
    ];
    final cache = ManagementSessionCache('s')..selectGeneration(_generation);
    _live(cache, events.sublist(0, 2));
    expect(_times(cache), [1000, 2000]);
    _live(cache, events.sublist(2));
    expect(_times(cache), [1000, 2000]);
    final reloaded = ManagementSessionCache('s')..appendTail(_stored(events));
    expect(_times(reloaded), [1000, 2000]);
  });

  test('a Host without the field gives no time', () {
    final cache = ManagementSessionCache('s')
      ..appendTail(_stored([_prompt('hello'), _chunk('hi')]));
    expect(_times(cache), [null, null]);
  });
}
