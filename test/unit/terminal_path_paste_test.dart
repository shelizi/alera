import 'package:alera/src/features/workbench/application/terminal_paste_shell_lookup.dart';
import 'package:alera/src/features/workbench/domain/terminal_path_paste.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  group('formatPathForTerminalPaste', () {
    test('keeps bare paths unquoted and trailing-spaced', () {
      expect(formatPathForTerminalPaste('/tmp/foo'), '/tmp/foo ');
    });

    test('single-quotes paths that contain whitespace', () {
      expect(formatPathForTerminalPaste('/tmp/my file'), "'/tmp/my file' ");
    });

    test(
      'quotes and escapes single quotes only when whitespace is present',
      () {
        // Jean-style: no whitespace means bare path, even with apostrophes.
        expect(formatPathForTerminalPaste("/tmp/it's"), "/tmp/it's ");
        expect(
          formatPathForTerminalPaste("/tmp/it's a file"),
          "'/tmp/it'\\''s a file' ",
        );
      },
    );

    test('sanitizes ESC before quoting', () {
      expect(formatPathForTerminalPaste('/tmp/\x1bsecret'), '/tmp/␛secret ');
    });

    test('trims surrounding whitespace before formatting', () {
      expect(formatPathForTerminalPaste('  /tmp/foo  '), '/tmp/foo ');
    });

    test('returns empty for blank input', () {
      expect(formatPathForTerminalPaste('   '), '');
    });
  });

  group('quoting for a known shell', () {
    test('leaves a plain path bare', () {
      for (final shell in TerminalPasteShell.values) {
        expect(
          formatPathForTerminalPaste('src/main.dart', shell: shell),
          'src/main.dart ',
        );
      }
    });

    test('keeps cmd variables and trailing backslashes literal', () {
      String cmd(String path) => formatPathForTerminalPaste(path, shell: .cmd);
      expect(cmd('my file'), '"my file" ');
      expect(cmd('%OS%'), '""^%"OS"^%"" ');
      expect(cmd(r'C:\a b\'), r'"C:\a b\\" ');
      expect(cmd(r'a\%'), r'"a\\"^%"" ');
    });

    test('takes PowerShell and POSIX special characters literally', () {
      expect(
        formatPathForTerminalPaste(r'a$(x).txt', shell: .powerShell),
        r"'a$(x).txt' ",
      );
      expect(
        formatPathForTerminalPaste("it's", shell: .powerShell),
        "'it''s' ",
      );
      expect(formatPathForTerminalPaste('a&b', shell: .posix), "'a&b' ");
      expect(formatPathForTerminalPaste("it's", shell: .posix), "'it'\\''s' ");
    });
  });

  group('decodeTerminalPasteShell', () {
    Map<String, Object?> reply(Map<String, Object?> extra) => <String, Object?>{
      'items': <Object?>[
        <String, Object?>{'handle': 's', 'running': true, ...extra},
      ],
    };

    test('reads the shell of a terminal without an Agent', () {
      expect(
        decodeTerminalPasteShell(reply({'shellFamily': 'cmd'}), 's'),
        TerminalPasteShell.cmd,
      );
    });

    test('is unknown for an Agent, another session or an older Host', () {
      expect(
        decodeTerminalPasteShell(
          reply({'shellFamily': 'cmd', 'displayAgentType': 'codex'}),
          's',
        ),
        isNull,
      );
      expect(
        decodeTerminalPasteShell(reply({'shellFamily': 'cmd'}), 'other'),
        isNull,
      );
      expect(decodeTerminalPasteShell(reply({}), 's'), isNull);
    });
  });

  group('formatPathsForTerminalPaste', () {
    test('joins multiple paths in order', () {
      expect(
        formatPathsForTerminalPaste(<String>['/a', '/b c', "/d'e", "/x y'z"]),
        "/a '/b c' /d'e '/x y'\\''z' ",
      );
    });

    test('skips blank entries', () {
      expect(formatPathsForTerminalPaste(<String>['', '  ', '/ok']), '/ok ');
    });

    test('returns empty for an empty iterable', () {
      expect(formatPathsForTerminalPaste(const <String>[]), '');
    });
  });
}
