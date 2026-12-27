import 'package:alera_web/src/features/account/infra/kept_session_store.dart';
import 'package:flutter_test/flutter_test.dart';

class _Storage([Map<String, String>? values]) implements TextStorage {
  final Map<String, String> values = {...?values};
  @override
  String? read(String key) => values[key];
  @override
  void write(String key, String value) => values[key] = value;
  @override
  void remove(String key) => values.remove(key);
}

/// A browser whose tabs share local storage and locks.
class _Browser {
  final local = _Storage();
  final locks = <String, Object>{};

  /// Runs while a tab waits for a lock.
  void Function()? whileWaiting;

  ({KeptSessionStore store, _Storage tab, void Function() close}) open([
    _Storage? tab,
  ]) {
    final id = Object();
    final own = tab ?? _Storage();
    return (
      tab: own,
      close: () => locks.removeWhere((_, holder) => holder == id),
      store: KeptSessionStore(own, local, (owner) async {
        whileWaiting?.call();
        return locks.putIfAbsent(owner, () => id) == id;
      }),
    );
  }
}

void main() {
  late _Browser browser;
  setUp(() => browser = _Browser());

  test('without being remembered a session ends with its tab', () async {
    final tab = browser.open()..store.save('one', remember: false);
    tab.close();
    expect(browser.local.values, isEmpty);
    expect(await browser.open(tab.tab).store.load(), 'one');
    expect(await browser.open().store.load(), isNull);
  });

  test('a remembered session and its newer tokens outlive the tab', () async {
    final tab = browser.open()
      ..store.save('one', remember: true)
      ..store.save('two');
    expect(tab.tab.values, isEmpty);
    tab.close();
    final next = browser.open();
    expect(await next.store.load(), 'two');
    expect(next.store.remembered, isTrue);
    next.store.save('three');
    next.close();
    expect(await browser.open().store.load(), 'three');
  });

  test('a second tab neither uses nor removes the session', () async {
    final first = browser.open()..store.save('one', remember: true);
    final second = browser.open();
    expect(await second.store.load(), isNull);
    expect(second.store.openElsewhere, isTrue);
    second.store
      ..save('other', remember: false)
      ..clear();
    first.close();
    expect(await browser.open().store.load(), 'one');
  });

  test('the last tab told to remember is the one remembered', () async {
    final first = browser.open()..store.save('one', remember: true);
    final second = browser.open()..store.save('two', remember: true);
    first.store.save('one again');
    expect(first.store.remembered, isFalse);
    expect(first.tab.values, isNotEmpty);
    second.close();
    expect(await browser.open().store.load(), 'two');
  });

  test('tokens saved while waiting for the lock are the ones used', () async {
    final first = browser.open()..store.save('old', remember: true);
    first.close();
    browser.whileWaiting = () {
      browser.whileWaiting = null;
      first.store.save('new');
    };
    expect(await browser.open().store.load(), 'new');
  });

  test('signing out forgets the session', () async {
    final tab = browser.open()..store.save('one', remember: true);
    tab.store.clear();
    tab.close();
    expect(browser.local.values, isEmpty);
    expect(await browser.open().store.load(), isNull);
  });
}
