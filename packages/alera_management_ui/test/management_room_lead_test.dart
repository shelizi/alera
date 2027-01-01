import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_lead_help.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' show id;
import 'management_rooms_test.dart' hide main;

const pill = Key('management-lead-pill');

ManagementJson option(
  String id,
  String category,
  String current,
  List<String> values,
) => {
  'id': id,
  'name': id,
  'category': category,
  'currentValue': current,
  'options': [
    for (final value in values)
      {
        'value': value,
        'name': '${value[0].toUpperCase()}${value.substring(1)}',
      },
  ],
};

/// A lead of Claude Code that has reported what it offers.
Rooms withLead() => Rooms()
  ..leadSettings = {
    'id': bot,
    'name': 'Scout',
    'instructions': 'Be brief.',
    'provider': 'claude',
    'asksFirst': true,
    'archived': false,
    'chatId': id,
    'models': {'claude': 'Opus'},
    'choosesModel': true,
    'modelName': 'Opus',
    'effortName': 'Low',
  }
  ..options['claude'] = [
    option('model', 'model', 'opus', ['opus', 'haiku']),
    option('effort', 'thought_level', 'low', ['low', 'high']),
    option('mode', 'mode', 'ask', ['ask', 'plan']),
  ];

void main() {
  Future<void> open(
    WidgetTester tester,
    Rooms rooms, {
    bool phone = false,
  }) async {
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(
      rooms.panel(
        expanded: !phone,
        phone: phone,
        providers: ['claude', 'devin'],
      ),
    );
    await settle(tester);
  }

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.ensureVisible(finder);
    await settle(tester);
    await tester.tap(finder);
    await settle(tester);
    await settle(tester);
  }

  testWidgets('the button beside Send switches model, effort and Agent', (
    tester,
  ) async {
    final rooms = withLead();
    await open(tester, rooms);
    await tester.enterText(input, 'Not sent yet');
    Finder inPill(String text) =>
        find.descendant(of: find.byKey(pill), matching: find.text(text));
    expect(inPill('Opus'), findsOneWidget);
    expect(inPill('Low'), findsOneWidget);
    await tap(tester, find.byKey(pill));
    expect(find.byKey(const ValueKey('management-config-mode')), findsNothing);
    final effort = find.byKey(const ValueKey('management-config-effort'));
    await tester.tapAt(tester.getTopRight(effort) + const Offset(-4, 14));
    await settle(tester);
    expect(rooms.chosen.single, {'configId': 'effort', 'value': 'high'});
    expect(find.text('High'), findsOneWidget);

    // A refresh leaves the menu open.
    rooms.changes.add(null);
    await settle(tester);
    expect(effort, findsOneWidget);
    await tap(tester, find.text('Haiku'));
    expect(effort, findsNothing);
    expect(rooms.chosen.last, {'configId': 'model', 'value': 'haiku'});
    expect(inPill('Haiku'), findsOneWidget);

    rooms.refuse = true;
    await tap(tester, find.byKey(pill));
    await tap(tester, find.text('Opus'));
    expect(
      find.textContaining('The model could not be changed.'),
      findsOneWidget,
    );
    final devin = find.byKey(const ValueKey('management-agent-devin'));
    await tap(tester, find.byKey(pill));
    await tap(tester, devin);
    expect(
      find.textContaining('The lead could not be changed.'),
      findsOneWidget,
    );
    expect(inPill('Haiku'), findsOneWidget);
    rooms.refuse = false;
    await tap(tester, find.byKey(pill));
    await tap(tester, devin);
    expect(rooms.saved.last, {
      'name': 'Scout',
      'instructions': 'Be brief.',
      'provider': 'devin',
      'asksFirst': true,
    });
    expect(inPill('Devin'), findsOneWidget);
    expect(find.textContaining('could not be changed.'), findsNothing);
    expect(tester.widget<TextField>(input).controller!.text, 'Not sent yet');
    await close(tester);
  });

  testWidgets('an open menu follows what another app chooses', (tester) async {
    final rooms = withLead();
    await open(tester, rooms);
    await tap(tester, find.byKey(pill));
    // Once in the button and once in the menu.
    expect(find.text('Low'), findsNWidgets(2));
    final asked = rooms.asked.length;
    rooms.changes.add(null);
    await settle(tester);
    expect(rooms.asked, hasLength(asked));
    rooms.leadSettings = {
      ...rooms.leadSettings!,
      'modelName': 'Haiku',
      'effortName': 'High',
    };
    rooms.options['claude'] = [
      option('model', 'model', 'haiku', ['opus', 'haiku']),
      option('effort', 'thought_level', 'high', ['low', 'high']),
    ];
    rooms.changes.add(null);
    await settle(tester);
    await settle(tester);
    expect(rooms.asked, hasLength(asked + 1));
    expect(find.text('High'), findsNWidgets(2));
    expect(find.text('Low'), findsNothing);
    await close(tester);
  });

  testWidgets('a suggestion is written with Tab or Right and never sent', (
    tester,
  ) async {
    final rooms = withLead();
    rooms.leadSettings!['suggestion'] = 'Run the tests';
    await open(tester, rooms);
    String draft() => tester.widget<TextField>(input).controller!.text;
    final faint = find.text('Run the tests');
    await tester.tap(input);
    await tester.pump();
    for (final key in [LogicalKeyboardKey.tab, LogicalKeyboardKey.arrowRight]) {
      expect(draft(), isEmpty);
      expect(faint, findsOneWidget);
      await tester.sendKeyEvent(key);
      await tester.pump();
      expect(draft(), 'Run the tests');
      expect(rooms.posted, isEmpty);
      await tester.enterText(input, '');
      await tester.pump();
    }
    // The first letters of an input method are not in the text yet for good.
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'ㄏㄠ',
        selection: TextSelection.collapsed(offset: 2),
        composing: TextRange(start: 0, end: 2),
      ),
    );
    await tester.pump();
    expect(
      tester.widget<TextField>(input).decoration!.hintText,
      isNot('Run the tests'),
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pump();
    expect(draft(), 'ㄏㄠ');
    await tester.enterText(input, '');
    rooms.leadSettings = {...rooms.leadSettings!, 'phase': 'running'};
    rooms.changes.add(null);
    await settle(tester);
    await settle(tester);
    expect(faint, findsNothing);
  });

  testWidgets('a phone writes a suggestion with a button', (tester) async {
    final rooms = withLead();
    rooms.leadSettings!['suggestion'] = 'Run the tests';
    await open(tester, rooms, phone: true);
    await tap(tester, find.byKey(const Key('management-room-suggestion')));
    expect(tester.widget<TextField>(input).controller!.text, 'Run the tests');
    expect(rooms.posted, isEmpty);
    expect(find.byKey(const Key('management-room-suggestion')), findsNothing);
  });

  testWidgets('the menu loads models only while it is open', (tester) async {
    final rooms = withLead();
    final known = rooms.options.remove('claude')!;
    await open(tester, rooms);
    expect(rooms.asked, isEmpty);
    await tap(tester, find.byKey(pill));
    expect(find.text('Loading models…'), findsOneWidget);
    await tester.tapAt(const Offset(4, 4));
    await settle(tester);
    final asked = rooms.asked.length;
    await tester.pump(const Duration(seconds: 3));
    expect(rooms.asked, hasLength(asked));
    await tap(tester, find.byKey(pill));
    rooms.options['claude'] = known;
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    expect(find.text('Haiku'), findsOneWidget);
    await tester.tapAt(const Offset(4, 4));
    await settle(tester);
    rooms
      ..options.clear()
      ..refuseOptions = true;
    await tap(tester, find.byKey(pill));
    expect(
      find.text('The models could not be loaded. Alera tries again by itself.'),
      findsOneWidget,
    );
    await close(tester);
  });

  testWidgets('models of an Agent without an account come after signing in', (
    tester,
  ) async {
    final rooms = withLead();
    final known = rooms.options.remove('claude')!;
    rooms
      ..leadSettings!['signedOut'] = true
      ..signedOut = true;
    await open(tester, rooms);
    Finder inPill(String text) =>
        find.descendant(of: find.byKey(pill), matching: find.text(text));
    expect(inPill('Not Signed In'), findsOneWidget);
    // What the Agent named meanwhile is not shown as if it were right.
    expect(inPill('Opus'), findsNothing);
    await tap(tester, find.byKey(pill));
    expect(find.textContaining('Claude Code is not signed in'), findsOneWidget);
    rooms
      ..leadSettings!['signedOut'] = false
      ..signedOut = false
      ..options['claude'] = known;
    await tester.pump(const Duration(seconds: 10));
    await settle(tester);
    expect(find.text('Haiku'), findsOneWidget);
    expect(rooms.chosen, isEmpty);
    // It worked, so nobody asks any more.
    final asked = rooms.asked.length;
    await tester.pump(const Duration(minutes: 2));
    expect(rooms.asked, hasLength(asked));
    await close(tester);
  });

  testWidgets('an older Host still switches the Agent', (tester) async {
    final rooms = withLead()..choosesModel = false;
    rooms.leadSettings!
      ..remove('choosesModel')
      ..remove('modelName')
      ..remove('effortName');
    await open(tester, rooms);
    expect(
      find.descendant(of: find.byKey(pill), matching: find.text('Claude Code')),
      findsOneWidget,
    );
    await tap(tester, find.byKey(pill));
    await tap(tester, find.byKey(const ValueKey('management-agent-devin')));
    expect(rooms.saved.single['provider'], 'devin');
    expect(rooms.asked, isEmpty);
    await close(tester);
  });

  testWidgets('the button is hidden when the lead does not answer', (
    tester,
  ) async {
    final rooms = withLead();
    await open(tester, rooms);
    expect(find.byKey(pill), findsOneWidget);
    await tester.enterText(input, '@cod');
    await settle(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(find.text('To: Codex'), findsOneWidget);
    expect(find.byKey(pill), findsNothing);

    // The lead itself is chosen like any other Bot.
    await tester.enterText(input, '@sco');
    await settle(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(find.text('To: Scout'), findsOneWidget);
    expect(find.byKey(pill), findsOneWidget);
    await close(tester);
  });

  const text = 'Answer short questions yourself.';

  testWidgets('the group chat gets a lead by itself, once', (tester) async {
    final rooms = Rooms()..refuse = true;
    await open(tester, rooms);
    expect(find.byKey(pill), findsOneWidget);
    expect(rooms.saved, hasLength(1));
    expect(
      find.textContaining('The lead could not be set up.'),
      findsOneWidget,
    );
    rooms.changes.add(null);
    await settle(tester);
    expect(rooms.saved, hasLength(1));
    // Nothing to set up yet.
    await tap(tester, find.byKey(const Key('management-room-lead')));
    expect(find.text('Lead Settings'), findsNothing);

    rooms.refuse = false;
    await tap(tester, find.byKey(pill));
    expect(find.text('Choose an Agent for the lead.'), findsOneWidget);
    expect(rooms.asked, isEmpty);
    await tap(tester, find.byKey(const ValueKey('management-agent-devin')));
    expect(rooms.saved.last, {
      'name': 'Lead',
      'instructions': startsWith(text),
      'provider': 'devin',
      'asksFirst': false,
    });
    expect(find.text('Lead: Lead'), findsOneWidget);
    expect(find.text('To: Lead'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a missing lead says why, and no longer once it is there', (
    tester,
  ) async {
    ManagementJson missing({required bool looking}) => {
      'features': ['ensureLead'],
      'leadMissing': {
        'looking': looking,
        'problems': [
          {
            'provider': 'claude',
            'problem': 'broken',
            'program': 'claude',
            'command': 'npm install -g claude',
          },
          {'provider': 'codex', 'problem': 'missing', 'command': 'other'},
        ],
      },
    };
    const none = 'No Agent is ready to use. Install and sign in to one first.';
    final rooms = Rooms()..extra = missing(looking: true);
    rooms.host.answers['ensureRoomLead'] = (_) => {'lead': null};
    await open(tester, rooms);
    // It may still be found, so nothing is wrong yet.
    expect(find.text(none), findsNothing);

    rooms.extra = missing(looking: false);
    await tester.pump(const Duration(seconds: 30));
    await settle(tester);
    expect(find.text(none), findsOneWidget);
    expect(
      find.text('Claude Code is installed but does not start.'),
      findsOneWidget,
    );
    expect(find.textContaining('npm install -g claude'), findsOneWidget);
    expect(find.textContaining('Codex was not found'), findsNothing);

    // The app sets it up in the background.
    rooms.leadSettings = withLead().leadSettings;
    rooms.extra = const {
      'features': ['ensureLead'],
    };
    rooms.changes.add(null);
    await settle(tester);
    expect(find.text(none), findsNothing);
    expect(find.textContaining('does not start'), findsNothing);
    await close(tester);
  });

  testWidgets('the line about a missing lead wraps on a narrow phone', (
    tester,
  ) async {
    const none = 'No Agent is ready to use. Install and sign in to one first.';
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(360, 640);
    tester.platformDispatcher.textScaleFactorTestValue = 1.6;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final rooms = Rooms()
      ..extra = const {
        'features': ['ensureLead', 'recheckLead'],
        'leadMissing': {
          'looking': false,
          'problems': [
            {'provider': 'claude', 'problem': 'missing', 'command': 'get'},
          ],
        },
      };
    rooms.host.answers['ensureRoomLead'] = (_) => {'lead': null};
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(
      rooms.panel(expanded: false, phone: true, width: 360, height: 640),
    );
    await settle(tester);

    expect(tester.takeException(), isNull);
    final message = tester.getRect(find.text(none));
    final button = tester.getRect(
      find.byKey(const Key('management-lead-check')),
    );
    expect(message.width, greaterThan(300));
    expect(button.top, greaterThanOrEqualTo(message.bottom));
    expect(button.right, lessThanOrEqualTo(360));
    await close(tester);
  });

  testWidgets('a missing lead is looked for again at once', (tester) async {
    const none = 'Checked again. No Agent is ready yet.';
    final check = find.byKey(const Key('management-lead-check'));
    ManagementJson missing(String problem, String command) => {
      'features': ['ensureLead', 'recheckLead'],
      'leadMissing': {
        'looking': false,
        'problems': [
          {
            'provider': 'claude',
            'problem': problem,
            'program': 'claude',
            'found': '1.0.0',
            'needed': '2.0.0',
            'command': command,
          },
        ],
      },
    };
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
    final rooms = Rooms()..extra = missing('missing', 'get claude');
    final asked = <ManagementJson>[];
    var answer = Completer<ManagementJson>()..complete({'lead': null});
    rooms.host.answers['ensureRoomLead'] = (request) {
      asked.add(request);
      return answer.future;
    };
    await open(tester, rooms);
    expect(find.text('Install it with: get claude'), findsOneWidget);
    expect(find.textContaining('Then sign in.'), findsOneWidget);
    // This device has no Terminal of the computer.
    expect(find.text('Run in Terminal'), findsNothing);
    await tap(tester, find.text('Copy Command').first);
    expect(copied, 'get claude');
    expect(find.text('Copied'), findsOneWidget);
    expect(asked.single.containsKey('recheck'), isFalse);

    answer = Completer();
    await tap(tester, check);
    expect(find.text('Checking...'), findsOneWidget);
    expect(asked.last['recheck'], isTrue);
    // A second click does not ask twice.
    await tester.tap(check);
    await tester.pump();
    expect(asked, hasLength(2));
    rooms.extra = missing('outdated', 'claude update');
    answer.complete({'lead': null});
    await settle(tester);
    expect(find.text(none), findsOneWidget);
    expect(find.text('Update it with: claude update'), findsOneWidget);
    // Whoever only updates is signed in already.
    expect(find.textContaining('Then sign in.'), findsNothing);

    answer = Completer()..complete({'lead': withLead().leadSettings});
    rooms.leadSettings = withLead().leadSettings;
    await tap(tester, check);
    expect(find.byKey(const Key('management-lead-help')), findsNothing);
    await close(tester);
  });

  testWidgets('a command runs only after a click, and then it is checked', (
    tester,
  ) async {
    final ran = <String>[];
    var checks = 0;
    var closed = Completer<void>();
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ManagementLeadHelp(
            message: 'No Agent',
            problems: const [
              {
                'provider': 'claude',
                'problem': 'missing',
                'program': 'claude',
                'command': 'get claude',
              },
            ],
            onCheck: () => checks++,
            onRun: (_, title, command) {
              ran.add('$title: $command');
              return closed.future;
            },
          ),
        ),
      ),
    );
    expect(ran, isEmpty);
    await tester.tap(find.text('Run in Terminal').first);
    await tester.pump();
    expect(ran, ['Claude Code: get claude']);
    expect(checks, 0);
    closed.complete();
    await tester.pump();
    expect(checks, 1);
    closed = Completer()..complete();
    await tester.tap(find.text('Run in Terminal').last);
    await tester.pump();
    expect(ran.last, 'Claude Code: claude');
  });

  testWidgets('newer lead settings of another computer are pointed at', (
    tester,
  ) async {
    for (final news in [
      null,
      {'revision': 4, 'deviceName': 'Laptop'},
    ]) {
      final rooms = withLead()..extra = {'settingsNews': news};
      await tester.pumpWidget(const SizedBox());
      await open(tester, rooms);
      await tap(tester, find.byKey(const Key('management-room-lead')));
      expect(
        find.textContaining('Laptop uploaded newer'),
        news == null ? findsNothing : findsOneWidget,
      );
    }
  });

  testWidgets('a new lead prefers an Agent that was tested', (tester) async {
    final rooms = Rooms();
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(
      rooms.panel(phone: true, providers: ['antigravity', 'codex']),
    );
    await settle(tester);
    expect(rooms.saved.single['provider'], 'codex');
    expect(
      find.descendant(of: find.byKey(pill), matching: find.text('Codex')),
      findsOneWidget,
    );
    await close(tester);
  });

  testWidgets('an archived lead comes back only when asked', (tester) async {
    final rooms = withLead();
    rooms.leadSettings!['archived'] = true;
    await open(tester, rooms);
    expect(rooms.saved, isEmpty);
    expect(find.text('Lead: Nobody'), findsOneWidget);
    await tap(tester, find.byKey(pill));
    expect(rooms.asked, isEmpty);
    await tap(tester, find.byKey(const ValueKey('management-agent-claude')));
    expect(rooms.saved.single, {
      'name': 'Scout',
      'instructions': 'Be brief.',
      'provider': 'claude',
      'asksFirst': true,
    });
    expect(find.text('Lead: Scout'), findsOneWidget);
    await close(tester);
  });

  for (final (width, author) in [
    for (final width in [336.0, 360.0, 411.0, 600.0])
      for (final author in ['bot', 'user']) (width, author),
  ]) {
    testWidgets('an answer to a $author fits a phone of $width', (
      tester,
    ) async {
      tester.view.physicalSize = Size(width, 700);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final rooms = withLead()
        ..leadSettings!['modelName'] = 'A Model with a Very Long Name'
        ..leadSettings!['effortName'] = 'Extra High'
        ..leadSettings!['usage'] = {'used': 90000, 'size': 200000}
        ..leadSettings!['cache'] = {
          'expiresAt': DateTime.now()
              .toUtc()
              .add(const Duration(minutes: 59))
              .toIso8601String(),
          'basis': 'estimated',
          'contextTokens': 186000,
          'keeping': true,
        };
      await open(tester, rooms, phone: true);
      rooms.say(
        'All done',
        id: 'answered',
        more: {
          'author': author,
          'authorName': author,
          if (author == 'bot') 'authorId': bot,
        },
      );
      rooms.changes.add(null);
      await settle(tester);
      await tap(tester, find.byIcon(Icons.reply).first);
      await tester.enterText(input, 'And then?');
      await settle(tester);
      expect(tester.takeException(), isNull);
      final send = find.byKey(const Key('management-room-send'));
      final clear = find.byTooltip('Remove Recipient');
      expect(tester.getRect(send).right, lessThanOrEqualTo(width));
      expect(clear.hitTestable(), findsOneWidget);
      await tap(tester, send.hitTestable());
      expect(rooms.posted.single, containsPair('replyTo', 'answered'));
      await close(tester);
    });
  }

  testWidgets('everything fits a narrow phone', (tester) async {
    tester.view.physicalSize = const Size(360, 640);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final rooms = withLead()
      ..leadSettings!['modelName'] = 'A Model with a Very Long Name'
      ..leadSettings!['usage'] = {'used': 190000, 'size': 200000}
      ..messages.clear();
    await open(tester, rooms, phone: true);
    await tester.enterText(input, 'Look at #app');
    await settle(tester);
    await tap(tester, find.text('APP').last);
    final send = tester.getRect(find.byKey(const Key('management-room-send')));
    final button = tester.getRect(find.byKey(pill));
    expect(button.right, lessThanOrEqualTo(send.left));
    expect(send.right, lessThanOrEqualTo(360));
    const left = '5% of the context left, 190k of 200k tokens used';
    final context = find.byTooltip(left);
    expect(tester.getRect(context).left, greaterThanOrEqualTo(button.right));
    expect(tester.getRect(context).right, lessThanOrEqualTo(send.left));
    await tap(tester, context);
    expect(find.text(left), findsOneWidget);
    await tap(tester, find.byKey(pill));
    expect(find.text('Haiku').hitTestable(), findsOneWidget);
    await tester.tapAt(const Offset(4, 4));
    await settle(tester);
    expect(tester.takeException(), isNull);
    await close(tester);
  });
}
