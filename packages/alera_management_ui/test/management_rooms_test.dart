import 'dart:async';
import 'dart:math' as math;

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/src/management_colors.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' hide main;

const bot = 'cccccccc-cccc-4ccc-8ccc-cccccccccccc';
const worker = 'dddddddd-dddd-4ddd-8ddd-dddddddddddd';

/// Two projects, one Bot and one worker that has reported.
class Rooms {
  Rooms() {
    host.answers['bots'] = (_) => {
      'revision': 1,
      'bots': [
        {
          'id': bot,
          'name': 'Scout',
          'purpose': '',
          'avatar': 'robot',
          'pinned': false,
          'archived': false,
          'sessionIds': <Object?>[],
        },
      ],
      'schedules': <Object?>[],
    };
    host.answers['rooms'] = (_) => {
      'rooms': [
        for (final project in ['app', 'site'])
          {
            'projectId': project,
            'name': project.toUpperCase(),
            'leadBotId': project == 'app' ? lead : null,
            'unread': project == 'app' ? unread : 0,
            'readSequence': readUpTo,
            'lastMessage': null,
          },
      ],
      if (!old)
        'room': {
          'leadBotId': lead,
          if (settings) 'lead': leadSettings,
          'unread': unread,
          'readSequence': readUpTo,
          'workers': work,
          'start': ?start,
          ...extra,
        },
    };
    host.answers['roomMessages'] = (request) {
      final before = request['beforeSequence'] as int?;
      final all = [
        for (final message in messages)
          if ((request['projectId'] == null ||
                  message['projectId'] == request['projectId']) &&
              (before == null || (message['sequence'] as int) < before))
            message,
      ];
      return {
        'messages': all.length > page ? all.sublist(all.length - page) : all,
        'hasMore': all.length > page,
        'chats': [
          {'projectId': request['projectId'] ?? '', 'botId': bot, 'chatId': id},
        ],
        'assignments': work,
      };
    };
    host.answers['postRoomMessage'] = (request) {
      posted.add(request);
      if (refuse) throw StateError('gone');
      say(
        request['text'] as String,
        id: request['messageId'] as String,
        project: request['projectId'] as String,
      );
      return {'message': messages.last};
    };
    host.answers['startRoomWorker'] = (request) {
      started.add(request);
      if (refuse) throw StateError('busy');
      say(
        request['text'] as String,
        id: request['messageId'] as String,
        project: request['projectId'] as String,
      );
      return {'message': messages.last};
    };
    host.answers['sendRoomMessageNow'] = (request) {
      interrupted.add(request);
      return {'message': messages.last};
    };
    host.answers['markRoomRead'] = (request) {
      unread = 0;
      changes.add('app');
      return {'saved': true};
    };
    host.answers['saveRoomLead'] = (request) {
      saved.add(request);
      if (refuse) throw StateError('answering');
      leadSettings = {
        'id': bot,
        'archived': false,
        ...request,
        'chatId': id,
        'models': {'claude': 'opus'},
        if (choosesModel) 'choosesModel': true,
      };
      changes.add(null);
      return leadSettings!;
    };
    host.answers['roomLeadOptions'] = (request) {
      asked.add(request);
      if (refuseOptions) throw StateError('no adapter');
      final provider = request['provider'] ?? leadSettings?['provider'];
      if (request['load'] == true) loading = true;
      return leadOptions(provider as String);
    };
    host.answers['setRoomLeadOption'] = (request) {
      chosen.add(request);
      if (refuse) throw StateError('answering');
      final provider = leadSettings!['provider'] as String;
      for (final option in options[provider]!) {
        if (option['id'] == request['configId']) {
          option['currentValue'] = request['value'];
        }
      }
      if (request['configId'] == 'model') {
        leadSettings = {...leadSettings!, 'modelName': 'Haiku'};
      }
      return leadOptions(provider);
    };
    host.answers['askLeadToCheck'] = (request) {
      leadAsked.add(request);
      leadCheck = 'asked';
      changes.add(null);
      return const <String, Object?>{'asked': true};
    };
    host.answers['acceptAssignment'] = (request) {
      state = 'accepted';
      acceptedBy = 'user';
      evidence = request['evidence'] as String;
      changes.add(null);
      return {'botId': bot, 'assignments': <Object?>[]};
    };
  }

  final host = Host();
  final changes = StreamController<String?>.broadcast();
  final messages = <ManagementJson>[];
  final posted = <ManagementJson>[];
  final started = <ManagementJson>[];
  final interrupted = <ManagementJson>[];
  final leadAsked = <ManagementJson>[];

  List<ManagementJson>? _workOverride;

  List<ManagementJson> get work =>
      _workOverride ??
      [
        {
          'id': worker,
          'title': 'Fix the build',
          'botId': owner,
          'acceptedBy': ?acceptedBy,
          'acceptedEvidence': ?evidence,
          'state': state,
          'projectId': 'app',
          'workspaceId': 'main',
          'workspaceName': 'main',
          'profileName': 'Codex',
          'tabId': 'tab',
          'canBeTold': true,
          'continues': ?continues,
          'leadCheck': ?leadCheck,
          'leadCheckProblem': ?leadCheckProblem,
        },
      ];

  set work(List<ManagementJson> value) => _workOverride = value;

  /// Who is responsible for it. The user, unless it is the ID of a Bot.
  String owner = 'user';
  String? acceptedBy;
  String? evidence;

  /// How far the check of the lead is. An older Host says nothing.
  String? leadCheck;
  String? leadCheckProblem;

  /// The accepted work that went on.
  String? continues;

  /// What a newer Host adds to the group chat, such as its features.
  ManagementJson extra = const {};

  /// A Host from when each project had its own group.
  bool old = false;

  /// False for a Host that only names its lead.
  bool settings = true;
  ManagementJson? leadSettings;
  final saved = <ManagementJson>[];

  /// False for a Host where only the chat of the lead changes its model.
  bool choosesModel = true;
  bool refuseOptions = false;
  bool loading = false;
  bool signedOut = false;
  final asked = <ManagementJson>[];
  final chosen = <ManagementJson>[];

  /// What each Agent has reported.
  final options = <String, List<ManagementJson>>{};

  ManagementJson leadOptions(String provider) {
    final current = provider == leadSettings?['provider'];
    final known = options[provider] ?? const [];
    return {
      'provider': provider,
      'current': current,
      'phase': current ? (loading ? 'starting' : 'stopped') : null,
      'loading': current && loading && known.isEmpty,
      'changePending': false,
      if (signedOut) 'signedOut': true,
      'configOptions': known,
    };
  }

  /// What can start.
  ManagementJson? start;
  int page = 60;
  int unread = 2;

  /// The newest messages are the unread ones.
  int get readUpTo => math.max(0, messages.length - unread);
  String state = 'reported';
  String? lead;
  bool refuse = false;

  void say(
    String text, {
    String? id,
    String project = 'app',
    ManagementJson more = const {'author': 'user', 'authorName': 'You'},
  }) => messages.add({
    'sequence': messages.length + 1,
    'id': id ?? 'message-${messages.length + 1}',
    'projectId': project,
    'text': text,
    'createdAt': '2026-12-25T10:00:00Z',
    ...more,
  });

  void report(String text) => say(
    text,
    more: {
      'author': 'worker',
      'authorId': worker,
      'authorName': 'Codex',
      'event': 'reported',
      'assignmentId': worker,
    },
  );

