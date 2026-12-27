part of 'terminal_host_client.dart';

extension _SocketTerminalHostClientConnections on SocketTerminalHostClient {
  Future<_TerminalHostConnection> _openTerminalConnection() async {
    if (_disposed) {
      throw const TerminalHostConnectionClosedException();
    }
    final runtime = await _runtimePaths();
    final control = await _readControl(runtime.controlFile);
    if (control != null) {
      try {
        return await _connectToPublishedControl(
          control,
          runtime.controlFile,
          .terminal,
        );
      } on _PublishedHostUnavailableException {
        // Only a control whose advertised port is no longer listening is
        // stale enough to remove. A slow hello still owns this runtime.
      }
    }
    final runtimeControl = await _readControl(runtime.runtimeControlFile);
    if (runtimeControl?.supportsRuntime == true) {
      try {
        return await _connectToPublishedControl(
          runtimeControl!,
          runtime.runtimeControlFile,
          .terminal,
        );
      } on _PublishedHostUnavailableException {
        // The dead control was cleared by _connectToPublishedControl.
      }
    }
    final runtimeFuture = _runtimeConnectionFuture;
    if (runtimeFuture != null) {
      try {
        final connection = await runtimeFuture;
        if (connection.supportsRuntime) {
          _terminalConnection = connection;
          return connection;
        }
      } catch (_) {
        if (_disposed) {
          throw const TerminalHostConnectionClosedException();
        }
        // A failed runtime connection must not prevent the terminal path from
        // starting its own host connection.
      }
    }
    if (_disposed) {
      throw const TerminalHostConnectionClosedException();
    }
    return _launchAndConnect(
      runtime,
      runtime.controlFile,
      requireOrchestration: false,
    );
  }

  Future<_TerminalHostConnection> _openRuntimeConnection({
    bool requireOrchestration = false,
    bool launchIfMissing = true,
  }) async {
    if (_disposed) {
      throw const TerminalHostConnectionClosedException();
    }
    final runtime = await _runtimePaths();
    final control = await _readControl(runtime.controlFile);
    if (_controlSupportsRuntime(control, requireOrchestration)) {
      try {
        return await _connectToPublishedControl(
          control!,
          runtime.controlFile,
          .runtime,
        );
      } on _PublishedHostUnavailableException {
        // The dead control was cleared by _connectToPublishedControl.
      }
    }
    if (requireOrchestration && control != null) {
      if (await _controlAcceptsHello(control) ||
          await _portIsListening(control.port)) {
        throw StateError(_orchestrationHostRestartRequiredMessage);
      }
      await _deleteControlFile(runtime.controlFile);
    }
    final runtimeControl = await _readControl(runtime.runtimeControlFile);
    if (_controlSupportsRuntime(runtimeControl, requireOrchestration)) {
      try {
        return await _connectToPublishedControl(
          runtimeControl!,
          runtime.runtimeControlFile,
          .runtime,
        );
      } on _PublishedHostUnavailableException {
        // The dead control was cleared by _connectToPublishedControl.
      }
    }
    if (requireOrchestration && runtimeControl != null) {
      if (await _controlAcceptsHello(runtimeControl) ||
          await _portIsListening(runtimeControl.port)) {
        throw StateError(_orchestrationHostRestartRequiredMessage);
      }
      await _deleteControlFile(runtime.runtimeControlFile);
    }
    if (!launchIfMissing) {
      throw StateError('No live Alera runtime host is available.');
    }
    if (_disposed) {
      throw const TerminalHostConnectionClosedException();
    }
    return _launchAndConnect(
      runtime,
      control == null || requireOrchestration
          ? runtime.controlFile
          : runtime.runtimeControlFile,
      requireOrchestration: requireOrchestration,
    );
  }

  Future<_TerminalHostConnection> _connectToPublishedControl(
    _TerminalHostControl control,
    File controlFile,
    _HostConnectionRole role,
  ) async {
    Object? lastError;
    final deadline = DateTime.now().add(_startupTimeout);
    while (true) {
      try {
        return await _connectToControl(control, role);
      } catch (error) {
        if (_disposed) {
          throw const TerminalHostConnectionClosedException();
        }
        lastError = error;
      }

      if (!await _portIsListening(control.port)) {
        // A new Host may have published itself here since [control] was read.
        // Removing its file would leave a live Host that nobody finds.
        final current = await _readControl(controlFile);
        if (current != null &&
            (current.port != control.port || current.token != control.token) &&
            DateTime.now().isBefore(deadline)) {
          control = current;
          continue;
        }
        await _deleteControlFile(controlFile);
        throw _PublishedHostUnavailableException(lastError);
      }

      // A listening port proves that some host still owns the runtime. Keep
      // its control identity and retry the same host instead of deleting the
      // file and starting a second sidecar that can only lose ownership.
      if (!DateTime.now().isBefore(deadline)) {
        Error.throwWithStackTrace(lastError, StackTrace.current);
      }
      await Future.pause(const Duration(milliseconds: 100));
    }
  }

