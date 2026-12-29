import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera/src/core/build_flavor.dart';

import '../testing/changed_tests.dart';

part 'alera_debug_context.dart';
part 'alera_debug_processes.dart';
part 'alera_debug_options.dart';

Future<void> main(List<String> arguments) async {
  if (arguments.isEmpty ||
      arguments.first == 'help' ||
      arguments.first == '--help' ||
      arguments.first == '-h') {
    _printUsage();
    return;
  }

  final command = arguments.first;
  final _Options options;
  try {
    options = _Options.parse(arguments.skip(1).toList());
  } on FormatException catch (error) {
    stderr.writeln(error.message);
    _printUsage();
    exitCode = 64;
    return;
  }
  final context = _DebugContext(options);
  if (<String>{
    'cli-build',
    'cli-help',
    'runtime-dev-build',
    'rust-test',
    if (!options.listOnly) 'test-changed',
    'host-debug',
    'app-debug',
    'app-profile',
    'app-debug-bundled-cli',
    'app-debug-runtime-dev',
  }.contains(command)) {
    final storageExit = await context.prepareBuildStorage();
    if (storageExit != 0) {
      exitCode = storageExit;
      return;
    }
  }

  final result = switch (command) {
    'cli-build' => await context.buildCli(),
    'cli-help' => await context.cliHelp(),
    'runtime-dev-build' => await context.buildRuntimeDev(),
    'rust-test' => await context.testRust(),
    'test-changed' => await context.testChanged(),
    'host-debug' => await context.hostDebugForeground(),
    'app-debug' => await context.appDebug(),
    'app-profile' => await context.appProfile(),
    'app-debug-bundled-cli' => await context.appDebugBundledCli(),
    'app-debug-runtime-dev' => await context.appDebugRuntimeDev(),
    'debug-processes' => await context.debugProcesses(),
    'host-stop' => await context.hostStop(),
    _ => _unknownCommand(command),
  };
  exitCode = result;
}

int _unknownCommand(String command) {
  stderr.writeln('Unknown debug command: $command');
  _printUsage();
  return 64;
}

void _printUsage() {
  stdout.writeln('''
Usage: dart tool/debug/alera_debug.dart <command> [options]

Commands:
  help                      List available make/debug commands.
  cli-build                 Build the Rust alera CLI sidecar (cargo).
  cli-help                  Build the sidecar and print alera --help.
  runtime-dev-build         Build an isolated dev-profile runtime host.
  host-debug                Run the Rust alera runtime-host in the foreground.
  app-debug                 Run the Flutter desktop app.
  app-profile               Run the Flutter desktop app in profile mode.
  app-debug-bundled-cli     Run the app against the compiled CLI bundle.
  app-debug-runtime-dev     Run Alera Dev against the dev runtime bundle.
  debug-processes           List likely Alera UI and host processes.
  host-stop                 Stop the current runtime host from host.json.
  test-changed              Run the tests that belong to the changes since main.

Make-only targets:
  rust-test                 Format, lint, and test the Rust workspace.
  perf-linux                Capture Linux startup and frame timings.
  perf-macos-resources      Capture macOS CPU and RSS by process group.
''');
}