  Widget panel({
    bool expanded = true,
    bool phone = false,
    bool readOnly = false,
    List<String> providers = const [],
    Set<String> elsewhere = const {},
    Future<bool> Function(ManagementAssignment worker)? openWorker,
    ManagementReviewOpener? openReview,
    Future<List<ManagementAttachment>> Function()? pickFiles,
    Future<List<ManagementAttachment>> Function()? pastedFiles,
    Future<bool> Function()? hasPastedFiles,
    AgentTypeFilterController? agentTypeFilter,
    String Function(String agentType)? canonicalAgentId,
    String Function(String agentType)? agentDisplayName,
    double? width,
    double? height,
    bool connected = true,
    ManagementAgentClient? client,
  }) => MaterialApp(
    home: Scaffold(
      body: SizedBox(
        width: width ?? (expanded ? 760 : 400),
        // Without a lead, the line about it takes some of the height. The send
        // button of a phone takes 48 px for the finger, so the chat of a phone
        // gets 8 px more than a computer needs for the same rows.
        height: height ?? (phone ? 588 : 560),
        child: ManagementAgentPanel(
          client: client ?? host.client,
          memory: host.memory,
          expanded: expanded,
          mobileAccess: phone || readOnly
              ? {
                  'providers': providers,
                  'enabled': true,
                  'mode': readOnly ? 'readOnly' : 'control',
                  'canControl': !readOnly,
                  'canReview': false,
                }
              : null,
          connected: connected,
          onClose: () {},
          sessionsElsewhere: elsewhere,
          platform: ManagementChatPlatform(
            roomChanges: changes.stream,
            openWorker: openWorker,
            openReview: openReview,
            pickFiles: pickFiles,
            pastedFiles: pastedFiles,
            hasPastedFiles: hasPastedFiles,
            agentTypeFilter: agentTypeFilter,
            canonicalAgentId: canonicalAgentId,
            agentDisplayName: agentDisplayName,
          ),
        ),
      ),
    ),
  );
}

Future<void> settle(WidgetTester tester) async {
  for (var i = 0; i < 8; i++) {
    await tester.pump(const Duration(milliseconds: 20));
  }
}

Future<void> close(WidgetTester tester) async {
  await tester.pumpWidget(const SizedBox.shrink());
  await tester.pump();
}

final input = find.byKey(const Key('management-room-input'));
const entrance = Key('management-room-entrance');
final arrow = find.widgetWithIcon(IconButton, Icons.reply);

