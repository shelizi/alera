import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_localizations.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' show id;
import 'management_rooms_test.dart' hide main;

const line = Key('management-room-working');
const list = Key('management-room-working-list');
const row = ValueKey('management-waiting-ask');
const answer = ValueKey('management-waiting-answer-ask');
const agree = Key('management-room-agree');
const refuse = Key('management-room-refuse');
const dismiss = Key('management-room-dismiss');

Finder inList(Finder what) =>
    find.descendant(of: find.byKey(list), matching: what);

/// The Host as it lists what waits, and closes it.
class Waiting extends Rooms {
  Waiting() {
    settings = true;
    leadSettings = {
      'id': bot,
      'name': 'Scout',
      'instructions': '',
      'provider': 'claude',
      'chatId': id,
      'phase': 'ready',
    };
    host.memory.selectedRoom = '';
    host.answers['answerRoomQuestion'] = (request) {
      sent.add(request);
      final question = _of(request['questionId']);
      question['open'] = false;
      question['answers'] = request['choices'];
      question['own'] = request['own'];
      publish();
      return {'message': messages.last};
    };
    host.answers['dismissRoomQuestion'] = (request) {
      dismissed.add(request);
      end(request['questionId'] as String, {'how': 'notNeeded'});
      return const {'closed': true};
    };
    host.answers['resolveBotCreationQuestion'] = (request) {
      resolved.add(request);
      final question = _of(request['questionId']);
      question['open'] = false;
      question['answers'] = [
        request['approved'] == true ? [0] : [1],
      ];
      publish();
      return {
        'kind': request['approved'] == true
            ? 'botCreated'
            : 'botCreationCancelled',
      };
    };
    publish();
  }
  bool shows = false;

  @override
  List<ManagementJson> get work => [
    for (final item in super.work)
      {
        ...item,
        if (shows)
          'activity': {'state': 'waiting', 'since': '2026-12-25T10:00:00Z'},
      },
  ];
  final sent = <ManagementJson>[];
  final dismissed = <ManagementJson>[];
  final resolved = <ManagementJson>[];
  List<ManagementJson> bots = const [];
  List<String> features = const ['waiting', 'ownAnswers'];

  Map<String, Object?> _of(Object? id) =>
      messages.firstWhere((one) => one['id'] == id)['question']!
          as Map<String, Object?>;

  void publish() {
    extra = {
      'features': features,
      'questions': [
        for (final message in messages)
          if (message['question'] case {'open': true}) message,
      ],
      'waiting': bots,
    };
    changes.add(null);
  }

  void ask(String id, {String? assignment}) {
    say(
      'Push main?',
      id: id,
      more: {
        'author': assignment == null ? 'bot' : 'worker',
        'authorId': assignment ?? bot,
        'authorName': assignment == null ? 'Scout' : 'Codex',
        'assignmentId': ?assignment,
        'question': <String, Object?>{
          'open': true,
          'confirm': {'affects': 'Everyone gets the new version.'},
          'items': [
            {
              'question': 'Push main?',
              'multiple': false,
              'options': [
                {'label': 'Agree', 'description': ''},
                {'label': "Don't", 'description': ''},
              ],
            },
          ],
        },
      },
    );
    publish();
  }

  void askBot({bool defaults = false, String avatar = 'review'}) {
    say(
      'Create Bot "Helper"?\nPurpose / instructions: Review changes\nAgent: Codex',
      id: 'bot-preview',
      more: {
        'author': 'bot',
        'authorId': bot,
        'authorName': 'Scout',
        'question': <String, Object?>{
          'open': true,
          'confirm': {
            'affects': 'The Bot will be saved.',
            'botCreation': {
              'botId': 'new-bot',
              'homeSessionId': 'new-chat',
              'name': 'Helper',
              'purpose': defaults ? '' : 'Review changes',
              'avatar': defaults ? 'bot' : avatar,
              'provider': 'codex',
              if (!defaults) 'model': 'gpt-5.2-codex',
              if (!defaults) 'effort': 'high',
            },
          },
          'items': [
            {
              'question': 'Create Bot "Helper"?',
              'multiple': false,
              'options': [
                {'label': 'Agree', 'description': ''},
                {'label': "Don't", 'description': ''},
              ],
            },
          ],
        },
      },
    );
    publish();
  }

  void end(String id, ManagementJson ended) {
    _of(id)
      ..['open'] = false
      ..['ended'] = ended;
    publish();
  }
}