  Future<_TerminalHostConnection> _launchAndConnect(
    _TerminalHostPaths runtime,
    File controlFile, {
    required bool requireOrchestration,
  }) async {
    if (_disposed || _appQuitInProgress) {
      throw const TerminalHostConnectionClosedException();
    }
    await _failIfIncompatibleHostHoldsRuntime(runtime);
    if (_disposed || _appQuitInProgress) {
      throw const TerminalHostConnectionClosedException();
    }
    final token = _newToken();
    // Masked in logs and crash reports from here on: the token grants full
    // control of the runtime, and a diagnostics bundle is meant to be shared.
    registerLogSecret(token);
    final startupLog = p.join(runtime.runtimeDir.path, 'logs', 'startup.log');
    final logger = Logger('SocketTerminalHostClient');
    logger.info('runtime host startup requested; journal=$startupLog');
    ProcessException? launcherError;
    StackTrace? launcherStackTrace;
    try {
      await _launcher.start(
        runtimeDir: runtime.runtimeDir.path,
        controlFilePath: controlFile.path,
        token: token,
        config: _config,
      );
    } on ProcessException catch (error, stackTrace) {
      // A bootstrap failure does not prove that its runtime host is down.
      // Recover only a published control bearing this launch's token.
      launcherError = error;
      launcherStackTrace = stackTrace;
      logger.warning(
        'runtime host bootstrap failed; checking published control',
        error,
        stackTrace,
      );
    } catch (error, stackTrace) {
      logger.severe('runtime host process launch failed', error, stackTrace);
      rethrow;
    }
    if (_disposed || _appQuitInProgress) {
      throw const TerminalHostConnectionClosedException();
    }
    final deadline = DateTime.now().add(_startupTimeout);
    Object? lastError;
    while (DateTime.now().isBefore(deadline)) {
      if (_disposed || _appQuitInProgress) {
        throw const TerminalHostConnectionClosedException();
      }
      await Future.pause(const Duration(milliseconds: 100));
      if (_disposed || _appQuitInProgress) {
        throw const TerminalHostConnectionClosedException();
      }
      final nextControl = await _readControl(controlFile);
      if (nextControl == null ||
          nextControl.token != token ||
          !_controlSupportsRuntime(nextControl, requireOrchestration)) {
        continue;
      }
      try {
        final connection = await _connectToControl(nextControl, .runtime);
        logger.info(
          launcherError == null
              ? 'runtime host connected successfully'
              : 'runtime host recovered after bootstrap failure',
        );
        return connection;
      } catch (error) {
        lastError = error;
      }
    }
    // Always record the timeout, even when no control file was published.
    // Keep the public exception stable for crash grouping.
    logger.warning('runtime host startup timed out; journal=$startupLog');
    if (lastError case final error?) {
      AppLogger.recordError(
        error,
        .current,
        context: 'SocketTerminalHostClient',
      );
    }
    if (launcherError != null) {
      // Preserve the original error type and stack for reconnect backoff.
      Error.throwWithStackTrace(launcherError, launcherStackTrace!);
    }
    throw TerminalHostStartupException(lastError);
  }

  Future<_TerminalHostConnection> _connectToControl(
    _TerminalHostControl control,
    _HostConnectionRole role,
  ) async {
    final connection = await _openHostConnection(control);
    if (_disposed) {
      connection.dispose();
      throw const TerminalHostConnectionClosedException();
    }
    unawaited(
      connection.done.then(
        (_) => _handleConnectionClosed(connection, null, 'socket_eof'),
        onError: (Object error, StackTrace _) {
          _handleConnectionClosed(connection, error, 'socket_reader_error');
        },
      ),
    );
    // Output frames bypass the JSON path entirely: no line split, no
    // jsonDecode, no base64. That is the whole point of the binary mode.
    connection.outputFrames.listen(
      (frame) => _emitHostEvent(
        frame.sessionId,
        TerminalHostOutputEvent(frame.sessionId, frame.data),
      ),
      onError: (Object _) {},
    );
    connection.decodedOutput.listen(
      (event) => _emitHostEvent(event.sessionId, event),
      onError: (Object _) {},
    );
    final lineSub = connection.lines.listen(
      (line) {
        try {
          _handleLine(connection, line);
        } catch (error) {
          _handleConnectionClosed(connection, error, 'message_dispatch_error');
        }
      },
      onError: (error) =>
          _handleConnectionClosed(connection, error, 'control_stream_error'),
      onDone: () =>
          _handleConnectionClosed(connection, null, 'control_stream_done'),
      cancelOnError: true,
    );
    try {
      connection.write(<String, Object?>{
        'id': 0,
        'type': 'hello',
        'payload': <String, Object?>{
          'protocolVersion': aleraTerminalHostProtocolVersion,
          'token': control.token,
          'clientKind': 'app',
          'supportedTabKinds': const <String>[],
          if (control.supportsBinaryFrames) 'binaryFrames': true,
        },
      });
      await connection.authenticated.timeout(
        _terminalHostConnectTimeout,
        onTimeout: () => throw TimeoutException(
          'Terminal host authentication timed out.',
          _terminalHostConnectTimeout,
        ),
      );
      if (connection.isClosed) {
        throw StateError(
          'Terminal host connection closed during authentication.',
        );
      }
      if (_disposed) {
        throw const TerminalHostConnectionClosedException();
      }
      switch (role) {
        case _HostConnectionRole.terminal:
          _terminalLineSub = lineSub;
          _terminalConnection = connection;
          _terminalConnectionFuture = null;
          if (connection.supportsRuntime) {
            _runtimeConnection = connection;
            _runtimeConnectionFuture = null;
            _runtimeLineSub = lineSub;
          }
        case _HostConnectionRole.runtime:
          _runtimeLineSub = lineSub;
          _runtimeConnection = connection;
          _runtimeConnectionFuture = null;
          if (_terminalConnection == null && connection.supportsRuntime) {
            _terminalConnection = connection;
            _terminalConnectionFuture = null;
            _terminalLineSub = lineSub;
          }
      }
      if (connection.supportsRuntime && !_runtimeEvents.isClosed) {
        _runtimeEvents.add(
          const RuntimeHostEvent(
            aleraRuntimeHostConnectedEvent,
            <String, Object?>{},
          ),
        );
      }
    } catch (_) {
      await lineSub.cancel();
      connection.dispose();
      rethrow;
    }
    return connection;
  }
}
