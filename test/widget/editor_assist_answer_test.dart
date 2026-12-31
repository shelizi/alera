import 'dart:io';

import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/application/workbench_providers.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/features/workbench/presentation/workspace_editor_surface.dart';
import 'package:code_forge/code_forge.dart' as code_forge;
import 'package:code_forge/src/rust/frb_generated.dart' as code_forge_rust;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:flutter_test/flutter_test.dart';

/// From the prompt box to the difference in the editor. Needs the editor's own
/// native library in ALERA_CODE_FORGE_TEST_DLL.
Future<void> settle(WidgetTester tester) async {
  for (var n = 0; n < 40; n++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

void main() {
  final dll = Platform.environment['ALERA_CODE_FORGE_TEST_DLL'];
  final canRun = dll != null && File(dll).existsSync();
  setUpAll(() async {
    if (!canRun) return;
    await code_forge_rust.RustLib.init(
      externalLibrary: ExternalLibrary.open(dll),
    );
  });

  testWidgets('the answer shows in the box and as a difference', (
    tester,
  ) async {
    final registry = EditorSessionRegistry();
    final now = DateTime(2027);
    final workspace = Workspace(
      id: 'w',
      projectId: 'p',
      name: 'main',
      path: '/repo',
      kind: .main,
      status: .active,
      createdAt: now,
      updatedAt: now,
    );
    final tab = WorkspaceTabRecord(
      id: 't',
      workspaceId: 'w',
      kind: .editor,
      title: 'app.rs',
      payload: const {'filePath': 'app.rs'},
      createdAt: now,
      updatedAt: now,
    );
    const text = 'fn main() {\n    let name = "alera";\n}\n';
    registry.documentFor('t')
      ..attachFile(workspacePath: '/repo', relativePath: 'app.rs')
      ..currentText = text;
    final host = _Host();
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          settingsControllerProvider.overrideWithValue(AleraSettings.defaults),
          editorSessionRegistryProvider.overrideWithValue(registry),
          runtimeHostClientProvider.overrideWithValue(host),
          workbenchControllerProvider.overrideWithValue(
            WorkbenchState(
              workspacesByProject: {
                'p': [workspace],
              },
              tabsByWorkspace: {
                'w': [tab],
              },
              activeProjectId: 'p',
              activeWorkspaceId: 'w',
              activeTabIdByWorkspace: const {'w': 't'},
            ),
          ),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: WorkspaceEditorSurface(
              workspace: workspace,
              tab: tab,
              autofocus: true,
              onOpenMarkdownViewerTab: (_) {},
            ),
          ),
        ),
      ),
    );
    await settle(tester);
    final editor = tester.widget<code_forge.CodeForge>(
      find.byType(code_forge.CodeForge),
    );
    editor.focusNode!.requestFocus();
    await settle(tester);
    editor.controller!.selection = const TextSelection(
      baseOffset: 16,
      extentOffset: 35,
    );
    registry.runNavigationCommand('t', .editorAssist);
    await settle(tester);
    tester.testTextInput.enterText('change it');
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);

    expect(host.prompt, contains('<alera-editor-context>'));
    expect(find.textContaining('Here is the change.'), findsOneWidget);
    expect(find.text('Accept'), findsOneWidget);
    expect(find.text('Discard'), findsOneWidget);
    expect(editor.controller!.text, text);
    expect(editor.controller!.virtualRemovedBlocks.toString(), isNot('[]'));
    expect(editor.controller!.lineDecorations, isNotEmpty);

    // Both buttons leave the keyboard in the box.
    FocusNode prompt() =>
        tester.widget<TextField>(find.byType(TextField)).focusNode!;
    for (final button in ['Discard', 'Clear and Start Over']) {
      await tester.tap(find.text(button), kind: .mouse);
      await settle(tester);
      expect(prompt().hasPrimaryFocus, isTrue, reason: button);
      tester.testTextInput.enterText('again');
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await settle(tester);
      expect(find.text('Accept'), findsOneWidget, reason: button);
    }

    await tester.tap(find.text('Accept'));
    await settle(tester);
    expect(editor.controller!.text, contains('REPLACED BY AGENT'));
    await tester.pumpWidget(const SizedBox());
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 500)),
    );
    await settle(tester);
  }, skip: !canRun);
}

/// Keeps a conversation as the Host does, and answers with what the Agent of
/// the retest answered.
class _Host extends Fake implements RuntimeHostClient {
  final events = <Map<String, Object?>>[];
  String prompt = '';

  @override
  Stream<RuntimeHostEvent> get runtimeEvents => const Stream.empty();

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
    Duration? timeout,
  ]) async {
    switch (type.split('.').last) {
      case 'sessions' || 'providers':
        return {'items': <Object?>[]};
      case 'preferences':
        return {'defaultProvider': 'codex'};
      case 'sessionStatus':
        return {
          'live': {
            'phase': 'ready',
            'generation': 'g',
            'latestCursor': events.length,
            'historySavedThroughCursor': events.length,
          },
        };
      case 'prompt':
        prompt = payload['text']! as String;
        final id = RegExp(r'alera-edit:([A-Za-z0-9-]+)')
            .firstMatch(prompt)
            ?.group(1);
        events.addAll([
          {'kind': 'userPrompt', 'text': prompt, 'turnId': 't'},
          {
            'kind': 'update',
            'update': {
              'sessionUpdate': 'agent_message_chunk',
              'content': {
                'type': 'text',
                'text':
                    'Here is the change.\n\n````alera-edit:$id\n'
                    'REPLACED BY AGENT\n````\n',
              },
            },
          },
          {'kind': 'promptFinished', 'stopReason': 'end_turn', 'turnId': 't'},
        ]);
        return {'turnId': 't'};
      case 'sessionHistory':
        return {
          'managementSessionId': payload['managementSessionId'],
          'items': [
            for (final (n, event) in events.indexed)
              {
                'sequence': n + 1,
                'cursor': n + 1,
                'generation': 'g',
                'event': event,
              },
          ],
          'nextBeforeSequence': events.isEmpty ? null : 1,
          'latestSequence': events.isEmpty ? null : events.length,
          'hasOlder': false,
        };
      default:
        return <String, Object?>{};
    }
  }
}