Future<void> show(WidgetTester tester, String project) async {
  await tester.tap(find.byKey(const Key('management-room-project')));
  await tester.pumpAndSettle();
  await tester.tap(find.text(project).last);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a report keeps the name its work had', (tester) async {
    final rooms = Rooms()
      ..report('Build fixed')
      ..report('Docs written');
    rooms.messages.first['workTitle'] = 'Repair CI';
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.text('Repair CI · main'), findsOneWidget);
    expect(find.text('Fix the build · main'), findsOneWidget);
  });

  testWidgets('a mention chooses who gets the message', (tester) async {
    final rooms = Rooms()
      ..settings = false
      ..report('Build fixed');
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    expect(find.text('2'), findsOneWidget);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.text('Build fixed'), findsOneWidget);
    expect(find.text('Note: nobody is asked to act'), findsOneWidget);
    // What was on screen counts as read.
    expect(rooms.unread, 0);

    await tester.enterText(input, 'Ship it @sc');
    await settle(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted, isEmpty);
    expect(find.text('To: Scout'), findsOneWidget);
    rooms.refuse = true;
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    // The text stays where it was sent, and the composer is free.
    expect(find.textContaining('could not be sent'), findsOneWidget);
    expect(find.textContaining('Not Sent'), findsOneWidget);
    expect(tester.widget<TextField>(input).controller!.text, isEmpty);
    rooms.refuse = false;
    await tester.tap(find.text('Retry'));
    await settle(tester);
    expect(find.textContaining('Not Sent'), findsNothing);
    expect(rooms.posted, hasLength(2));
    // The same message, so the Host stores it once.
    expect(rooms.posted[0], rooms.posted[1]);
    expect(rooms.posted[1]['text'], 'Ship it');
    expect(rooms.posted[1]['target'], {'kind': 'bot', 'id': bot});
    expect(tester.widget<TextField>(input).controller!.text, isEmpty);
    await close(tester);
  });

  testWidgets('every mention of a worker leads to its Terminal', (
    tester,
  ) async {
    final target = {'kind': 'assignment', 'id': worker, 'name': 'Codex'};
    final rooms = Rooms()
      ..unread = 0
      ..report('First try')
      ..report('Second try')
      ..say(
        'Check again',
        more: {'author': 'bot', 'authorName': 'Scout', 'target': target},
      )
      ..say(
        'And the docs',
        more: {'author': 'user', 'authorName': 'You', 'target': target},
      );
    final opened = <String?>[];
    var there = false;
    await tester.pumpWidget(
      rooms.panel(
        openWorker: (item) async {
          opened.add(item.tabId);
          return there;
        },
      ),
    );
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    // The older entry too, by what it was about.
    await tester.tap(find.text('Fix the build · main').first);
    await settle(tester);
    expect(find.textContaining('The Terminal of this worker'), findsOneWidget);
    there = true;
    // What a Bot told it is one line, which has the way to it too.
    expect(find.text('To: Codex'), findsNothing);
    await tester.tap(
      find.byWidgetPredicate(
        (widget) => widget is ManagementOpenAgentButton && widget.line,
      ),
    );
    await settle(tester);
    expect(find.textContaining('The Terminal of this worker'), findsNothing);
    await tester.tap(find.byKey(const ValueKey('management-sent-message-3')));
    await tester.pump();
    await tester.tap(find.text('To: Codex').first);
    // Buttons stay at the newest report and at an own message.
    final buttons = find.byWidgetPredicate(
      (widget) => widget is ManagementOpenAgentButton && !widget.line,
    );
    expect(buttons, findsNWidgets(2));
    await tester.tap(buttons.last);
    await settle(tester);
    expect(opened, ['tab', 'tab', 'tab', 'tab']);
    await close(tester);
  });

  testWidgets('what a Bot tells an Agent is one line at first', (tester) async {
    final target = {'kind': 'assignment', 'id': worker, 'name': 'Codex'};
    const words = 'Fix the login\n\nThe second paragraph';
    final rooms = Rooms()..unread = 0;
    void tell(String text, String delivery, {String? problem}) => rooms.say(
      text,
      more: {
        'author': 'bot',
        'authorName': 'Scout',
        'target': target,
        'delivery': delivery,
        'problem': problem,
      },
    );
    rooms.report('First try');
    tell(words, 'delivered');
    tell('Lost words', 'failed', problem: 'The Terminal is gone.');
    tell('Who knows', 'uncertain');
    await tester.pumpWidget(rooms.panel(openWorker: (_) async => true));
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    // Each line says which work it is, not how the message starts.
    expect(find.text('Fix the build'), findsNWidgets(3));
    expect(find.text('Fix the login'), findsNothing);
    expect(find.textContaining('second paragraph'), findsNothing);
    expect(find.text('Delivered'), findsOneWidget);
    // What went wrong shows without opening it.
    Color? color(String text) =>
        tester.widget<Text>(find.text(text)).style?.color;
    expect(color('Not Sent'), isNot(color('Delivered')));
    expect(color('State Unknown'), ManagementColors.waiting);
    expect(find.text('The Terminal is gone.'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('management-sent-message-2')));
    await settle(tester);
    expect(find.textContaining('second paragraph'), findsOneWidget);
    expect(find.text('Lost words'), findsNothing);
    // It stays open when something new arrives.
    rooms.report('Second try');
    await settle(tester);
    expect(find.textContaining('second paragraph'), findsOneWidget);
    await tester.tap(find.byTooltip('Hide Message'));
    await settle(tester);
    expect(find.textContaining('second paragraph'), findsNothing);
    await close(tester);
  });

  testWidgets('what an Agent says on the way differs from its report', (
    tester,
  ) async {
    final rooms = Rooms()
      ..host.memory.selectedRoom = ''
      ..say(
        'The tests run, then I commit.',
        more: {
          'author': 'worker',
          'authorId': worker,
          'authorName': 'Codex',
          'assignmentId': worker,
        },
      )
      ..report('All done.');
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    // All of it shows, without a click.
    expect(find.text('The tests run, then I commit.'), findsOneWidget);
    expect(find.text('Progress, Not the Result'), findsOneWidget);
    Color? ground(String words) =>
        (tester
                    .widget<AnimatedContainer>(
                      find
                          .ancestor(
                            of: find.text(words),
                            matching: find.byType(AnimatedContainer),
                          )
                          .first,
                    )
                    .decoration
                as BoxDecoration?)
            ?.color;
    expect(ground('The tests run, then I commit.'), isNot(ground('All done.')));
    await close(tester);
  });

  testWidgets('a phone shows the whole label of progress and of a busy line', (
    tester,
  ) async {
    final rooms = Rooms()
      ..host.memory.selectedRoom = ''
      ..extra = {
        'workers': [
          {
            'id': worker,
            'title': 'Fix the build',
            'state': 'running',
            'projectId': 'app',
            'workspaceId': 'main',
            'workspaceName': 'main',
            'profileName': 'Claude Code',
            'tabId': 'tab',
            'activity': {
              'state': 'working',
              'since': DateTime.now()
                  .subtract(const Duration(minutes: 72))
                  .toUtc()
                  .toIso8601String(),
            },
          },
        ],
      }
      ..say(
        'Look at the build and tell me what is wrong with it.',
        more: {
          'author': 'bot',
          'authorId': bot,
          'authorName': 'Scout',
          'target': {'kind': 'assignment', 'id': worker, 'name': 'Claude Code'},
          'delivery': 'delivered',
        },
      )
      ..say(
        'I look at it.',
        more: {
          'author': 'worker',
          'authorId': worker,
          'authorName': 'Claude Code',
          'assignmentId': worker,
        },
      );
    // The line must fit: an overflow fails the test by itself.
    await tester.pumpWidget(
      rooms.panel(phone: true, expanded: false, width: 360),
    );
    await settle(tester);
    final label = tester.renderObject<RenderParagraph>(
      find.descendant(
        of: find.text('Progress, Not the Result'),
        matching: find.byType(RichText),
      ),
    );
    expect(label.didExceedMaxLines, false);
    await close(tester);
  });

  testWidgets('only the last entry of a worker offers actions', (tester) async {
    final rooms = Rooms()
      ..report('First try')
      ..report('Second try');
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.text('Mark as Done'), findsOneWidget);
    await tester.tap(arrow.first);
    await tester.pump();
    expect(find.text('To: Codex'), findsOneWidget);
    await tester.enterText(input, 'Add a test');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted.single['target'], {'kind': 'assignment', 'id': worker});
    expect(rooms.posted.single['replyTo'], 'message-2');
    await tester.tap(find.text('Mark as Done'));
    await settle(tester);
    expect(find.text('Mark as Done'), findsNothing);
    await close(tester);
  });

  testWidgets('states and links have a color with a gray theme', (
    tester,
  ) async {
    final rooms = Rooms()..unread = 0;
    for (final event in ['needsInput', 'failed', 'accepted', 'reported']) {
      rooms.say(
        event,
        more: {
          'author': 'worker',
          'authorId': worker,
          'authorName': 'Codex',
          'event': event,
          'assignmentId': worker,
        },
      );
    }
    final app = rooms.panel(openWorker: (_) async => true) as MaterialApp;
    const gray = Color(0xFFE0E0E0);
    final theme = ThemeData(
      colorScheme: const ColorScheme.dark(primary: gray, error: Colors.red),
    );
    await tester.pumpWidget(MaterialApp(theme: theme, home: app.home));
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    Color? color(String text) =>
        tester.widget<Text>(find.text(text).last).style?.color;
    expect(color('Needs an Answer'), ManagementColors.waiting);
    expect(color('Not Marked as Done'), ManagementColors.waiting);
    expect(color('Did Not Start'), Colors.red);
    expect(color('Accepted'), ManagementColors.done);
    expect(color('Fix the build · main'), ManagementColors.link);
    await close(tester);
  });

  testWidgets('every message can be replied to and copied', (tester) async {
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
    final rooms = Rooms()
      ..say('To myself')
      ..say(
        'For the worker',
        more: {
          'author': 'user',
          'authorName': 'You',
          'target': {'kind': 'assignment', 'id': worker, 'name': 'Codex'},
        },
      );
    Future<void> rightClick(String text) async {
      await tester.tap(
        find.textContaining(text, findRichText: true).last,
        buttons: kSecondaryButton,
        kind: PointerDeviceKind.mouse,
      );
      await tester.pumpAndSettle();
    }

    rooms.host.memory.selectedRoom = '';
    rooms.settings = false;
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    // Nobody else is there to answer the first one.
    expect(arrow, findsOneWidget);
    rooms.lead = bot;
    rooms.changes.add(null);
    await settle(tester);
    expect(arrow, findsNWidgets(2));
    await rightClick('For the worker');
    await tester.tap(find.text('Reply'));
    await tester.pumpAndSettle();
    expect(find.text('To: Codex'), findsOneWidget);
    await rightClick('To myself');
    await tester.tap(find.text('Copy message'));
    await tester.pumpAndSettle();
    expect(copied, 'To myself');
    await rightClick('To myself');
    await tester.tap(find.text('Reply'));
    await tester.pumpAndSettle();
    expect(find.text('To: Scout'), findsOneWidget);
    await tester.enterText(input, 'And now');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted.single['target'], {'kind': 'bot', 'id': bot});
    expect(rooms.posted.single['replyTo'], 'message-1');

    // Marked words can still be copied on their own.
    final words = find.textContaining('To myself', findRichText: true).last;
    final at = tester.getTopLeft(words) + const Offset(6, 8);
    await tester.tapAt(at, kind: PointerDeviceKind.mouse);
    await tester.pump(const Duration(milliseconds: 50));
    await tester.tapAt(at, kind: PointerDeviceKind.mouse);
    await tester.pump(const Duration(milliseconds: 500));
    await rightClick('To myself');
    await tester.tap(find.text('Copy'));
    await tester.pumpAndSettle();
    expect(copied, 'To');
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      null,
    );
    await close(tester);
  });

  for (final (name, empty) in [
    ('without a session', true),
    ('with its only session in a tab', false),
  ]) {
    testWidgets('the group chat stays open $name', (tester) async {
      final rooms = Rooms();
      if (empty) {
        rooms.host.answers['sessions'] = (_) => {'items': <Object?>[]};
      }
      await tester.pumpWidget(rooms.panel(elsewhere: empty ? {} : {id}));
      await settle(tester);
      await tester.tap(find.byKey(entrance));
      await settle(tester);
      expect(input, findsOneWidget);
      int lists() => rooms.host.requests
          .where((request) => request.$1 == 'sessions')
          .length;
      final before = lists();
      // The list is read again by the clock of the computer.
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 2300)),
      );
      await tester.pump(const Duration(seconds: 2));
      await settle(tester);
      expect(lists(), greaterThan(before));
      expect(input, findsOneWidget);
      expect(rooms.host.memory.selectedRoom, '');
      await close(tester);
    });
  }

  testWidgets('Up and Down bring back what was sent', (tester) async {
    final rooms = Rooms()
      ..say('For the app')
      ..report('Not mine')
      ..say('For the site', project: 'site');
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    String text() => tester.widget<TextField>(input).controller!.text;
    Future<void> press(LogicalKeyboardKey key) async {
      await tester.sendKeyEvent(key);
      await settle(tester);
    }

    await tester.enterText(input, 'Later @');
    await settle(tester);
    // The list of people comes first.
    await press(LogicalKeyboardKey.arrowUp);
    expect(text(), 'Later @');
    await tester.enterText(input, 'Later');
    await settle(tester);
    tester.widget<TextField>(input).controller!.selection =
        const TextSelection.collapsed(offset: 0);
    await press(LogicalKeyboardKey.arrowUp);
    expect(text(), 'For the site');
    await press(LogicalKeyboardKey.arrowUp);
    await press(LogicalKeyboardKey.arrowUp);
    expect(text(), 'For the app');
    await press(LogicalKeyboardKey.arrowDown);
    await press(LogicalKeyboardKey.arrowDown);
    expect(text(), 'Later');
    await tester.enterText(input, 'Now');
    await press(LogicalKeyboardKey.enter);
    expect(rooms.posted.single['text'], 'Now');
    // Also what the filter hides.
    await show(tester, 'SITE');
    await tester.tap(input);
    await press(LogicalKeyboardKey.arrowUp);
    expect(text(), 'For the site');
    await press(LogicalKeyboardKey.arrowUp);
    expect(text(), 'Now');
    await close(tester);
  });

  testWidgets('a phone answers workers but does not decide about them', (
    tester,
  ) async {
    final rooms = Rooms()..report('**Fixed**');
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel(expanded: false, phone: true));
    await settle(tester);
    expect(arrow, findsOneWidget);
    expect(find.text('Mark as Done'), findsNothing);
    await tester.longPress(find.text('Fixed', findRichText: true));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Reply'));
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(input).controller!.text, '@Codex ');
    await close(tester);
  });

  testWidgets('a project only filters what is shown', (tester) async {
    final rooms = Rooms()
      ..say('For the app')
      ..say('For the site', project: 'site')
      ..say('For nobody', project: '');
    await tester.pumpWidget(rooms.panel(expanded: false));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.text('For the app'), findsOneWidget);
    expect(find.text('For nobody'), findsOneWidget);
    expect(find.text('# SITE'), findsOneWidget);
    await tester.enterText(input, 'Go on @cod');
    await settle(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    await show(tester, 'SITE');
    expect(find.text('For the app'), findsNothing);
    expect(find.text('For the site'), findsOneWidget);
    // What was being written stays, and so does everyone it can go to.
    expect(tester.widget<TextField>(input).controller!.text, 'Go on ');
    expect(find.text('To: Codex'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted.single['projectId'], 'app');
    await tester.enterText(input, 'A note');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted.last['projectId'], 'site');
    await show(tester, 'All Projects');
    expect(find.text('Go on'), findsOneWidget);
    await tester.tap(find.text('# SITE').hitTestable().first);
    await settle(tester);
    expect(find.text('Go on'), findsNothing);
    await tester.enterText(input, 'Draft');

    // The panel is closed and opened again.
    await close(tester);
    await tester.pumpWidget(rooms.panel(expanded: false));
    await settle(tester);
    expect(tester.widget<TextField>(input).controller!.text, 'Draft');
    expect(find.text('Go on'), findsNothing);
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await settle(tester);
    await tester.tap(find.byKey(const ValueKey(id)));
    await settle(tester);
    expect(input, findsNothing);
    expect(rooms.host.memory.selectedRoom, isNull);
    await close(tester);
  });

  testWidgets('a # says which project a message is about', (tester) async {
    final rooms = Rooms()
      ..start = {
        'agents': [
          {'id': 'claude', 'name': 'Claude', 'agentType': 'claude'},
        ],
        'workspaces': [
          for (final (id, project) in [('main', 'app'), ('docs', 'site')])
            {'id': id, 'name': id, 'projectId': project, 'busy': false},
        ],
      };
    const about = Key('management-project-tag');
    Future<void> write(String text) async {
      await tester.enterText(input, text);
      await settle(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await settle(tester);
    }

    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.byKey(about), findsNothing);
    await write('Look at this #si');
    expect(rooms.posted, isEmpty);
    expect(tester.widget<TextField>(input).controller!.text, 'Look at this ');
    expect(tester.widget<Text>(find.byKey(about)).data, '# SITE');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted.single['projectId'], 'site');
    expect(find.byKey(about), findsNothing);

    // The wide sign works too, and the project stays when a Bot is chosen.
    await write('＃app');
    await write('Go @sco');
    expect(find.text('To: Scout'), findsOneWidget);
    expect(tester.widget<Text>(find.byKey(about)).data, '# APP');
    await tester.tap(find.byKey(about));
    await settle(tester);
    expect(find.byKey(about), findsNothing);
    expect(find.text('To: Scout'), findsOneWidget);

    // It decides where a new Agent starts, before or after the Agent.
    await write('Write @cla');
    expect(find.text('Choose a Worktree'), findsOneWidget);
    await write('Write #site');
    expect(find.text('SITE / docs'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.started.single['projectId'], 'site');
    expect(rooms.started.single['workspaceId'], 'docs');

    // A worker stays in the project of its work.
    await write('#site');
    await write('Go on @cod');
    expect(tester.widget<Text>(find.byKey(about)).data, '# APP');
    await write('Go on #site');
    expect(rooms.posted.last['projectId'], 'app');
    expect(rooms.posted.last['text'], 'Go on #site');

    // Neither a heading nor a number is a project.
    await write('# Plan');
    await write('Fix #12');
    expect([for (final sent in rooms.posted) sent['text']].sublist(2), [
      '# Plan',
      'Fix #12',
    ]);
    await close(tester);
  });

  testWidgets('an answer quotes a report that is not loaded', (tester) async {
    final rooms = Rooms()
      ..say(
        'I checked it.',
        more: {
          'author': 'bot',
          'authorId': bot,
          'authorName': 'Scout',
          'replyTo': 'gone',
          'quote': {'authorName': 'Codex', 'text': 'Build fixed'},
        },
      );
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.text('Codex: Build fixed'), findsOneWidget);
    await close(tester);
  });

  testWidgets('an older Host needs a project for a message', (tester) async {
    final rooms = Rooms()..old = true;
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    await tester.enterText(input, 'Hello');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted, isEmpty);
    expect(find.textContaining('Choose a project first'), findsOneWidget);
    await show(tester, 'APP');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted.single['projectId'], 'app');
    await close(tester);
  });

  testWidgets('older messages load on the way up and stay', (tester) async {
    final rooms = Rooms()..page = 20;
    for (var i = 1; i <= 50; i++) {
      rooms.say('Line $i');
    }
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    final list = find.byKey(const ValueKey('management-history-room'));
    for (var i = 0; i < 12; i++) {
      await tester.drag(list, const Offset(0, 400));
      await settle(tester);
    }
    expect(find.textContaining('Line 1', findRichText: true), findsWidgets);
    rooms.say('Newest');
    rooms.changes.add('app');
    await settle(tester);
    for (var i = 0; i < 14; i++) {
      await tester.drag(list, const Offset(0, -400));
      await settle(tester);
    }
    expect(find.text('Newest'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a new Agent starts only in a chosen free worktree', (
    tester,
  ) async {
    final rooms = Rooms()
      ..start = {
        'agents': [
          {'id': 'claude', 'name': 'Claude', 'agentType': 'claude'},
        ],
        'workspaces': [
          for (final (name, project) in [
            ('main', 'app'),
            ('fix', 'app'),
            ('docs', 'site'),
          ])
            {
              'id': name,
              'name': name,
              'projectId': project,
              'busy': name == 'main',
            },
        ],
      };
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    await tester.enterText(input, 'Write the guide @cla');
    await settle(tester);
    expect(find.text('Start a New Agent'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(find.text('New: Claude'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.started, isEmpty);

    await tester.tap(find.byKey(const Key('management-room-start-in')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('APP / main').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('SITE / docs').last);
    await tester.pumpAndSettle();
    rooms.refuse = true;
    final send = find.byKey(const Key('management-room-send'));
    await tester.tap(send);
    await settle(tester);
    expect(find.textContaining('could not start'), findsOneWidget);
    rooms.refuse = false;
    await tester.tap(find.text('Retry'));
    await settle(tester);
    expect(rooms.started, hasLength(2));
    // The same request, so the Host starts one Agent.
    expect(rooms.started[0], rooms.started[1]);
    expect(rooms.started[1]['workspaceId'], 'docs');
    expect(rooms.started[1]['projectId'], 'site');
    expect(rooms.started[1]['profileId'], 'claude');
    expect(rooms.started[1]['text'], 'Write the guide');
    expect(rooms.posted, isEmpty);
    expect(find.text('New: Claude'), findsNothing);
    await close(tester);
  });

  testWidgets('a waiting message can go to a busy worker now', (tester) async {
    final rooms = Rooms();
    for (final kind in ['bot', 'assignment']) {
      rooms.say(
        'For a $kind',
        more: {
          'author': 'user',
          'authorName': 'You',
          'delivery': 'queued',
          'target': {
            'kind': kind,
            'id': kind == 'bot' ? bot : worker,
            'name': 'Someone',
          },
        },
      );
    }
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.text('Cancel'), findsNWidgets(2));
    await tester.tap(find.text('Send Now'));
    await settle(tester);
    expect(rooms.interrupted, [
      {'messageId': 'message-2'},
    ]);
    await close(tester);
  });

  testWidgets('why a message still waits goes away once it was sent', (
    tester,
  ) async {
    const reason = 'Not sent yet: the Agent is silent.';
    final rooms = Rooms()
      ..say(
        'Go on',
        more: {
          'author': 'user',
          'authorName': 'You',
          'delivery': 'queued',
          'target': {'kind': 'assignment', 'id': worker, 'name': 'Someone'},
        },
      );
    rooms.host.answers['sendRoomMessageNow'] = (_) => throw StateError(reason);
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    await tester.tap(find.text('Send Now'));
    await settle(tester);
    expect(find.text(reason), findsOneWidget);
    rooms.changes.add(null);
    await settle(tester);
    expect(find.text(reason), findsOneWidget);

    rooms.messages.last['delivery'] = 'delivered';
    rooms.changes.add(null);
    await settle(tester);
    expect(find.text(reason), findsNothing);
    await close(tester);
  });

  const leadButton = Key('management-room-lead');
  const instructionsField = Key('management-lead-instructions');
  const saveButton = Key('management-lead-save');
  String textOf(WidgetTester tester, Key key) =>
      tester.widget<TextField>(find.byKey(key)).controller!.text;
  Future<void> openRoom(
    WidgetTester tester,
    Rooms rooms, {
    Locale? locale,
  }) async {
    rooms.host.memory.selectedRoom = '';
    final panel = rooms.panel();
    await tester.pumpWidget(
      locale == null
          ? panel
          : ManagementLocaleScope(locale: locale, child: panel),
    );
    await settle(tester);
  }

  Future<void> tapSeen(WidgetTester tester, Finder finder) async {
    // Typing scrolls to the caret first.
    await tester.pumpAndSettle();
    await tester.ensureVisible(finder);
    await tester.pumpAndSettle();
    await tester.tap(finder);
    await tester.pumpAndSettle();
  }

  Future<void> openOrder(WidgetTester tester, {bool lead = false}) => tapSeen(
    tester,
    find.byKey(
      Key(
        lead ? 'management-lead-order-open' : 'management-dispatch-order-open',
      ),
    ),
  );
  Future<void> leaveOrder(WidgetTester tester) =>
      tapSeen(tester, find.byKey(const Key('management-sub-page-back')));

  testWidgets('a refused change keeps what was entered', (tester) async {
    final rooms = Rooms()
      ..leadSettings = {
        'id': bot,
        'name': 'Scout',
        'instructions': 'Be brief.',
        'provider': 'claude',
        'asksFirst': false,
        'archived': false,
        'chatId': id,
        'models': {'devin': 'swe'},
      };
    await openRoom(tester, rooms);
    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    expect(textOf(tester, instructionsField), 'Be brief.');
    await tester.enterText(find.byKey(instructionsField), 'Plan first.');

    // Another app changes the lead meanwhile.
    rooms.leadSettings = {
      ...rooms.leadSettings!,
      'instructions': 'Other text',
      'provider': 'devin',
    };
    rooms.changes.add(null);
    await settle(tester);
    expect(textOf(tester, instructionsField), 'Plan first.');

    rooms.refuse = true;
    await tester.tap(find.byKey(saveButton));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('The lead could not be changed.'),
      findsOneWidget,
    );
    expect(textOf(tester, instructionsField), 'Plan first.');
    rooms.refuse = false;
    await tester.tap(find.byKey(saveButton));
    await tester.pumpAndSettle();
    expect(find.text('Lead Settings'), findsNothing);
    expect(rooms.saved, hasLength(2));
    expect(rooms.saved.last, {
      'name': 'Scout',
      'instructions': 'Plan first.',
      'provider': 'devin',
      'asksFirst': false,
    });

    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    await tapSeen(tester, find.text('Restore Default'));
    expect(
      textOf(tester, instructionsField),
      startsWith('Answer short questions yourself.'),
    );
    await tapSeen(tester, find.byKey(const Key('management-lead-asks')));
    await tapSeen(tester, find.byKey(saveButton));
    expect(rooms.saved.last['asksFirst'], isTrue);
    await close(tester);
  });

  testWidgets('the number of workers is chosen beside the lead', (
    tester,
  ) async {
    const field = Key('management-worker-limit');
    final limits = <Object?>[];
    final rooms = Rooms()
      ..lead = bot
      ..leadSettings = {
        'id': bot,
        'name': 'Scout',
        'instructions': 'Be brief.',
        'provider': 'claude',
        'asksFirst': false,
      };
    rooms.host.answers['setBotWorkerLimit'] = (request) {
      limits.add(request['limit']);
      rooms.extra = {...rooms.extra, 'workerLimit': request['limit']};
      return {'saved': true};
    };
    await openRoom(tester, rooms);
    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    // An older Host has no such setting.
    expect(find.byKey(field), findsNothing);
    await tester.tap(find.byKey(saveButton));
    await tester.pumpAndSettle();
    expect(rooms.saved, hasLength(1));
    rooms.extra = {
      'features': ['workerLimit'],
      'workerLimit': 4,
    };
    rooms.changes.add(null);
    await settle(tester);

    for (final (label, sent) in [('8', 8), ('No Limit', null), ('2', 2)]) {
      await tester.tap(find.byKey(leadButton));
      await tester.pumpAndSettle();
      await tapSeen(tester, find.byKey(field));
      await tester.tap(find.text(label).last);
      await tester.pumpAndSettle();
      await tapSeen(tester, find.byKey(saveButton));
      await settle(tester);
      expect(find.text('Lead Settings'), findsNothing);
      expect(limits.last, sent);
    }
    expect(limits, [8, null, 2]);
    // The lead itself stays as it is, so it may even be answering.
    expect(rooms.saved, hasLength(1));
    await close(tester);
  });

  testWidgets('switches report format without resaving unchanged lead', (
    tester,
  ) async {
    const field = Key('management-report-format');
    final formats = <Object?>[];
    final rooms = Rooms()
      ..lead = bot
      ..leadSettings = {
        'id': bot,
        'name': 'Scout',
        'instructions': 'Be brief.',
        'provider': 'claude',
        'asksFirst': false,
      };
    rooms.host.answers['setBotReportFormat'] = (request) {
      formats.add(request['format']);
      rooms.extra = {...rooms.extra, 'reportFormat': request['format']};
      return {'saved': true};
    };
    await openRoom(tester, rooms);
    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    // An older Host has no reportFormat feature.
    expect(find.byKey(field), findsNothing);
    await tester.tap(find.byKey(saveButton));
    await tester.pumpAndSettle();
    expect(rooms.saved, hasLength(1));

    rooms.extra = {
      'features': ['reportFormat'],
      'reportFormat': 'outline',
    };
    rooms.changes.add(null);
    await settle(tester);

    for (final (label, sent) in [('Full', 'full'), ('Outline', 'outline')]) {
      await tester.tap(find.byKey(leadButton));
      await tester.pumpAndSettle();
      await tapSeen(tester, find.byKey(field));
      await tester.tap(find.text(label).last);
      await tester.pumpAndSettle();
      await tapSeen(tester, find.byKey(saveButton));
      await settle(tester);
      expect(find.text('Lead Settings'), findsNothing);
      expect(formats.last, sent);
    }
    expect(formats, ['full', 'outline']);
    expect(rooms.saved, hasLength(1));
    await close(tester);
  });

  testWidgets('lead order saves separately from worker dispatch order', (
    tester,
  ) async {
    final rooms = Rooms()
      ..lead = bot
      ..leadSettings = {
        'id': bot,
        'name': 'Scout',
        'instructions': 'Be brief.',
        'provider': 'claude',
        'asksFirst': false,
      }
      ..extra = {
        'features': ['leadOrder', 'dispatchOrder'],
        'leadOrder': <Object?>[],
        'dispatchOrder': [
          {'agent': 'grok'},
        ],
      };
    final requests = <Object?>[];
    rooms.host.answers['setBotDispatchOrder'] = (request) {
      requests.add(request['leadOrder']);
      expect(request.containsKey('order'), isFalse);
      rooms.extra = {...rooms.extra, 'leadOrder': request['leadOrder']};
      return {'saved': true};
    };
    await openRoom(tester, rooms);
    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    await openOrder(tester, lead: true);
    for (var i = 0; i < 2; i++) {
      await tapSeen(tester, find.byKey(const Key('management-lead-order-add')));
    }
    await tester.enterText(
      find.byKey(const Key('management-lead-order-model-1')),
      'sonnet',
    );
    await tester.enterText(
      find.byKey(const Key('management-lead-order-effort-1')),
      'high',
    );
    await tapSeen(tester, find.byKey(const Key('management-lead-order-up-1')));
    await leaveOrder(tester);
    expect(find.text('Claude Code › Codex'), findsOneWidget);
    await tapSeen(tester, find.byKey(saveButton));
    await settle(tester);
    expect(requests, [
      [
        {'agent': 'claude', 'model': 'sonnet', 'effort': 'high'},
        {'agent': 'codex'},
      ],
    ]);
    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    await openOrder(tester, lead: true);
    for (var i = 0; i < 2; i++) {
      await tapSeen(
        tester,
        find.byKey(const Key('management-lead-order-remove-0')),
      );
    }
    await leaveOrder(tester);
    await tapSeen(tester, find.byKey(saveButton));
    await settle(tester);
    expect(requests.last, isEmpty);
    await close(tester);
  });

  testWidgets('dispatch order can be added, reordered, removed, and saved', (
    tester,
  ) async {
    final orders = <Object?>[];
    final modelProfiles = <String>[];
    final rooms = Rooms()
      ..lead = bot
      ..leadSettings = {
        'id': bot,
        'name': 'Scout',
        'instructions': 'Be brief.',
        'provider': 'claude',
        'asksFirst': false,
      };
    rooms.host.answers['roomAgentModels'] = (request) {
      modelProfiles.add(request['profileId'] as String);
      return {
        'models': [
          {
            'id': 'sonnet',
            'name': 'Sonnet',
            'efforts': ['high'],
          },
        ],
        'complete': true,
        'choosesModel': true,
        'efforts': ['low', 'high'],
      };
    };
    rooms.host.answers['setBotDispatchOrder'] = (request) {
      orders.add(request['order']);
      rooms.extra = {...rooms.extra, 'dispatchOrder': request['order']};
      return {'saved': true};
    };
    await openRoom(tester, rooms);
    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    // An older Host without the feature hides the dispatch order.
    expect(
      find.byKey(const Key('management-dispatch-order-open')),
      findsNothing,
    );
    await tester.tap(find.byKey(saveButton));
    await tester.pumpAndSettle();
    expect(rooms.saved, hasLength(1));

    rooms.extra = {
      'features': ['dispatchOrder'],
      'dispatchOrder': <Object?>[],
    };
    rooms.changes.add(null);
    await settle(tester);

    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    await openOrder(tester);
    expect(
      find.byKey(const Key('management-dispatch-order-empty')),
      findsOneWidget,
    );
    await tapSeen(
      tester,
      find.byKey(const Key('management-dispatch-order-add')),
    );
    await tapSeen(
      tester,
      find.byKey(const Key('management-dispatch-order-add')),
    );
    await tester.pumpAndSettle();
    expect(modelProfiles.toSet(), {'installed:codex', 'installed:claude'});
    await tapSeen(
      tester,
      find.byKey(const Key('management-dispatch-order-agent-1')),
    );
    await tester.pumpAndSettle();
    await tapSeen(tester, find.text('Grok Build'));
    await tester.pumpAndSettle();
    await tapSeen(
      tester,
      find.byKey(const Key('management-dispatch-order-agent-1')),
    );
    await tester.pumpAndSettle();
    final agentMenu = find.byType(Scrollable).hitTestable();
    expect(agentMenu, findsOneWidget);
    await tester.drag(agentMenu, const Offset(0, 400));
    await tester.pumpAndSettle();
    final claudeOption = find.text('Claude Code').hitTestable();
    expect(claudeOption, findsOneWidget);
    await tester.tap(claudeOption);
    await tester.pumpAndSettle();
    expect(modelProfiles, contains('installed:grok'));
    await tapSeen(
      tester,
      find.byKey(const Key('management-dispatch-order-model-1')),
    );
    await tester.pumpAndSettle();
    await tapSeen(tester, find.text('Sonnet'));
    await tester.pumpAndSettle();
    await tapSeen(
      tester,
      find.byKey(const Key('management-dispatch-order-effort-1')),
    );
    await tester.pumpAndSettle();
    await tapSeen(tester, find.text('High'));
    await tapSeen(
      tester,
      find.byKey(const Key('management-dispatch-order-up-1')),
    );
    await leaveOrder(tester);
    await tapSeen(tester, find.byKey(saveButton));
    await settle(tester);

    expect(find.text('Lead Settings'), findsNothing);
    expect(orders, [
      [
        {'agent': 'claude', 'model': 'sonnet', 'effort': 'high'},
        {'agent': 'codex'},
      ],
    ]);
    // Lead instructions stayed unchanged, so saveRoomLead was not called again.
    expect(rooms.saved, hasLength(1));

    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    await openOrder(tester);
    await tapSeen(
      tester,
      find.byKey(const Key('management-dispatch-order-remove-1')),
    );
    await leaveOrder(tester);
    await tapSeen(tester, find.byKey(saveButton));
    await settle(tester);
    expect(orders.last, [
      {'agent': 'claude', 'model': 'sonnet', 'effort': 'high'},
    ]);
    await close(tester);
  });

  testWidgets('detected order menus preserve saved values outside the list', (
    tester,
  ) async {
    final orders = <Object?>[];
    final rooms = Rooms()
      ..lead = bot
      ..leadSettings = {
        'id': bot,
        'name': 'Scout',
        'instructions': 'Be brief.',
        'provider': 'claude',
        'asksFirst': false,
      }
      ..extra = {
        'features': ['dispatchOrder'],
        'dispatchOrder': [
          {
            'agent': 'codex',
            'model': 'legacy-model',
            'effort': 'legacy-effort',
          },
        ],
      };
    rooms.host.answers['roomAgentModels'] = (_) => {
      'models': [
        {
          'id': 'gpt-5',
          'name': 'GPT 5',
          'efforts': ['low', 'high'],
        },
      ],
      'complete': true,
      'choosesModel': true,
      'efforts': ['low', 'high'],
    };
    rooms.host.answers['setBotDispatchOrder'] = (request) {
      orders.add(request['order']);
      return {'saved': true};
    };

    await openRoom(tester, rooms);
    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    await openOrder(tester);

    expect(
      tester
          .widget<DropdownButtonFormField<String>>(
            find.byKey(const Key('management-dispatch-order-model-0')),
          )
          .initialValue,
      'legacy-model',
    );
    expect(
      tester
          .widget<DropdownButtonFormField<String>>(
            find.byKey(const Key('management-dispatch-order-effort-0')),
          )
          .initialValue,
      'legacy-effort',
    );

    await leaveOrder(tester);
    await tester.tap(find.byKey(saveButton));
    await tester.pumpAndSettle();
    expect(orders, isEmpty);
    await close(tester);
  });

  testWidgets('unsupported model detection exposes the saved manual values', (
    tester,
  ) async {
    final orders = <Object?>[];
    final rooms = Rooms()
      ..lead = bot
      ..leadSettings = {
        'id': bot,
        'name': 'Scout',
        'instructions': 'Be brief.',
        'provider': 'claude',
        'asksFirst': false,
      }
      ..extra = {
        'features': ['dispatchOrder'],
        'dispatchOrder': [
          {
            'agent': 'codex',
            'model': 'legacy-model',
            'effort': 'legacy-effort',
          },
        ],
      };
    rooms.host.answers['roomAgentModels'] = (_) =>
        throw UnsupportedError('roomAgentModels is not available');
    rooms.host.answers['setBotDispatchOrder'] = (request) {
      orders.add(request['order']);
      return {'saved': true};
    };

    await openRoom(tester, rooms);
    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    await openOrder(tester);

    expect(
      find.text(
        'Could not load model choices. This Host may not support model detection; enter values manually.',
      ),
      findsOneWidget,
    );
    expect(
      tester
          .widget<TextField>(
            find.byKey(const Key('management-dispatch-order-model-0')),
          )
          .controller!
          .text,
      'legacy-model',
    );
    expect(
      tester
          .widget<TextField>(
            find.byKey(const Key('management-dispatch-order-effort-0')),
          )
          .controller!
          .text,
      'legacy-effort',
    );
    await leaveOrder(tester);
    await tester.tap(find.byKey(saveButton));
    await tester.pumpAndSettle();
    expect(orders, isEmpty);
    await close(tester);
  });

  testWidgets('an older Host only names its lead', (tester) async {
    final rooms = Rooms()
      ..settings = false
      ..lead = bot;
    await openRoom(tester, rooms);
    expect(find.text('Lead: Scout'), findsOneWidget);
    expect(find.text('To: Scout'), findsOneWidget);
    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    expect(find.text('Lead Settings'), findsNothing);
    await close(tester);
  });

  for (final phone in [false, true]) {
    testWidgets('questions are answered one at a time, phone $phone', (
      tester,
    ) async {
      final rooms = Rooms()..unread = 0;
      final question = <String, Object?>{
        'open': true,
        'answers': null,
        'items': [
          {
            'question': 'Which database?',
            'multiple': false,
            'options': [
              {'label': 'SQLite', 'description': 'One file'},
              {'label': 'Postgres', 'description': ''},
            ],
          },
          {
            'question': 'Which tests?',
            'multiple': true,
            'options': [
              {'label': 'Unit', 'description': ''},
              {'label': 'Window', 'description': ''},
            ],
          },
        ],
      };
      rooms.say(
        'As text',
        id: 'ask',
        more: {
          'author': 'bot',
          'authorId': bot,
          'authorName': 'Scout',
          'question': question,
        },
      );
      final answers = <ManagementJson>[];
      rooms.host.answers['answerRoomQuestion'] = (request) {
        answers.add(request);
        if (rooms.refuse) throw StateError('closed');
        question['open'] = false;
        question['answers'] = request['choices'];
        return {'message': rooms.messages.last};
      };
      rooms.host.memory.selectedRoom = '';
      Future<void> show() async {
        await tester.pumpWidget(rooms.panel(expanded: !phone, phone: phone));
        await settle(tester);
      }

      await show();
      expect(find.text('As text'), findsNothing);
      expect(find.text('One file'), findsOneWidget);
      expect(find.text('Which tests?'), findsNothing);
      Finder option(int question, int option) =>
          find.byKey(ValueKey('management-room-choice-$question-$option'));
      Finder tab(int page) =>
          find.byKey(ValueKey('management-room-question-tab-$page'));
      Finder done(int page) => find.descendant(
        of: tab(page),
        matching: find.byIcon(Icons.check_circle),
      );
      final send = find.byKey(const Key('management-room-answer'));
      final next = find.byKey(const Key('management-room-next-question'));
      Future<void> tap(Finder what) async {
        await tester.ensureVisible(what);
        await tester.pump();
        await tester.tap(what);
        await tester.pump();
      }

      // Nothing is chosen, so Next does nothing, but every tab can be opened.
      await tap(next);
      expect(option(0, 0), findsOneWidget);
      await tap(tab(2));
      expect(find.text('Not answered yet'), findsNWidgets(2));
      await tap(send);
      expect(answers, isEmpty);
      await tap(tab(1));
      expect(next, findsOneWidget);
      await tap(tab(0));
      await tap(option(0, 0));
      expect(done(0), findsOneWidget);
      expect(done(1), findsNothing);
      await tap(next);
      await tap(option(1, 1));
      await tap(option(1, 0));

      // Another chat takes its place, and new messages arrive meanwhile.
      rooms.say('Something else');
      rooms.changes.add('app');
      await settle(tester);
      await tester.pumpWidget(const SizedBox());
      await show();
      expect(option(1, 0), findsOneWidget);
      expect(find.byIcon(Icons.check_box), findsNWidgets(2));
      await tap(next);
      expect(find.text('SQLite'), findsOneWidget);
      expect(find.text('Unit, Window'), findsOneWidget);
      // An answer leads back to its question, which can still be changed.
      await tap(find.byKey(const ValueKey('management-room-answer-0')));
      await tap(option(0, 1));
      await tap(tab(2));
      expect(find.text('Postgres'), findsOneWidget);
      rooms.refuse = true;
      await tap(send);
      await settle(tester);
      expect(
        find.text('The answer could not be sent. The question may be closed.'),
        findsOneWidget,
      );
      rooms.refuse = false;
      await tap(send);
      rooms.changes.add('app');
      await settle(tester);
      expect(answers.last['questionId'], 'ask');
      expect(answers.last['choices'], [
        [1],
        [0, 1],
      ]);
      // Only the questions and the answers are left of it.
      expect(send, findsNothing);
      expect(tab(0), findsNothing);
      expect(find.text('One file'), findsNothing);
      expect(find.text('Postgres'), findsOneWidget);
      expect(find.text('Unit, Window'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await close(tester);
    });
  }

  for (final questions in [1, 3]) {
    testWidgets('what is chosen stays until it is sent, $questions', (
      tester,
    ) async {
      final rooms = Rooms()..unread = 0;
      rooms.host.memory.selectedRoom = '';
      final question = <String, Object?>{
        'open': true,
        'answers': null,
        'items': [
          for (var at = 0; at < questions; at++)
            {
              'question': 'Question about $at?',
              'multiple': false,
              'options': [
                {'label': 'Yes', 'description': ''},
                {'label': 'No', 'description': ''},
              ],
            },
        ],
      };
      rooms.say(
        'As text',
        id: 'ask',
        more: {
          'author': 'bot',
          'authorId': bot,
          'authorName': 'Scout',
          'question': question,
        },
      );
      Future<void> show() async {
        await tester.pumpWidget(rooms.panel());
        await settle(tester);
      }

      await show();
      final last = questions - 1;
      if (questions > 1) {
        await tester.tap(
          find.byKey(ValueKey('management-room-question-tab-$last')),
        );
        await tester.pump();
      }
      final option = find.byKey(ValueKey('management-room-choice-$last-1'));
      await tester.tap(option);
      await tester.pump();
      final marked = find.descendant(
        of: option,
        matching: find.byIcon(Icons.radio_button_checked),
      );
      expect(marked, findsOneWidget);

      // The page is read again, first without and then with something new.
      rooms.changes.add('app');
      await settle(tester);
      expect(marked, findsOneWidget);
      // So much that the question leaves the screen, and back to it.
      for (var at = 0; at < 30; at++) {
        rooms.say('Note $at\n\nwith a second line');
      }
      rooms.changes.add('app');
      await settle(tester);
      expect(option, findsNothing);
      for (var at = 0; at < 40 && option.evaluate().isEmpty; at++) {
        await tester.dragFrom(const Offset(500, 250), const Offset(0, 300));
        await settle(tester);
      }
      expect(marked, findsOneWidget);
      // Another project, then a new connection.
      rooms.host.memory.selectedRoom = 'app';
      await tester.pumpWidget(const SizedBox());
      await show();
      rooms.host.memory.selectedRoom = '';
      await tester.pumpWidget(const SizedBox());
      await show();
      for (var at = 0; at < 40 && option.evaluate().isEmpty; at++) {
        await tester.dragFrom(const Offset(500, 250), const Offset(0, 300));
        await settle(tester);
      }
      expect(marked, findsOneWidget);
      await close(tester);
    });
  }

  testWidgets('closing an Agent is asked in the language of the app', (
    tester,
  ) async {
    const asked =
        'Close Claude "Fix CI"? It is still working. '
        'Its worktree has 2 changes that are not committed.';
    const shown = '要關閉 Claude「Fix CI」嗎？ 它還在工作。 它的 Worktree 有 2 項修改還沒提交。';
    final rooms = Rooms()..unread = 0;
    rooms.say(
      asked,
      id: 'close',
      more: {
        'author': 'bot',
        'authorId': bot,
        'authorName': 'Scout',
        'question': {
          'open': true,
          'answers': null,
          'items': [
            {
              'question': asked,
              'multiple': false,
              'options': [
                {
                  'label': 'Close',
                  'description':
                      'Ends the Agent and closes its tab. '
                      'Files and the conversation stay.',
                },
                {'label': 'Keep', 'description': 'Nothing changes.'},
              ],
            },
          ],
        },
      },
    );
    var refusal = 'This Agent has already ended, so nothing was closed.';
    rooms.host.answers['answerRoomQuestion'] = (_) => throw StateError(refusal);
    await openRoom(
      tester,
      rooms,
      locale: const Locale.fromSubtags(languageCode: 'zh', scriptCode: 'Hant'),
    );
    expect(find.text(shown), findsOneWidget);
    expect(find.text('保留'), findsOneWidget);
    expect(find.text('結束這個 Agent 並關閉它的分頁，檔案和對話都會保留。'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('management-room-choice-0-0')));
    await tester.pump();
    await tester.tap(find.byKey(const Key('management-room-answer')));
    await settle(tester);
    expect(find.text('這個 Agent 已經結束，沒有關閉任何東西。'), findsOneWidget);
    // What is inside the Host is nothing to read.
    refusal = r'database is locked at C:\data';
    await tester.tap(find.byKey(const Key('management-room-answer')));
    await settle(tester);
    expect(find.text('無法送出回答，這個問題可能已結束。'), findsOneWidget);
    await close(tester);
  });

  testWidgets('what a Bot tells a worker names the worker', (tester) async {
    final rooms = Rooms()
      ..say(
        'Add a test',
        more: {
          'author': 'bot',
          'authorId': bot,
          'authorName': 'Scout',
          'target': {'kind': 'assignment', 'id': worker, 'name': 'Codex'},
          'delivery': 'queued',
        },
      );
    await openRoom(tester, rooms);
    expect(find.text('Codex'), findsOneWidget);
    expect(find.text('Queued'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('management-sent-message-1')));
    await tester.pump();
    expect(find.text('To: Codex · Queued'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a Host that tells of changes is caught up with rarely', (
    tester,
  ) async {
    Future<int> looks(ManagementJson extra) async {
      final rooms = Rooms()..extra = extra;
      var asked = 0;
      final answer = rooms.host.answers['rooms']!;
      rooms.host.answers['rooms'] = (request) {
        asked++;
        return answer(request);
      };
      await openRoom(tester, rooms);
      asked = 0;
      for (var i = 0; i < 12; i++) {
        await tester.pump(const Duration(seconds: 10));
        await settle(tester);
      }
      final caughtUp = asked;
      rooms.changes.add('app');
      await settle(tester);
      expect(asked, caughtUp + 1);
      await close(tester);
      return caughtUp;
    }

    final before = await looks({});
    final quiet = await looks({'changesAnnounced': true});
    expect(quiet, greaterThan(0));
    expect(quiet, lessThan(before));
    // Installing an Agent happens where the Host does not notice it.
    final missing = await looks({
      'changesAnnounced': true,
      'leadMissing': {'looking': false, 'problems': <Object?>[]},
    });
    expect(missing, before);
  });

  testWidgets('a Host without a group chat shows no entrance', (tester) async {
    final rooms = Rooms();
    rooms.host.answers['rooms'] = (_) =>
        throw StateError('Unknown management agent request.');
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    expect(find.byKey(entrance), findsNothing);
    await close(tester);
  });

  testWidgets('handed over assignment stays out of the working list', (
    tester,
  ) async {
    final rooms = Rooms()
      ..work = [
        {
          'id': 'old-work',
          'title': 'Old Task',
          'state': 'stopped',
          'botId': bot,
          'projectId': 'app',
          'workspaceId': 'ws',
          'workspaceName': 'Main',
          'profileName': 'Codex',
          'agentType': 'codex',
          'quotaPause': {
            'kind': 'quotaExhausted',
            'reason': 'limit',
            'menuOpen': false,
          },
          'handedOverTo': {
            'assignmentId': 'new-work',
            'profileName': 'Claude',
            'agentType': 'claude',
            'state': 'done',
          },
        },
        {
          'id': 'new-work',
          'title': 'New Task',
          'state': 'running',
          'botId': bot,
          'projectId': 'app',
          'workspaceId': 'ws',
          'workspaceName': 'Main',
          'profileName': 'Claude',
          'agentType': 'claude',
          'canBeTold': true,
          'activity': {'state': 'working'},
          'handedOverFrom': 'old-work',
        },
      ];
    await openRoom(tester, rooms);
    expect(find.byKey(const Key('management-room-working')), findsOneWidget);
    expect(find.textContaining('2 Working'), findsNothing);
    expect(find.textContaining('Working'), findsOneWidget);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await tester.pumpAndSettle();
    expect(find.textContaining('Old Task'), findsNothing);
    expect(find.textContaining('New Task'), findsWidgets);
    expect(
      find.descendant(
        of: find.byKey(const Key('management-room-working-list')),
        matching: find.textContaining('New Task'),
      ),
      findsOneWidget,
    );
    expect(find.textContaining('Handed Over to Claude'), findsNothing);
    await close(tester);
  });

  testWidgets('custom quota handover threshold stays selectable in options', (
    tester,
  ) async {
    final rooms = Rooms()
      ..lead = bot
      ..leadSettings = {
        'id': bot,
        'name': 'Scout',
        'instructions': 'Be brief.',
        'provider': 'claude',
        'asksFirst': false,
      }
      ..extra = {
        'features': ['quotaHandover'],
        'quotaHandover': 'auto',
        'quotaHandoverAfterMinutes': 45,
      };
    await openRoom(tester, rooms);
    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    final dropdown = tester.widget<DropdownButton<int>>(
      find.byKey(const Key('management-quota-handover-threshold')),
    );
    expect(dropdown.value, 45);
    expect(dropdown.items?.map((item) => item.value), [
      15,
      30,
      45,
      60,
      120,
      240,
    ]);
    await close(tester);
  });

  testWidgets('disk space thresholds can be added and saved per drive', (
    tester,
  ) async {
    final saved = <Object?>[];
    final rooms = Rooms()
      ..lead = bot
      ..leadSettings = {
        'id': bot,
        'name': 'Scout',
        'instructions': 'Be brief.',
        'provider': 'claude',
        'asksFirst': false,
      }
      ..extra = {
        'features': ['diskSpaceThresholds'],
        'diskSpaceThresholds': {'D:': 20},
      };
    rooms.host.answers['setBotDiskSpaceThresholds'] = (request) {
      saved.add(request['thresholds']);
      rooms.extra = {
        ...rooms.extra,
        'diskSpaceThresholds': request['thresholds'],
      };
      return {'saved': true, 'thresholds': request['thresholds']};
    };
    await openRoom(tester, rooms);
    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    await tapSeen(tester, find.byKey(const Key('management-disk-add')));
    await tester.enterText(
      find.byKey(const Key('management-disk-drive-1')),
      'c',
    );
    await tester.enterText(
      find.byKey(const Key('management-disk-limit-1')),
      '10',
    );
    await tester.pumpAndSettle();
    await tapSeen(tester, find.byKey(saveButton));
    await settle(tester);
    expect(saved, [
      {'C:': 10, 'D:': 20},
    ]);
    await close(tester);
  });
}
