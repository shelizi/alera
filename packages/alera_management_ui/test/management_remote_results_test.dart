import 'dart:convert';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/src/management_file_access.dart';
import 'package:alera_management_ui/src/management_middle_text.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

const _long =
    'packages/alera_management_ui/lib/src/features/a_very_long_folder_name/report.txt';
final _entry = find.byKey(const ValueKey('management-remote-results-job'));

Map<String, Object?> _file(String id, [Map<String, Object?> more = const {}]) =>
    {
      'id': id,
      'name': '$id.txt',
      'path': '$id.txt',
      'from': 'named',
      'size': 2048,
      'diff': false,
      ...more,
    };

class _Coded implements ManagementCodedFailure {
  const _Coded(this.code, this.message);
  @override
  final String code;
  @override
  final String message;
}

class _Remote {
  _Remote({this.phone = false, List<String>? features}) {
    rooms
      ..settings = false
      ..unread = 0
      ..extra = {
        'features': features ?? ['board', 'remoteResults'],
      };
    final answers = rooms.host.answers;
    final work = {
      'id': 'job',
      'botId': 'user',
      'title': 'Studio / Fix',
      'state': 'reported',
      'projectId': 'peer:studio-id:website',
      'workspaceId': '',
      'workspaceName': 'main',
      'profileName': 'Claude',
      'agentType': 'claude',
      'canBeTold': false,
      'updatedAt': '2026-12-25T10:00:00Z',
      'remote': {'runtimeId': 'studio-id', 'hostName': 'Studio'},
    };
    answers['roomMessages'] = (_) => {
      'messages': rooms.messages,
      'hasMore': false,
      'chats': <Object?>[],
      'assignments': [work],
    };
    answers['remoteResults'] = (_) {
      if (failure case final error?) throw error;
      listed++;
      return {'files': files, 'more': more, 'shared': shared};
    };
    answers['remoteResultDiff'] = (_) => {
      'diff': '--- a\n+++ b\n@@ -1 +1 @@\n-old\n+new\n',
      'truncated': false,
    };
    answers['fetchRemoteResult'] = (request) {
      if (failure case final error?) throw error;
      fetched.add(request);
      return copies.isEmpty ? {'state': 'none'} : copies.removeAt(0);
    };
    answers['readRemoteResult'] = (request) {
      final offset = request['offset'] as int;
      read.add(offset);
      final end = (offset + 4).clamp(0, content.length);
      return {
        'size': content.length,
        'offset': offset,
        'data': base64Encode(content.sublist(offset, end)),
      };
    };
    Future<ManagementJson> request(
      String method,
      ManagementJson payload,
      Duration _,
    ) async => await answers[method.split('.').last]?.call(payload) ?? const {};
    client = phone
        ? ManagementAgentClient.mobile(request)
        : ManagementAgentClient(request);
    rooms.say(
      'Done',
      project: 'peer:studio-id:website',
      more: {
        'author': 'worker',
        'authorId': 'job',
        'authorName': 'Claude',
        'event': 'reported',
        'assignmentId': 'job',
      },
    );
  }

  final bool phone;
  final rooms = Rooms();
  late final ManagementAgentClient client;
  late final controller = ManagementRoomsController(
    client,
    rooms.changes.stream,
  )..open('');

  List<Map<String, Object?>> files = [];
  var more = 0;
  var shared = false;
  var listed = 0;
  Object? failure;
  final copies = <Map<String, Object?>>[];
  final fetched = <ManagementJson>[];
  final read = <int>[];
  final content = utf8.encode('hello from studio');
  final revealed = <String>[];

  Future<void> show(
    WidgetTester tester, {
    double width = 760,
    bool canControl = true,
  }) async {
    addTearDown(controller.dispose);
    tester.view.physicalSize = Size(width, 700);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      ManagementFileScope(
        access: ManagementFileAccess(
          platform: () => ManagementChatPlatform(
            openFile: (_) async => true,
            revealFile: (path) async {
              revealed.add(path);
              return true;
            },
          ),
          local: !phone,
          fetch: (_, _) async => null,
        ),
        child: MaterialApp(
          home: Scaffold(
            body: ManagementRoomView(
              controller: controller,
              memory: rooms.host.memory,
              touch: phone,
              canControl: canControl,
              localFiles: !phone,
            ),
          ),
        ),
      ),
    );
    await settle(tester);
  }

  Future<void> open(WidgetTester tester) async {
    await tester.tap(_entry);
    await settle(tester);
  }
}

