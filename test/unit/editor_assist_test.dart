import 'package:alera/src/features/editor_assist/application/editor_assist_runner.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_editor_context_source.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('taken back text goes to the group chat again in full', () {
    final source = DesktopEditorContextSource(
      state: () => const WorkbenchState(),
      editors: EditorSessionRegistry(),
      openContext: (_) async {},
    );
    const context = ManagementEditorContext(
      tabId: 'tab',
      path: 'a.dart',
      content: 'unsaved text',
      contentState: 'full',
      unsaved: true,
    );
    String? sent() => managementSplitEditorContext(
      source.composeWith('words', context, null, conversation: 'room:bot'),
    ).context?.contentState;

    expect(sent(), 'full');
    expect(sent(), 'unchanged');
    source.forget('room');
    expect(sent(), 'full');
  });

  test('a turn that cannot be stopped does not hold up what waits', () async {
    var phase = 'ready';
    var turns = 0;
    final runner = EditorAssistRunner(
      client: ManagementAgentClient((method, payload, _) async {
        switch (method.split('.').last) {
          case 'sessions' || 'providers':
            return {'items': <Object?>[]};
          case 'preferences':
            return {'defaultProvider': 'codex'};
          case 'sessionStatus':
            return {
              'live': {'phase': phase, 'generation': 'g'},
            };
          case 'prompt':
            phase = 'running';
            return {'turnId': 't${++turns}'};
          case 'cancel':
            phase = 'ready';
            throw StateError('gone');
          default:
            return <String, Object?>{};
        }
      }),
      workspaceId: 'workspace',
      abandoned: () => false,
    );
    final composed = <String>[];
    for (final words in ['one', 'two']) {
      runner.ask(
        EditorAssistRequest(
          tabId: 'tab',
          words: words,
          choice: (provider: null, model: null, thinking: null, once: false),
          compose: (_) {
            composed.add(words);
            return words;
          },
          forget: (_) {},
        ),
      );
    }
    await Future<void>.delayed(const Duration(milliseconds: 100));
    await runner.cancelCurrent();
    await Future<void>.delayed(const Duration(milliseconds: 100));
    expect(composed, ['one', 'two']);
    await runner.cancelAll();
  });
}
