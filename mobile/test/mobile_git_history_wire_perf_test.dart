import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/core/mobile_git_history_trace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('wire diagnostics measure accepted requests, not logical API calls', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final sockets = <WebSocket>[];
    final received = <Map<String, Object?>>[];
    const delay = Duration(milliseconds: 100);
    addTearDown(() async {
      for (final socket in sockets) {
        await socket.close();
      }
      await server.close(force: true);
    });
    server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      sockets.add(socket);
      socket.listen((raw) async {
        final message = jsonDecode(raw as String) as Map<String, Object?>;
        final type = message['type'];
        final input = message['payload'] as Map;
        final isHistory = type == 'mobile.workspaceGit.history';
        if (isHistory) {
          received.add(message);
          if (input['fixture'] == 'timeout') return;
          await Future<void>.delayed(delay);
        }
        final selected = input['savedBranchRef'] != null
            ? {'name': 'feature/topic', 'remote': false}
            : input['selectedBranch'];
        final payload = <String, Object?>{
          if (type == 'mobile.hello')
            'runtimeCapabilities': [
              mobileWorkspaceGitHistoryCapability,
              mobileWorkspaceGitBranchHistoryCapability,
              mobileWorkspaceGitHistoryPagingCapability,
              mobileWorkspaceGitSavedBranchHistoryCapability,
            ]
          else if (isHistory) ...{
            'branch': 'main',
            'branchScope': input['branchScope'] ?? 'head',
            'paged': input['paged'] == true,
            'selectedBranch': selected,
            'refs': [
              {'name': 'feature/topic', 'remote': false, 'commitId': 'abc'},
            ],
            'commits': [
              {'id': 'abc', 'parents': []},
            ],
            'truncated': false,
          },
        };
        socket.add(jsonEncode({
          'id': message['id'],
          'ok': true,
          'payload': payload,
        }));
      });
    });
    final client = await MobileRuntimeClient.connect(
      'ws://${server.address.address}:${server.port}',
    );
    addTearDown(client.dispose);
    await client.authenticate(deviceId: 'phone', deviceToken: 'token');
    expect(client.supportsWorkspaceGitSavedBranchHistory, isTrue);
    const selected = MobileGitSelectedBranch(name: 'feature/topic', remote: false);
    const workspace = 'private-workspace';
    final legacy = <MobileGitHistoryWireSample>[];
    final modern = <MobileGitHistoryWireSample>[];

    // Use actual client APIs and a real loopback WebSocket. The fixture
    // deliberately holds every history response for the same 100 ms.
    final legacyClock = Stopwatch()..start();
    await MobileGitHistoryWirePerf.capture(legacy.add, () async {
      final catalog = await client.loadWorkspaceGitHistoryPage(
        workspace, scope: MobileGitBranchScope.all, limit: 1,
      );
      expect(catalog.refs.single.name, selected.name);
      await client.loadWorkspaceGitHistoryPage(
        workspace, scope: MobileGitBranchScope.all, selectedBranch: selected,
      );
    });
    legacyClock.stop();
    final modernClock = Stopwatch()..start();
    await MobileGitHistoryWirePerf.capture(modern.add, () async {
      final result = await client.loadWorkspaceGitSavedBranchHistory(
        workspace, 'feature/topic',
      );
      expect(result.selectedBranch!.matches(selected), isTrue);
      expect(result.commits.single.id, 'abc');
    });
    modernClock.stop();
    expect(received, hasLength(3));
    expect(legacy.map((s) => s.mode), [
      MobileGitHistoryWireMode.firstPage, MobileGitHistoryWireMode.firstPage,
    ]);
    expect(modern.map((s) => s.mode), [MobileGitHistoryWireMode.savedBranch]);
    for (final sample in [...legacy, ...modern]) {
      expect(sample.outcome, MobileGitHistoryWireOutcome.ok);
      expect(sample.elapsedUs, greaterThanOrEqualTo(90000));
      expect(sample.toString(), isNot(contains(workspace)));
      expect(sample.toString(), isNot(contains('feature/topic')));
      expect(sample.toString(), isNot(contains('abc')));
    }
    printOnFailure('legacy: ${legacyClock.elapsedMicroseconds}us; modern: ${modernClock.elapsedMicroseconds}us');
    // The benchmark is descriptive, not a flaky timing-ratio assertion.
    // ignore: avoid_print
    print('Git history loopback (100 ms held response): '
        'legacy 2 RPCs ${legacyClock.elapsedMicroseconds}us, '
        'saved 1 RPC ${modernClock.elapsedMicroseconds}us');

    final a = <MobileGitHistoryWireSample>[];
    final b = <MobileGitHistoryWireSample>[];
    await Future.wait([
      MobileGitHistoryWirePerf.capture(a.add, () async {
        await client.requestMap('mobile.workspaceGit.history', {
          'workspaceId': workspace,
          'paged': true,
          'cursor': {'offset': 1},
        });
        // Unrelated requests must never be counted.
        await client.requestMap('fixture.unrelated');
      }),
      MobileGitHistoryWirePerf.capture(b.add, () async {
        await client.requestMap('mobile.workspaceGit.history', {
          'workspaceId': workspace,
          'knownSnapshot': {'count': 1},
          'paged': true,
        });
        await expectLater(
          client.requestMap(
            'mobile.workspaceGit.history',
            {'fixture': 'timeout', 'paged': true},
            const Duration(milliseconds: 30),
          ),
          throwsA(isA<TimeoutException>()),
        );
      }),
    ]);
    expect(a.map((s) => s.mode), [MobileGitHistoryWireMode.nextPage]);
    expect(b.map((s) => s.mode), [
      MobileGitHistoryWireMode.conditional, MobileGitHistoryWireMode.firstPage,
    ]);
    expect(b.map((s) => s.outcome), [
      MobileGitHistoryWireOutcome.ok, MobileGitHistoryWireOutcome.timeout,
    ]);
    expect(b.last.elapsedUs, greaterThanOrEqualTo(20000));
    final all = [...legacy, ...modern, ...a, ...b];
    expect(all.map((s) => s.sequence).toSet(), hasLength(all.length));
    expect(received, hasLength(all.length));

    // Diagnostics must not mask transport results, even if the sink fails.
    await MobileGitHistoryWirePerf.capture((_) => throw StateError('sink'), () async {
      final result = await client.requestMap('mobile.workspaceGit.history');
      expect(result['branch'], 'main');
    });
  });

  test('wire tracing is off by default and modes do not retain payloads', () async {
    expect(MobileGitHistoryWirePerf.begin('fixture.unrelated', {}), isNull);
    if (!const bool.fromEnvironment('ALERA_GIT_HISTORY_PERF')) {
      expect(MobileGitHistoryWirePerf.begin('mobile.workspaceGit.history', {}), isNull);
    }
    final samples = <MobileGitHistoryWireSample>[];
    await MobileGitHistoryWirePerf.capture(samples.add, () async {
      final request = MobileGitHistoryWirePerf.begin('mobile.workspaceGit.history', {
        'savedBranchRef': 'private-branch',
        'knownSnapshot': {'count': 1, 'fingerprint': 'private-proof'},
      })!;
      await request.observe(Future.value(1));
      final tag = MobileGitHistoryWirePerf.begin('mobile.workspaceGit.history', {
        'selectedTag': {'name': 'private-tag'},
      })!;
      await expectLater(tag.observe(Future<int>.error(StateError('private-error'))), throwsStateError);
    });
    expect(samples.map((s) => s.mode), [
      MobileGitHistoryWireMode.savedBranchConditional, MobileGitHistoryWireMode.tag,
    ]);
    expect(samples.map((s) => s.outcome), [
      MobileGitHistoryWireOutcome.ok, MobileGitHistoryWireOutcome.error,
    ]);
    expect(samples.toString(), isNot(contains('private-')));
  });
}
