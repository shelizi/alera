import 'dart:async';
import 'dart:io';

import 'package:alera/src/features/app_window/application/app_window_controller.dart';
import 'package:logging/logging.dart';

final class PlatformAppWindowCloseStrategy({
  bool? isLinux,
  final Future<void> Function()? beforeLinuxExit,

  /// Frees what must not outlive the engine on Windows and macOS.
  final Future<void> Function()? beforeDestroy,
  final Duration destroyGracePeriod = const Duration(seconds: 2),
  void Function(int)? exitProcess,
  final Duration linuxExitGracePeriod = const Duration(seconds: 1),
  Logger? logger,
}) implements AppWindowCloseStrategy {
  this
    : _isLinux = isLinux ?? Platform.isLinux,
      _exitProcess = exitProcess ?? exit,
      _logger = logger ?? Logger('PlatformAppWindowCloseStrategy');

  final bool _isLinux;

  final void Function(int) _exitProcess;

  final Logger _logger;

  @override
  Future<void> close(AppWindowController window) async {
    if (!_isLinux) {
      try {
        await beforeDestroy?.call().timeout(destroyGracePeriod);
      } catch (error, stackTrace) {
        _logger.warning(
          'failed to free native views before closing the window',
          error,
          stackTrace,
        );
      }
      await window.setPreventClose(false);
      await window.destroy();
      return;
    }

    final beforeExit = beforeLinuxExit;
    if (beforeExit != null) {
      try {
        await beforeExit().timeout(linuxExitGracePeriod);
      } catch (error, stackTrace) {
        _logger.warning(
          'failed to detach runtime host before controlled Linux exit',
          error,
          stackTrace,
        );
      }
    }
    _exitProcess(0);
  }
}
