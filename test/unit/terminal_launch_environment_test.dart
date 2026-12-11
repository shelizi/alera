import 'dart:async';
import 'dart:io' show Platform;

import 'package:alera/src/features/workbench/application/terminal_launch_environment.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const wrapper = 'ALERA_AGENT_WRAPPER_PATH';
  final separator = Platform.isWindows ? ';' : ':';

  test(
    'independent preparation starts together and merges in launch order',
    () async {
      final shim = Completer<Map<String, String>>();
      final hooks = Completer<Map<String, String>>();
      final started = <String>[];
      final base = <String, String>{wrapper: 'base', 'ACCOUNT': 'selected'};
      final prepared = prepareTerminalLaunchEnvironment(
        base: base,
        prepareShim: () {
          started.add('shim');
          return shim.future;
        },
        prepareClaudeHooks: () {
          started.add('hooks');
          return hooks.future;
        },
      );
      expect(started, ['shim', 'hooks']);
      // Claude completes first, but the wrapper list and overlapping keys
      // must still follow base, shim, Claude order.
      hooks.complete({
        wrapper: 'shim${separator}claude',
        'SHARED': 'claude',
        'ALERA_CLAUDE_COPY_SETTINGS': 'settings.json',
      });
      shim.complete({
        wrapper: 'shim',
        'SHARED': 'shim',
        'ALERA_RUNTIME_DIR': 'runtime',
      });
      expect(await prepared, {
        wrapper: 'base${separator}shim${separator}claude',
        'ACCOUNT': 'selected',
        'SHARED': 'claude',
        'ALERA_RUNTIME_DIR': 'runtime',
        'ALERA_CLAUDE_COPY_SETTINGS': 'settings.json',
      });
      expect(base, {wrapper: 'base', 'ACCOUNT': 'selected'});
    },
  );

  test('synchronous shim failure does not discard prepared hooks', () async {
    expect(
      await prepareTerminalLaunchEnvironment(
        base: {'ACCOUNT': 'selected'},
        prepareShim: () => throw StateError('shim unavailable'),
        prepareClaudeHooks: () async => {'HOOK': 'ready'},
      ),
      {'ACCOUNT': 'selected', 'HOOK': 'ready'},
    );
  });

  test('asynchronous hook failure preserves shim and account values', () async {
    expect(
      await prepareTerminalLaunchEnvironment(
        base: {'ACCOUNT': 'selected'},
        prepareShim: () async => {'ALERA_RUNTIME_DIR': 'runtime'},
        prepareClaudeHooks: () async => throw StateError('hook unavailable'),
      ),
      {'ACCOUNT': 'selected', 'ALERA_RUNTIME_DIR': 'runtime'},
    );
  });

  test('disabled Claude hooks only prepare the shim', () async {
    expect(
      await prepareTerminalLaunchEnvironment(
        base: {},
        prepareShim: () async => {wrapper: 'shim'},
      ),
      {wrapper: 'shim'},
    );
  });

  test(
    'no prepared environment preserves the nullable launch contract',
    () async {
      expect(
        await prepareTerminalLaunchEnvironment(
          base: {},
          prepareShim: () async => throw StateError('shim unavailable'),
          prepareClaudeHooks: () async => throw StateError('hook unavailable'),
        ),
        isNull,
      );
    },
  );
}
