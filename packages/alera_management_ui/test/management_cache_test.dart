import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_cache_time.dart';
import 'package:alera_management_ui/src/management_colors.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

Map<String, Object?> _cache(
  Duration left, {
  String basis = 'estimated',
  bool keeping = true,
}) => {
  // A little more, so the shown minute does not change during the test.
  'expiresAt': DateTime.now()
      .toUtc()
      .add(left + const Duration(seconds: 50))
      .toIso8601String(),
  'basis': basis,
  'contextTokens': 186000,
  'keeping': keeping,
};

void main() {
  Future<void> shows(WidgetTester tester, Map<String, Object?> cache) =>
      tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: ManagementCacheTime(cache: ManagementCache.fromJson(cache)!),
          ),
        ),
      );
  String about(WidgetTester tester) =>
      tester.widget<Tooltip>(find.byType(Tooltip)).message!;

  testWidgets('the time says how sure it is', (tester) async {
    await shows(tester, _cache(const Duration(minutes: 42)));
    expect(find.text('~42 min · 186k'), findsOneWidget);
    expect(about(tester), contains('Estimated.'));
    expect(about(tester), contains('Alera asks before it ends.'));

    await shows(
      tester,
      _cache(const Duration(minutes: 9), basis: 'configured'),
    );
    expect(find.byIcon(Icons.tune), findsOneWidget);
    expect(about(tester), contains('By your setting, not found out.'));
    expect(
      tester.widget<Text>(find.text('9 min · 186k')).style!.color,
      ManagementColors.waiting,
    );

    await shows(tester, {
      ..._cache(const Duration(minutes: -5), keeping: false),
      'stopped': 'idleUser',
    });
    expect(find.text('Cache Expired · 186k'), findsOneWidget);
    expect(about(tester), contains('you wrote nothing for a while'));

    // Nobody knows the end, so nothing counts down.
    await shows(tester, {'contextTokens': 900, 'keeping': false});
    expect(find.text('900'), findsOneWidget);
    expect(find.byIcon(Icons.hourglass_bottom), findsNothing);
    await close(tester);
  });

  group('settings', () {
    late Rooms rooms;
    late List<Map<String, Object?>> asked;
    setUp(() {
      asked = [];
      rooms = Rooms()
        ..host.memory.selectedRoom = ''
        ..lead = bot
        ..leadSettings = {
          'id': bot,
          'name': 'Scout',
          'provider': 'claude',
          'choosesModel': true,
          'cache': _cache(const Duration(minutes: 30)),
        }
        ..extra = {
          'features': ['wakesADay', 'reminder', 'keepWarm'],
          'wakesADay': 200,
          'remindMinutes': 10,
          'keepWarm': {
            'enabled': true,
            'idleHours': 5,
            'silentMinutes': 20,
            'checksToday': 4,
            'agents': [
              for (final (type, name, minutes) in [
                ('claude', 'Claude Code', 50),
                ('grok', 'Grok', null),
              ])
                {
                  'agentType': type,
                  'name': name,
                  'enabled': minutes != null,
                  'minutes': minutes,
                  'defaultMinutes': minutes,
                  'known': minutes != null,
                },
            ],
          },
        };
      rooms.host.answers['setBotWakesADay'] = (request) {
        asked.add(request);
        rooms.extra = {...rooms.extra, 'wakesADay': request['limit']};
        return {'saved': true};
      };
      rooms.host.answers['setRoomReminder'] = (request) {
        asked.add(request);
        return {'saved': true};
      };
      rooms.host.answers['setRoomKeepWarm'] = (request) {
        asked.add(request);
        return {'saved': true};
      };
    });

    Future<void> open(WidgetTester tester) async {
      await tester.pumpWidget(rooms.panel());
      await settle(tester);
      await tester.tap(find.byKey(const Key('management-cache-time')));
      await tester.pumpAndSettle();
    }

    testWidgets('the daily limit is saved when its field is left', (
      tester,
    ) async {
      await open(tester);
      final limit = find.byKey(const Key('management-wakes-a-day'));
      await tester.enterText(limit, '5000');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(asked, [
        {'limit': 1000},
      ]);
      expect(
        find.descendant(of: limit, matching: find.text('1000')),
        findsOneWidget,
      );
      // An empty field keeps what was there.
      await tester.enterText(limit, '');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(asked, hasLength(1));
      await close(tester);
    });

    testWidgets('the time until a reminder stays within its limits', (
      tester,
    ) async {
      await open(tester);
      final minutes = find.byKey(const Key('management-remind-minutes'));
      expect(
        find.descendant(of: minutes, matching: find.text('10')),
        findsOneWidget,
      );
      await tester.enterText(minutes, '2');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(asked, [
        {'minutes': 5},
      ]);
      await close(tester);
    });

    testWidgets('each Agent has its own switch and minutes', (tester) async {
      await open(tester);
      Switch of(String agent) =>
          tester.widget(find.byKey(ValueKey('management-keep-$agent')));
      expect(of('claude').value, true);
      expect(of('grok').value, false);
      // Its time is unknown, so it needs one first.
      expect(of('grok').onChanged, null);
      final minutes = find.byKey(const Key('management-keep-minutes-grok'));
      await tester.ensureVisible(minutes);
      await tester.enterText(minutes, '15');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('management-keep-claude')));
      await tester.pumpAndSettle();
      expect(asked, [
        {
          'agents': {
            'grok': {'minutes': 15},
          },
        },
        {
          'agents': {
            'claude': {'enabled': false},
          },
        },
      ]);
      await close(tester);
    });

    testWidgets('a used up limit says what to do and leads to it', (
      tester,
    ) async {
      rooms.say(
        'Scout has used all',
        project: '',
        more: {
          'author': 'bot',
          'authorId': bot,
          'authorName': 'Scout',
          'event': 'wakesUsedUp',
          'wakes': {'used': 200, 'limit': 200},
        },
      );
      await tester.pumpWidget(rooms.panel());
      await settle(tester);
      expect(
        find.textContaining(
          'Scout has used all 200 automatic turns',
          findRichText: true,
        ),
        findsOneWidget,
      );
      await tester.tap(find.text('Automatic Checks'));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('management-wakes-a-day')), findsOneWidget);
      await close(tester);
    });
  });
}
