import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';
import 'dart:convert';
import 'dart:typed_data' show BytesBuilder;

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_controller.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_state.dart';
import 'package:alera_mobile/src/features/terminal/application/mobile_terminal_display_controller.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_terminal_display_prefs.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_display_screen.dart';
import 'package:alera_mobile/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_accessory_layout_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_input_mode_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_session_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_tab_session.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_accessory_key.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_terminal_scrollback.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_terminal_restore_worker.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_lazy_terminal.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_terminal_output_search.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_output_search_screen.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_input_mode.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_compose_draft.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_shortcut_palette.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_restore_progress.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_snapshot_decoder.dart';
import 'package:alera_mobile/src/features/runtime/domain/terminal_snapshot_bytes.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_terminal_line_history.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_replay_safety_scanner.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_accessory_bar.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_compose_bar.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_model_menu_control.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_replay_cache.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tab_swipe_region.dart';
import 'package:alera_mobile/src/features/workbench/application/prompt_attachment_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/infra/prompt_image_picker.dart';
import 'package:alera_mobile/src/features/workbench/presentation/prompt_attachment_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_output_batcher.dart';
import 'package:logging/logging.dart';
import 'package:xterm2/xterm.dart';

part 'terminal_attachment_actions.dart';
part 'terminal_tab_state_widgets.dart';

