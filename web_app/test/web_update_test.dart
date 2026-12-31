import 'package:alera_web/src/features/version/application/page_work.dart';
import 'package:alera_web/src/features/version/application/web_update.dart';
import 'package:alera_web/src/features/version/application/web_update_ports.dart';
import 'package:alera_web/src/features/version/domain/web_build.dart';
import 'package:alera_web/src/features/workbench/domain/typed_line.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

final _old = DateTime.utc(2027, 1, 1, 1);
final _new = DateTime.utc(2027, 1, 2, 1);

class _Server {
  DateTime? served = _old;
  bool offline = false;
  int reads = 0;

  Future<DateTime?> read() async {
    reads++;
    if (offline) throw StateError('offline');
    return served;
  }
}

class _Refusing extends MemoryUpdateAttempts {
  @override
  bool keep(String build) => false;
}

void main() {
  late _Server server;
  late UpdateAttempts attempts;
  late int reloads;

  setUp(() {
    server = _Server();
    attempts = MemoryUpdateAttempts();
    reloads = 0;
  });

  ProviderContainer? opened;

  // Its timer has to be gone before the test ends.
  void testPage(String name, Future<void> Function(WidgetTester) body) =>
      testWidgets(name, (tester) async {
        await body(tester);
        opened?.dispose();
        opened = null;
      });

  Future<ProviderContainer> open(
    WidgetTester tester, {
    DateTime? builtAt,
    bool dev = false,
  }) async {
    final container = ProviderContainer(
      overrides: [
        pageBuildProvider.overrideWithValue(
          WebBuild(builtAt: dev ? null : builtAt ?? _old),
        ),
        servedBuildReaderProvider.overrideWithValue(server.read),
        updateAttemptsProvider.overrideWithValue(attempts),
        pageReloadProvider.overrideWithValue(() => reloads++),
      ],
    );
    opened = container;
    tester.binding.handleAppLifecycleStateChanged(.resumed);
    container.listen(webUpdateProvider, (_, _) {});
    await tester.pump();
    return container;
  }

  Future<void> hide(WidgetTester tester) async {
    tester.binding.handleAppLifecycleStateChanged(.inactive);
    tester.binding.handleAppLifecycleStateChanged(.hidden);
    await tester.pump(WebUpdate.settle);
    await tester.pump();
  }

  Future<void> show(WidgetTester tester) async {
    tester.binding.handleAppLifecycleStateChanged(.inactive);
    tester.binding.handleAppLifecycleStateChanged(.resumed);
    await tester.pump();
  }

  testPage('knows of a newer build from the start, and of no other', (
    tester,
  ) async {
    final container = await open(tester);
    expect(container.read(webUpdateProvider), isNull);

    server.served = _new;
    await container.read(webUpdateProvider.notifier).check();
    expect(container.read(webUpdateProvider), _new);

    // Unreachable, or saying nothing, changes nothing.
    server.offline = true;
    await container.read(webUpdateProvider.notifier).check();
    server
      ..offline = false
      ..served = null;
    await container.read(webUpdateProvider.notifier).check();
    expect(container.read(webUpdateProvider), _new);
    expect(reloads, 0);
  });

  testPage('a development build never asks', (tester) async {
    server.served = _new;
    final container = await open(tester, dev: true);
    expect(container.read(webUpdateProvider), isNull);
    expect(server.reads, 0);
  });

  testPage('looks every quarter of an hour, but not while hidden', (
    tester,
  ) async {
    await open(tester);
    expect(server.reads, 1);
    await tester.pump(WebUpdate.checkEvery);
    expect(server.reads, 2);
    await hide(tester);
    await tester.pump(WebUpdate.checkEvery * 4);
    expect(server.reads, 2);
    await show(tester);
    expect(server.reads, 3);
  });

  testPage('reloads a hidden page that has nothing going on', (tester) async {
    final container = await open(tester);
    server.served = _new;
    await tester.pump(WebUpdate.checkEvery);
    expect(container.read(webUpdateProvider), _new);
    expect(reloads, 0, reason: 'never while it is looked at');

    await hide(tester);
    expect(reloads, 1);
    expect(attempts.tried, _new.toIso8601String());
  });

  testPage('tries each build only once by itself', (tester) async {
    // What a reload during a deployment leaves: the old page, tried already.
    attempts.keep(_new.toIso8601String());
    server.served = _new;
    final container = await open(tester);
    await hide(tester);
    expect(reloads, 0);
    expect(container.read(webUpdateProvider), _new);

    // The next deployment is another build.
    server.served = _new.add(const Duration(days: 1));
    await show(tester);
    await hide(tester);
    expect(reloads, 1);
  });

  testPage('waits while anything on the page is going on', (tester) async {
    server.served = _new;
    final container = await open(tester);
    var busy = true;
    container.read(pageWorkProvider).watch(() => busy);
    await hide(tester);
    expect(reloads, 0);

    busy = false;
    await show(tester);
    await hide(tester);
    expect(reloads, 1);
  });

  testPage('does not reload without the server', (tester) async {
    server.served = _new;
    await open(tester);
    server.offline = true;
    await hide(tester);
    expect(reloads, 0);
  });

  testPage('does not reload when the try cannot be remembered', (tester) async {
    attempts = _Refusing();
    server.served = _new;
    await open(tester);
    await hide(tester);
    expect(reloads, 0);
  });

  test('work is busy until it ends, also when it fails', () async {
    final work = PageWork()..watch(() => true, lost: false);
    expect(work.busy, isTrue);
    expect(work.wouldLose, isFalse);
    final failing = work.during(Future<void>.error('no'));
    expect(work.wouldLose, isTrue);
    await expectLater(failing, throwsA('no'));
    expect(work.wouldLose, isFalse);
  });

  test('knows whether a line is left in a terminal', () {
    expect(lineTyped(false, 'l'), isTrue);
    expect(lineTyped(true, '\r'), isFalse);
    expect(lineTyped(true, '\x03'), isFalse);
    expect(lineTyped(false, '\x1b[A'), isFalse);
    expect(lineTyped(true, '\x1b[I'), isTrue);
    expect(lineTyped(false, '\x1b[200~ls\x1b[201~'), isTrue);
  });
}
