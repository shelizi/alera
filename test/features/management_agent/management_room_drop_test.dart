import 'package:alera/src/features/management_agent/presentation/management_composer_drop_target.dart';
import 'package:alera/src/features/workbench/presentation/sidebar_place_drag.dart';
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

Widget _source(String project, [String? worktree, String? tab]) {
  final place = (projectId: project, workspaceId: worktree, tabId: tab);
  final name = tab ?? worktree ?? project;
  return tab == null && worktree != null
      ? TerminalPathDraggable<TerminalPathDragData>(
          data: SidebarWorktreeDragData(paths: ['/work/$name'], place: place),
          feedback: const SizedBox(),
          child: Text('drag $name'),
        )
      : TerminalPathDraggable<SidebarPlaceDragData>(
          data: SidebarPlaceDragData(place: place),
          feedback: const SizedBox(),
          child: Text('drag $name'),
        );
}

/// Drags [name] over the composer, checks what it says, and lets go.
Future<void> _drag(WidgetTester tester, String name, String? hint) async {
  final gesture = await tester.startGesture(
    tester.getCenter(find.text('drag $name')),
  );
  await gesture.moveBy(const Offset(30, 0));
  await gesture.moveTo(tester.getCenter(_input));
  await tester.pump();
  if (hint == null) {
    expect(_hint, findsNothing);
  } else {
    expect(
      find.descendant(of: _hint, matching: find.text(hint)),
      findsOneWidget,
    );
  }
  await gesture.up();
  await _settle(tester);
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

  testWidgets('a project and a worktree choose what a message is about', (
    tester,
  ) async {
    final room = _Room();
    await tester.pumpWidget(
      room.app([
        _source('app'),
        _source('site', 'blog'),
        _source('site', 'used'),
        _source('gone'),
      ]),
    );
    await _settle(tester);
    await tester.enterText(_input, 'Fixes #12');
    await _drag(tester, 'app', 'Drop to write about APP');
    // A number at the end of the text is not a project being written.
    expect(_draft(tester), 'Fixes #12');
    expect(find.text('# APP'), findsOneWidget);
    await _drag(tester, 'gone', null);
    await _drag(tester, 'blog', 'Drop to write about SITE');
    expect(find.text('# SITE'), findsOneWidget);
    expect(_draft(tester), 'Fixes #12');

    // An Agent chosen afterwards starts in the dropped worktree.
    await tester.enterText(_input, '@cla');
    await _settle(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await _settle(tester);
    expect(find.text('New: Claude'), findsOneWidget);
    expect(find.text('SITE / blog'), findsOneWidget);
    // And one chosen before moves there, unless it is in use.
    await _drag(tester, 'app', 'Drop to write about APP');
    expect(find.text('APP / main'), findsOneWidget);
    await _drag(tester, 'used', 'Drop to write about SITE');
    expect(find.text('SITE / used'), findsNothing);
    await _drag(tester, 'blog', 'Drop to start in SITE / blog');
    expect(find.text('SITE / blog'), findsOneWidget);
    await _close(tester, room);
  });

  testWidgets('an Agent becomes the recipient when it can be written to', (
    tester,
  ) async {
    for (final reachable in [true, false]) {
      final room = _Room()..reachable = reachable;
      await tester.pumpWidget(
        room.app([
          _source('app', 'main', 'tab'),
          _source('app', 'main', 'other'),
          _source('site'),
        ]),
      );
      await _settle(tester);
      await _drag(
        tester,
        'tab',
        reachable ? 'Drop to write to Codex' : 'Drop to write about APP',
      );
      expect(find.text('To: Codex'), reachable ? findsOneWidget : findsNothing);
      expect(find.text('# APP'), findsOneWidget);
      if (reachable) {
        await _drag(tester, 'site', 'Codex stays in the project of its work');
        expect(find.text('To: Codex'), findsOneWidget);
        expect(find.text('# APP'), findsOneWidget);
      } else {
        await _drag(tester, 'other', 'Drop to write about APP');
      }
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
