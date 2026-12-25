import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/web_terminal_session.dart';
import 'package:flutter/material.dart';
import 'package:xterm2/xterm.dart';

class const TerminalPane({
  super.key,
  required final MobileTerminalClient client,
  required final String tabId,
}) extends StatefulWidget {
  @override
  State<TerminalPane> createState() => _TerminalPaneState();
}

class _TerminalPaneState extends State<TerminalPane> {
  static const _fontSize = 13.0;

  late WebTerminalSession _session = _open();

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
      .ready => TerminalView(
        _session.terminal,
        autofocus: true,
        padding: const EdgeInsets.all(AleraTokens.space8),
        textStyle: const TerminalStyle(
          fontFamily: AleraTokens.monoFontFamily,
          fontSize: _fontSize,
        ),
      ),
    },
  );
}
