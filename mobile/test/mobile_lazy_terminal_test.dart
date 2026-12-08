import 'package:alera_mobile/src/features/terminal/domain/mobile_lazy_terminal.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/core.dart';

String history(int count) => List.generate(
  count,
  (i) => '\x1b[31mrow $i 中文e\u0301 ${'long ' * (i % 17)}\x1b[0m\r\n',
).join();

void expectSame(Terminal actual, Terminal reference) {
  expect(actual.viewWidth, reference.viewWidth);
  expect(actual.viewHeight, reference.viewHeight);
  expect(actual.buffer.cursorX, reference.buffer.cursorX);
  expect(actual.buffer.cursorY, reference.buffer.cursorY);
  expect(actual.buffer.height, reference.buffer.height);
  for (var i = 0; i < reference.buffer.height; i++) {
    final a = actual.buffer.lines[i];
    final b = reference.buffer.lines[i];
    expect(a.isWrapped, b.isWrapped, reason: 'wrap at $i');
    expect(
      a.getText(0, a.length),
      b.getText(0, b.length),
      reason: 'text at $i',
    );
    for (var j = 0; j < a.length; j++) {
      expect(a.getContent(j), b.getContent(j), reason: 'cell $i,$j');
      expect(a.getForeground(j), b.getForeground(j));
      expect(a.getBackground(j), b.getBackground(j));
      expect(a.getAttributes(j), b.getAttributes(j));
      expect(a.getCombiningCharacters(j), b.getCombiningCharacters(j));
    }
  }
}

void main() {
  test('only tail is active; pages preserve complete colored wrapped history after resize', () {
    final text = history(1600);
    final lazy = MobileLazyTerminal()
      ..resize(100, 24)
      ..write(text);
    final reference =
        Terminal(
            maxLines: 40000,
            preserveOrphanCombiningMarks: true,
            reflowWithHiddenCursor: true,
          )
          ..resize(100, 24)
          ..write(text);
    addTearDown(lazy.dispose);
    addTearDown(reference.dispose);
    lazy.deferHistory();
    expect(lazy.hasDeferredHistory, isTrue);
    expect(lazy.buffer.height, lessThanOrEqualTo(302));
    expect(lazy.buffer.lines[0].isWrapped, isFalse);
    lazy.resize(42, 32);
    reference.resize(42, 32);
    expect(lazy.buffer.height, lessThan(reference.buffer.height));
    final tail = lazy.buffer.lines[0];
    final added = lazy.loadEarlier();
    expect(added, greaterThan(0));
    expect(lazy.buffer.lines[added], same(tail));
    expect(lazy.hasDeferredHistory, isTrue);
    while (lazy.hasDeferredHistory) {
      expect(lazy.loadEarlier(), greaterThan(0));
    }
    expectSame(lazy, reference);
    const live = '\x1b[?1049h\x1b[32mTUI\x1b[?1049l\r\nnew output';
    lazy.write(live);
    reference.write(live);
    expectSame(lazy, reference);
  });

  test('explicit scrollback erase cannot resurrect older deferred rows', () {
    final lazy = MobileLazyTerminal()
      ..resize(80, 24)
      ..write(history(1000));
    addTearDown(lazy.dispose);
    lazy.deferHistory();
    expect(lazy.hasDeferredHistory, isTrue);
    lazy.write('\x1b[3J');
    expect(lazy.hasDeferredHistory, isFalse);
    expect(lazy.loadEarlier(), 0);
    expect(lazy.buffer.height, 24);
  });

  test('second geometry change hydrates history before resizing', () {
    final text = history(700);
    final lazy = MobileLazyTerminal()
      ..resize(100, 24)
      ..write(text);
    final reference =
        Terminal(
            maxLines: 40000,
            preserveOrphanCombiningMarks: true,
            reflowWithHiddenCursor: true,
          )
          ..resize(100, 24)
          ..write(text);
    addTearDown(lazy.dispose);
    addTearDown(reference.dispose);
    lazy.deferHistory();
    lazy.resize(42, 32);
    reference.resize(42, 32);
    expect(lazy.hasDeferredHistory, isTrue);
    lazy.resize(60, 24);
    reference.resize(60, 24);
    expect(lazy.hasDeferredHistory, isFalse);
    expectSame(lazy, reference);
  });

  test(
    'alternate screen and archived hyperlinks fall back to full history',
    () {
      final lazy = MobileLazyTerminal()
        ..resize(80, 24)
        ..write('\x1b]8;;https://example.org\x1b\\link\x1b]8;;\x1b\\\r\n')
        ..write(history(1000));
      addTearDown(lazy.dispose);
      lazy.deferHistory();
      expect(lazy.hasDeferredHistory, isFalse);
      lazy.write('\x1b[?1049h');
      lazy.deferHistory();
      expect(lazy.hasDeferredHistory, isFalse);
    },
  );
}
