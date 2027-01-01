import 'dart:async';

class const ProcessRunOutput({
  required final int exitCode,
  required final String stdout,
  required final String stderr,
});

class StartedProcess({
  required final void Function(List<int> data) stdinWrite,
  final void Function() stdinClose = _noopStdinClose,
  required final Stream<List<int>> stdout,
  required final Stream<List<int>> stderr,
  required final int pid,
  required final Future<int> exitCode,
  required final bool Function([dynamic signal]) kill,
});

void _noopStdinClose() {}

abstract interface class ProcessRunner {
  Future<ProcessRunOutput> run(
    String executable,
    List<String> arguments, {
    String? workingDirectory,
    Map<String, String>? environment,
  });

  Future<StartedProcess> start(
    String executable,
    List<String> arguments, {
    String? workingDirectory,
    Map<String, String>? environment,
    bool includeParentEnvironment = true,
  });
}

/// Runs what the user asked to have run or opened: setup commands, editors,
/// terminals and folders. Alera's other commands skip the current directory
/// when a program is looked for on Windows, which would break batch files that
/// call their neighbours.
class const UserProcessRunner(final ProcessRunner _inner)
    implements ProcessRunner {
  /// The Rust side takes this out before the child sees it.
  static const String marker = 'ALERA_USER_COMMAND';

  @override
  Future<ProcessRunOutput> run(
    String executable,
    List<String> arguments, {
    String? workingDirectory,
    Map<String, String>? environment,
  }) => _inner.run(
    executable,
    arguments,
    workingDirectory: workingDirectory,
    environment: <String, String>{...?environment, marker: '1'},
  );

  @override
  Future<StartedProcess> start(
    String executable,
    List<String> arguments, {
    String? workingDirectory,
    Map<String, String>? environment,
    bool includeParentEnvironment = true,
  }) => _inner.start(
    executable,
    arguments,
    workingDirectory: workingDirectory,
    environment: <String, String>{...?environment, marker: '1'},
    includeParentEnvironment: includeParentEnvironment,
  );
}
