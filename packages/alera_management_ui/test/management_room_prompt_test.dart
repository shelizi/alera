import 'dart:convert';
import 'dart:io';

import 'package:alera_management/alera_management.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('reads the words apart as the Rust apps do', () {
    final cases = jsonDecode(
      File('../../rust/alera-core/src/room_prompt_words.json')
          .readAsStringSync(),
    ) as List<Object?>;
    for (final one in cases.cast<Map<String, Object?>>()) {
      final found = managementRoomPromptWords(one['sent']! as String);
      expect(found?.words, one['words'], reason: '${one['name']}');
      expect(found?.lead, one['lead'], reason: '${one['name']}');
    }
  });

  test('a message of the group chat keeps what was sent aside', () {
    const sent =
        '[Alera] The user wrote to you in the group chat, which covers all '
        'projects. Writing @ and a name reaches nobody.\n'
        '\nMessage from the user:\nFix the build';
    final room = ManagementMessage.fromUser(sent, origin: 'room');
    expect(
      (room.text, room.sent, room.fromRoom),
      ('Fix the build', sent, true),
    );
    expect(room.roomLead, isNull);
    // What was typed in the chat itself is never taken apart.
    final typed = ManagementMessage.fromUser(sent);
    expect((typed.text, typed.fromRoom), (sent, false));
  });
}