/// One terminal tab filling the available space, with the quick-key bar and
/// the compose/direct input modes stacked above the keyboard.
class const TerminalTabView({
  super.key,
  required final String hostId,
  required final String workspaceId,
  required final String tabId,
  final String? expectedSessionId,
  final bool deferAttachment = false,
  final bool active = true,
  final VoidCallback? onEvictWarm,
  final ValueChanged<int>? onSwipeTab,
  final MobileTerminalReplayCache? replayCache,
  final Object? replayCacheKey,
  final TextEditingValue? initialDraft,
  final ValueChanged<TextEditingValue>? onDraftChanged,
  final TerminalComposeDraft? draftModel,

  /// The way to the management chat, as a line of its own or inside one.
  final Widget Function({required bool bar})? chatEntrance,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<TerminalTabView> createState() => _TerminalTabViewState();
}

class _TerminalTabViewState extends ConsumerState<TerminalTabView> {
  final GlobalKey<_TerminalSurfaceState> _surfaceKey =
      GlobalKey<_TerminalSurfaceState>();
  bool _refreshing = false;
  // Latches once the tab has attached, so a reconnect keeps the input bars
  // that a first start has not earned yet.
  bool _hadSession = false;
  // Preserve the latest draft even if switching to Direct Input temporarily
  // unmounts the composer before the workspace itself rebuilds.
  late final _localDraft = TerminalComposeDraft(widget.initialDraft);
  TerminalComposeDraft? _replacementDraft;
  TerminalTabSession? _draftAttachment;
  String? _draftSessionId;
  TerminalComposeDraft get _activeDraft =>
      _replacementDraft ?? widget.draftModel ?? _localDraft;

  void _bindDraft(TerminalTabSession attachment) {
    if (identical(_draftAttachment, attachment)) return;
    final previous = _draftSessionId;
    final matchesExpected =
        widget.expectedSessionId == null ||
        widget.expectedSessionId == attachment.sessionId;
    if (attachment.created ||
        !matchesExpected ||
        (previous != null && previous != attachment.sessionId)) {
      _replacementDraft = TerminalComposeDraft();
    }
    _draftAttachment = attachment;
    _draftSessionId = attachment.sessionId;
    if (matchesExpected) widget.onDraftChanged?.call(_activeDraft.value);
  }

  bool _paletteOpen = false;
  bool _reading = false;

  /// The session for which the Host has no model menu.
  String? _sessionWithoutModels;

  void _modelsAvailable(String session, {required bool available}) {
    final without = available ? null : session;
    if (!mounted || _sessionWithoutModels == without) return;
    setState(() => _sessionWithoutModels = without);
  }

  void _toggleReading() {
    if (!mounted) return;
    if (!_reading &&
        ref
                .read(
                  mobileAiDictationControllerProvider(
                    widget.hostId,
                    'terminal-${widget.tabId}',
                  ),
                )
                .stage !=
            MobileAiDictationStage.idle) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(
          content: MobileText(
            'Finish reviewing the recording before reading mode',
          ),
        ),
      );
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() => _reading = !_reading);
  }

  void _draftChanged(TextEditingValue value) {
    if (widget.expectedSessionId == null ||
        widget.expectedSessionId == _draftSessionId) {
      widget.onDraftChanged?.call(value);
    }
  }

  @override
  Widget build(BuildContext context) {
    final inputMode = ref.watch(
      terminalInputModeControllerProvider(widget.tabId),
    );
    // Do not even initialize the session provider for an intermediate swipe
    // target. The cached preview has no live terminal, lease or input controls.
    final chatEntrance = widget.active ? widget.chatEntrance : null;
    if (widget.deferAttachment) {
      return Column(
        children: [
          Expanded(child: _loadingSurface(null, inputMode, pendingSwipe: true)),
          ?chatEntrance?.call(bar: true),
        ],
      );
    }
    final session = ref.watch(
      terminalSessionControllerProvider(widget.hostId, widget.tabId),
    );
    if (!widget.active &&
        (session is! AsyncData<TerminalTabSession> ||
            !session.requireValue.running ||
            session.requireValue.sessionId != widget.expectedSessionId)) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && !widget.active) widget.onEvictWarm?.call();
      });
    }
    final accessoryKeys =
        ref
            .watch(terminalAccessoryLayoutControllerProvider)
            .value
            ?.visibleKeys() ??
        const <TerminalAccessoryKey>[];
    final notifier = ref.read(
      terminalSessionControllerProvider(widget.hostId, widget.tabId).notifier,
    );
    notifier.setViewActive(widget.active);
    final canSend =
        widget.active && notifier.inputAttachmentRevision != null && !_reading;
    final display =
        ref.watch(mobileTerminalDisplayControllerProvider).value ??
        MobileTerminalDisplayPrefs.defaults;
    if (session is AsyncData<TerminalTabSession>) {
      _hadSession = true;
      _bindDraft(session.requireValue);
    }
    // Only the emulator swaps with the session state. The input bars below it
    // stay mounted across a reconnect or a restore, because rebuilding them
    // throws away the composed text and disposes the controller an in-flight
    // attachment pick is waiting to write into.
    final connection = ref.watch(terminalClientProvider(widget.hostId));
    final liveClient =
        connection is AsyncData<MobileTerminalClient> && !connection.isLoading
        ? connection.value
        : null;
    final surface = switch (session) {
      AsyncData(value: final tabSession) => _TerminalSurface(
        key: _surfaceKey,
        session: tabSession,
        tabId: widget.replayCacheKey ?? widget.tabId,
        replayCache: widget.replayCache,
        // The output stream ends when the socket dies in the background.
        // Keep the last frame up until the replacement connection is bound.
        holdDisconnectedBanner: !identical(tabSession.replaySource, liveClient),
        inputMode: inputMode,
        reading: _reading,
        topInset:
            !_reading &&
                _sessionWithoutModels != tabSession.sessionId &&
                watchAgentTerminal(
                  ref,
                  hostId: widget.hostId,
                  workspaceId: widget.workspaceId,
                  tabId: widget.tabId,
                  sessionId: tabSession.sessionId,
                )
            ? terminalModelInset
            : 0,
        active: widget.active,
        onEvictWarm: widget.onEvictWarm,
        display: display,
        onInput: (data) => notifier.write(utf8.encode(data)),
        onViewportResize: notifier.resize,
        onReconnect: notifier.reconnect,
        onSwipeTab: widget.onSwipeTab,
        decodeSnapshot: ref.watch(terminalSnapshotDecoderProvider),
        restoreWorker: ref.watch(mobileTerminalRestoreWorkerProvider),
      ),
      AsyncError(:final error) => _SessionError(
        error: error,
        onReconnect: notifier.reconnect,
        onRestart: notifier.supportsRestart
            ? () => _confirmRestart(context, notifier)
            : null,
      ),
      AsyncLoading(:final progress) => _loadingSurface(progress, inputMode),
    };
    Widget accessoryBar({bool showExpand = false, VoidCallback? expand}) =>
        TerminalAccessoryBar(
          keys: accessoryKeys,
          enabled: canSend,
          showExpandComposer: showExpand,
          onExpandComposer: expand,
          onMoreKeys: () => _openShortcutPalette(notifier),
          onKey: (bytes) => unawaited(_writeQuickKey(notifier, bytes)),
          onAction: (action) => switch (action) {
            TerminalAccessoryAction.paste => _pasteClipboard(notifier),
          },
          trailing: _reading ? null : chatEntrance?.call(bar: false),
        );
    final inputModeButton = AleraIconButton(
      tooltip: mobileText(
        context,
        inputMode == TerminalInputMode.compose
            ? 'Switch To Direct Input'
            : 'Switch To Compose Input',
      ),
      icon: inputMode == TerminalInputMode.compose
          ? Icons.keyboard_alt_outlined
          : Icons.bolt,
      backgroundColor: inputMode == TerminalInputMode.direct
          ? AleraTokens.accentSubtle
          : AleraTokens.surfaceElevated,
      borderColor: AleraTokens.borderSubtle,
      onPressed: ref
          .read(terminalInputModeControllerProvider(widget.tabId).notifier)
          .toggle,
    );
    // Terminal-level controls stack in one corner rail rather than sitting in
    // the key strip, which belongs to what gets typed. A keyboard in landscape
    // leaves little of the Terminal, and the bars below stay free of them.
    Widget rail(BuildContext context, BoxConstraints area) {
      const button = 40.0 + AleraTokens.spaceXs;
      if (area.maxHeight < button) return const SizedBox.shrink();
      final low = area.maxHeight < button * 2;
      return Align(
        alignment: Alignment.topRight,
        child: Padding(
          padding: const EdgeInsets.all(AleraTokens.spaceXs),
          child: Row(
            mainAxisSize: .min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (!_reading && low) ...[
                inputModeButton,
                const SizedBox(width: AleraTokens.spaceXs),
              ],
              if (session is AsyncData<TerminalTabSession>) ...[
                AleraIconButton(
                  tooltip: mobileText(context, 'Search Terminal'),
                  icon: Icons.search,
                  backgroundColor: AleraTokens.surfaceElevated,
                  borderColor: AleraTokens.borderSubtle,
                  onPressed: () =>
                      unawaited(_surfaceKey.currentState?.openOutputSearch()),
                ),
                const SizedBox(width: AleraTokens.spaceXs),
                if (!_reading) ...[
                  AleraIconButton(
                    tooltip: mobileText(context, 'Enter reading mode'),
                    icon: Icons.open_in_full,
                    backgroundColor: AleraTokens.surfaceElevated,
                    borderColor: AleraTokens.borderSubtle,
                    onPressed: _toggleReading,
                  ),
                  const SizedBox(width: AleraTokens.spaceXs),
                ],
              ],
              Column(
                children: <Widget>[
                  AleraIconButton(
                    tooltip: mobileText(
                      context,
                      _refreshing ? 'Refreshing Terminal' : 'Refresh Terminal',
                    ),
                    icon: _refreshing ? AleraIcons.loading : AleraIcons.refresh,
                    backgroundColor: AleraTokens.surfaceElevated,
                    borderColor: AleraTokens.borderSubtle,
                    onPressed: _refreshing ? null : _refreshTerminal,
                  ),
                  if (!_reading && !low) ...[
                    const SizedBox(height: AleraTokens.spaceXs),
                    inputModeButton,
                  ],
                ],
              ),
            ],
          ),
        ),
      );
    }

    return Column(
      children: <Widget>[
        Expanded(
          child: Stack(
            fit: .expand,
            children: [
              surface,
              if (!_reading && session is AsyncData<TerminalTabSession>)
                Positioned(
                  top: AleraTokens.spaceXs,
                  left: AleraTokens.spaceXs,
                  child: TerminalModelMenuControl(
                    hostId: widget.hostId,
                    workspaceId: widget.workspaceId,
                    tabId: widget.tabId,
                    sessionId: session.requireValue.sessionId,
                    onAvailable: _modelsAvailable,
                  ),
                ),
              Positioned.fill(child: LayoutBuilder(builder: rail)),
            ],
          ),
        ),
        if (!_hadSession) ?chatEntrance?.call(bar: true),
        // A first start has nothing to compose against yet; only a tab that
        // has already attached keeps its bars through the loading state.
        if (_hadSession) ...<Widget>[
          if (inputMode == TerminalInputMode.direct)
            Visibility(
              visible: !_reading,
              maintainState: true,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [const _DirectModeBanner(), accessoryBar()],
              ),
            ),
          if (inputMode == TerminalInputMode.compose)
            Visibility(
              visible: !_reading,
              maintainState: true,
              child: TerminalComposeBar(
                key: ObjectKey(_activeDraft),
                hostId: widget.hostId,
                tabId: widget.tabId,
                draftModel: _activeDraft,
                canSend: canSend,
                accessoryBuilder: (expand) =>
                    accessoryBar(showExpand: true, expand: expand),
                onDraftChanged: _draftChanged,
                onSend: notifier.sendComposedText,
                onPickAttachments: widget.active && _canAttach
                    ? _pickAttachments
                    : null,
              ),
            ),
          if (_reading)
            Material(
              color: Theme.of(context).colorScheme.surfaceContainerLow,
              child: Padding(
                padding: const EdgeInsets.fromLTRB(12, 2, 8, 2),
                child: Row(
                  children: [
                    const Icon(Icons.visibility_outlined, size: 18),
                    const SizedBox(width: 8),
                    const Expanded(
                      child: MobileText(
                        'Reading mode',
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    IconButton(
                      tooltip: mobileText(context, 'Terminal display settings'),
                      icon: const Icon(Icons.text_fields),
                      onPressed: _openDisplaySettings,
                    ),
                    TextButton(
                      onPressed: _toggleReading,
                      child: const MobileText('Exit'),
                    ),
                    ?chatEntrance?.call(bar: false),
                  ],
                ),
              ),
            ),
        ],
      ],
    );
  }

  Future<void> _openDisplaySettings() async {
    if (!mounted || ModalRoute.of(context)?.isCurrent != true) return;
    FocusManager.instance.primaryFocus?.unfocus();
    await Navigator.of(context).push<void>(
      MaterialPageRoute(builder: (_) => const MobileTerminalDisplayScreen()),
    );
  }

  Widget _loadingSurface(
    num? progress,
    TerminalInputMode inputMode, {
    bool pendingSwipe = false,
  }) {
    final fallback = _SessionLoading(
      operation: pendingSwipe
          ? _TerminalLoadingOperation.selecting
          : switch (progress) {
              0.25 => _TerminalLoadingOperation.reconnecting,
              0.75 => _TerminalLoadingOperation.restarting,
              _ => _TerminalLoadingOperation.starting,
            },
    );
    // Swiping must work on cold tabs as well as cache hits, including while
    // their Host request is in flight. Recovery of an existing live view is
    // left alone, and direct input mode keeps its existing gesture policy.
    Widget withSwipe(Widget child) {
      final swipe = widget.onSwipeTab;
      return swipe != null && inputMode == TerminalInputMode.compose
          ? WorkspaceTabSwipeRegion(onSwitch: swipe, child: child)
          : child;
    }

    final cache = widget.replayCache;
    if (_hadSession || progress != null) return fallback;
    if (cache == null) return withSwipe(fallback);
    final client = ref.watch(terminalClientProvider(widget.hostId));
    if (client is! AsyncData) return withSwipe(fallback);

    return ListenableBuilder(
      listenable: cache,
      builder: (context, _) {
        final preview = cache.previewText(
          tabId: widget.replayCacheKey ?? widget.tabId,
          source: client.value,
          sessionId: widget.expectedSessionId,
        );
        return withSwipe(
          preview == null
              ? fallback
              : _CachedTerminalPreview(
                  text: preview,
                  pendingSwipe: pendingSwipe,
                ),
        );
      },
    );
  }

  Future<void> _writeQuickKey(
    TerminalSessionController notifier,
    List<int> bytes,
  ) async {
    final revision = notifier.inputAttachmentRevision;
    if (revision == null) return;
    try {
      await notifier.writeShortcut(bytes, revision: revision);
    } on Object {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: MobileText('Terminal key not confirmed')),
        );
      }
    }
  }

  Future<void> _openShortcutPalette(TerminalSessionController notifier) async {
    final revision = notifier.inputAttachmentRevision;
    if (_paletteOpen || revision == null) return;
    _paletteOpen = true;
    FocusManager.instance.primaryFocus?.unfocus();
    try {
      final key = await showTerminalShortcutPalette(context);
      if (key == null ||
          !mounted ||
          ModalRoute.of(context)?.isCurrent != true) {
        return;
      }
      await notifier.writeShortcut(key.bytes, revision: revision);
    } on Object {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText(
              'Shortcut not confirmed. Review the terminal before retrying.',
            ),
          ),
        );
      }
    } finally {
      _paletteOpen = false;
    }
  }

  Future<void> _pasteClipboard(TerminalSessionController notifier) async {
    final revision = notifier.inputAttachmentRevision;
    if (revision == null) return;
    try {
      final data = await Clipboard.getData(Clipboard.kTextPlain);
      if (!mounted || notifier.inputAttachmentRevision != revision) return;
      final text = data?.text;
      if (text == null || text.isEmpty) {
        if (mounted) {
          ScaffoldMessenger.of(context).showSnackBar(
            const SnackBar(content: MobileText('Clipboard has no text')),
          );
        }
        return;
      }
      await notifier.pasteText(text);
    } catch (error, stackTrace) {
      Logger('TerminalTabView')
          .warning('terminal clipboard paste failed', error, stackTrace);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: MobileText('Could not paste clipboard')),
        );
      }
    }
  }

  Future<void> _refreshTerminal() async {
    if (_refreshing) {
      return;
    }
    setState(() => _refreshing = true);
    try {
      await _surfaceKey.currentState?.refreshRendering();
    } finally {
      if (mounted) {
        setState(() => _refreshing = false);
      }
    }
  }

  Future<void> _confirmRestart(
    BuildContext context,
    TerminalSessionController notifier,
  ) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) {
        return AlertDialog(
          title: const MobileText('Restart Terminal?'),
          content: const MobileText(
            'This will stop the current process tree and start a new shell. Terminal history will be preserved.',
          ),
          actions: <Widget>[
            TextButton(
              onPressed: () => Navigator.of(dialogContext).pop(false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.of(dialogContext).pop(true),
              child: const MobileText('Restart Terminal'),
            ),
          ],
        );
      },
    );
    if (confirmed == true) {
      await notifier.restartTerminal();
    }
  }
}