void main() {
  testWidgets('lists what the work changed and what cannot be sent', (
    tester,
  ) async {
    final remote = _Remote()
      ..shared = true
      ..more = 3
      ..files = [
        _file('report', {
          'path': _long,
          'from': 'changed',
          'added': 4,
          'removed': 2,
          'diff': true,
        }),
        _file('big', {'problem': 'file_too_large'}),
        _file('keys', {'problem': 'secret_file'}),
      ];
    await remote.show(tester, width: 320);
    await remote.open(tester);
    expect(find.text('report.txt'), findsOneWidget);
    expect(find.textContaining('…'), findsWidgets);
    expect(find.textContaining('+4'), findsOneWidget);
    expect(find.text('2 KB'), findsNWidgets(3));
    expect(find.text('Files of more than 25 MB are not sent.'), findsOneWidget);
    expect(
      find.text('This may hold a secret, so it is neither shown nor sent.'),
      findsOneWidget,
    );
    expect(
      find.text('This may include changes of other Agents or of the user.'),
      findsOneWidget,
    );
    expect(find.text('3 more files are not listed.'), findsOneWidget);
    expect(find.text('Get File'), findsOneWidget);

    await tester.tap(find.text('report.txt'));
    await settle(tester);
    expect(find.textContaining('+new'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the entry stands among the buttons of the card', (tester) async {
    final remote = _Remote();
    await remote.show(tester);
    expect(
      find.ancestor(of: _entry, matching: find.byType(Wrap)),
      findsWidgets,
    );
    expect(find.text('View Changes'), findsNothing);
  });

  testWidgets('a path keeps its start and its end', (tester) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: Center(
            child: SizedBox(width: 300, child: ManagementMiddleText(_long)),
          ),
        ),
      ),
    );
    final shown = tester.widget<Text>(find.byType(Text)).data!;
    expect(shown, startsWith('pack'));
    expect(shown, endsWith('.txt'));
    expect(shown, contains('…'));
  });

  testWidgets('offers the files only with control and a Host that has them', (
    tester,
  ) async {
    final watching = _Remote();
    await watching.show(tester, canControl: false);
    expect(_entry, findsNothing);
    await close(tester);

    final older = _Remote(features: ['board']);
    await older.show(tester);
    expect(_entry, findsNothing);
  });

  testWidgets('gets a file and opens it, but never a program', (tester) async {
    final remote = _Remote()
      ..files = [
        _file('notes'),
        _file('setup', {'runnable': true}),
      ]
      ..copies.addAll([
        {'state': 'fetching', 'receivedBytes': 1024, 'size': 2048},
        {'state': 'ready', 'path': '/received/notes.txt'},
        {'state': 'ready', 'path': '/received/setup.txt', 'runnable': true},
      ]);
    await remote.show(tester);
    await remote.open(tester);
    await tester.tap(find.text('Get File').first);
    await settle(tester);
    expect(find.text('Getting File (50%)'), findsOneWidget);
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    expect(remote.fetched.last['start'], isFalse);
    expect(find.text('Open'), findsOneWidget);
    expect(find.text('Show in Folder'), findsOneWidget);

    await tester.tap(find.text('Get File'));
    await settle(tester);
    expect(find.text('Open'), findsOneWidget);
    expect(find.text('Show in Folder'), findsNWidgets(2));
    await tester.tap(find.text('Show in Folder').last);
    expect(remote.revealed, ['/received/setup.txt']);
  });

  testWidgets('says why a copy failed and what to do', (tester) async {
    final remote = _Remote()
      ..files = [_file('notes')]
      ..copies.addAll([
        {'state': 'failed', 'problem': 'offline'},
        {'state': 'failed', 'problem': 'file_changed'},
      ]);
    await remote.show(tester);
    await remote.open(tester);
    await tester.tap(find.text('Get File'));
    await settle(tester);
    expect(
      find.text('Studio is not connected. Try again when it is.'),
      findsOneWidget,
    );
    await tester.tap(find.text('Retry'));
    await settle(tester);
    expect(
      find.text('The file changed on the other computer. Refresh the list.'),
      findsOneWidget,
    );
    final before = remote.listed;
    await tester.tap(find.text('Refresh'));
    await settle(tester);
    expect(remote.listed, before + 1);
    expect(find.text('Get File'), findsOneWidget);
  });

  testWidgets('a list that did not come can be asked for again', (
    tester,
  ) async {
    final remote = _Remote()
      ..failure = const _Coded(
        'results_not_supported',
        'Alera on the other computer cannot send files back yet.',
      );
    await remote.show(tester);
    await remote.open(tester);
    expect(
      find.text(
        'Alera on Studio cannot send files back yet. Update it there, then try again.',
      ),
      findsOneWidget,
    );
    remote.failure = null;
    await tester.tap(find.text('Try Again'));
    await settle(tester);
    expect(
      find.text('There are no files to show for this work yet.'),
      findsOneWidget,
    );
  });

  for (final width in [320.0, 390.0]) {
    testWidgets('a phone reads a file in parts at $width wide', (tester) async {
      final remote = _Remote(phone: true)
        ..files = [
          _file('notes', {
            'path': _long,
            'local': {'state': 'ready'},
          }),
        ];
      await remote.show(tester, width: width);
      expect(tester.getSize(_entry).height, greaterThanOrEqualTo(44));
      await remote.open(tester);
      final preview = find.ancestor(
        of: find.text('Preview'),
        matching: find.byWidgetPredicate((widget) => widget is TextButton),
      );
      expect(tester.getSize(preview).height, greaterThanOrEqualTo(44));
      await tester.tap(preview);
      await settle(tester);
      expect(remote.read, [0, 4, 8, 12, 16]);
      expect(find.textContaining('hello from studio'), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }
}
