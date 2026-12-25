import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/application/web_terminal_session.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:xterm2/xterm.dart';

class const TerminalPane({
  super.key,
  required final MobileRuntimeClient client,
  required final String tabId,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<TerminalPane> createState() => _TerminalPaneState();
}

class _TerminalPaneState extends ConsumerState<TerminalPane> {
  static const _fontSize = 13.0;

  late WebTerminalSession _session = _open();
  final _focus = FocusNode();
  late final void Function() _stopReceiving;
  bool _uploading = false;

  @override
  void initState() {
    super.initState();
    _stopReceiving = ref
        .read(terminalTransferProvider)
        .receive(
          acceptsPaste: () => _focus.hasFocus,
          onText: (text) => _session.terminal.paste(text),
          onFiles: (files) => unawaited(_attach(files)),
        );
  }

  /// Uploads the files and types their paths, leaving Enter to the user.
  Future<void> _attach(List<LocalFile> files) async {
    if (_uploading || _session.phase.value != .ready) return;
    final session = _session;
    setState(() => _uploading = true);
    try {
      final text = await uploadForPrompt(widget.client, files);
      if (!mounted) return;
      if (!identical(session, _session)) {
        throw StateError('The terminal was reconnected. Attach again.');
      }
      session.terminal.paste(text);
      _focus.requestFocus();
    } on Object catch (error) {
      if (mounted) showError(context, error);
    } finally {
      if (mounted) setState(() => _uploading = false);
    }
  }

  /// Leaves the paste shortcut to the browser. Its paste event carries files
  /// and, unlike reading the clipboard, needs no permission.
  KeyEventResult _onKey(FocusNode _, KeyEvent event) {
    final keys = HardwareKeyboard.instance;
    final paste =
        event is! KeyUpEvent &&
        event.logicalKey == LogicalKeyboardKey.keyV &&
        !keys.isAltPressed &&
        (defaultTargetPlatform == TargetPlatform.macOS
            ? keys.isMetaPressed
            : keys.isControlPressed);
    return paste ? .skipRemainingHandlers : .ignored;
  }

  WebTerminalSession _open() {
    final session = WebTerminalSession(
      client: widget.client,
      tabId: widget.tabId,
    );
    unawaited(session.attach());
    return session;
  }

  @override
  void dispose() {
    _stopReceiving();
    _focus.dispose();
    _session.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: _session.phase,
    builder: (context, phase, _) => switch (phase) {
      // Mounting the view states its size, which must wait for the replay.
      .attaching => const Center(child: CircularProgressIndicator()),
      .failed => AleraEmptyState(
        message: '${_session.error}',
        action: FilledButton(
          onPressed: () => setState(() {
            _session.dispose();
            _session = _open();
          }),
          child: const Text('Reconnect'),
        ),
      ),
      .ready => Stack(
        fit: .expand,
        children: [
          TerminalView(
            _session.terminal,
            focusNode: _focus,
            autofocus: true,
            onKeyEvent: _onKey,
            padding: const EdgeInsets.all(AleraTokens.space8),
            textStyle: const TerminalStyle(
              fontFamily: AleraTokens.monoFontFamily,
              fontSize: _fontSize,
            ),
          ),
          if (_uploading)
            const Align(
              alignment: .topCenter,
              child: LinearProgressIndicator(minHeight: 2),
            ),
        ],
      ),
    },
  );
}
