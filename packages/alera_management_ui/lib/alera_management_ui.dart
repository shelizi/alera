import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:uuid/uuid.dart';

import 'src/management_bot_work_controller.dart';
import 'src/management_agent_options.dart';
import 'src/management_close_question.dart';
import 'src/management_colors.dart';
import 'src/management_composer_editor.dart';
import 'src/management_available_agents.dart';
import 'src/management_chat_find.dart';
import 'src/management_chat_finder.dart';
import 'src/management_chat_name.dart';
export 'src/management_chat_name.dart';
export 'src/management_markdown_emphasis.dart';
export 'src/management_host_error.dart';
import 'src/management_chat_platform.dart';
import 'src/management_diagrams.dart';
import 'src/management_editor_context_card.dart';
import 'src/management_chat_agent_picker.dart';
import 'src/management_chat_cards.dart';
import 'src/management_chat_chrome.dart';
import 'src/management_chat_composer.dart';
import 'src/management_chat_draft_controller.dart';
import 'src/management_chat_rows.dart';
import 'src/management_chat_settings.dart';
import 'src/management_chat_selection.dart';
import 'src/management_chat_settings_controller.dart';
import 'src/management_chat_sidebar.dart';
import 'src/management_chat_stamp.dart';
import 'src/management_chat_sync_controller.dart';
import 'src/management_file_access.dart';
import 'src/management_empty_chat.dart';
import 'src/management_localizations.dart';
import 'src/management_message_links.dart';
import 'src/management_link_scope.dart';
import 'src/management_message_rows.dart';
import 'src/management_reminder_lines.dart';
import 'src/management_permission_card.dart';
import 'src/management_queue_cards.dart';
import 'src/management_recall.dart';
import 'src/management_room_view.dart';
import 'src/management_room_peek.dart';
import 'src/management_rooms_controller.dart';
import 'src/management_session_chrome.dart';
import 'src/management_session_dialogs.dart';
import 'src/management_suggestions.dart';
import 'src/management_transcript_rows.dart';
import 'src/management_transcript_scroll.dart';
import 'src/management_unread_line.dart';
import 'src/management_transcript_view.dart';
import 'src/management_turn_bar.dart';
import 'src/management_turn_status.dart';

export 'src/management_attention_button.dart';
export 'src/management_agent_type_filter.dart';
export 'src/management_agent_type_filter_menu.dart';
export 'src/management_bot_labels.dart'
    show managementBotIcons, managementBotProviderName;
export 'src/management_bot_work_controller.dart';
export 'src/management_chat_platform.dart';
export 'src/management_editor_context_card.dart';
export 'src/management_composer_editor.dart'
    show
        ManagementComposerBuilder,
        ManagementComposerEditor,
        ManagementRoomComposerEditor,
        ManagementRoomPlace;
export 'src/management_empty_chat.dart' show ManagementChatIdentity;
export 'src/management_picture_paste.dart' show managementPicture;
export 'src/management_lead_starter.dart';
export 'src/management_room_agents_controller.dart';
export 'src/management_room_agents_panel.dart' show managementRoomAgentProblem;
export 'src/management_place_line.dart';
export 'src/management_room_search_shortcut_scope.dart';
export 'src/management_review_buttons.dart'
    show ManagementReviewOpener, ManagementReviewView;
export 'src/management_review_page.dart';
export 'src/management_room_view.dart';
export 'src/management_rooms_controller.dart';
export 'src/management_suggestions.dart' show ManagementSuggestion;
export 'src/management_transcript_line.dart' show ManagementSpinner;
export 'src/management_web_links.dart' show ManagementWebLinks;
export 'src/management_diagrams.dart'
    show ManagementDiagramStore, ManagementDiagrams;
export 'src/management_main_button.dart' show ManagementOpenAgentButton;
export 'src/management_markdown.dart' show ManagementMarkdown;
export 'src/management_localizations.dart'
    show
        managementLocaleIndex,
        ManagementText,
        ManagementSystemLocale,
        ManagementLocaleScope,
        managementText,
        managementTranslate;
export 'src/terminal_model_menu.dart';
export 'src/alera_badge_surface.dart';
export 'src/alera_dialog_surface.dart';
export 'src/alera_empty_state_surface.dart';
export 'src/alera_history_edit_status_surface.dart';
export 'src/alera_message_editor_surface.dart';
export 'src/alera_section_header_surface.dart';
export 'src/alera_status_dot_surface.dart';