class const _TerminalSurface({
  super.key,
  required final TerminalTabSession session,
  required final Object tabId,
  final MobileTerminalReplayCache? replayCache,
  required final TerminalInputMode inputMode,
  required final bool reading,
  required final double topInset,
  required final bool active,
  final VoidCallback? onEvictWarm,
  required final MobileTerminalDisplayPrefs display,
  required final ValueChanged<String> onInput,
  required final void Function(int cols, int rows) onViewportResize,
  required final Future<void> Function() onReconnect,
  required final TerminalSnapshotDecoder decodeSnapshot,
  required final MobileTerminalRestoreWorker restoreWorker,
  final ValueChanged<int>? onSwipeTab,
  final bool holdDisconnectedBanner = false,
}) extends StatefulWidget {
  @override
  State<_TerminalSurface> createState() => _TerminalSurfaceState();
}

class _TerminalSurfaceState extends State<_TerminalSurface> {
  late Terminal _terminal;
  final TerminalController _controller = TerminalController();
  GlobalKey<TerminalViewState> _terminalViewKey =
      GlobalKey<TerminalViewState>();
  MobileTerminalOutputHit? _locatedHit;
  bool _searchOpen = false;
  late final ScrollController _scrollController = ScrollController(
    keepScrollOffset: false,
    onAttach: _onScrollAttach,
    onDetach: _onScrollDetach,
  );
  Terminal? _scrollOwner;
  MobileTerminalScrollAnchor? _detachedScrollAnchor;
  MobileTerminalScrollAnchor? _pendingScrollAnchor;
  bool _historyLoadScheduled = false;
  int _historyLoadEpoch = 0;
  final _warmBudgetClock = Stopwatch();
  bool _warmEvictionScheduled = false;

