import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_colors.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('the chat marks states with the colors of the app', () {
    expect(ManagementColors.working, AleraTokens.info);
    expect(ManagementColors.waiting, AleraTokens.warning);
    expect(ManagementColors.onWaiting, AleraTokens.onAccent);
    expect(ManagementColors.done, AleraTokens.success);
  });

  test('the chat tells own words, answers and reports apart', () {
    ManagementEntryKind kind(Map<String, Object?> fields) =>
        ManagementEntryKind.of(
          ManagementRoomMessage.fromJson({
            'id': 'm',
            'sequence': 1,
            'text': 'words',
            'projectId': '',
            'authorName': '',
            ...fields,
          })!,
        );
    expect(kind({'author': 'user'}), ManagementEntryKind.mine);
    expect(kind({'author': 'bot'}), ManagementEntryKind.answer);
    expect(
      kind({
        'author': 'bot',
        'target': {'kind': 'assignment', 'id': 'w', 'name': 'Codex'},
      }),
      ManagementEntryKind.passing,
    );
    for (final (event, expected) in [
      ('reported', ManagementEntryKind.report),
      ('needsInput', ManagementEntryKind.waiting),
      ('failed', ManagementEntryKind.problem),
      ('running', ManagementEntryKind.passing),
      ('accepted', ManagementEntryKind.passing),
    ]) {
      expect(kind({'author': 'worker', 'event': event}), expected);
    }
  });
}
