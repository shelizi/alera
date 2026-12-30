import 'dart:io';

import 'package:alera_management_ui/src/management_file_problem.dart';
import 'package:alera_management_ui/src/management_host_reason.dart';
import 'package:alera_management_ui/src/management_localizations.dart';
import 'package:alera_management_ui/src/management_strings.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

const _taiwan = Locale('zh', 'TW');

void main() {
  test('a file that was not sent is told in the language of the app', () {
    expect(
      managementTranslate(_taiwan, 'plan.pdf is empty and cannot be sent.'),
      'plan.pdf 是空的，無法傳送。',
    );
    expect(
      managementTranslate(
        _taiwan,
        'The other computer does not have enough storage space for a.b (1).zip.',
      ),
      '另一台電腦的空間不足，放不下 a.b (1).zip。',
    );
    expect(
      managementTranslate(const Locale('en'), 'plan.pdf no longer exists.'),
      'plan.pdf no longer exists.',
    );
  });

  test('the name of a file is never a template or a sentence', () {
    for (final name in [
      r'{name} $1.txt',
      'x could not be read.',
      '報告 [v2]+.md',
    ]) {
      for (final template in managementFileProblems) {
        final text = template.replaceAll('{name}', name);
        expect(managementFileProblem(text), (template, name));
        expect(managementTranslate(_taiwan, text), contains(name));
      }
    }
    expect(managementFileProblem('It could not be read'), isNull);
    expect(managementFileProblem(' could not be read.'), isNull);
  });

  test('a refusal that begins with the name of a file is shown', () {
    for (final (text, shown) in [
      ('報告.pdf is empty and cannot be sent.', true),
      ('notes.txt no longer exists.', true),
      (r'C:\Users\me\notes.txt could not be read.', false),
      ('/home/me/notes.txt could not be read.', false),
    ]) {
      expect(managementHostReason(StateError(text)), shown ? text : null);
    }
  });

  test('every sentence of the Host is known and translated', () {
    const path = 'rust/alera-cli/src/terminal_host/server/remote_files.rs';
    final source = [
      File('../../$path'),
      File(path),
    ].firstWhere((file) => file.existsSync()).readAsStringSync();
    final start = source.indexOf('fn file_problem_message(');
    final end = source.indexOf('\n}', start);
    final told = RegExp(r'format!\("([^"]+)"\)')
        .allMatches(source.substring(start, end))
        .map((match) => match[1]!);
    expect(told.toSet(), managementFileProblems.toSet());
    for (final template in managementFileProblems) {
      expect(managementStrings[template], hasLength(3), reason: template);
    }
  });
}
