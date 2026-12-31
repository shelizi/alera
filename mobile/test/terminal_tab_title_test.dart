import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('a program path is shown by its file name unless the user typed it', () {
    const path = r'C:\Program Files\Alera\alera.exe';
    WorkspaceTabSummary tab({
      String title = 'Terminal 1',
      String? runtimeTitle,
      Map<String, Object?> payload = const {},
    }) => WorkspaceTabSummary(
      id: 'tab',
      workspaceId: 'workspace',
      kind: 'terminal',
      title: title,
      payload: payload,
      runtimeTitle: runtimeTitle,
    );
    expect(tab(runtimeTitle: path).displayTitle, 'alera.exe');
    expect(tab(title: path).displayTitle, 'alera.exe');
    expect(
      tab(title: path, payload: const {'manualTitle': true}).displayTitle,
      path,
    );
  });
}
