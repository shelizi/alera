import 'package:alera/src/app/localization/alera_localizations.dart';

import 'dart:async';

import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/keyboard/application/keybinding_resolver.dart';
import 'package:alera/src/features/keyboard/presentation/keyboard_command_dispatcher.dart';
import 'package:alera/src/features/keyboard/domain/key_chord.dart';
import 'package:alera/src/features/keyboard/domain/keyboard_action.dart';
import 'package:alera/src/features/workbench/application/terminal_paste_shell_lookup.dart';
import 'package:alera/src/features/workbench/domain/terminal_path_paste.dart';
import 'package:alera/src/features/workbench/presentation/file_drop_hit_test.dart';
import 'package:alera/src/features/workbench/presentation/terminal_composer_drop_target.dart';
import 'package:alera/src/features/workbench/presentation/terminal_composer_workspace_file_opener.dart';
import 'package:alera/src/features/workbench/presentation/terminal_model_menu_control.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera/src/features/workbench/domain/terminal_toolbar_placement.dart';
import 'package:alera/src/features/workbench/presentation/terminal_runtime.dart';
import 'package:alera/src/features/workbench/presentation/terminal_search_controller.dart';
import 'package:alera/src/features/workbench/presentation/terminal_search_overlay.dart';
import 'package:alera/src/features/workbench/presentation/terminal_surface_toolbar.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

part 'terminal_surface_states.dart';

