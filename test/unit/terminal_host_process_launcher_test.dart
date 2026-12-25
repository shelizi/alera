import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera/src/features/workbench/infra/terminal_host/terminal_host_process_launcher.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/process/process_runner.dart';
import 'package:alera/src/shared/infra/runtime/alera_cli_sidecar.dart';
import 'package:flutter_test/flutter_test.dart';

const _token = 'launcher-test-token';

class _Resolver implements AleraCliResolver {
  @override
  Future<AleraCliCommand> resolve({required String runtimeDir}) async =>
      const AleraCliCommand(executable: 'alera');

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Runner(final Future<int> _exitCode) implements ProcessRunner {
  final List<String> arguments = <String>[];
  Map<String, String>? environment;
  bool stdinClosed = false;
  bool killed = false;

  @override
  Future<StartedProcess> start(
    String executable,
    List<String> arguments, {
    String? workingDirectory,
    Map<String, String>? environment,
    bool includeParentEnvironment = true,
  }) async {
    this.arguments.addAll(arguments);
    this.environment = environment;
    return StartedProcess(
      stdinWrite: (_) {},
      stdinClose: () => stdinClosed = true,
      stdout: Stream<List<int>>.value(utf8.encode('ready')),
      stderr: const Stream<List<int>>.empty(),
      pid: 7,
      exitCode: _exitCode,
      kill: ([_]) => killed = true,
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

Future<void> _start(_Runner runner, {Duration? timeout}) =>
    DefaultTerminalHostProcessLauncher(
      cliResolver: _Resolver(),
      processRunner: runner,
      environment: () async => const <String, String>{'ALERA_FLAVOR': 'dev'},
      timeout: timeout,
    ).start(
      runtimeDir: 'runtime',
      controlFilePath: 'control.json',
      token: _token,
      config: TerminalHostConfig.defaults,
    );

void main() {
  test('starts the bootstrap through the shared process runner', () async {
    final runner = _Runner(Future<int>.value(0));
    await _start(runner);
    expect(runner.arguments.take(7), <String>[
      'runtime-host-launch',
      '--runtime-dir',
      'runtime',
      '--control-file',
      'control.json',
      '--token',
      _token,
    ]);
    expect(runner.environment, <String, String>{'ALERA_FLAVOR': 'dev'});
    expect(runner.stdinClosed, isTrue);
  });

  test('a failed bootstrap reports its code but never the token', () async {
    await expectLater(
      _start(_Runner(Future<int>.value(64))),
      throwsA(
        isA<ProcessException>()
            .having((error) => error.errorCode, 'code', 64)
            .having((error) => '$error', 'text', isNot(contains(_token))),
      ),
    );
  });

  test('a slow bootstrap is given up without stopping its Host', () async {
    final runner = _Runner(Completer<int>().future);
    await expectLater(
      _start(runner, timeout: const Duration(milliseconds: 20)),
      throwsA(isA<ProcessException>()),
    );
    expect(runner.killed, isFalse);
  });
}
