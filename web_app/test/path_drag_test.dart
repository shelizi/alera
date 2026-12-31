import 'dart:convert';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/domain/terminal_path.dart';
import 'package:alera_web/src/features/workbench/presentation/path_drag.dart';
import 'package:alera_web/src/features/workbench/presentation/terminal_pane.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/xterm.dart';

class _Client extends Fake implements MobileRuntimeClient {
  _Client({this.attachDelay = Duration.zero});

  final Duration attachDelay;
  final written = StringBuffer();

  @override
  Stream<MobileRuntimeEvent> get events => const .empty();

  @override
  Stream<MobileTerminalOutputEvent> get terminalOutput => const .empty();

  @override
  Future<MobileTerminalSession> attachTerminal(
    String tabId, {
    int? cols,
    int? rows,
  }) async {
    if (attachDelay > Duration.zero) await Future<void>.delayed(attachDelay);
    return MobileTerminalSession(
      tab: .new(
        id: tabId,
        workspaceId: 'workspace',
        kind: 'terminal',
        title: 'Terminal',
        payload: const {},
      ),
      attachment: const .new(
        sessionId: 'session',
        created: false,
        running: true,
        snapshot: [],
      ),
    );
  }

  @override
  Future<void> writeTerminal(
    String sessionId,
    List<int> bytes, {
    bool bracketedPaste = false,
    bool deferredEnter = false,
  }) async => written.write(utf8.decode(bytes));

  @override
  Future<void> resizeTerminal(String sessionId, int cols, int rows) async {}

  @override
  Future<void> detachTerminal(String sessionId) async {}
}

class _Transfer extends Fake implements TerminalTransfer {
  @override
  void Function() receive({
    required bool Function() isCurrent,
    required bool Function() acceptsPaste,
    void Function(String text)? onText,
    required void Function(List<LocalFile> files) onFiles,
    void Function(bool over)? onHover,
  }) => () {};
}

void main() {
  test('paths are quoted only when they have to be', () {
    expect(pathForTerminal('lib/main.dart'), 'lib/main.dart ');
    expect(pathForTerminal("my dir/it's.txt"), r"'my dir/it'\''s.txt' ");
    expect(pathForTerminal('a\nb'), 'ab ');
    expect(pathForTerminal('\n'), '');
  });

  testWidgets('an Agent that attaches keeps its first line below the pill', (
    tester,
  ) async {
    Future<double> topOf(List<AgentPresenceSummary> agents) async {
      await tester.pumpWidget(
        ProviderScope(
          key: UniqueKey(),
          overrides: [
            terminalTransferProvider.overrideWithValue(_Transfer()),
            hostCatalogProvider.overrideWith(
              (_, _) async => HostCatalog(
                projects: const [],
                workspaces: const [],
                agents: agents,
              ),
            ),
          ],
          child: MaterialApp(
            home: Scaffold(
              body: TerminalPane(
                client: _Client(attachDelay: const Duration(milliseconds: 50)),
                runtimeId: 'host',
                workspaceId: 'workspace',
                tabId: 'tab',
                focused: false,
                visible: true,
                onFocus: () {},
              ),
            ),
          ),
        ),
      );
      // The list of Agents arrives first, then the session.
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 100));
      await tester.pump();
      return tester
          .widget<TerminalView>(find.byType(TerminalView))
          .padding!
          .top;
    }

    expect(await topOf(const []), 8);
    expect(
      await topOf(const [
        AgentPresenceSummary(
          terminalSessionId: 'session',
          workspaceId: 'workspace',
          tabId: 'tab',
          agentType: 'claude',
          state: 'done',
        ),
      ]),
      40,
    );
  });

  testWidgets('a path dropped on a terminal is typed there', (tester) async {
    final client = _Client();
    var focused = 0;
    var taps = 0;
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalTransferProvider.overrideWithValue(_Transfer()),
          hostCatalogProvider.overrideWith(
            (_, _) async =>
                const HostCatalog(projects: [], workspaces: [], agents: []),
          ),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: Row(
              children: [
                SizedBox(
                  width: 200,
                  child: PathDraggable(
                    path: 'docs/my notes.md',
                    child: ListTile(
                      title: const Text('notes'),
                      onTap: () => taps++,
                    ),
                  ),
                ),
                Expanded(
                  child: TerminalPane(
                    client: client,
                    runtimeId: 'host',
                    workspaceId: 'workspace',
                    tabId: 'tab',
                    focused: false,
                    visible: true,
                    onFocus: () => focused++,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    await tester.pump(const Duration(milliseconds: 100));

    // A hand that shakes while clicking still clicks.
    final start = tester.getCenter(find.text('notes'));
    var mouse = await tester.startGesture(start, kind: PointerDeviceKind.mouse);
    await mouse.moveBy(const Offset(6, 0));
    await mouse.up();
    await tester.pump();
    expect(taps, 1);
    expect(client.written.toString(), isEmpty);

    mouse = await tester.startGesture(start, kind: PointerDeviceKind.mouse);
    await mouse.moveBy(const Offset(40, 0));
    await tester.pump();
    await mouse.moveTo(tester.getCenter(find.byType(TerminalPane)));
    await tester.pump();
    await mouse.up();
    await tester.pump(const Duration(milliseconds: 100));
    expect(client.written.toString(), "'docs/my notes.md' ");
    expect((focused, taps), (1, 1));
  });
}
