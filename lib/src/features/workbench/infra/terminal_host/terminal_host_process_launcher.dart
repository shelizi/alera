import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera/src/core/build_flavor.dart';

import 'package:alera/src/shared/infra/runtime/alera_cli_sidecar.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/logging/log_redaction.dart';
import 'package:alera/src/shared/infra/process/process_runner.dart';
import 'package:alera/src/shared/infra/process/rust_process_runner.dart';
import 'package:path/path.dart' as p;
import 'package:logging/logging.dart';
import 'package:alera/src/shared/infra/storage/alera_support_directory.dart';

const _compiledRuntimeArchivePublicKey = String.fromEnvironment(
  'ALERA_UPDATE_MANIFEST_PUBLIC_KEY',
);

abstract interface class TerminalHostProcessLauncher {
  Future<void> start({
    required String runtimeDir,
    required String controlFilePath,
    required String token,
    required TerminalHostConfig config,
  });
}

// coverage:ignore-start
final class DefaultTerminalHostProcessLauncher._(
  final AleraCliResolver _cliResolver,
  final ProcessRunner _processRunner,
  final Future<Map<String, String>> Function() _environment,
  final Duration? _timeout,
) implements TerminalHostProcessLauncher {
  factory({
    AleraCliResolver? cliResolver,
    ProcessRunner processRunner = const RustProcessRunner(),
    Future<Map<String, String>> Function() environment =
        _terminalHostEnvironment,
    Duration? timeout,
  }) {
    return DefaultTerminalHostProcessLauncher._(
      cliResolver ?? DefaultAleraCliResolver(),
      processRunner,
      environment,
      timeout,
    );
  }

  @override
  Future<void> start({
    required String runtimeDir,
    required String controlFilePath,
    required String token,
    required TerminalHostConfig config,
  }) async {
    registerLogSecret(token);
    final command = await _cliResolver.resolve(runtimeDir: runtimeDir);
    final logger = Logger('TerminalHostProcessLauncher');
    final StartedProcess process;
    try {
      process = await _processRunner.start(
        command.executable,
        <String>[
          ...command.prefixArguments,
          'runtime-host-launch',
          '--runtime-dir',
          runtimeDir,
          '--control-file',
          controlFilePath,
          '--token',
          token,
          '--empty-shutdown-delay-seconds',
          config.emptyShutdownDelaySeconds.toString(),
          '--detached-session-shutdown-delay-seconds',
          config.detachedSessionShutdownDelaySeconds.toString(),
          '--scrollback-bytes',
          config.scrollbackBytes.toString(),
          if (config.crashReporting) '--crash-reporting',
        ],
        workingDirectory: command.workingDirectory,
        // Only this short-lived bootstrap is attached. Its child supervisor
        // owns the Host pipes and survives desktop exit.
        environment: await _environment(),
      );
    } on ProcessException catch (error) {
      // ProcessException includes the argument list (including the token).
      throw ProcessException(
        command.executable,
        const <String>[],
        redactLogText(error.message),
        error.errorCode,
      );
    }
    process.stdinClose();
    logger.info('spawned runtime host bootstrap pid=${process.pid}');
    final List<Object> outcome;
    try {
      outcome =
          await Future.wait<Object>(<Future<Object>>[
            process.exitCode,
            captureRuntimeHostLaunchOutput(process.stdout),
            captureRuntimeHostLaunchOutput(process.stderr),
          ], eagerError: true).timeout(
            _timeout ??
                (command.prefixArguments.isEmpty
                    ? const Duration(seconds: 15)
                    : const Duration(minutes: 2)),
          );
    } on TimeoutException {
      // Killing the bootstrap would take its whole process tree, and with it a
      // Host that may already be running. It ends on its own.
      throw ProcessException(
        command.executable,
        const <String>[],
        'Runtime Host launcher timed out; see terminal_host/logs/startup.log',
      );
    }
    final code = outcome[0] as int;
    for (final (name, index) in [('stdout', 1), ('stderr', 2)]) {
      final output = outcome[index] as String;
      if (output.isNotEmpty) {
        logger.info('runtime host bootstrap $name: $output');
      }
    }
    logger.info(
      'runtime host bootstrap exited code=$code (0x${(code & 0xffffffff).toRadixString(16)})',
    );
    if (code != 0) {
      throw ProcessException(
        command.executable,
        const <String>[],
        'Runtime Host launcher exited with code $code; see terminal_host/logs/startup.log',
        code,
      );
    }
  }
}

/// Drain the entire stream, but retain only a bounded complete result. Do not
/// log a truncated raw prefix: the cut could expose part of a secret.
Future<String> captureRuntimeHostLaunchOutput(
  Stream<List<int>> stream, {
  int maxBytes = 64 * 1024,
}) async {
  final bytes = <int>[];
  var overflow = false;
  await for (final chunk in stream) {
    if (overflow) continue;
    if (bytes.length + chunk.length > maxBytes) {
      bytes.clear();
      overflow = true;
    } else {
      bytes.addAll(chunk);
    }
  }
  if (overflow) return '[bootstrap output limit reached; output omitted]';
  return redactLogText(utf8.decode(bytes, allowMalformed: true)).trim();
}

Future<Map<String, String>> _terminalHostEnvironment() async {
  final environment = <String, String>{
    'ALERA_TERMINAL_HOST': '1',
    // The sidecar tags its crash reports with this so dev noise can be filtered
    // out in Sentry; it cannot infer the flavor of the app that launched it.
    'ALERA_FLAVOR': kAleraFlavor,
  };
  if (_compiledRuntimeArchivePublicKey.isNotEmpty) {
    environment['ALERA_RUNTIME_ARCHIVE_PUBLIC_KEY'] =
        _compiledRuntimeArchivePublicKey;
  }
  final support = await aleraApplicationSupportDirectory();
  environment['ALERA_WHISPER_MODEL_ROOT'] = p.join(
    support.path,
    'models',
    'ai-dictation',
  );
  return environment;
}

// coverage:ignore-end