  void _onScrollAttach(ScrollPosition position) {
    final owner = _terminal;
    _scrollOwner = owner;
    position.addListener(_scheduleEarlierHistory);
    position.isScrollingNotifier.addListener(_scheduleEarlierHistory);
    final anchor = _pendingScrollAnchor;
    _pendingScrollAnchor = null;
    if (anchor == null || widget.inputMode == TerminalInputMode.direct) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted ||
          !identical(owner, _terminal) ||
          !_scrollController.positions.contains(position) ||
          !position.hasContentDimensions ||
          position.isScrollingNotifier.value) {
        return;
      }
      final offset = anchor.resolve(
        owner,
        position.maxScrollExtent,
        position.viewportDimension,
      );
      if (offset != null) position.jumpTo(offset);
    });
  }

  MobileTerminalScrollAnchor? _captureScroll(ScrollPosition position) {
    if (!identical(_scrollOwner, _terminal) ||
        !position.hasContentDimensions ||
        _batcher?.debugRestoring == true) {
      return null;
    }
    return MobileTerminalScrollAnchor.capture(
      _terminal,
      position.pixels,
      position.maxScrollExtent,
      position.viewportDimension,
    );
  }

  void _onScrollDetach(ScrollPosition position) {
    position.removeListener(_scheduleEarlierHistory);
    position.isScrollingNotifier.removeListener(_scheduleEarlierHistory);
    if (identical(_scrollOwner, _terminal)) {
      _detachedScrollAnchor = _captureScroll(position);
      _scrollOwner = null;
    }
  }

  void _scheduleEarlierHistory() {
    if (!mounted ||
        !widget.active ||
        _historyLoadScheduled ||
        _searchOpen ||
        _terminal is! MobileLazyTerminal ||
        !(_terminal as MobileLazyTerminal).hasDeferredHistory ||
        _scrollController.positions.length != 1) {
      return;
    }
    final position = _scrollController.position;
    final owner = _terminal as MobileLazyTerminal;
    final render = _terminalViewKey.currentState?.renderTerminal;
    // Avoid interrupting a drag/fling or selection. Prefetch when a reader
    // settles near the upper edge, not while following the live tail.
    if (!position.hasContentDimensions ||
        position.isScrollingNotifier.value ||
        position.extentAfter <= 8 ||
        owner.isUsingAltBuffer ||
        owner.synchronizedUpdateMode ||
        _controller.selection != null ||
        render == null ||
        render.lineHeight <= 0 ||
        position.pixels > render.lineHeight * 80) {
      return;
    }
    _historyLoadScheduled = true;
    final generation = ++_historyLoadEpoch;
    void finish() {
      if (generation == _historyLoadEpoch) _historyLoadScheduled = false;
    }

    WidgetsBinding.instance.addPostFrameCallback((_) async {
      if (!mounted ||
          !widget.active ||
          _searchOpen ||
          generation != _historyLoadEpoch ||
          !identical(owner, _terminal) ||
          !_scrollController.positions.contains(position) ||
          !position.hasContentDimensions ||
          position.isScrollingNotifier.value ||
          owner.isUsingAltBuffer ||
          _controller.selection != null ||
          position.extentAfter <= 8) {
        finish();
        return;
      }
      MobileRemoteTerminalPage? remotePage;
      if (owner.hasRemoteHistory) {
        try {
          remotePage = await owner.fetchRemoteEarlier();
        } on Object {
          finish();
          if (mounted && identical(owner, _terminal)) {
            ScaffoldMessenger.of(context).showSnackBar(
              const SnackBar(
                content: MobileText(
                  'Could not load earlier terminal history. Scroll to retry.',
                ),
              ),
            );
          }
          return;
        }
        if (!mounted ||
            _searchOpen ||
            generation != _historyLoadEpoch ||
            !identical(owner, _terminal) ||
            !_scrollController.positions.contains(position) ||
            !position.hasContentDimensions ||
            position.isScrollingNotifier.value ||
            owner.isUsingAltBuffer ||
            owner.synchronizedUpdateMode ||
            _controller.selection != null ||
            position.extentAfter <= 8 ||
            position.pixels > render.lineHeight * 80 ||
            remotePage == null) {
          finish();
          return;
        }
      }
      final anchor = _captureScroll(position);
      // Moving already parsed cells does not change the recorded byte proof.
      // Preserve the candidate just as we do for verified PTY writes.
      int added;
      _writingVerifiedOutput = true;
      try {
        added = remotePage == null
            ? owner.loadEarlier()
            : owner.applyRemoteEarlier(remotePage);
      } on Object {
        finish();
        if (mounted && identical(owner, _terminal)) {
          ScaffoldMessenger.of(context).showSnackBar(
            const SnackBar(
              content: MobileText(
                'Earlier terminal history could not be restored.',
              ),
            ),
          );
        }
        return;
      } finally {
        _writingVerifiedOutput = false;
      }
      if (added == 0) {
        finish();
        return;
      }
      // Wait for the extent to grow, then resolve the same physical line,
      // not an estimated character or byte offset.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        finish();
        if (!mounted ||
            generation != _historyLoadEpoch ||
            !identical(owner, _terminal) ||
            !_scrollController.positions.contains(position) ||
            !position.hasContentDimensions ||
            position.isScrollingNotifier.value) {
          return;
        }
        final target = anchor?.resolve(
          owner,
          position.maxScrollExtent,
          position.viewportDimension,
        );
        if (target != null) position.jumpTo(target);
        _scheduleEarlierHistory();
      });
      WidgetsBinding.instance.ensureVisualUpdate();
    });
    // Scroll-end notifications need not otherwise schedule another frame.
    WidgetsBinding.instance.ensureVisualUpdate();
  }

  final FocusNode _focusNode = FocusNode(debugLabel: 'MobileTerminal');
  final ValueNotifier<TerminalRestoreProgress?> _restoreProgress =
      ValueNotifier<TerminalRestoreProgress?>(null);
  TerminalOutputBatcher? _batcher;
  StreamSubscription<MobileTerminalOutputEvent>? _outputSub;
  ByteConversionSink? _utf8Input;
  bool _decodingSnapshot = false;
  int _outputEpoch = 0;
  bool _outputEnded = false;
  int _viewGeneration = 0;
  (int, int)? _suppressedViewportSize;
  MobileTerminalReplayEntry? _replayCandidate;
  // Bytes owned by the in-flight large worker. Retain only while the
  // complete prefix and the queued live suffix remain independently safe.
  TerminalSnapshotBytes? _pendingLargeReplay;
  TerminalReplaySafetyScanner? _replayScanner;
  final BytesBuilder _liveReplayBytes = BytesBuilder();
  int? _replayCacheGeneration;
  bool _writingVerifiedOutput = false;

  @override
  void initState() {
    super.initState();
    _bindSession(widget.session, notify: false);
    _applyReadingInputPolicy();
  }

  @override
  void didUpdateWidget(_TerminalSurface oldWidget) {
    super.didUpdateWidget(oldWidget);
    // The session id is stable across re-attaches, so this State survives a
    // reconnect that hands down a new session over a new client. Without
    // rebinding, the subscription stays on the previous client's closed stream
    // and the terminal freezes on whatever it had drawn.
    if (!identical(oldWidget.session, widget.session)) {
      _bindSession(widget.session, notify: true);
    }
    if (oldWidget.reading != widget.reading ||
        oldWidget.active != widget.active) {
      _applyReadingInputPolicy();
    }
    if (oldWidget.active && !widget.active) {
      _historyLoadEpoch++;
      _historyLoadScheduled = false;
      _checkWarmBudget(force: true);
    } else if (widget.active) {
      _warmBudgetClock.stop();
      _warmBudgetClock.reset();
    }
  }

  void _applyReadingInputPolicy() {
    _focusNode.canRequestFocus = widget.active && !widget.reading;
    _controller.setSuspendPointerInput(!widget.active);
    // Reading mode blocks taps and keyboard input while keeping wheel scroll
    // routing active so alternate-screen TUIs can still scroll their history.
    _controller.setPointerInputs(
      widget.reading
          ? const PointerInputs({PointerInput.scroll})
          : const PointerInputs({PointerInput.tap, PointerInput.scroll}),
    );
    if (widget.reading || !widget.active) _focusNode.unfocus();
  }

  void _checkWarmBudget({bool force = false}) {
    if (widget.active || _warmEvictionScheduled || widget.onEvictWarm == null) {
      return;
    }
    if (!force &&
        _warmBudgetClock.isRunning &&
        _warmBudgetClock.elapsed < const Duration(seconds: 1)) {
      return;
    }
    _warmBudgetClock
      ..reset()
      ..start();
    if (MobileTerminalReplayCache.fitsWarmViewBudget(_terminal)) return;
    _warmEvictionScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _warmEvictionScheduled = false;
      if (mounted && !widget.active) widget.onEvictWarm?.call();
    });
    WidgetsBinding.instance.ensureVisualUpdate();
  }

  @override
  void dispose() {
    _outputEpoch++;
    unawaited(_outputSub?.cancel());
    _utf8Input = null;
    final candidate = _replayCandidate;
    final generation = _replayCacheGeneration;
    final cache = widget.replayCache;
    final retain =
        candidate != null &&
        generation != null &&
        cache != null &&
        !_outputEnded &&
        _replayScanner?.isComplete == true &&
        _batcher?.pendingChars == 0 &&
        _batcher?.droppedLiveOutput == false &&
        _batcher?.debugRestoring == false;
    final scrollAnchor = _scrollController.hasClients
        ? _captureScroll(_scrollController.position)
        : _detachedScrollAnchor;
    _batcher?.dispose();
    _locatedHit = null;
    if (!retain ||
        !cache.put(
          widget.tabId,
          generation,
          _withLivePrefix(candidate, scrollAnchor),
        )) {
      _terminal.dispose();
    }
    _invalidateReplayCandidate();
    _restoreProgress.dispose();
    _controller.dispose();
    _scrollController.dispose();
    _focusNode.dispose();
    super.dispose();
  }

  /// Keeps the mounted emulator when the replacement snapshot still starts
  /// with the bytes already on screen. A background reconnect would otherwise
  /// rebuild the terminal and replay history from the top.
  bool _continueMountedScreen(TerminalTabSession session, List<int> snapshot) {
    final candidate = _replayCandidate;
    if (session.created ||
        session.replaySource == null ||
        candidate == null ||
        !identical(candidate.terminal, _terminal) ||
        candidate.sessionId != session.sessionId ||
        session.lineHistory != null ||
        session.portableHistory != null ||
        _replayScanner?.isComplete != true ||
        _batcher?.pendingChars != 0 ||
        _batcher?.droppedLiveOutput == true ||
        _batcher?.debugRestoring == true ||
        _utf8Input == null) {
      return false;
    }
    final MobileTerminalReplayHistory proof;
    try {
      proof = _liveReplayBytes.isEmpty
          ? candidate.snapshot
          : candidate.snapshot.appendVerifiedLive(_liveReplayBytes.toBytes());
    } on Object {
      return false;
    }
    if (proof.length == 0 ||
        snapshot.length < proof.length ||
        snapshot.length - proof.length >=
            mobileTerminalRestoreWorkerThreshold) {
      return false;
    }
    final extended = proof.extendedWith(snapshot);
    if (extended == null) return false;
    _liveReplayBytes.clear();
    _setReplayCandidate(
      extended,
      session.snapshotCols,
      session.snapshotRows,
      session,
    );
    if (snapshot.length > proof.length) {
      final suffix = snapshot is TerminalSnapshotBytes
          ? snapshot.slice(proof.length).contiguousBytes()
          : snapshot.sublist(proof.length);
      _utf8Input!.add(suffix);
    }
    return true;
  }

  void _bindSession(TerminalTabSession session, {required bool notify}) {
    final epoch = ++_outputEpoch;
    unawaited(_outputSub?.cancel());
    _outputSub = null;
    _outputEnded = false;
    final snapshot = session.takeSnapshot();
    if (_continueMountedScreen(session, snapshot)) {
      _outputSub = session.output.listen(
        (event) {
          if (mounted && epoch == _outputEpoch) _handleOutput(event);
        },
        onError: (Object _, StackTrace _) {
          if (mounted && epoch == _outputEpoch) _markOutputEnded();
        },
        onDone: () {
          if (mounted && epoch == _outputEpoch) _markOutputEnded();
        },
      );
      return;
    }
    final cache = widget.replayCache;
    final lineHistory = session.lineHistory;
    final portableHistory = session.portableHistory;
    final source = lineHistory == null && portableHistory == null
        ? session.replaySource
        : null;
    final cols = session.snapshotCols;
    final rows = session.snapshotRows;
    final prepared = cache?.prepare(
      tabId: widget.tabId,
      source: source,
      sessionId: session.sessionId,
      cols: cols,
      rows: rows,
      snapshot: snapshot,
      allowReuse: !session.created,
    );
    final reused = prepared?.retained;
    final initial = portableHistory == null
        ? null
        : (MobileLazyTerminal()
            ..restorePortableCheckpoint(portableHistory.takeInitialState())
            ..attachRemoteHistory(portableHistory));
    _replaceEmulator(
      notify: notify,
      retained:
          initial ??
          reused?.terminal ??
          (lineHistory == null
              ? null
              : (MobileLazyTerminal()..attachLineHistory(lineHistory))),
    );
    _pendingScrollAnchor = reused?.scrollAnchor;
    _setReplayCandidate(prepared?.history, cols, rows, session);
    if (reused != null || initial != null) {
      // A reused emulator has already consumed the start of the UTF-8 stream.
      _resetUtf8Decoder(afterWorkerPrefix: true);
    }
    if (initial != null) {
      _suppressedViewportSize = (initial.viewWidth, initial.viewHeight);
      _restoreProgress.value = null;
    }
    final prefixBytes = reused?.snapshot.length ?? 0;
    _restoreSnapshot(
      prefixBytes == 0
          ? snapshot
          : snapshot is TerminalSnapshotBytes
          ? snapshot.slice(prefixBytes).contiguousBytes()
          : snapshot is Uint8List
          ? Uint8List.sublistView(snapshot, prefixBytes)
          : snapshot.sublist(prefixBytes),
      // The reused parser is already at precisely this geometry. Avoid
      // resetting margins or reflowing it before applying the suffix.
      cols: reused == null && initial == null ? cols : null,
      rows: reused == null && initial == null ? rows : null,
      preserveInitialBom: reused != null || initial != null,
    );
    _outputSub = session.output.listen(
      (event) {
        if (mounted && epoch == _outputEpoch) _handleOutput(event);
      },
      // Old stream callbacks cannot mark a replacement session as ended.
      onError: (Object _, StackTrace _) {
        if (mounted && epoch == _outputEpoch) _markOutputEnded();
      },
      onDone: () {
        if (mounted && epoch == _outputEpoch) _markOutputEnded();
      },
    );
  }

  /// Builds a fresh emulator rather than writing clear sequences into the old
  /// one, so alt-buffer, mouse reporting, and cursor modes reset too.
  void _replaceEmulator({required bool notify, Terminal? retained}) {
    _historyLoadEpoch++;
    _historyLoadScheduled = false;
    final previous = _batcher == null ? null : _terminal;
    _pendingScrollAnchor = null;
    _detachedScrollAnchor = null;
    _scrollOwner = null;
    _batcher?.dispose();
    // A replacement snapshot is an independent byte stream. Never append an
    // incomplete UTF-8 prefix from the previous connection to its first byte.
    _utf8Input = null;
    _decodingSnapshot = false;
    _invalidateReplayCandidate();
    _replayCacheGeneration = null;
    _suppressedViewportSize = null;
    _clearLocatedHit();
    _controller.clearSelection();
    final next =
        retained ??
        Terminal(
          maxLines: mobileTerminalScrollbackLines,
          preserveOrphanCombiningMarks: true,
          allowITerm2ClipboardCapture: false,
          allowKittyClipboard: false,
          // Unset callbacks let TerminalView grant remote system clipboard access.
          onClipboardStore: (_, _) {},
          onClipboardQuery: (_) => null,
          // Bind callbacks below, for both fresh and retained emulators.
          // This emulator is filled from restored history, and the program that
          // wrote it keeps the cursor hidden for as long as it runs. Without this
          // the resize down to the phone's width truncates every line of that
          // history instead of reflowing it, on the assumption that whoever hid
          // the cursor is about to redraw - which is true of the live screen and
          // false of everything scrolled above it.
          reflowWithHiddenCursor: true,
        );
    _bindEmulatorCallbacks(next);
    // One write per frame. The batcher follows the active emulator when a
    // background worker hands over the actual parsed terminal state.
    _batcher = TerminalOutputBatcher(
      write: (text) {
        _writingVerifiedOutput = true;
        try {
          _terminal.write(text);
        } finally {
          _writingVerifiedOutput = false;
        }
      },
      onRestoreProgress: _handleRestoreProgress,
    );
    _resetUtf8Decoder();
    if (!identical(previous, next)) previous?.dispose();
    if (notify) {
      setState(() => _terminal = next);
    } else {
      _terminal = next;
    }
  }

  void _bindEmulatorCallbacks(Terminal next) {
    // A restored scrollback is a recording, not a live PTY request.
    // A cached or transferred emulator has no old widget callbacks.
    next.onClipboardStore = denyMobileTerminalClipboard;
    next.onClipboardQuery = denyMobileTerminalClipboardQuery;
    next.onOutput = (data) {
      if (!widget.active || _batcher?.debugRestoring == true) return;
      _invalidateReplayCandidate();
      widget.onInput(data);
    };
    next.onResize = (width, height, _, _) =>
        _handleViewportResize(width, height);
    next.addListener(() {
      _checkWarmBudget();
      if (!_writingVerifiedOutput) _invalidateReplayCandidate();
      final located = _locatedHit;
      if (mounted && located != null && located.resolve(next) == null) {
        _clearLocatedHit();
      }
    });
  }

  void _resetUtf8Decoder({bool afterWorkerPrefix = false}) {
    // A retained emulator or worker prefix has consumed the initial BOM.
    // Prime the local decoder so an interior U+FEFF remains in the stream.
    var discardSeed = afterWorkerPrefix;
    _utf8Input = const Utf8Decoder(allowMalformed: true).startChunkedConversion(
      _TerminalDecodedTextSink((text) {
        if (discardSeed) {
          discardSeed = false;
          text = text.substring(1);
          if (text.isEmpty) return;
        }
        final batcher = _batcher!;
        if (_decodingSnapshot) {
          batcher.addSnapshot(text);
        } else {
          batcher.add(text);
        }
      }),
    );
    if (afterWorkerPrefix) _utf8Input!.add(const [0x20]);
  }

  void _setReplayCandidate(
    MobileTerminalReplayHistory? captured,
    int? cols,
    int? rows,
    TerminalTabSession session,
  ) {
    final cache = widget.replayCache;
    final source = session.replaySource;
    if (cache == null ||
        captured == null ||
        source == null ||
        cols == null ||
        rows == null) {
      return;
    }
    _replayCacheGeneration = cache.generation;
    _replayScanner = TerminalReplaySafetyScanner(
      allowLiveTuiDisplayEffects:
          captured.length > MobileTerminalReplayCache.maxSnapshotBytes,
    );
    _replayCandidate = MobileTerminalReplayEntry(
      source: source,
      sessionId: session.sessionId,
      cols: cols,
      rows: rows,
      snapshot: captured,
      terminal: _terminal,
    );
  }

  void _invalidateReplayCandidate() {
    _replayCandidate = null;
    _pendingLargeReplay = null;
    _replayScanner = null;
    _liveReplayBytes.clear();
  }

  MobileTerminalReplayEntry _withLivePrefix(
    MobileTerminalReplayEntry entry,
    MobileTerminalScrollAnchor? scrollAnchor,
  ) {
    final snapshot = _liveReplayBytes.isEmpty
        ? entry.snapshot
        : entry.snapshot.appendVerifiedLive(_liveReplayBytes.takeBytes());
    return MobileTerminalReplayEntry(
      source: entry.source,
      sessionId: entry.sessionId,
      cols: entry.cols,
      rows: entry.rows,
      snapshot: snapshot,
      terminal: entry.terminal,
      scrollAnchor: scrollAnchor,
    );
  }

  void _handleOutput(MobileTerminalOutputEvent event) {
    if (event.replacesScrollback) {
      _replaceEmulator(notify: true);
      if (widget.replayCache != null &&
          widget.session.replaySource != null &&
          event.snapshotCols != null &&
          event.snapshotRows != null) {
        _setReplayCandidate(
          MobileTerminalReplayCache.capture(event.data),
          event.snapshotCols,
          event.snapshotRows,
          widget.session,
        );
      }
      _restoreSnapshot(
        event.data,
        cols: event.snapshotCols,
        rows: event.snapshotRows,
      );
      return;
    }
    // PTY frames do not align to Unicode code points. Keep at most the
    // decoder's incomplete suffix between frames, including snapshot/live.
    final candidate = _replayCandidate;
    final prefixLength =
        candidate?.snapshot.length ?? _pendingLargeReplay?.length;
    if (prefixLength != null && event.data.isNotEmpty) {
      // A frame can end inside a scalar or escape. Track the scanner across
      // frames, requiring a complete boundary and fully drained queue only
      // when transferring ownership. The Host still confirms the raw prefix.
      final bytes = prefixLength + _liveReplayBytes.length + event.data.length;
      if (bytes > MobileTerminalReplayCache.maxLargeSnapshotBytes ||
          !_replayScanner!.add(event.data)) {
        _invalidateReplayCandidate();
      } else {
        _liveReplayBytes.add(event.data);
      }
    }
    _utf8Input!.add(event.data);
  }

  /// Replays restored history at the size it was written at.
  ///
  /// The snapshot is the raw PTY stream, which only reconstructs the screen it
  /// came from at the geometry that produced it: every absolute cursor move and
  /// hard wrap in it is stated in those columns. Parsing it at the phone's much
  /// narrower width is what made the restored scrollback unreadable while the
  /// live screen below it looked fine, since the running program redrew that
  /// part itself. Replaying wide and then letting the view resize turns the
  /// difference into a reflow, which is the operation that preserves the text.
  ///
  /// The view stays unmounted until the last byte is in, so the resize that
  /// reflows happens once, against the whole history rather than a prefix.
  void _restoreSnapshot(
    List<int> bytes, {
    required int? cols,
    required int? rows,
    bool preserveInitialBom = false,
  }) {
    if (bytes.isEmpty) return;
    if (cols != null && rows != null) {
      // The PTY is already this size; echoing it back would be a pointless
      // round trip, and a wrong one once the view states the real viewport.
      _suppressedViewportSize = (cols, rows);
      _terminal.resize(cols, rows);
    }
    // Only the bytes actually being restored need a contiguous buffer.
    // On a cache hit this is the new suffix, never the whole history.
    final data = bytes is TerminalSnapshotBytes
        ? bytes.contiguousBytes()
        : bytes;
    var boundary = terminalSnapshotWorkerBoundary(data);
    final useLargeWorker =
        !kIsWeb &&
        !preserveInitialBom &&
        _replayCandidate == null &&
        data.length >= mobileTerminalRestoreWorkerThreshold &&
        data.length <= mobileTerminalRestoreWorkerMaxBytes &&
        cols != null &&
        rows != null &&
        cols > 0 &&
        cols <= 240 &&
        rows > 0 &&
        rows <= 120;
    // The usual streaming decoder keeps the last scalar locally even
    // when complete. A large authoritative worker can consume the whole
    // snapshot when that scalar is valid, establishing an exact proof.
    // Preserve an incomplete or malformed suffix for the streaming path.
    if (useLargeWorker && boundary > 0) {
      try {
        const Utf8Decoder().convert(data, boundary);
        boundary = data.length;
      } on FormatException {
        // A split scalar may still be completed by the next PTY frame.
      }
    }
    if (boundary > 0) {
      final batcher = _batcher!;
      batcher.beginSnapshotDecode(data.length);
      _resetUtf8Decoder(afterWorkerPrefix: true);
      _decodingSnapshot = true;
      try {
        _utf8Input!.add(data.sublist(boundary));
      } finally {
        _decodingSnapshot = false;
      }
      if (useLargeWorker) {
        final cache = widget.replayCache;
        // Do not offer a split UTF-8 or partial escape as a complete prefix.
        // A worker can still restore it correctly, without retention.
        if (cache != null &&
            widget.session.replaySource != null &&
            boundary == data.length &&
            data.length <= MobileTerminalReplayCache.maxLargeSnapshotBytes) {
          _pendingLargeReplay = TerminalSnapshotBytes.copyOf(bytes);
          _replayCacheGeneration = cache.generation;
          _replayScanner = TerminalReplaySafetyScanner(
            allowLiveTuiDisplayEffects: true,
          );
        }
        unawaited(_restoreParserInWorker(batcher, data, boundary, cols, rows));
        return;
      }
      unawaited(
        _decodeSnapshotPrefix(
          batcher,
          data,
          boundary,
          preserveInitialBom: preserveInitialBom,
        ),
      );
      return;
    }
    _decodingSnapshot = true;
    try {
      _utf8Input!.add(data);
    } finally {
      _decodingSnapshot = false;
    }
  }

  Future<void> _restoreParserInWorker(
    TerminalOutputBatcher batcher,
    List<int> data,
    int boundary,
    int cols,
    int rows,
  ) async {
    Terminal parsed;
    try {
      final prefix =
          _pendingLargeReplay?.contiguousBytes() ??
          (data is Uint8List
              ? Uint8List.sublistView(data, 0, boundary)
              : Uint8List.fromList(data.sublist(0, boundary)));
      parsed = await widget.restoreWorker(prefix, cols, rows);
    } on Object {
      if (!mounted || !identical(_batcher, batcher)) return;
      _invalidateReplayCandidate();
      // Preserve queued UTF-8 boundary bytes and live output on fallback.
      await _decodeSnapshotPrefix(
        batcher,
        data,
        boundary,
        preserveInitialBom: false,
      );
      return;
    }
    if (!mounted || !identical(_batcher, batcher)) {
      parsed.dispose();
      return;
    }
    final previous = _terminal;
    _bindEmulatorCallbacks(parsed);
    _terminal = parsed;
    previous.dispose();
    final pending = _pendingLargeReplay;
    final cache = widget.replayCache;
    final source = widget.session.replaySource;
    final history = pending == null
        ? null
        : MobileTerminalReplayCache.captureWorkerProof(pending, parsed);
    if (history != null &&
        cache != null &&
        source != null &&
        _replayCacheGeneration == cache.generation &&
        parsed.viewWidth == cols &&
        parsed.viewHeight == rows) {
      _pendingLargeReplay = null;
      // Live output may already be queued. Its incremental safety scanner
      // and proof bytes must survive the worker handoff unchanged.
      _replayCandidate = MobileTerminalReplayEntry(
        source: source,
        sessionId: widget.session.sessionId,
        cols: cols,
        rows: rows,
        snapshot: history,
        terminal: parsed,
      );
    } else {
      _invalidateReplayCandidate();
    }
    // Resume the existing ordered queue; never replay the parsed prefix.
    batcher.finishSnapshotDecode('');
  }

  Future<void> _decodeSnapshotPrefix(
    TerminalOutputBatcher batcher,
    List<int> bytes,
    int boundary, {
    required bool preserveInitialBom,
  }) async {
    String decoded;
    try {
      decoded = await widget.decodeSnapshot(bytes, boundary);
    } on Object catch (error, stackTrace) {
      // A disposed/replaced surface must neither do fallback work nor
      // deliver its old worker result to a newer emulator.
      if (!mounted || !identical(_batcher, batcher)) return;
      Logger('TerminalSurface').warning(
        'Terminal snapshot worker failed; decoding locally.',
        error,
        stackTrace,
      );
      decoded = decodeTerminalSnapshotPrefix(bytes, boundary);
    }
    if (!mounted || !identical(_batcher, batcher)) return;
    // The worker decodes a standalone prefix, so it strips a leading BOM.
    // In a retained stream that byte sequence is an ordinary U+FEFF.
    if (preserveInitialBom &&
        bytes.length >= 3 &&
        bytes[0] == 0xef &&
        bytes[1] == 0xbb &&
        bytes[2] == 0xbf) {
      decoded = '\ufeff$decoded';
    }
    batcher.finishSnapshotDecode(decoded);
  }

  void _handleRestoreProgress(TerminalRestoreProgress? progress) {
    if (!mounted) {
      return;
    }
    // Clearing this mounts the view, whose layout states the phone's viewport
    // and reflows the history that was just replayed at the host's.
    _restoreProgress.value = progress;
  }

  void _markOutputEnded() {
    if (!mounted || _outputEnded) {
      return;
    }
    setState(() => _outputEnded = true);
  }

  void _handleViewportResize(int width, int height) {
    if (!widget.active) return;
    // Reflow changes the cell grid, not the bytes this parser already
    // consumed. The proof has to survive that resize so a later attach can
    // append only the missed suffix. Cache insertion still requires the
    // emulator view to match the recorded snapshot geometry.
    final suppressed = _suppressedViewportSize;
    _suppressedViewportSize = null;
    if (suppressed == (width, height)) {
      return;
    }
    widget.onViewportResize(width, height);
  }

  Future<void> refreshRendering() async {
    if (!mounted) {
      return;
    }
    final restoreFocus = _focusNode.hasFocus;
    _pendingScrollAnchor = _scrollController.hasClients
        ? _captureScroll(_scrollController.position)
        : null;
    _suppressedViewportSize = (_terminal.viewWidth, _terminal.viewHeight);
    setState(() {
      _viewGeneration += 1;
      _terminalViewKey = GlobalKey<TerminalViewState>();
    });
    await WidgetsBinding.instance.endOfFrame;
    if (mounted && restoreFocus) {
      _focusNode.requestFocus();
    }
  }

  void _clearLocatedHit() {
    if (_locatedHit == null) return;
    _locatedHit = null;
    _controller.clearSearchHighlights();
  }

  Future<void> openOutputSearch() async {
    if (_searchOpen || !mounted) return;
    if (_restoreProgress.value != null || _batcher?.debugRestoring == true) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(
          content: MobileText('Wait for terminal history to finish restoring'),
        ),
      );
      return;
    }
    _searchOpen = true;
    // Search remains complete, including deferred history. An explicit
    // full-history search intentionally hydrates the remaining prefix.
    final terminal = _terminal;
    if (terminal is MobileLazyTerminal) {
      terminal.hydrateHistory();
      if (terminal.hasRemoteHistory) {
        try {
          await terminal.hydrateRemoteHistory();
        } on Object {
          _searchOpen = false;
          if (mounted && identical(terminal, _terminal)) {
            ScaffoldMessenger.of(context).showSnackBar(
              const SnackBar(
                content: MobileText(
                  'Could not load complete terminal history for search.',
                ),
              ),
            );
          }
          return;
        }
        if (!mounted || !identical(terminal, _terminal)) {
          _searchOpen = false;
          return;
        }
      }
    }
    FocusManager.instance.primaryFocus?.unfocus();
    try {
      final hit = await Navigator.of(context).push<MobileTerminalOutputHit>(
        MaterialPageRoute(
          builder: (_) => TerminalOutputSearchScreen(
            search: (query, {required caseSensitive}) {
              if (!mounted ||
                  _restoreProgress.value != null ||
                  _batcher?.debugRestoring == true) {
                throw StateError('Terminal history unavailable');
              }
              return searchMobileTerminalOutput(
                _terminal,
                query,
                caseSensitive: caseSensitive,
              );
            },
          ),
        ),
      );
      if (!mounted || hit == null) return;
      await WidgetsBinding.instance.endOfFrame;
      if (!mounted || ModalRoute.of(context)?.isCurrent != true) return;
      _locateOutput(hit);
    } finally {
      _searchOpen = false;
    }
  }

  void _locateOutput(MobileTerminalOutputHit hit) {
    final range = hit.resolve(_terminal);
    final render = _terminalViewKey.currentState?.renderTerminal;
    if (range == null ||
        render == null ||
        !render.attached ||
        _scrollController.positions.length != 1 ||
        !_scrollController.position.hasContentDimensions ||
        !render.lineHeight.isFinite ||
        render.lineHeight <= 0 ||
        _restoreProgress.value != null) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(
          content: MobileText('Output changed or was evicted. Search again.'),
        ),
      );
      return;
    }
    _controller.clearSelection();
    _locatedHit = hit;
    _controller.setSearchHighlights(_terminal.buffer, [range]);
    final position = _scrollController.position;
    final target =
        range.begin.y * render.lineHeight - position.viewportDimension / 3;
    position.jumpTo(
      target
          .clamp(position.minScrollExtent, position.maxScrollExtent)
          .toDouble(),
    );
  }

  Future<void> _copyOutput({bool match = false}) async {
    final selection = _controller.selectionFor(_terminal.buffer);
    final hit = _locatedHit;
    final text = match
        ? (hit != null && hit.resolve(_terminal) != null ? hit.text : null)
        : selection == null
        ? null
        : copyableMobileTerminalSelection(_terminal, selection);
    if (text == null || text.isEmpty) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText(
              'Output unavailable, concealed, or selection too large',
            ),
          ),
        );
      }
      return;
    }
    try {
      await Clipboard.setData(ClipboardData(text: text));
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: MobileText('Terminal text copied')),
        );
      }
    } on Object {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: MobileText('Could not copy terminal text')),
        );
      }
    }
  }

  void _jumpToLatest() {
    _clearLocatedHit();
    _controller.clearSelection();
    if (_scrollController.positions.length == 1 &&
        _scrollController.position.hasContentDimensions) {
      _scrollController.jumpTo(_scrollController.position.maxScrollExtent);
    }
  }

  Widget _outputControls() => ListenableBuilder(
    listenable: Listenable.merge([_controller, _scrollController]),
    builder: (context, _) {
      final selected = _controller.selectionFor(_terminal.buffer) != null;
      final located = _locatedHit != null;
      final away =
          _scrollController.positions.length == 1 &&
          _scrollController.position.hasContentDimensions &&
          _scrollController.position.extentAfter > 8;
      if (!selected && !located && !away) return const SizedBox.shrink();
      return Material(
        color: Theme.of(context).colorScheme.surfaceContainerHigh,
        borderRadius: BorderRadius.circular(8),
        elevation: 2,
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (selected || located) ...[
              IconButton(
                tooltip: mobileText(
                  context,
                  selected ? 'Copy terminal selection' : 'Copy located match',
                ),
                icon: const Icon(Icons.copy),
                onPressed: () => unawaited(_copyOutput(match: !selected)),
              ),
              IconButton(
                tooltip: mobileText(context, 'Clear terminal selection'),
                icon: const Icon(Icons.close),
                onPressed: () {
                  _clearLocatedHit();
                  _controller.clearSelection();
                },
              ),
            ],
            IconButton(
              tooltip: mobileText(context, 'Latest output'),
              icon: const Icon(Icons.vertical_align_bottom),
              onPressed: _jumpToLatest,
            ),
          ],
        ),
      );
    },
  );

  // Full-screen programs do not opt out: in these modes the terminal is
  // read-only, so they only ever receive vertical drags, as scrolling.
  bool _canSwipeTab() =>
      (widget.reading || widget.inputMode == TerminalInputMode.compose) &&
      (_batcher?.debugRestoring == true || _controller.selection == null);

  Widget _withTabSwipe(Widget child) {
    final onSwitch = widget.onSwipeTab;
    if (onSwitch == null) return child;
    return WorkspaceTabSwipeRegion(
      canStart: _canSwipeTab,
      onSwitch: onSwitch,
      child: child,
    );
  }

  @override
  Widget build(BuildContext context) {
    final direct =
        widget.inputMode == TerminalInputMode.direct && !widget.reading;
    return Column(
      children: <Widget>[
        if (_outputEnded && !widget.holdDisconnectedBanner)
          _OutputEndedBanner(onReconnect: widget.onReconnect),
        Expanded(
          child: ColoredBox(
            color: AleraTokens.background,
            // Restoring a tab replays its whole scrollback over many frames.
            // The view is held back rather than covered: mounting it states
            // the phone's viewport, which would resize the emulator away from
            // the size the history is being replayed at, reflowing a prefix of
            // it and then fighting the rest.
            child: ValueListenableBuilder<TerminalRestoreProgress?>(
              valueListenable: _restoreProgress,
              builder: (context, progress, _) => progress != null
                  ? _withTabSwipe(_TerminalRestoreState(progress: progress))
                  : Stack(
                      fit: StackFit.expand,
                      children: [
                        _withTabSwipe(
                          TerminalView(
                            _terminal,
                            key: _terminalViewKey,
                            shortcuts: clipboardTerminalShortcuts,
                            shiftOverridesMouseReporting: true,
                            touchScrollLinesPerWheelEvent: 3,
                            controller: _controller,
                            scrollController: _scrollController,
                            focusNode: _focusNode,
                            // Compose mode keeps the terminal read-only so tapping it
                            // scrolls instead of raising the soft keyboard; direct
                            // mode streams keys.
                            readOnly: !direct,
                            hardwareKeyboardOnly: widget.reading,
                            onPaste: widget.reading ? () async {} : null,
                            autofocus: direct && _viewGeneration == 0,
                            backgroundOpacity: 0,
                            cursorBlink: widget.display.cursorBlink,
                            textStyle: TerminalStyle(
                              fontFamily: AleraTokens.monoFontFamily,
                              fontSize: widget.display.fontSize,
                              height: widget.display.lineHeight,
                            ),
                            padding:
                                EdgeInsets.all(
                                  widget.display.compactPadding
                                      ? 4
                                      : AleraTokens.spaceSm,
                                ) +
                                EdgeInsets.only(top: widget.topInset),
                          ),
                        ),
                        Positioned(
                          right: 8,
                          bottom: 8,
                          child: _outputControls(),
                        ),
                      ],
                    ),
            ),
          ),
        ),
      ],
    );
  }
}

/// Forward decoded text immediately instead of accumulating the full PTY
/// stream. Dart's chunked UTF-8 decoder owns only its incomplete byte suffix.
class _TerminalDecodedTextSink extends StringConversionSinkBase {
  _TerminalDecodedTextSink(this.onText);

  final void Function(String) onText;

  @override
  void add(String chunk) {
    if (chunk.isNotEmpty) onText(chunk);
  }

  @override
  void addSlice(String chunk, int start, int end, bool isLast) {
    if (start < end) {
      onText(
        start == 0 && end == chunk.length ? chunk : chunk.substring(start, end),
      );
    }
    if (isLast) close();
  }

  @override
  void close() {}
}
