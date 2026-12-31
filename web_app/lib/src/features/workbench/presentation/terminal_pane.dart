import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/version/application/page_work.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/fonts/web_fonts.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/kept_terminals.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/application/web_terminal_session.dart';
import 'package:alera_web/src/features/workbench/domain/terminal_path.dart';
import 'package:alera_web/src/features/workbench/presentation/terminal_key_bar.dart';
import 'package:alera_web/src/features/workbench/presentation/terminal_model_menu_control.dart';
import 'package:alera_web/src/features/workbench/presentation/terminal_search_bar.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_shortcuts.dart';
import 'package:alera_web/src/features/workbench/presentation/path_drag.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:xterm2/xterm.dart';

class const TerminalPane({
  super.key,
  required final MobileRuntimeClient client,
  required final String runtimeId,
  required final String workspaceId,
  required final String tabId,

  /// Whether this is the pane the user works in. Takes the keyboard when it
  /// becomes that.
  required final bool focused,

  /// False while another page covers the terminal.
  required final bool visible,

  /// Makes this the pane the user works in.
  required final VoidCallback onFocus,

  /// Where its terminal comes from and goes to. Without it, leaving the pane
  /// ends it.
  final KeptTerminals? kept,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<TerminalPane> createState() => TerminalPaneState();
}

class TerminalPaneState extends ConsumerState<TerminalPane> {
  static const _fontSize = 13.0;
  static const _touchScrollLines = 3;

  /// How long a terminal of a phone stays attached below another page. The
  /// same as in the phone app, so a short look elsewhere costs nothing.
  static const _phoneGrace = Duration(seconds: 2);

  late final AppLifecycleListener _lifecycle;
  late WebTerminalSession _session = _open();
  final _view = GlobalKey<TerminalViewState>();
  final _focus = FocusNode();
  final _controller = TerminalController();
  final _scroll = ScrollController();
  bool _searching = false;
  late final void Function() _stopReceiving;
  bool _uploading = false;
  Timer? _releaseTimer;

  /// Whether the terminal let go of the Host below another page.
  bool _released = false;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(onStateChange: (_) => _tellVisible());
    _stopReceiving = ref
        .read(terminalTransferProvider)
        .receive(
          isCurrent: () => widget.focused,
          acceptsPaste: () => _focus.hasFocus,
          onText: (text) => _session.terminal.paste(text),
          onFiles: (files) => unawaited(_attach(files)),
        );
    _tellVisible();
    if (!widget.visible) _releaseSoon();
    // A kept one is ready from the start and will not say so.
    _takeKeyboard();
  }

  @override
  void didUpdateWidget(TerminalPane oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.visible != oldWidget.visible) {
      if (widget.visible) {
        _comeBack();
      } else {
        _releaseSoon();
      }
      _tellVisible();
    }
    if (widget.focused == oldWidget.focused) return;
    if (widget.focused) {
      _takeKeyboard();
    } else {
      // Until the other pane is ready, keys must not end up here.
      _focus.unfocus();
    }
  }

  /// Gives the desktop its width back. A wide window keeps the terminal, whose
  /// width is no hindrance there.
  void _releaseSoon() {
    _releaseTimer?.cancel();
    _releaseTimer = Timer(_phoneGrace, () {
      if (!isPhoneSized(MediaQuery.sizeOf(context))) return;
      // The path of the file still has to be typed into the terminal.
      if (_uploading) return _releaseSoon();
      _released = true;
      _session.release();
    });
  }

  void _comeBack() {
    _releaseTimer?.cancel();
    if (!_released) return;
    _released = false;
    // A failed one says so and waits for Reconnect.
    if (_session.phase.value != .failed) _session.attach().ignore();
  }

  /// A page beside another window is still seen, although it is inactive.
  void _tellVisible() => _session.setVisible(
    widget.visible &&
        switch (WidgetsBinding.instance.lifecycleState) {
          null || .resumed || .inactive => true,
          .hidden || .paused || .detached => false,
        },
  );

  /// Moves the keyboard here unless the user is typing into a text field. On a
  /// phone it would cover half of the terminal, so there a tap asks for it.
  void _takeKeyboard() {
    if (isTouchDevice) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !widget.focused || _session.phase.value != .ready) return;
      final typing =
          FocusManager.instance.primaryFocus?.context
              ?.findAncestorWidgetOfExactType<EditableText>() !=
          null;
      final covered = !(ModalRoute.of(context)?.isCurrent ?? true);
      if (!typing && !covered) _focus.requestFocus();
    });
  }

  /// Text the selection covers, for the clipboard.
  Future<void> _copy() async {
    final selection = _controller.selection;
    if (selection == null) return;
    await Clipboard.setData(
      .new(text: _session.terminal.buffer.getText(selection)),
    );
    _controller.clearSelection();
  }

  void _toggleKeyboard() {
    final view = _view.currentState;
    if (MediaQuery.viewInsetsOf(context).bottom > 0) {
      view?.closeKeyboard();
      _focus.unfocus();
    } else {
      _controller.clearSelection();
      view?.requestKeyboard();
    }
  }

  void search() => setState(() => _searching = true);

  void _closeSearch() {
    setState(() => _searching = false);
    _focus.requestFocus();
  }

  /// Types a path dragged here, leaving Enter to the user.
  void _dropPath(String path) {
    widget.onFocus();
    _session.terminal.paste(pathForTerminal(path));
    _focus.requestFocus();
  }

  /// Uploads the files and types their paths, leaving Enter to the user.
  Future<void> _attach(List<LocalFile> files) async {
    if (_uploading || _session.phase.value != .ready) return;
    final session = _session;
    setState(() => _uploading = true);
    try {
      final text = await ref
          .read(pageWorkProvider)
          .during(uploadForPrompt(widget.client, files));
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
    if (WorkbenchShortcuts.handle(context, event) == .handled) return .handled;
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
    final session =
        widget.kept?.take(widget.tabId) ??
        (WebTerminalSession(
          client: widget.client,
          tabId: widget.tabId,
          work: ref.read(pageWorkProvider),
        )..attach().ignore());
    session.phase.addListener(_takeKeyboard);
    return session;
  }

  @override
  void dispose() {
    _releaseTimer?.cancel();
    _lifecycle.dispose();
    _stopReceiving();
    _focus.dispose();
    _session.phase.removeListener(_takeKeyboard);
    if (widget.kept case final kept?) {
      kept.keep(widget.workspaceId, _session);
    } else {
      _session.dispose();
    }
    _controller.dispose();
    _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final catalog = ref.watch(hostCatalogProvider(widget.runtimeId)).value;
    // The session is only known once it is attached, which rebuilds nothing but
    // the part below that listens to the phase.
    bool isAgentTerminal() =>
        catalog?.agents.any(
          (agent) =>
              agent.workspaceId == widget.workspaceId &&
              agent.tabId == widget.tabId &&
              agent.terminalSessionId == _session.sessionId,
        ) ??
        false;
    return ValueListenableBuilder(
      valueListenable: _session.phase,
      builder: (context, phase, _) => switch (phase) {
        // Mounting the view states its size, which must wait for the replay.
        .attaching => const Center(child: ManagementSpinner.indeterminate()),
        .failed => AleraEmptyState(
          message: context.tr(errorText(_session.error!)),
          action: FilledButton(
            onPressed: () => setState(() {
              _session.dispose();
              _session = _open();
              _tellVisible();
            }),
            child: const Tr('Reconnect'),
          ),
        ),
        .ready => Column(
          children: [
            Expanded(
              child: Stack(
                fit: .expand,
                children: [
                  PathDropArea(
                    onDrop: _dropPath,
                    child: TerminalView(
                      _session.terminal,
                      key: _view,
                      focusNode: _focus,
                      controller: _controller,
                      scrollController: _scroll,
                      onKeyEvent: _onKey,
                      padding: EdgeInsets.fromLTRB(
                        AleraTokens.space8,
                        terminalContentTopPadding(
                          isAgentTerminal: isAgentTerminal(),
                          searching: _searching,
                        ),
                        AleraTokens.space8,
                        AleraTokens.space8,
                      ),
                      touchScrollLinesPerWheelEvent: _touchScrollLines,
                      textStyle: TerminalStyle(
                        fontFamily: isTouchDevice
                            ? phoneTerminalFont
                            : AleraTokens.monoFontFamily,
                        fontFamilyFallback: terminalFontFallback,
                        fontSize: _fontSize,
                      ),
                    ),
                  ),
                  if (_searching)
                    Positioned(
                      top: AleraTokens.space8,
                      left: AleraTokens.space8,
                      right: AleraTokens.space16,
                      child: TerminalSearchBar(
                        terminal: _session.terminal,
                        controller: _controller,
                        scroll: _scroll,
                        onClose: _closeSearch,
                      ),
                    )
                  else if (_session.sessionId case final sessionId?)
                    Positioned(
                      top: AleraTokens.space8,
                      left: AleraTokens.space8,
                      child: TerminalModelMenuControl(
                        client: widget.client,
                        runtimeId: widget.runtimeId,
                        workspaceId: widget.workspaceId,
                        tabId: widget.tabId,
                        sessionId: sessionId,
                      ),
                    ),
                  ValueListenableBuilder(
                    valueListenable: _session.catchingUp,
                    builder: (_, catchingUp, _) => _uploading || catchingUp
                        ? const Align(
                            alignment: .topCenter,
                            child: LinearProgressIndicator(minHeight: 2),
                          )
                        : const SizedBox.shrink(),
                  ),
                ],
              ),
            ),
            if (isTouchDevice)
              TerminalKeyBar(
                controller: _controller,
                onKey: _session.press,
                onPaste: _session.terminal.paste,
                onCopy: _copy,
                onKeyboard: _toggleKeyboard,
              ),
          ],
        ),
      },
    );
  }
}

double terminalContentTopPadding({
  required bool isAgentTerminal,
  required bool searching,
}) => isAgentTerminal && !searching
    ? AleraTokens.space32 + AleraTokens.space8
    : AleraTokens.space8;