class const TerminalSurface({
  super.key,
  required final TerminalSessionHandle session,
  final bool autofocus = false,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<TerminalSurface> createState() => _TerminalSurfaceState();
}

class _TerminalSurfaceState extends ConsumerState<TerminalSurface> {
  TerminalVisibilityLease? _visibilityLease;
  bool _refreshing = false;
  int _refreshGeneration = 0;
  late bool _composerVisible;

  /// The session for which the Host has no model menu.
  String? _sessionWithoutModels;

  void _modelsAvailable(String session, {required bool available}) {
    final without = available ? null : session;
    if (!mounted || _sessionWithoutModels == without) return;
    setState(() => _sessionWithoutModels = without);
  }

  @override
  void initState() {
    super.initState();
    _visibilityLease = widget.session.acquireVisibility();
    _attachComposer(widget.session);
    _scheduleStart(widget.session);
  }

  @override
  void didUpdateWidget(TerminalSurface oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.session != widget.session) {
      _refreshGeneration += 1;
      _refreshing = false;
      _visibilityLease?.dispose();
      _visibilityLease = widget.session.acquireVisibility();
      _detachComposer(oldWidget.session);
      _attachComposer(widget.session);
      _scheduleStart(widget.session);
    }
  }

  @override
  void dispose() {
    _visibilityLease?.dispose();
    _visibilityLease = null;
    _detachComposer(widget.session);
    super.dispose();
  }

  void _attachComposer(TerminalSessionHandle session) {
    _composerVisible = session.composerController.visible;
    session.composerController.addListener(_handleComposerChanged);
  }

  void _detachComposer(TerminalSessionHandle session) {
    session.composerController.removeListener(_handleComposerChanged);
  }

  void _handleComposerChanged() {
    final visible = widget.session.composerController.visible;
    if (visible == _composerVisible) {
      return;
    }
    _composerVisible = visible;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || widget.session.composerController.visible != visible) {
        return;
      }
      if (visible) {
        widget.session.composerController.focusNode.requestFocus();
      } else {
        widget.session.requestFocus();
      }
    });
  }

  void _scheduleStart(TerminalSessionHandle session) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || widget.session != session) {
        return;
      }
      unawaited(session.ensureStarted());
    });
  }

  Future<void> _refreshTerminal() async {
    if (_refreshing) {
      return;
    }
    final generation = ++_refreshGeneration;
    setState(() => _refreshing = true);
    try {
      await widget.session.refreshRendering();
    } finally {
      if (mounted && generation == _refreshGeneration) {
        setState(() => _refreshing = false);
      }
    }
  }

  /// Intercepts Alera shortcuts before the key reaches the PTY. Returning
  /// `handled` swallows the key; `ignored` lets the terminal/shell receive it.
  KeyEventResult _handleTerminalKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent) {
      return KeyEventResult.ignored;
    }
    final keyboard = ref.read(settingsControllerProvider).keyboard;
    final resolver = KeybindingResolver(settings: keyboard);
    final modifiers = KeyModifierState.fromKeyboard(.instance);
    final resolved = resolver.resolveAction(event, modifiers);
    // Ctrl+I is Tab to a terminal, and the editor assistant is not for it.
    if (resolved == null || resolved.id == KeyboardActionId.editorAssist) {
      return KeyEventResult.ignored;
    }
    // Under terminal-first, defer everything except bindings explicitly marked
    // as safe to intercept while a terminal is focused.
    if (keyboard.terminalPolicy == TerminalShortcutPolicy.terminalFirst &&
        !resolved.allowInTerminal) {
      return KeyEventResult.ignored;
    }
    KeyboardCommandDispatcher(
      ref: ref,
      context: context,
      terminalSession: widget.session,
    ).dispatch(resolved.id);
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    // Keep the surface usable in isolated previews and test harnesses that do
    // not mount the application ProviderScope.
    final hasProviderScope = _hasProviderScope(context);
    final toolbarCorner = hasProviderScope
        ? ref.watch(
            settingsControllerProvider.select(
              (settings) => settings.terminal.toolbarCorner,
            ),
          )
        : TerminalToolbarCorner.topRight;
    return AnimatedBuilder(
      animation: .merge(<Listenable>[
        widget.session,
        widget.session.composerController,
      ]),
      builder: (context, _) => _buildSurface(
        context,
        toolbarCorner: toolbarCorner,
        canPersistToolbarCorner: hasProviderScope,
      ),
    );
  }

  Widget _buildSurface(
    BuildContext context, {
    required TerminalToolbarCorner toolbarCorner,
    required bool canPersistToolbarCorner,
  }) {
    final error = switch (widget.session.errorMessage) {
      final String message when message.trim().isNotEmpty => message,
      _ => null,
    };
    final operation = error == null ? widget.session.operation : null;
    final searchController = widget.session.searchController;
    return DropTarget(
      enable: error == null,
      onDragDone: (details) {
        if (!fileDropReaches(context, details.globalPosition)) return;
        handleTerminalFileDrop(
          session: widget.session,
          paths: details.files.map((file) => file.path),
          globalPosition: details.globalPosition,
          readShell: _readPasteShell,
        );
      },
      child: DragTarget<TerminalPathDragPayload>(
        onWillAcceptWithDetails: (_) => error == null,
        onAcceptWithDetails: (details) {
          unawaited(
            handleTerminalPathDrop(
              session: widget.session,
              paths: details.data.paths,
              readShell: _readPasteShell,
            ),
          );
        },
        builder: (context, _, _) => _buildSurfaceContent(
          context,
          error: error,
          operation: operation,
          searchController: searchController,
          toolbarCorner: toolbarCorner,
          canPersistToolbarCorner: canPersistToolbarCorner,
        ),
      ),
    );
  }

  /// Asked at the drop, because an Agent can start or end at any time.
  Future<TerminalPasteShell?> _readPasteShell() async {
    final sessionId = widget.session.terminalSessionId;
    if (sessionId == null) return null;
    try {
      final reply = await ref
          .read(runtimeHostClientProvider)
          .runtimeRequest('orchestration.terminals')
          .timeout(const Duration(seconds: 2));
      return decodeTerminalPasteShell(reply, sessionId);
    } on Object {
      // The path is still pasted, in the format without a shell.
      return null;
    }
  }

  Widget _buildSurfaceContent(
    BuildContext context, {
    required String? error,
    required TerminalSessionOperation? operation,
    required TerminalSearchController? searchController,
    required TerminalToolbarCorner toolbarCorner,
    required bool canPersistToolbarCorner,
  }) {
    return Column(
      children: <Widget>[
        Expanded(
          child: _buildTerminalViewport(
            context,
            error: error,
            operation: operation,
            searchController: searchController,
            toolbarCorner: toolbarCorner,
            canPersistToolbarCorner: canPersistToolbarCorner,
          ),
        ),
        if (widget.session.composerController.visible)
          buildTerminalComposerForWorkspace(ref, widget.session),
      ],
    );
  }

  Widget _buildTerminalViewport(
    BuildContext context, {
    required String? error,
    required TerminalSessionOperation? operation,
    required TerminalSearchController? searchController,
    required TerminalToolbarCorner toolbarCorner,
    required bool canPersistToolbarCorner,
  }) {
    final toolbarButtonCount = terminalToolbarButtonCount(
      supportsPulse: widget.session.supportsTerminalPulse,
    );
    return LayoutBuilder(
      builder: (context, constraints) {
        return Stack(
          children: <Widget>[
            Positioned.fill(child: _buildTerminalContent(context, error)),
            if (operation != null)
              Positioned.fill(
                child: _TerminalOperationState(operation: operation),
              ),
            if (error == null) _buildRestoreOverlay(),
            TerminalSurfaceToolbar(
              session: widget.session,
              viewportSize: constraints.biggest,
              corner: toolbarCorner,
              refreshing: _refreshing,
              onRefresh: () => unawaited(_refreshTerminal()),
              onCornerChanged: canPersistToolbarCorner
                  ? _persistToolbarCorner
                  : null,
            ),
            if (searchController?.isOpen == true)
              _buildSearchOverlay(
                searchController!,
                toolbarCorner,
                toolbarButtonCount,
              )
            else if (error == null &&
                widget.session.isRunning &&
                widget.session.terminalSessionId != null &&
                _hasProviderScope(context))
              Positioned(
                top: AleraTokens.space4,
                left: toolbarCorner.isLeft ? null : AleraTokens.space4,
                right: toolbarCorner.isLeft ? AleraTokens.space4 : null,
                child: TerminalModelMenuControl(
                  workspaceId: widget.session.workspaceId,
                  tabId: widget.session.tabId,
                  sessionId: widget.session.terminalSessionId!,
                  onAvailable: _modelsAvailable,
                ),
              ),
          ],
        );
      },
    );
  }

  Widget _buildTerminalContent(BuildContext context, String? error) {
    if (error != null) {
      return _TerminalErrorState(
        message: error,
        onReconnect: widget.session.reconnect,
        onRestart: widget.session.canRestart
            ? () => _confirmRestart(context)
            : null,
      );
    }
    final view = widget.session.buildView(
      autofocus: widget.autofocus,
      onKeyEvent: _handleTerminalKey,
    );
    return DecoratedBox(
      decoration: const BoxDecoration(color: AleraTokens.bg),
      child: _hasProviderScope(context)
          ? TerminalModelInset(
              sessionId: widget.session.isRunning
                  ? widget.session.terminalSessionId
                  : null,
              available:
                  _sessionWithoutModels != widget.session.terminalSessionId,
              child: view,
            )
          : view,
    );
  }

  Widget _buildRestoreOverlay() {
    // Restoring an evicted terminal replays its whole scrollback over several
    // frames, so cover the area until the history is back.
    return Positioned.fill(
      child: ValueListenableBuilder<TerminalRestoreProgress?>(
        valueListenable: widget.session.restoreProgress,
        builder: (context, progress, _) {
          if (progress == null) {
            return const SizedBox.shrink();
          }
          return _TerminalRestoreState(progress: progress);
        },
      ),
    );
  }

  Widget _buildSearchOverlay(
    TerminalSearchController searchController,
    TerminalToolbarCorner toolbarCorner,
    int toolbarButtonCount,
  ) {
    final layout = terminalSearchOverlayLayout(
      toolbarCorner: toolbarCorner,
      toolbarButtonCount: toolbarButtonCount,
    );
    return Positioned(
      top: AleraTokens.space4,
      left: layout.left,
      right: layout.right,
      child: Align(
        alignment: layout.alignLeft ? Alignment.topLeft : Alignment.topRight,
        child: ConstrainedBox(
          constraints: const BoxConstraints(
            maxWidth: AleraTokens.dialogWideWidth,
          ),
          child: TerminalSearchOverlay(
            controller: searchController,
            onClose: _closeSearch,
          ),
        ),
      ),
    );
  }

  void _persistToolbarCorner(TerminalToolbarCorner corner) {
    final terminal = ref.read(settingsControllerProvider).terminal;
    if (terminal.toolbarCorner == corner) {
      return;
    }
    unawaited(
      ref
          .read(settingsControllerProvider.notifier)
          .updateTerminal(
            (terminal) => terminal.copyWith(toolbarCorner: corner),
          ),
    );
  }

  void _closeSearch() {
    widget.session.closeSearch();
    widget.session.requestFocus();
  }

  bool _hasProviderScope(BuildContext context) {
    try {
      ProviderScope.containerOf(context, listen: false);
      return true;
    } on StateError {
      return false;
    }
  }

  Future<void> _confirmRestart(BuildContext context) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) {
        return AlertDialog(
          title: Text(context.tr('Restart Terminal?')),
          content: const Text(
            'This will stop the current process tree and start a new shell. Terminal history will be preserved.',
          ),
          actions: <Widget>[
            TextButton(
              onPressed: () => Navigator.of(dialogContext).pop(false),
              child: Text(context.tr('Cancel')),
            ),
            FilledButton(
              onPressed: () => Navigator.of(dialogContext).pop(true),
              child: Text(context.tr('Restart Terminal')),
            ),
          ],
        );
      },
    );
    if (confirmed == true) {
      await widget.session.restart();
    }
  }
}
