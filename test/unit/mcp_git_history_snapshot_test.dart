import 'package:alera/src/features/workbench/application/mcp_git_history_snapshot.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'projection includes loaded metadata without duplicate or hidden records',
    () {
      const first = GitHistoryItem(
        id: 'abc',
        parentIds: ['parent'],
        subject: 'First',
        message: 'First\n編譯😀 full message',
        author: 'Developer',
        authorEmail: 'private@example.test',
        references: [GitHistoryItemRef(id: 'refs/heads/topic', name: 'topic')],
      );
      const second = GitHistoryItem(
        id: 'def',
        parentIds: [],
        subject: 'Second',
        message: 'Second',
      );
      final text = projectMcpGitHistory(
        [first, first, second],
        hasMore: true,
        pageFailed: false,
      );
      expect(RegExp('Commit: abc').allMatches(text).length, 1);
      expect(text, contains('編譯😀 full message'));
      expect(text, contains('Ref: topic'));
      expect(text, contains('Commit: def'));
      expect(text, isNot(contains('private@example.test')));
      expect(text, contains('unloaded commits not searched'));
    },
  );

  test(
    'projection keeps complete commit records and marks bounded results',
    () {
      const first = GitHistoryItem(
        id: 'a',
        parentIds: [],
        subject: 'First',
        message: 'First',
      );
      final big = GitHistoryItem(
        id: 'b',
        parentIds: [],
        subject: 'Big',
        message: '😀' * 1024,
      );
      final text = projectMcpGitHistory(
        [first, big],
        hasMore: false,
        pageFailed: true,
        maxChars: 512,
      );
      expect(text.length, lessThanOrEqualTo(512));
      expect(text, contains('Commit: a'));
      expect(text, isNot(contains('Commit: b')));
      expect(text, contains('Snapshot size limit reached'));
      expect(text, contains('unloaded commits not searched'));
    },
  );
}
