import 'package:alera_management/alera_management.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

/// A report that changed two files.
class _Changed extends Rooms {
  _Changed({bool offered = true}) {
    extra = {
      'features': [if (offered) 'changes'],
    };
    report('Build fixed');
    messages.last['changes'] = {
      'files': [
        {'path': 'lib/build.dart', 'added': 2, 'removed': 1},
        {'path': 'readme.md', 'added': 1, 'removed': 0},
      ],
      'more': 3,
      'shared': true,
    };
    host.answers['roomChangeDiff'] = (request) {
      read.add(request);
      if (refuse) throw StateError('gone');
      return {
        'diff':
            'diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1,2 @@\n-old\n+new\n',
        'truncated': true,
      };
    };
  }
  final read = <ManagementJson>[];
}

void main() {
  testWidgets('a report lists its files and opens a difference', (
    tester,
  ) async {
    for (final width in [760.0, 320.0]) {
      final rooms = _Changed();
      await tester.pumpWidget(rooms.panel());
      await settle(tester);
      await tester.tap(find.byKey(entrance));
      await settle(tester);
      await tester.pumpWidget(rooms.panel(width: width));
      await settle(tester);
      expect(find.text('2 changed files'), findsOneWidget);
      expect(find.text('3 more files are not listed.'), findsOneWidget);
      expect(find.textContaining('same worktree'), findsOneWidget);
      await tester.tap(find.textContaining('build.dart'));
      await settle(tester);
      expect(rooms.read, [
        {'messageId': 'message-1', 'path': 'lib/build.dart'},
      ]);
      // Only what changed, without the lines that name the file.
      expect(find.textContaining('+new'), findsOneWidget);
      expect(find.textContaining('+++'), findsNothing);
      expect(find.text('The rest is too long to show.'), findsOneWidget);
      rooms.refuse = true;
      await tester.tap(find.textContaining('readme.md'));
      await settle(tester);
      expect(find.text('The difference could not be loaded.'), findsOneWidget);
      await close(tester);
    }
  });

  testWidgets('nothing is listed when the Host does not offer it', (
    tester,
  ) async {
    await tester.pumpWidget(_Changed(offered: false).panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.text('2 changed files'), findsNothing);
    await close(tester);
  });
}
