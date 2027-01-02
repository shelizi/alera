import 'dart:convert';
import 'dart:io';

import 'package:alera_management/alera_management.dart';
import 'package:test/test.dart';

void main() {
  test('the codes match the Host catalog', () {
    final file = File(
      '../../rust/alera-cli/src/terminal_host/host_notices.json',
    );
    expect(managementHostNotices, jsonDecode(file.readAsStringSync()));
  });

  test('a code gives the sentence of this app', () {
    expect(
      managementHostSentence({
        'code': 'file_empty',
        'params': {'name': 'a.txt'},
      }, 'Reworded.'),
      'a.txt is empty and cannot be sent.',
    );
    expect(
      managementHostSentence({'code': 'question_not_found'}, 'Reworded.'),
      'Question not found',
    );
    expect(managementHostSentence({'code': 'new_code'}, 'Sent.'), 'Sent.');
    expect(managementHostSentence({'code': 'file_empty'}, 'Sent.'), 'Sent.');
    expect(managementHostSentence(null, 'Sent.'), 'Sent.');
  });
}
