import 'package:alera/src/features/management_agent/presentation/management_composer_drop_target.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

final _input = find.byKey(const Key('management-room-input'));
final _hint = find.byKey(const Key('management-composer-drop-hint'));

/// A Host with one Bot, one worker and two projects.
class _Room {
  List<String> features = ['attachments'];
  bool reachable = true;
  final memory = ManagementSessionMemory();
  late final client = ManagementAgentClient((type, payload, _) async {
    return switch (type.split('.').last) {
      'bots' => {'revision': 1, 'bots': <Object?>[], 'schedules': <Object?>[]},
      'rooms' => {
        'rooms': [
          for (final id in ['app', 'site'])
            {'projectId': id, 'name': id.toUpperCase()},
        ],
        'room': {
          'features': features,
          'workers': [
            {
              'id': 'worker',
              'title': 'Fix the build',
              'state': 'running',
              'projectId': 'app',
              'workspaceId': 'main',
              'profileName': 'Codex',
              'tabId': 'tab',
              'canBeTold': reachable,
            },
          ],
          'start': {
            'agents': [
              {'id': 'claude', 'name': 'Claude'},
            ],
            'workspaces': [
              for (final (id, project, busy) in [
                ('main', 'app', false),
                ('blog', 'site', false),
                ('used', 'site', true),
              ])
                {'id': id, 'name': id, 'projectId': project, 'busy': busy},
            ],
          },
        },
      },
      'roomMessages' => {'messages': <Object?>[], 'hasMore': false},
      _ => throw StateError('Unexpected $type'),
    };
  });
  late final rooms = ManagementRoomsController(client, const Stream.empty())
    ..open('');

  Widget app(List<Widget> sources) => MaterialApp(
    home: Scaffold(
      body: Column(
        children: [
          ...sources,
          Expanded(
            child: ManagementRoomView(
              controller: rooms,
              memory: memory,
              composerBuilder: managementComposerDropTarget,
            ),
          ),
        ],
      ),
    ),
  );
}

Future<void> _settle(WidgetTester tester) async {
  for (var i = 0; i < 6; i++) {
    await tester.pump(const Duration(milliseconds: 40));
  }
}

Future<void> _close(WidgetTester tester, _Room room) async {
  await tester.pumpWidget(const SizedBox());
  room.rooms.dispose();
}

String _draft(WidgetTester tester) =>
    tester.widget<TextField>(_input).controller!.text;

/// What the native side of a file drag reports.
Future<void> _native(WidgetTester tester, String method, Object? value) =>
    tester.binding.defaultBinaryMessenger.handlePlatformMessage(
      'desktop_drop',
      const StandardMethodCodec().encodeMethodCall(MethodCall(method, value)),
      (_) {},
    );

void main() {
  testWidgets('files of the computer are attached, or written as paths', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    for (final attaches in [true, false]) {
      final room = _Room()..features = [if (attaches) 'attachments'];
      await tester.pumpWidget(room.app(const []));
      await _settle(tester);
      final at = tester.getCenter(_input);
      await _native(tester, 'entered', [at.dx, at.dy]);
      await tester.pump();
      expect(
        find.descendant(
          of: _hint,
          matching: find.text(
            attaches ? 'Drop to attach' : 'Drop to insert the path',
          ),
        ),
        findsOneWidget,
      );
      await _native(tester, 'performOperation', [r'C:\work\notes.txt']);
      await _settle(tester);
      expect(_hint, findsNothing);
      expect(room.memory.roomAttachments, hasLength(attaches ? 1 : 0));
      expect(find.text('notes.txt'), attaches ? findsOneWidget : findsNothing);
      expect(_draft(tester), attaches ? '' : r'C:\work\notes.txt ');
      await _close(tester, room);
    }
  });

  testWidgets('a file dragged inside Alera writes its path', (tester) async {
    final room = _Room();
    await tester.pumpWidget(
      room.app([
        const TerminalPathDraggable<TerminalPathDragData>(
          data: TerminalPathDragData(paths: ['/work/a.dart']),
          feedback: SizedBox(),
          child: Text('file'),
        ),
      ]),
    );
    await _settle(tester);
    final gesture = await tester.startGesture(
      tester.getCenter(find.text('file')),
    );
    await gesture.moveBy(const Offset(30, 0));
    await gesture.moveTo(tester.getCenter(_input));
    await tester.pump();
    expect(find.text('Drop to insert the path'), findsOneWidget);
    await gesture.up();
    await _settle(tester);
    expect(_draft(tester), '/work/a.dart ');
    expect(room.memory.roomAttachments, isEmpty);
    await _close(tester, room);
  });
}