part 'src/management_agent_panel_widget.dart';
part 'src/management_panel_composer_view.dart';
part 'src/management_panel_conversation_view.dart';
part 'src/management_panel_draft.dart';
part 'src/management_panel_find.dart';
part 'src/management_panel_header_view.dart';
part 'src/management_panel_reading.dart';
part 'src/management_panel_refresh.dart';
part 'src/management_panel_rows_view.dart';
part 'src/management_panel_selection.dart';
part 'src/management_panel_session_actions.dart';
part 'src/management_panel_settings.dart';
part 'src/management_panel_state.dart';

String _phaseLabel(String? phase) => switch (phase) {
  'starting' => 'Starting',
  'ready' => 'Ready',
  'queued' => 'Queued',
  'running' => 'Working',
  'cancelling' => 'Cancelling',
  'stopping' => 'Stopping',
  'stopped' => 'Idle',
  'failed' => 'Failed',
  _ => 'Loading',
};

/// From here on the conversations have their own column.
const _twoPaneWidth = 680.0;

class _ManagementAgentPanelState extends State<ManagementAgentPanel>
    implements ManagementComposerEditor {
  late final ManagementTranscriptScroll _place = ManagementTranscriptScroll(
    followsEnd: () =>
        _sessionId == null || !_held && _memory.followsEnd(_sessionId!),
    saveFollowsEnd: (follows) {
      final id = _sessionId;
      if (id == null) return;
      if (follows) {
        _leftAt = null;
      } else if (_place.following) {
        _leftAt = _cache?.messages.lastOrNull?.key;
      }
      _held = false;
      _memory.saveFollowsEnd(id, follows);
    },
    saveOffset: (_) => _look(),
    railKeyOf: _railKeyOf,
  );

  /// The end was followed until nobody could see it any more. It is again when
  /// nothing was written in the meantime.
  bool _held = false;
  bool _wasRead = false;
  bool _onScreen = true;
  bool _uncovered = true;
  bool _looking = false;
  late final AppLifecycleListener _lifecycle;

  /// The first message that came while nobody looked.
  String? _unreadFrom;

  /// The newest message when the reader left the end.
  String? _leftAt;
  late final _diagrams = ManagementDiagramStore(
    (source) => widget.client.request('renderDiagram', {
      'source': source,
      'theme': 'dark',
    }, const Duration(seconds: 30)),
    supported: () => !_mobile || widget.mobileAccess?['diagrams'] == true,
  );
  late final _files = ManagementFileAccess(
    platform: () => widget.platform,
    local: !_mobile,
    fetch: (item, limit) => widget.client.attachmentContent(
      item,
      sessionId: _sessionId,
      limit: limit,
    ),
  );
  final _draft = TextEditingController();
  final _adapter = TextEditingController();
  final _search = TextEditingController();
  final _expandedTools = <String>{};
  final _expandedToolGroups = <String>{};
  final _openTurns = <String>{};
  final _openPrompts = <String>{};
  final _openThoughts = <String>{};
  final _toolDetails = <String, ManagementToolDetail>{};
  final _suggestions = ManagementSuggestionModel();
  final _openChanges = <String>{};
  final _openReports = <String>{};
  ManagementBotWorkController? _work;
  ManagementRoomsController? _rooms;
  StreamSubscription<String?>? _sessionChanges;
  bool _tasksOpen = false;
  bool _queueOpen = true;

  /// Rebuilds the Agent picker, which lives in a route of its own.
  final _pickerChanges = ValueNotifier(0);
  bool _pickerOpen = false;
  bool _agentsLoaded = false;

  @override
  void setState(VoidCallback fn) {
    super.setState(fn);
    if (_pickerOpen) _pickerChanges.value++;
  }

  /// A read failed since the last one that worked.
  bool _lostHost = false;
  late final _finder = ManagementChatFinder(
    messages: () => _cache?.messages ?? const [],
    hasEarlier: () => _cache?.hasOlder == true && !_cache!.localLimit,
    position: () => _cache?.beforeSequence,
    canRead: () => _canRead,
    loadEarlier: _loadOlder,
    show: _showMessage,
    changed: () {
      if (mounted) setState(() {});
    },
    alive: () => mounted,
  );

  List<ManagementTranscriptRow> _rows = const [];
  final _tailVersion = ValueNotifier<int>(0);
  ManagementMessage? _tailMessage;
  String? _tailSessionId;

  /// Answers that arrived while this chat was open, by how much of each is
  /// shown. Anything loaded as history is complete from the start.
  final _revealed = <String, int>{};
  final _recall = ManagementRecall();

  late final ManagementChatDraftController _draftController;

  /// A finished request is being confirmed. Nothing is known to be wrong.
  bool _settling = false;
  late final ManagementChatSyncController _sync;

  late final ManagementChatSettingsController _settingsController;

  final _chosen = ManagementChatSelection();
  String? get _sessionId => _chosen.id;
  String? _queuedNavigationId;
  bool _settings = false;

  /// The one that only reads for a dialog. It has to hear of the link too.
  ManagementRoomsController? _peeking;

  bool _flushing = false;
  bool _showSessions = false;

  /// Listed first since the list was opened, so no row moves under a finger.
  Set<String> _waitedFirst = const {};
  bool _showReceiptArchive = false;
  final _draftFocus = FocusNode();

  /// Keeps the shortcuts of the chat after a click beside its text fields.
  final _chatFocus = FocusNode(skipTraversal: true);
  bool _busy = false;
  bool _disposed = false;
  bool _forceFollow = false;

  /// What the chat on screen was built with.
  bool _drawnCaughtUp = false;
  int get _selectionEpoch => _chosen.epoch;

  @override
  void initState() {
    super.initState();
    _sync = ManagementChatSyncController(
      client: widget.client,
      memory: widget.memory,
      mobile: () => _mobile,
      canRead: () => _canRead,
      refresh: _refresh,
      hearsChanges: widget.platform.sessionChanges != null,
      selected: () => _sessionId,
    );
    _draftController =
        ManagementChatDraftController(
          client: () => widget.client,
          memory: () => _memory,
          draft: _draft,
          draftFocus: _draftFocus,
          suggestions: _suggestions,
          recall: _recall,
          mounted: () => mounted,
          disposed: () => _disposed,
          touch: () => _touch,
          canControl: () => _canControl,
          busy: () => _busy,
          fresh: () => _fresh,
          settling: () => _settling,
          configPending: () => _configPending,
          historyCaughtUp: () => _historyCaughtUp,
          working: () => _working,
          phase: () => _phase,
          sessionId: () => _sessionId,
          generation: () => _generation,
          turn: () => _turn,
          selectionEpoch: () => _selectionEpoch,
          scope: () => _scope,
          status: () => _status,
          view: () => _view,
          record: () => _record,
          cache: () => _cache,
          isCurrent: _isCurrent,
          findFiles: widget.platform.findFiles,
          editorContext: () => widget.platform.editorContext,
          run: _run,
          refresh: _refresh,
          syncDraft: _syncDraft,
          forgetTranscript: _forgetTranscript,
          scrollToLatest: _scrollToLatest,
          markForceFollow: () => _forceFollow = true,
          resetPlaceForFollow: () {
            _place.restoring = false;
            _place.setFollowing(true);
          },
          applyLiveView: (value) => _fresh = value,
          onError: (message) => _error = message,
          onListDirty: () => _listDirty = true,
          onForkOpened: (target, title) {
            final open = widget.platform.openChat;
            if (open != null) {
              open(target, title);
            } else {
              _queuedNavigationId = target;
            }
          },
          preparedId: () => _preparedId,
          setPreparedId: (value) => _preparedId = value,
          preparing: () => _preparing,
          setPreparing: (value) => _preparing = value,
          setState: setState,
        )..bindViewStatusUpdater((view, status) {
          _view = view;
          _status = status;
        });
    _settingsController =
        ManagementChatSettingsController(
          client: widget.client,
          alive: () => mounted && !_disposed,
          settingsOpen: () => _settings,
          mobile: () => _mobile,
          mobileAccess: () => widget.mobileAccess,
          canControl: () => _canControl,
          panelBusy: () => _busy || _refreshing || _loadingOlder,
          errorChanged: (error) => _error = error,
        )..addListener(() {
          if (mounted) setState(() {});
        });
    _onScreen = _shows(WidgetsBinding.instance.lifecycleState);
    _lifecycle = AppLifecycleListener(
      onStateChange: (state) {
        final wasShown = _onScreen;
        _onScreen = _shows(state);
        _attendPlace();
        // The system may have stopped the app, and notices with it.
        if (_onScreen && !wasShown) _onSessionChanged(null);
      },
    );
    _sessions = List.of(_memory.sessionSummaries);
    _chosen.restore(
      only: widget.onlySessionId,
      remembered: _memory.selectedId,
      elsewhere: widget.sessionsElsewhere,
    );
    if (_sessionId != null) {
      _draft.text = _memory.draft(_sessionId!);
      _place.restoring = true;
    }
    if (widget.platform.workChanges case final changes?) {
      _work = ManagementBotWorkController(widget.client, changes)
        ..addListener(_workChanged);
    }
    if (widget.platform.sessionChanges case final changes?) {
      _sessionChanges = changes.listen(
        _onSessionChanged,
        onError: (Object _) {},
      );
    }
    _followRooms();
    unawaited(_sendWaitingAnswers());
    _draft
      ..addListener(_rememberDraft)
      ..addListener(_suggest);
    _draftFocus.addListener(_prepareAgent);
    if (widget.navigationTarget != null || widget.takesKeyboard) {
      _focusComposer();
    }
    unawaited(_refresh());
  }

  /// Follows the group chat and shares what waits with [_memory].
  void _followRooms() {
    if (widget.platform.roomChanges case final changes? when _listed) {
      _rooms =
          ManagementRoomsController(
              widget.client,
              changes,
              agents: _mobile ? _phoneAgents : null,
              agentChanges: widget.platform.agentChanges,
            )
            ..open(
              _single || widget.roomElsewhere ? null : _memory.selectedRoom,
            )
            ..addListener(_roomsChanged);
      _rooms!
        ..keepOutgoing(
          _memory.roomOutgoing,
          answers: _memory.roomAnswers,
          kept: _memory.saveWaiting,
          ready: _memory.waitingReady,
        )
        ..hold(offline: !widget.connected, forbidden: !_mayWrite);
    }
  }

  static bool _shows(AppLifecycleState? state) =>
      state == null ||
      state == AppLifecycleState.resumed ||
      state == AppLifecycleState.inactive;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // Another page or tab may be shown over it.
    _uncovered = Visibility.of(context) && TickerMode.valuesOf(context).enabled;
    _attendPlace();
  }

  void _workChanged() {
    if (mounted) setState(() {});
  }

  void _roomsChanged() {
    // The list beside a conversation only counts what is unread.
    if (!mounted || _single) return;
    // Leaving it is remembered where it is left.
    if (_rooms!.project case final project?) _memory.selectedRoom = project;
    setState(() {});
  }

  void _rememberDraft() {
    final id = _sessionId;
    if (id != null) _memory.saveDraft(id, _draft.text);
  }

  @override
  void didUpdateWidget(covariant ManagementAgentPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    _sync
      ..client = widget.client
      ..memory = widget.memory;
    _settingsController.client = widget.client;
    // Another memory may belong to another Host. What waits in the old one
    // must never leave through the new client.
    if (!identical(oldWidget.memory.roomOutgoing, widget.memory.roomOutgoing)) {
      if (_rooms case final old?) {
        old.removeListener(_roomsChanged);
        _rooms = null;
        // The view below lets go of it while this is built.
        WidgetsBinding.instance.addPostFrameCallback((_) => old.dispose());
        _followRooms();
      }
    }
    _rooms?.client = widget.client;
    _rooms?.hold(offline: !widget.connected, forbidden: !_mayWrite);
    _peeking?.hold(offline: !widget.connected, forbidden: !_mayWrite);
    if (widget.connected && !oldWidget.connected) {
      unawaited(_sendWaitingAnswers());
    }
    _attend();
    if ((widget.connected && !oldWidget.connected) ||
        widget.mobileAccess?['diagrams'] !=
            oldWidget.mobileAccess?['diagrams']) {
      // Not while the tree is built: the pictures that listen rebuild.
      scheduleMicrotask(_diagrams.retry);
    }
    if (widget.groupRequest != oldWidget.groupRequest &&
        (!_inRoom || _showSessions)) {
      _openRoom(_rooms?.project ?? '');
    }
    final target = widget.navigationTarget;
    if (target != null &&
        !identical(target.request, oldWidget.navigationTarget?.request)) {
      if (_busy) {
        _queuedNavigationId = target.id;
      } else if (_canRead) {
        _settings = false;
        _select(target.id);
        _focusComposer();
      }
    }
    if (_sessionId != null && widget.sessionsElsewhere.contains(_sessionId)) {
      _select(_firstSession(_sessions), chosen: false);
    }
    final accessChanged =
        oldWidget.mobileAccess?['mode'] != widget.mobileAccess?['mode'] ||
        _mobile && widget.mobileAccess!['enabled'] != true;
    if (!_canRead ||
        accessChanged ||
        oldWidget.connected != widget.connected ||
        oldWidget.active != widget.active) {
      _fresh = false;
      _syncWarning = null;
      // Read again now; it is said again if that fails.
      if (widget.connected && _refreshFailed) _error = null;
      _chosen.invalidate();
      // The Host may have closed an idle Agent in the meantime.
      _preparedId = null;
      _preparing = null;
      _listDirty = true;
      // A lost connection alone takes nothing off the screen.
      if (accessChanged) {
        _showReceiptArchive = false;
        _status = {};
        _view = {};
        _rows = const [];
        _tailMessage = null;
        _tailSessionId = null;
      }
      _sync.lastHistory = null;
      _historyCaughtUp = false;
      _sync.cancelPolling();
      _settingsController.invalidateProbePolling();
      if (_canControl && _settings) _scheduleProbePoll();
      if (_canRead) unawaited(_refresh());
    }
    if (oldWidget.expanded != widget.expanded) {
      _place.remember();
      _place.restoring = true;
      _restoreScroll();
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _lifecycle.dispose();
    unawaited(_sessionChanges?.cancel());
    _work?.dispose();
    _place.remember();
    _sync.dispose();
    _settingsController.dispose();
    _draft
      ..removeListener(_rememberDraft)
      ..removeListener(_suggest);
    // The edit was never sent, so the draft it pushed aside comes back.
    if ((_editing, _sessionId) case (final editing?, final id?)) {
      _memory
        ..saveDraft(id, editing.aside.text)
        ..saveAttachments(id, editing.aside.attachments)
        ..saveProject(id, editing.aside.project);
    }
    _suggestions.dispose();
    _finder.dispose();
    _chatFocus.dispose();
    _rooms?.dispose();
    _tailVersion.dispose();
    _draft.dispose();
    _draftFocus
      ..removeListener(_prepareAgent)
      ..dispose();
    _place.dispose();
    _adapter.dispose();
    _search.dispose();
    super.dispose();
  }

  @override
  bool get editable =>
      !_touch &&
      _mayWrite &&
      !_settings &&
      !_gone &&
      _record != null &&
      _record!['archived'] != true;

  @override
  bool get attachable => editable && _canControl && _view['chatVersion'] == 1;

  @override
  void attach(List<ManagementAttachment> files) {
    final id = _sessionId;
    if (id == null || !mounted || files.isEmpty) return;
    final next = managementAttached(_memory.attachments(id), files);
    setState(() {
      _memory.saveAttachments(id, next.files);
      _error = next.problem ?? _error;
    });
    if (!_touch) _draftFocus.requestFocus();
  }

  void _suggest() => _draftController.suggest();

  @override
  void edit(TextEditingValue Function(TextEditingValue draft) change) {
    if (!editable) return;
    _draft.value = change(_draft.value);
    _draftFocus.requestFocus();
  }

  void _prepareAgent() => _draftController.prepareAgent();

  @override
  Widget build(BuildContext context) {
    _drawnCaughtUp = _historyCaughtUp;
    _tailMessage = null;
    _tailSessionId = null;
    _look();
    _showWanted(_sessionId);
    final files = ManagementFileScope(
      access: _files,
      child: ManagementLinkScope(
        offline: !widget.connected,
        child: Material(
          color: Theme.of(context).colorScheme.surface,
          elevation: _single || widget.page ? 0 : 12,
          borderRadius: _single || widget.page
              ? null
              : BorderRadius.circular(12),
          clipBehavior: _single || widget.page ? Clip.none : Clip.antiAlias,
          child: Column(
            children: [
              if (_listed && !_sheet)
                Padding(
                  padding: const EdgeInsets.only(left: 10, right: 2, top: 4),
                  child: Row(
                    children: [
                      ?widget.leading,
                      Icon(
                        _touch ? Icons.support_agent : Icons.smart_toy_outlined,
                        size: 18,
                      ),
                      const SizedBox(width: 6),
                      Expanded(
                        child: LayoutBuilder(
                          builder: (context, box) => Row(
                            children: [
                              ConstrainedBox(
                                constraints: BoxConstraints(
                                  maxWidth: widget.openPlace == null
                                      ? box.maxWidth
                                      : box.maxWidth * 0.6,
                                ),
                                child: Tooltip(
                                  message: managementText(
                                    context,
                                    'Management Agent',
                                  ),
                                  child: ManagementText(
                                    'Management Agent',
                                    maxLines: 2,
                                    overflow: TextOverflow.ellipsis,
                                    style: Theme.of(context)
                                        .textTheme
                                        .titleMedium,
                                  ),
                                ),
                              ),
                              if (widget.openPlace case final place?) ...[
                                const SizedBox(width: 12),
                                Expanded(
                                  child: Align(
                                    alignment: Alignment.centerLeft,
                                    child: place,
                                  ),
                                ),
                              ],
                            ],
                          ),
                        ),
                      ),
                      _refreshButton(),
                      if (!_mobile)
                        IconButton(
                          tooltip: managementText(context, 'Settings'),
                          onPressed: _busy
                              ? null
                              : () {
                                  _place.remember();
                                  _place.restoring = true;
                                  setState(() {
                                    _settings = !_settings;
                                    _showReceiptArchive = false;
                                  });
                                  _settingsController.invalidateProbePolling();
                                  if (_settings)
                                    unawaited(_run(_loadPreferences));
                                  else
                                    _restoreScroll();
                                },
                          icon: const Icon(Icons.settings_outlined, size: 18),
                        ),
                      ..._panelButtons(),
                      ?widget.trailing,
                    ],
                  ),
                ),
              if (_mobile && !_canRead)
                Padding(
                  padding: const EdgeInsets.all(6),
                  child: ManagementText(widget.disconnectedMessage),
                ),
              if (_mobile && _canRead && !_canControl)
                const Padding(
                  padding: EdgeInsets.all(6),
                  child: ManagementText('Read-only access'),
                ),
              if (_busy &&
                  (_sessionId == null || _memory.outgoing(_sessionId!) == null))
                const LinearProgressIndicator(minHeight: 2),
              // The notice above already says that the Host is out of reach.
              if (_error != null && (widget.connected || !_refreshFailed))
                Padding(
                  padding: const EdgeInsets.all(6),
                  child: Text(
                    managementText(context, _error!),
                    style: TextStyle(
                      color: Theme.of(context).colorScheme.error,
                    ),
                  ),
                ),
              if (_syncWarning != null)
                Padding(
                  padding: const EdgeInsets.all(6),
                  child: Text(
                    managementText(context, _syncWarning!),
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ),
              if (_listed && _memory.pendingCreate != null)
                const Padding(
                  padding: EdgeInsets.all(6),
                  child: ManagementText(
                    'Session creation is pending. Retry using the same session ID.',
                  ),
                ),
              if (_listed && !_sheet) const Divider(height: 1),
              if (_gone && !_listed)
                const Expanded(child: ManagementGoneChat())
              else if (_settings)
                Expanded(
                  child: SingleChildScrollView(
                    padding: const EdgeInsets.all(12),
                    child: _configuration(),
                  ),
                )
              else
                Expanded(
                  child: LayoutBuilder(
                    builder: (context, constraints) {
                      if (_listed &&
                          (widget.expanded || widget.page) &&
                          constraints.maxWidth >= _twoPaneWidth) {
                        return Row(
                          children: [
                            _sidebar(),
                            const VerticalDivider(width: 1),
                            Expanded(
                              child: _inRoom
                                  ? _roomView(titled: true)
                                  : _gone
                                  ? const ManagementGoneChat()
                                  : _conversation(),
                            ),
                          ],
                        );
                      }
                      final inlineSessionSelector =
                          !_touch &&
                          !_inRoom &&
                          !_single &&
                          constraints.maxWidth >= 360 &&
                          MediaQuery.textScalerOf(context).scale(14) <= 16 &&
                          !_showSessions &&
                          !_showReceiptArchive &&
                          _record != null &&
                          _cache != null;
                      return Column(
                        children: [
                          if (!inlineSessionSelector && _listed)
                            _sessionSelector(),
                          Expanded(
                            child: _showSessions
                                ? _sidebar(compact: true)
                                : _inRoom
                                ? _roomView()
                                : _gone
                                ? const ManagementGoneChat()
                                : _conversation(
                                    inlineSessionSelector:
                                        inlineSessionSelector,
                                  ),
                          ),
                        ],
                      );
                    },
                  ),
                ),
            ],
          ),
        ),
      ),
    );
    final panel = ManagementEditorContextScope(
      source: widget.platform.editorContext,
      child: ManagementDiagrams(store: _diagrams, child: files),
    );
    // Also for texts that are marked one by one, and what they open.
    return DefaultSelectionStyle.merge(
      selectionColor: ManagementColors.selection,
      child: panel,
    );
  }
}
