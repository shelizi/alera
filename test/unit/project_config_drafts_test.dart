import 'package:alera/src/features/projects/domain/project_config.dart';
import 'package:alera/src/features/settings/presentation/panes/project_config_drafts.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('each project keeps what was typed and not saved', () {
    final drafts = ProjectConfigDrafts();
    drafts.open('a', .empty).promptAppend = 'Run the tests.';
    drafts.open('b', .empty);

    final reopened = drafts.open('a', .empty);
    expect(reopened.promptAppend, 'Run the tests.');
    expect(reopened.isUnsaved, isTrue);
    expect(drafts['b']?.isUnsaved, isFalse);
  });

  test('a draft without changes follows the stored configuration', () {
    final drafts = ProjectConfigDrafts();
    drafts.open('a', .empty);
    const stored = ProjectConfig(
      newWorkspace: NewWorkspaceConfig(promptAppend: 'From the repo file.'),
    );

    expect(drafts.open('a', stored).promptAppend, 'From the repo file.');
  });
}