void main() {
  late Waiting rooms;

  Future<void> open(
    WidgetTester tester, {
    bool phone = false,
    bool readOnly = false,
    Locale? locale,
  }) async {
    final panel = rooms.panel(
      expanded: !phone,
      phone: phone,
      readOnly: readOnly,
    );
    await tester.pumpWidget(
      locale == null
          ? panel
          : ManagementLocaleScope(locale: locale, child: panel),
    );
    await settle(tester);
  }

  setUp(() {
    rooms = Waiting()..state = 'accepted';
  });

  for (final phone in [false, true]) {
    testWidgets('a question is answered in the list, phone $phone', (
      tester,
    ) async {
      rooms.ask('ask');
      await open(tester, phone: phone);
      // Nobody works, and the number shows while the list is closed.
      expect(
        find.text(
          phone
              ? 'To Confirm 1 · Scout · Push main?'
              : '1 Waiting for You · Scout · Push main?',
        ),
        findsOne,
      );
      await tester.tap(find.byKey(const Key('management-room-working-all')));
      await settle(tester);
      expect(inList(find.text('Waiting for You (1)')), findsOne);
      expect(inList(find.byKey(agree)), findsNothing);
      await tester.tap(find.byKey(answer));
      await settle(tester);
      expect(
        inList(find.text('Affects: Everyone gets the new version.')),
        findsOne,
      );
      await tester.ensureVisible(inList(find.byKey(agree)));
      await tester.tap(inList(find.byKey(agree)));
      await settle(tester);
      expect(rooms.sent.single['questionId'], 'ask');
      expect(rooms.sent.single['choices'], [
        [0],
      ]);
      expect(find.byKey(line), findsNothing);
      expect(tester.takeException(), isNull);
      await close(tester);
    });

    testWidgets('the row leads to the card, phone $phone', (tester) async {
      rooms.ask('ask');
      for (var i = 0; i < 30; i++) {
        rooms.say('Note $i\n\nwith a second line');
      }
      rooms.publish();
      await open(tester, phone: phone);
      expect(find.byKey(agree), findsNothing);
      await tester.tap(find.byKey(const Key('management-room-working-all')));
      await settle(tester);
      await tester.tap(find.text('Scout · Push main?').last);
      await tester.pumpAndSettle(
        const Duration(milliseconds: 50),
        EnginePhase.sendSemanticsUpdate,
        const Duration(seconds: 5),
      );
      expect(find.byKey(agree), findsOne);
      expect(find.byKey(row), phone ? findsNothing : findsOne);
      await close(tester);
    });
  }

  testWidgets('the right button copies what a row of the list says', (
    tester,
  ) async {
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied = (call.arguments as Map)['text'] as String;
        }
        return null;
      },
    );
    rooms.ask('ask');
    await open(tester);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    await tester.tapAt(
      tester.getTopLeft(find.byKey(row)) + const Offset(60, 10),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Copy'));
    await tester.pumpAndSettle();
    expect(copied, startsWith('Scout · Push main?'));
    await close(tester);
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      null,
    );
  });

  testWidgets('a refusal and own words are answers too', (tester) async {
    rooms.ask('ask');
    await open(tester);
    await tester.tap(find.byKey(refuse));
    await settle(tester);
    expect(rooms.sent.last['choices'], [
      [1],
    ]);
    // What was chosen shows in the language of the app.
    expect(find.text("Don't"), findsOne);

    rooms.ask('next');
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-room-write')));
    await settle(tester);
    expect(find.byKey(agree), findsNothing);
    await tester.enterText(
      find.byKey(const ValueKey('management-room-own-0')),
      'Tomorrow',
    );
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-room-answer')));
    await settle(tester);
    expect(rooms.sent.last['own'], ['Tomorrow']);
    expect(rooms.sent.last['choices'], [<int>[]]);
    await close(tester);
  });

  for (final phone in [false, true]) {
    testWidgets(
      'a Bot preview uses the explicit creation control, phone $phone',
      (tester) async {
        rooms.askBot();
        await open(tester, phone: phone);
        await tester.tap(find.byKey(const Key('management-room-working-all')));
        await settle(tester);
        await tester.tap(find.text('Scout · Create Bot "Helper"?').last);
        await settle(tester);
        expect(find.text('Bot Setup Preview'), findsOne);
        expect(find.text('Name: Helper'), findsOne);
        expect(find.text('Purpose / Instructions: Review changes'), findsOne);
        expect(find.text('Agent: Codex'), findsOne);
        expect(find.text('Model: gpt-5.2-codex'), findsOne);
        expect(find.text('Thinking Level: high'), findsOne);
        expect(find.text('Avatar: Review'), findsOne);
        expect(find.byKey(dismiss), findsNothing);
        // The card is below every row, where a phone scrolls to it.
        await tester.ensureVisible(find.byKey(agree));
        await tester.pump();
        await tester.tap(find.byKey(agree));
        await settle(tester);
        expect(rooms.resolved.single['questionId'], 'bot-preview');
        expect(rooms.resolved.single['approved'], isTrue);
        expect(rooms.sent, isEmpty);
        expect(find.text('Bot Created.'), findsOne);
        await close(tester);
      },
    );
  }

  testWidgets('a Bot preview shows the frozen Agent defaults', (tester) async {
    rooms.askBot(defaults: true);
    await open(tester);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    await tester.tap(find.text('Scout · Create Bot "Helper"?').last);
    await settle(tester);
    expect(find.text('Purpose / Instructions: None.'), findsOne);
    expect(find.text('Model: Agent Default'), findsOne);
    expect(find.text('Thinking Level: Agent Default'), findsOne);
    expect(find.text('Avatar: Bot'), findsOne);
    await close(tester);
  });

  testWidgets('a Bot question and avatar use the app language', (tester) async {
    rooms.askBot(avatar: 'owl');
    await open(tester, locale: const Locale('zh', 'TW'));
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    await tester.tap(find.text('Scout · 要建立 Bot「Helper」嗎？').last);
    await settle(tester);
    expect(find.text('頭像：貓頭鷹'), findsOne);
    await tester.tap(find.byKey(agree));
    await settle(tester);
    expect(find.text('Bot 已建立。'), findsOne);
    await close(tester);
  });

  testWidgets('a read-only phone cannot confirm a Bot preview', (tester) async {
    rooms.askBot();
    await open(tester, phone: true, readOnly: true);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    await tester.tap(find.text('Scout · Create Bot "Helper"?').last);
    await settle(tester);
    expect(find.byKey(agree), findsNothing);
    expect(find.byKey(refuse), findsNothing);
    expect(find.byKey(dismiss), findsNothing);
    expect(
      find.text('A user with room control must confirm this Bot setup.'),
      findsOne,
    );
    expect(rooms.resolved, isEmpty);
    await close(tester);
  });

  testWidgets('a question that is not needed leaves the list', (tester) async {
    rooms.ask('ask');
    await open(tester);
    await tester.tap(find.byKey(dismiss));
    await settle(tester);
    expect(rooms.dismissed.single['questionId'], 'ask');
    expect(rooms.dismissed.single['text'], startsWith('Not needed.'));
    expect(find.text('Marked as not needed'), findsOne);
    expect(find.byKey(line), findsNothing);
    expect(rooms.sent, isEmpty);
    await close(tester);
  });

  testWidgets('a withdrawn question says why and takes no answer', (
    tester,
  ) async {
    rooms.ask('ask');
    await open(tester);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    await tester.tap(find.byKey(answer));
    await settle(tester);
    // The lead does it while the card is open in the list.
    rooms.end('ask', {
      'how': 'withdrawn',
      'reason': 'Already pushed',
      'by': 'Scout',
    });
    await settle(tester);
    expect(find.byKey(line), findsNothing);
    expect(find.text('Withdrawn by Scout: Already pushed'), findsOne);
    for (final button in [agree, refuse, dismiss]) {
      expect(find.byKey(button), findsNothing);
    }
    await tester.tap(find.byKey(const ValueKey('management-room-choice-0-0')));
    await settle(tester);
    expect(rooms.sent, isEmpty);
    await close(tester);
  });

  testWidgets('the question of an Agent counts once and has to be answered', (
    tester,
  ) async {
    rooms
      ..state = 'needsInput'
      ..shows = true
      ..ask('ask', assignment: worker);
    await open(tester);
    expect(find.textContaining('1 Waiting for You'), findsOne);
    expect(find.byKey(agree), findsOne);
    expect(find.byKey(dismiss), findsNothing);
    await close(tester);
  });

  testWidgets('an approval is listed and leads to its chat', (tester) async {
    rooms.bots = [
      {
        'id': 'a',
        'kind': 'approval',
        'botId': bot,
        'botName': 'Scout',
        'chatId': id,
        'title': 'Run tests',
      },
    ];
    rooms.ask('ask');
    await open(tester);
    expect(find.text('2 Waiting for You'), findsOne);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    expect(find.text('Scout · Asks for Approval'), findsOne);
    expect(find.text('Run tests'), findsOne);
    await close(tester);
  });

  testWidgets('a phone that only reads sees what waits', (tester) async {
    rooms.ask('ask');
    await open(tester, phone: true, readOnly: true);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    expect(find.byKey(row), findsOne);
    expect(find.byKey(answer), findsNothing);
    expect(find.byKey(dismiss), findsNothing);
    await close(tester);
  });

  testWidgets('an older Host only has its waiting Agents', (tester) async {
    rooms
      ..features = const []
      ..shows = true
      ..state = 'needsInput'
      ..publish();
    await open(tester);
    expect(find.textContaining('1 Waiting for You'), findsOne);
    await close(tester);
  });

  test('the badge counts an Agent with its question once', () {
    final state = ManagementRoomState.fromJson({
      'questions': [
        {
          'id': 'ask',
          'sequence': 1,
          'projectId': '',
          'text': 'Which?',
          'createdAt': '2026-12-25T10:00:00Z',
          'author': 'worker',
          'assignmentId': worker,
          'question': {'items': <Object?>[], 'open': true},
        },
      ],
      'waiting': [
        {'id': 'a', 'botId': bot, 'chatId': id},
      ],
      'workers': rooms.work,
    });
    expect(state.waitsForUser, 2);
  });
}
