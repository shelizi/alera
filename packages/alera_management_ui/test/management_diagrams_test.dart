import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/src/management_diagram_fences.dart';
import 'package:alera_management_ui/src/management_diagrams.dart';
import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_test/flutter_test.dart';

const _svg =
    "<svg xmlns='http://www.w3.org/2000/svg' width='20' height='10'>"
    "<path fill='#ffffff' d='M0 0H20V10H0Z'/></svg>";
const _block = '```mermaid\nflowchart TD\n  A --> B\n```';

Future<void> _show(
  WidgetTester tester,
  String source,
  ManagementDiagramStore? store,
) async {
  final words = ManagementMarkdown(source: source);
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: SingleChildScrollView(
          child: store == null
              ? words
              : ManagementDiagrams(store: store, child: words),
        ),
      ),
    ),
  );
  await tester.pump();
}

void main() {
  setUp(ManagementDiagramStore.forget);

  testWidgets('a finished block is shown as the picture of the Host', (
    tester,
  ) async {
    var asked = 0;
    final store = ManagementDiagramStore((source) async {
      asked++;
      return {'svg': _svg, 'width': 20, 'height': 10};
    });
    await _show(tester, _block, store);
    expect(find.byType(SvgPicture), findsOneWidget);
    expect(find.textContaining('flowchart'), findsNothing);

    await _show(tester, '$_block\n\nMore words.', store);
    expect(find.byType(SvgPicture), findsOneWidget);
    expect(asked, 1);
  });

  testWidgets('a block that is still being written stays text', (tester) async {
    final store = ManagementDiagramStore((source) async => fail('asked'));
    await _show(tester, '```mermaid\nflowchart TD\n  A --> B', store);
    expect(
      find.textContaining('flowchart', findRichText: true),
      findsOneWidget,
    );
  });

  testWidgets('without a picture the source stays with the reason', (
    tester,
  ) async {
    final old = ManagementDiagramStore(
      (source) async => throw StateError('Unknown request'),
    );
    await _show(tester, _block, old);
    expect(
      find.text('The computer cannot draw diagrams right now.'),
      findsOneWidget,
    );
    expect(
      find.textContaining('flowchart', findRichText: true),
      findsOneWidget,
    );
    expect(old.known('flowchart TD\n  A --> B'), isNull);

    final refused = ManagementDiagramStore(
      (source) async => {'reason': 'tooLarge'},
    );
    await _show(tester, '```mermaid\nflowchart LR\n```', refused);
    expect(find.text('This diagram is too large to draw.'), findsOneWidget);
  });

  testWidgets('one message shows eight pictures', (tester) async {
    final store = ManagementDiagramStore(
      (source) async => {'svg': _svg, 'width': 20, 'height': 10},
    );
    await _show(
      tester,
      [for (var i = 0; i < 10; i++) '```mermaid\nflowchart $i\n```'].join('\n'),
      store,
    );
    expect(find.byType(SvgPicture), findsNWidgets(8));
  });

  testWidgets('without a Host a block is only text', (tester) async {
    await _show(tester, _block, null);
    expect(find.byType(SvgPicture), findsNothing);
    expect(
      find.textContaining('flowchart', findRichText: true),
      findsOneWidget,
    );
  });

  test('what may pass is asked again, a few times and not at once', () async {
    var now = DateTime(2027);
    var asked = 0;
    var answer = <String, Object?>{'reason': 'timeout'};
    final store = ManagementDiagramStore((source) async {
      asked++;
      return answer;
    }, now: () => now);
    Future<void> draw() async => store.draw('a');

    await draw();
    await draw();
    expect(asked, 1);
    expect(store.dueIn('a'), const Duration(seconds: 30));
    for (var i = 0; i < 2; i++) {
      now = now.add(const Duration(seconds: 30));
      await draw();
    }
    expect(asked, 3);
    expect(store.dueIn('a'), isNull);
    now = now.add(const Duration(seconds: 30));
    await draw();
    expect(asked, 3);
    now = now.add(const Duration(minutes: 10));
    answer = {'reason': 'invalid'};
    await draw();
    now = now.add(const Duration(days: 1));
    await draw();
    expect(asked, 4);
    expect(store.known('a'), isNotNull);
  });

  test('a Host that does not draw is not asked', () async {
    final store = ManagementDiagramStore(
      (source) async => fail('asked'),
      supported: () => false,
    );
    final result = await store.draw('a') as ManagementDiagramFailure;
    expect(result.mayPass, isTrue);
  });

  testWidgets('a picture is drawn again when the Host is back', (tester) async {
    var there = false;
    final store = ManagementDiagramStore((source) async {
      if (!there) throw StateError('offline');
      return {'svg': _svg, 'width': 20, 'height': 10};
    });
    await _show(tester, _block, store);
    expect(find.byType(SvgPicture), findsNothing);
    there = true;
    store.retry();
    await tester.pump();
    await tester.pump();
    expect(find.byType(SvgPicture), findsOneWidget);
  });

  testWidgets('a drawing that was missed is tried again by itself', (
    tester,
  ) async {
    var asked = 0;
    var now = DateTime(2027);
    final store = ManagementDiagramStore((source) async {
      return ++asked == 1
          ? {'reason': 'timeout'}
          : {'svg': _svg, 'width': 20, 'height': 10};
    }, now: () => now);
    await _show(tester, _block, store);
    now = now.add(const Duration(seconds: 30));
    await tester.pump(const Duration(seconds: 30));
    await tester.pump();
    expect(find.byType(SvgPicture), findsOneWidget);
  });

  test('an open fence is the end of a message that grows', () {
    expect(managementEndsInFence(_block), isFalse);
    expect(managementEndsInFence('> ```mermaid\n> a\n> ```'), isFalse);
    expect(managementEndsInFence('- ~~~mmd\n  a'), isTrue);
    expect(managementStillWriting('$_block\n```mermaid\nx', 'x\n'), isTrue);
    expect(managementStillWriting('$_block\n```rust\nx', 'A --> B\n'), isFalse);
  });
}
