import 'package:alera/src/features/workbench/application/mcp_editor_snapshot.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('live unsaved buffer wins over cached text without focus or save', () {
    final registry = EditorSessionRegistry();
    addTearDown(registry.dispose);
    registry.documentFor('tab').acceptUntitled('cached');
    var saved = false;
    final handle = EditorSessionHandle(
      isDirty: () => true,
      save: () async {
        saved = true;
      },
      discard: () async {},
      snapshotText: () => '未存檔😀',
    );
    registry.register('tab', handle);
    expect(registry.snapshotForMcp('tab'), (text: '未存檔😀', dirty: true));
    expect(registry.snapshotForMcp('missing'), isNull);
    expect(saved, isFalse);
    registry.unregister('tab', handle);
    expect(registry.snapshotForMcp('tab')?.text, 'cached');
  });
  test('loading live buffer is never returned as current', () {
    final registry = EditorSessionRegistry();
    addTearDown(registry.dispose);
    registry.documentFor('tab').acceptUntitled('old');
    registry.register(
      'tab',
      EditorSessionHandle(
        isDirty: () => true,
        save: () async {},
        discard: () async {},
        snapshotText: () => 'stale',
        isReadyForMcpRead: () => false,
      ),
    );
    expect(registry.snapshotForMcp('tab'), isNull);
  });
  test('read pages use Unicode scalar offsets and exact end', () {
    final result = inspectMcpEditorText(
      text: '甲😀乙',
      dirty: true,
      action: 'read_editor_tab',
      arguments: {'offset': 1, 'maxChars': 1},
    );
    expect(result, {
      'text': '😀',
      'offset': 1,
      'nextOffset': 2,
      'totalChars': 3,
      'dirty': true,
    });
    expect(
      inspectMcpEditorText(
        text: '甲😀乙',
        dirty: false,
        action: 'read_editor_tab',
        arguments: {'offset': 3, 'maxChars': 1},
      )?['nextOffset'],
      isNull,
    );
    expect(
      inspectMcpEditorText(
        text: '甲',
        dirty: false,
        action: 'read_editor_tab',
        arguments: {'offset': 2, 'maxChars': 1},
      ),
      isNull,
    );
  });
  test('case-insensitive exact text search returns line and scalar column', () {
    final result = inspectMcpEditorText(
      text: 'first\n😀Rust 編譯錯誤',
      dirty: true,
      action: 'search_editor_tab',
      arguments: {'query': 'rust 編譯錯誤'},
    );
    expect(result?['found'], isTrue);
    expect(result?['line'], 2);
    expect(result?['column'], 2);
    expect(result?['snippet'], contains('Rust 編譯錯誤'));
    expect(
      inspectMcpEditorText(
        text: 'abc',
        dirty: false,
        action: 'search_editor_tab',
        arguments: {'query': 'xyz'},
      ),
      {'found': false, 'dirty': false},
    );
  });
}
