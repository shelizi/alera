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
import 'src/management_chat_name.dart';
export 'src/management_chat_name.dart';
import 'src/management_chat_platform.dart';
import 'src/management_editor_context_card.dart';
import 'src/management_chat_agent_picker.dart';
import 'src/management_chat_cards.dart';
import 'src/management_chat_chrome.dart';
import 'src/management_chat_composer.dart';
import 'src/management_chat_draft_controller.dart';
import 'src/management_chat_rows.dart';
import 'src/management_chat_settings.dart';
import 'src/management_chat_settings_controller.dart';
import 'src/management_chat_sidebar.dart';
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

/// The buttons of a panel that can have a window of its own.
class ManagementPanelWindow {
  const ManagementPanelWindow({
    required this.floating,
    required this.onMove,
    this.keepsOnTop = false,
    this.onKeepOnTop,
  });

  /// Whether it is in its own window now.
  final bool floating;
  final VoidCallback onMove;
  final bool keepsOnTop;
  final ValueChanged<bool>? onKeepOnTop;
}

class ManagementAgentPanel extends StatefulWidget {
  const ManagementAgentPanel({
    super.key,
    required this.client,
    required this.memory,
    required this.onClose,
    this.expanded = false,
    this.onToggleSize,
    this.mobileAccess,
    this.touch,
    this.leading,
    this.trailing,
    this.openPlace,
    this.connected = true,
    this.disconnectedMessage = 'Disconnected · cached history only',
    this.active = true,
    this.navigationTarget,
    this.onlySessionId,
    this.page = false,
    this.attention,
    this.groupRequest,
    this.onChoose,
    this.sessionsElsewhere = const {},
    this.onShowElsewhere,
    this.roomElsewhere = false,
    this.onChosen,
    this.composerBuilder,
    this.platform = const ManagementChatPlatform(),
    this.takesKeyboard = false,
    this.window,
  });
  final ManagementAgentClient client;
  final ManagementSessionMemory memory;
  final VoidCallback onClose;
  final bool expanded;
  final VoidCallback? onToggleSize;

  /// Null for the authenticated desktop surface. Remote policy never exposes adapter paths.
  final ManagementJson? mobileAccess;

  /// Whether it is used with a finger and a keyboard on the screen. Null takes
  /// that from [mobileAccess]; a browser on a computer has a remote policy but
  /// a mouse and a keyboard.
  final bool? touch;

  /// Buttons of the app at both ends of the first row, where a phone has no
  /// room for a row of its own above the panel.
  final Widget? leading;
  final Widget? trailing;

  /// What is open in the app, usually a [ManagementOpenPlace]. Null where the
  /// app shows that already.
  final Widget? openPlace;
  final bool connected;

  /// Explains why nothing can be sent while [connected] is false.
  final String disconnectedMessage;
  final bool active;
  final ({Object request, String id})? navigationTarget;

  /// Shows exactly this conversation as a plain page: it never changes to
  /// another one, and a missing one is explained instead of replaced.
  final String? onlySessionId;

  /// Fills a page, so it neither floats nor can be collapsed.
  final bool page;

  /// What waits in the conversations, shown at the list of them. What is on
  /// screen counts as seen.
  final ManagementAttention? attention;

  /// Another one leads back to the group chat, whatever is shown.
  final Object? groupRequest;

  /// Opens another conversation, or the group chat for null, in place of this
  /// panel. With it, a page of one conversation has the list of all of them.
  final void Function(String? id, String title)? onChoose;

  /// Conversations another panel already shows. They are handed to
  /// [onShowElsewhere], so a conversation never has two composers.
  final Set<String> sessionsElsewhere;
  final ValueChanged<String>? onShowElsewhere;

  /// Another panel shows the group chat, so this one opens with a conversation.
  final bool roomElsewhere;

  /// Told what a person chose, null for the group chat, so that it opens again
  /// next time. A conversation that is gone gives way to the group chat then.
  final ValueChanged<String?>? onChosen;
  final ManagementComposerBuilder? composerBuilder;
  final ManagementChatPlatform platform;

  /// Whether the composer has the keyboard from the start.
  final bool takesKeyboard;

  /// Null where the panel cannot have a window of its own.
  final ManagementPanelWindow? window;
  @override
  State<ManagementAgentPanel> createState() => _ManagementAgentPanelState();
}

class _ManagementAgentPanelState extends State<ManagementAgentPanel>
    implements ManagementComposerEditor {
  bool get _single => widget.onlySessionId != null;

  /// Whether all conversations are listed beside or above this one.
  bool get _listed => !_single || widget.onChoose != null;
  bool get _mobile => widget.mobileAccess != null;
  bool get _touch => widget.touch ?? _mobile;

  /// On a phone the title is given up, so its buttons share the row of the
  /// conversation and the messages get the height.
  bool get _sheet =>
      (_touch && widget.onToggleSize != null || widget.leading != null) &&
      MediaQuery.sizeOf(context).width < _twoPaneWidth;

  /// Whether this person may write at all, reachable Host or not. The composer
  /// and what was loaded stay while only the latter is missing.
  bool get _mayWrite => !_mobile || widget.mobileAccess!['canControl'] == true;
  bool get _linked => widget.connected && widget.active;
  bool get _canControl => _linked && _mayWrite;
  bool get _mayReview =>
      _mayWrite && (!_mobile || widget.mobileAccess!['canReview'] == true);

  /// What was read last still shows as it was while the Host is unreachable.
  bool get _shown => _fresh || !_linked;
  bool get _canReview =>
      _canControl && (!_mobile || widget.mobileAccess!['canReview'] == true);
  bool get _canRead =>
      widget.connected &&
      widget.active &&
      (!_mobile || widget.mobileAccess!['enabled'] == true);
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

  ManagementEditingState? get _editing => _draftController.editing;

  bool _finding = false;
  final _find = TextEditingController();
  final _findFocus = FocusNode();
  String? _found;

  List<ManagementTranscriptRow> _rows = const [];
  final _tailVersion = ValueNotifier<int>(0);
  ManagementMessage? _tailMessage;
  String? _tailSessionId;

  /// Answers that arrived while this chat was open, by how much of each is
  /// shown. Anything loaded as history is complete from the start.
  final _revealed = <String, int>{};
  final _recall = ManagementRecall();

  /// Set once per turn, so the clock never jumps between two polls.
  ({String turn, DateTime at})? get _turnStarted =>
      _draftController.turnStarted;
  late final ManagementChatDraftController _draftController;

  /// A finished request is being confirmed. Nothing is known to be wrong.
  bool _settling = false;
  late final ManagementChatSyncController _sync;

  List<ManagementJson> get _sessions => _sync.sessions;
  set _sessions(List<ManagementJson> value) => _sync.sessions = value;
  ManagementJson get _status => _sync.status;
  set _status(ManagementJson value) => _sync.status = value;
  ManagementJson get _view => _sync.view;
  set _view(ManagementJson value) => _sync.view = value;
  bool get _refreshing => _sync.refreshing;
  set _refreshing(bool value) => _sync.refreshing = value;
  bool get _refreshAgain => _sync.refreshAgain;
  set _refreshAgain(bool value) => _sync.refreshAgain = value;
  bool get _loadingOlder => _sync.loadingOlder;
  bool get _fresh => _sync.fresh;
  set _fresh(bool value) => _sync.fresh = value;
  bool get _listLoaded => _sync.listLoaded;
  bool get _listDirty => _sync.listDirty;
  set _listDirty(bool value) => _sync.listDirty = value;
  bool get _historyCaughtUp => _sync.historyCaughtUp;
  set _historyCaughtUp(bool value) => _sync.historyCaughtUp = value;
  DateTime? get _lastList => _sync.lastList;
  String? get _error => _sync.error;
  set _error(String? value) => _sync.error = value;
  String? get _syncWarning => _sync.syncWarning;
  set _syncWarning(String? value) => _sync.syncWarning = value;
  String? get _preparedId => _sync.preparedId;
  set _preparedId(String? value) => _sync.preparedId = value;
  Future<String?>? get _preparing => _sync.preparing;
  set _preparing(Future<String?>? value) => _sync.preparing = value;

  late final ManagementChatSettingsController _settingsController;

  ManagementJson? get _preferences => _settingsController.preferences;
  List<ManagementJson> get _providers => _settingsController.providers;
  String? get _prefProvider => _settingsController.prefProvider;
  set _prefProvider(String? value) => _settingsController.prefProvider = value;
  bool get _mcpEnabled => _settingsController.mcpEnabled;

  String? _sessionId;
  String? _queuedNavigationId;
  bool _settings = false;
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
  int _selectionEpoch = 0;
  ManagementSessionMemory get _memory => widget.memory;
  ManagementSessionCache? get _cache =>
      _sessionId == null ? null : _memory.cache(_sessionId!);
  String? get _generation => _status['generation'] as String?;
  String? get _turn => _status['turnId'] as String?;
  ManagementScope? get _scope => _sessionId == null || _generation == null
      ? null
      : ManagementScope(_sessionId!, _generation!);
  ManagementJson? get _record => switch (_recordRow) {
    final row? => managementJson(row['record']),
    null => null,
  };

  ManagementJson? get _recordRow {
    if (_view['record'] is Map) return _view;
    for (final row in _sessions) {
      if (managementJson(row['record'])['id'] == _sessionId) return row;
    }
    return null;
  }

  String get _phase => _status['phase'] as String? ?? 'loading';
  bool get _configPending => _status['configChangePending'] == true;
  bool get _working =>
      const ['queued', 'running', 'cancelling'].contains(_phase);
  bool get _active => !['stopped', 'failed', 'loading'].contains(_phase);
  bool _isCurrent(String id, int epoch) =>
      mounted && !_disposed && _sessionId == id && _selectionEpoch == epoch;
  bool _recent(DateTime? value, int milliseconds) =>
      value != null &&
      DateTime.now().difference(value).inMilliseconds < milliseconds;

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
    _sessionId = widget.onlySessionId ?? _memory.selectedId;
    if (widget.sessionsElsewhere.contains(_sessionId)) _sessionId = null;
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
    unawaited(_sendWaitingAnswers());
    _draft
      ..addListener(_rememberDraft)
      ..addListener(_suggest);
    _find.addListener(_findChanged);
    _draftFocus.addListener(_prepareAgent);
    if (widget.navigationTarget != null || widget.takesKeyboard) {
      _focusComposer();
    }
    unawaited(_refresh());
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

  /// Whether someone can see the messages of the chat.
  bool get _reads =>
      _onScreen &&
      _uncovered &&
      widget.active &&
      !_inRoom &&
      !_showSessions &&
      !_settings &&
      !_showReceiptArchive;

  /// Out of view the end is not followed, so what comes in the meantime starts
  /// below what was seen last.
  void _attendPlace() {
    final reads = _reads;
    if (reads == _wasRead) return;
    _wasRead = reads;
    if (reads) {
      if (_held) unawaited(_refresh());
    } else if (_place.following && _sessionId != null) {
      _held = true;
    }
  }

  /// Remembers what is on screen after the next frame.
  void _look() {
    if (_looking) return;
    _looking = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _looking = false;
      _seePlace();
    });
  }

  void _seePlace() {
    if (mounted) _attendPlace();
    final (id, messages) = (_sessionId, _cache?.messages);
    if (!mounted ||
        _place.restoring ||
        _held ||
        !_reads ||
        id == null ||
        messages == null ||
        messages.isEmpty) {
      return;
    }
    final top = _place.topRow;
    if (top == null) return;
    final row = _place.rowKeys.indexOf(top.id);
    if (row < 0 || row >= _rows.length || _rows[row].start >= messages.length) {
      return;
    }
    final last = messages.last;
    if ((messages[_rows[row].start].key, last.key) case (
      final message?,
      final key?,
    )) {
      _memory.places.setChat(id, (
        message: message,
        bottom: top.bottom,
        last: key,
        length: last.text.length,
        ended: _place.following,
      ));
    }
  }

  /// Once all that is new was read: follows the end again when there is
  /// nothing, and stays at what was seen last otherwise.
  void _settleHeld() {
    final id = _sessionId;
    if (!_held || !_reads || id == null || !_historyCaughtUp) return;
    final messages = _cache?.messages ?? const <ManagementMessage>[];
    final place = _memory.places.chat(id);
    final at = place == null
        ? -1
        : messages.indexWhere((message) => message.key == place.last);
    final more = at >= 0 && at < messages.length - 1;
    if (!more && (at < 0 || messages[at].text.length <= (place?.length ?? 0))) {
      _place.setFollowing(true);
      return _scrollToLatest(id, _selectionEpoch);
    }
    setState(() {
      _place.setFollowing(false);
      _leftAt = place!.last;
      _unreadFrom = more ? messages[at + 1].key : null;
    });
    _place.updateJump();
  }

  void _workChanged() {
    if (mounted) setState(() {});
  }

  void _onSessionChanged(String? id) {
    if (!mounted || _disposed || !_canRead) return;
    _sync.noteListChange();
    if (id != null && id != _sessionId) return;
    if (_refreshing || _loadingOlder || _busy) {
      _refreshAgain = true;
      return;
    }
    _sync.cancelPolling();
    unawaited(_refresh());
  }

  void _roomsChanged() {
    // The list beside a conversation only counts what is unread.
    if (!mounted || _single) return;
    // Leaving it is remembered where it is left.
    if (_rooms!.project case final project?) _memory.selectedRoom = project;
    setState(() {});
  }

  /// A phone learns them together with its access.
  Future<List<String>> _phoneAgents() async => managementAgentsInOrder(
    (widget.mobileAccess?['providers'] as List? ?? const [])
        .whereType<String>(),
    widget.mobileAccess?['defaultProvider'],
  );

  bool get _inRoom => _rooms?.project != null && _rooms!.supported;

  /// Conversations that wait for the user, without the one on screen.
  Map<String, ({int pending, int results})> get _waiting => {
    for (final MapEntry(:key, :value)
        in (widget.attention?.waiting ?? const {}).entries)
      if (_inRoom || key != _sessionId) key: value,
  };

  void _attend() {
    if (_sessionId case final id? when !_inRoom) {
      widget.attention?.acknowledge(id);
    }
  }

  /// Empty for all projects. Null goes back to the chat.
  void _openRoom(String? id) {
    if (_rooms == null) return;
    _place.remember();
    if (_single) return widget.onChoose!(null, '');
    _memory.selectedRoom = id;
    _rooms!.open(id);
    if (id == null) _place.restoring = true;
    if (_showSessions) _toggleSessionList();
    if (id == null) _restoreScroll();
    // Out of sight, the dock may take the conversation.
    if (id != null && widget.page) {
      _select(null, refresh: false, chosen: false);
    }
  }

  /// Opening a chat on purpose is a request to write in it.
  void _focusComposer() {
    if (_mobile) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _draftFocus.requestFocus();
    });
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
    _rooms?.client = widget.client;
    _rooms?.hold(offline: !widget.connected, forbidden: !_mayWrite);
    _peeking?.hold(offline: !widget.connected, forbidden: !_mayWrite);
    if (widget.connected && !oldWidget.connected) {
      unawaited(_sendWaitingAnswers());
    }
    _attend();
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
      _selectionEpoch++;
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

  void _syncDraft(String id) {
    final draft = _memory.draft(id);
    if (_draft.text != draft) {
      _draft.value = TextEditingValue(
        text: draft,
        selection: TextSelection.collapsed(offset: draft.length),
      );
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
    _find.dispose();
    _findFocus.dispose();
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

  Future<void> _takeFiles(
    Future<List<ManagementAttachment>> Function() choose,
  ) async {
    final id = _sessionId;
    try {
      final files = await choose();
      if (mounted && _sessionId == id) attach(files);
    } catch (error) {
      if (!mounted) return;
      setState(() => _error = managementPickProblem(error));
    }
  }

  bool get _pastesPictures =>
      widget.platform.hasPastedFiles != null &&
      widget.platform.pastedFiles != null &&
      _view['chatVersion'] == 1;

  void _takePictures(Future<List<ManagementAttachment>> Function() choose) =>
      unawaited(_takeFiles(choose));

  List<ManagementAttachment> get _attached => _draftController.attached;

  void _suggest() => _draftController.suggest();

  void _choose(ManagementSuggestion item) => _draftController.choose(item);

  void _setDraft(String id, ManagementDraftMessage message) =>
      _draftController.setDraft(id, message);

  void _quote(String text) => _draftController.quote(text);

  void _startEditing(ManagementMessage message) =>
      _draftController.startEditing(message);

  void _stopEditing() => _draftController.stopEditing();

  /// The Host removed messages, so what was read before is not valid.
  void _forgetTranscript() {
    _sync.lastHistory = null;
    _sync.lastSavedCursor = null;
    _historyCaughtUp = false;
    _draftController.resetTranscriptState();
    _revealed.clear();
    _toolDetails.clear();
    _found = null;
  }

  Future<void> _fork(ManagementMessage message) => _draftController.fork(
    message,
    (truncated) =>
        managementText(context, '{title} (Fork)', {'title': truncated}),
  );

  void _sendNow(String id, int index) => _draftController.sendNow(id, index);

  Future<ManagementToolDetail?> _toolDetail(
    String id,
    ManagementToolCall tool,
  ) async {
    final detail = await widget.client.toolDetail(
      id,
      tool.generation,
      tool.id!,
    );
    if (detail != null) {
      _toolDetails.remove(tool.key);
      _toolDetails[tool.key] = detail;
      while (_toolDetails.length > 32) {
        _toolDetails.remove(_toolDetails.keys.first);
      }
    }
    return detail;
  }

  /// Text fields let go of the focus when something beside them is clicked.
  void _keepChatFocus() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && !_chatFocus.hasFocus) _chatFocus.requestFocus();
    });
    WidgetsBinding.instance.scheduleFrame();
  }

  void _openFind() {
    setState(() => _finding = true);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _findFocus.requestFocus();
      _find.selection = TextSelection(
        baseOffset: 0,
        extentOffset: _find.text.length,
      );
    });
    unawaited(_findEarlier());
  }

  void _closeFind() {
    setState(() {
      _finding = false;
      _found = null;
    });
    if (!_touch) _draftFocus.requestFocus();
  }

  void _findChanged() {
    if (!_finding) return;
    final matches = managementFindMatches(
      _cache?.messages ?? const [],
      _find.text,
    );
    if (!matches.contains(_found)) {
      _found = matches.lastOrNull;
      if (_found != null) _showMessage(_found!);
    }
    setState(() {});
    unawaited(_findEarlier());
  }

  void _stepFind(int step) {
    final matches = managementFindMatches(
      _cache?.messages ?? const [],
      _find.text,
    );
    if (matches.isEmpty) return;
    final at = matches.indexOf(_found ?? '');
    setState(() => _found = matches[(at + step) % matches.length]);
    _showMessage(_found!);
  }

  bool _findingEarlier = false;

  /// A search covers the whole chat, so earlier pages are read for it.
  Future<void> _findEarlier() async {
    if (_findingEarlier) return;
    _findingEarlier = true;
    try {
      while (mounted &&
          _finding &&
          _canRead &&
          _find.text.trim().isNotEmpty &&
          _cache?.hasOlder == true &&
          !_cache!.localLimit) {
        final before = _cache!.beforeSequence;
        await _loadOlder();
        if (!mounted || !_finding) return;
        if (_found == null) _findChanged();
        // Busy with something else, or the connection is gone for a moment.
        if (_cache?.beforeSequence == before) {
          await Future<void>.delayed(const Duration(milliseconds: 400));
        }
      }
    } finally {
      _findingEarlier = false;
      if (mounted) setState(() {});
    }
  }

  /// Goes to the request that the editor's prompt box asked to see.
  void _showWanted(String? id) {
    if (id == null) return;
    final source = widget.platform.editorContext;
    final wanted = source?.wanted(id);
    if (wanted == null) return;
    final message = _cache?.messages
        .where(
          (message) =>
              message.kind == 'user' &&
              message.text.contains('alera-edit:$wanted'),
        )
        .lastOrNull;
    if (message == null) return;
    source!.shown();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _sessionId == id) _showMessage(message.key!);
    });
  }

  /// Unfolds and scrolls to one message of the loaded history.
  void _showMessage(String key) {
    final id = _sessionId;
    final messages = _cache?.messages;
    if (id == null || messages == null) return;
    final index = messages.indexWhere((message) => message.key == key);
    if (index < 0) return;
    if (messages[index].kind == 'thought') _remember(_openThoughts, key);
    for (final row in managementTranscriptRows(
      messages,
      live: _working && _shown,
    )) {
      if ((row.kind == ManagementRowKind.turn ||
              row.kind == ManagementRowKind.routine ||
              row.kind == ManagementRowKind.routines) &&
          row.start <= index &&
          index < row.end) {
        _remember(_openTurns, row.key);
      }
      // A thought between two calls is one of the steps behind their line.
      if (row.kind == ManagementRowKind.tools &&
          row.covers(index) &&
          messages[index].kind == 'thought') {
        _remember(_expandedToolGroups, 'tool-$id-${row.key}');
      }
    }
    setState(() {});
    _place.show(
      () => mounted && _sessionId == id
          ? _rows.indexWhere((row) => row.covers(index))
          : -1,
    );
  }

  /// The message of the person whose turn has this row.
  String? _railKeyOf(int row) {
    final messages = _cache?.messages;
    if (messages == null || row >= _rows.length) return null;
    final last = _rows[row].end.clamp(0, messages.length);
    for (var i = last - 1; i >= 0; i--) {
      if (messages[i].kind == 'user') return messages[i].key;
    }
    return null;
  }

  @override
  void edit(TextEditingValue Function(TextEditingValue draft) change) {
    if (!editable) return;
    _draft.value = change(_draft.value);
    _draftFocus.requestFocus();
  }

  /// Another conversation is never chosen for a page that shows only one.
  bool get _gone =>
      _single &&
      _listLoaded &&
      !_sessions.any(
        (row) => managementJson(row['record'])['id'] == widget.onlySessionId,
      );

  String? _firstSession(List<ManagementJson> sessions) => sessions
      .map((row) => managementJson(row['record'])['id'])
      .whereType<String>()
      .where((id) => !widget.sessionsElsewhere.contains(id))
      .firstOrNull;

  /// [chosen] is false when only the list changed. Nobody asked to leave the
  /// group chat then.
  void _select(String? id, {bool refresh = true, bool chosen = true}) {
    if (widget.onChoose case final choose?
        when chosen && id != null && id != widget.onlySessionId) {
      _place.remember();
      final row = _sessions
          .where((row) => managementJson(row['record'])['id'] == id)
          .firstOrNull;
      return choose(id, row == null ? '' : managementChatName(context, row));
    }
    if (_single && id != widget.onlySessionId) return;
    if (id != null && widget.sessionsElsewhere.contains(id)) {
      if (_showSessions) _toggleSessionList();
      widget.onShowElsewhere?.call(id);
      return;
    }
    if (chosen && id != null) widget.onChosen?.call(id);
    if (chosen && _inRoom) _openRoom(null);
    if (_sessionId == id) {
      // Another panel may have shown it behind the group chat.
      if (id != null) _syncDraft(id);
      if (chosen && _showSessions) _toggleSessionList();
      return;
    }
    _place.remember();
    _stopEditing();
    setState(() {
      _finding = false;
      _found = null;
      _place.stopShowing();
      _toolDetails.clear();
      _place.railCurrent.value = null;
      _sessionId = id;
      _attend();
      _preparedId = null;
      _preparing = null;
      if (chosen) {
        _showSessions = false;
        _search.clear();
      }
      _showReceiptArchive = false;
      _memory.selectedId = id;
      _selectionEpoch++;
      _status = {};
      _view = {};
      _fresh = false;
      _error = null;
      _syncWarning = null;
      _rows = const [];
      _tailMessage = null;
      _tailSessionId = null;
      _sync.lastHistory = null;
      _sync.lastSavedCursor = null;
      _historyCaughtUp = false;
      _place.restoring = true;
      _forceFollow = _held = false;
      _unreadFrom = _leftAt = null;
      _place.userScrolling = false;
      _draftController.knownAnswers = null;
      _revealed.clear();
      _recall.reset();
      _draftController.turnStarted = null;
      final draft = id == null ? '' : _memory.draft(id);
      _draft.value = TextEditingValue(
        text: draft,
        selection: TextSelection.collapsed(offset: draft.length),
      );
    });
    _restoreScroll();
    if (refresh) unawaited(_refresh());
  }

  void _toggleSessionList() {
    if (!_showSessions) _place.remember();
    setState(() {
      _showSessions = !_showSessions;
      _waitedFirst = _showSessions ? _waiting.keys.toSet() : const {};
      _showReceiptArchive = false;
      if (!_showSessions) {
        _search.clear();
        _place.restoring = true;
      }
    });
    if (!_showSessions) _restoreScroll();
  }

  /// Shows what was on screen last, or the end when that is not known. While
  /// the messages are not loaded this waits for the next refresh.
  void _restoreScroll() {
    final id = _sessionId;
    if (id == null) return;
    final epoch = _selectionEpoch;
    final cache = _memory.cache(id);
    if (!_memory.places.isReady ||
        !cache.historyLoaded && cache.messages.isEmpty) {
      return;
    }
    final place = _memory.places.chat(id);
    final at = place == null
        ? -1
        : cache.messages.indexWhere((message) => message.key == place.message);
    if (at < 0) {
      _held = false;
      _memory.saveFollowsEnd(id, true);
      return _place.restore(null, ready: () => _isCurrent(id, epoch));
    }
    setState(() {
      // The rows are built from there on, however far up it is.
      _memory
        ..saveHistoryOrigin(id, place!.message)
        ..saveFollowsEnd(id, place.ended);
      _held = place.ended;
      _leftAt ??= place.last;
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_isCurrent(id, epoch) || !_place.restoring) return;
      final row = _rows.indexWhere((row) => row.end > at);
      if (row < 0 || row >= _place.rowKeys.length) return;
      _place.placeAt(
        _place.rowKeys[row],
        place!.bottom,
        start: 0,
        still: () => _isCurrent(id, epoch),
        onThere: () {
          _place.updateJump();
          _settleHeld();
          _look();
        },
      );
    });
  }

  void _scrollToLatest(String id, int epoch) =>
      _place.scrollToLatest(() => _isCurrent(id, epoch));

  Future<void> _loadPreferences() =>
      _settingsController.loadPreferences(loadAdapter: _loadAdapter);

  Widget _composer(Widget composer) =>
      widget.composerBuilder?.call(context, this, composer) ?? composer;

  void _scheduleProbePoll() => _settingsController.scheduleProbePoll();

  void _loadAdapter() {
    final paths = managementJson(
      managementJson(_preferences!['preferences'])['adapterPaths'],
    );
    _adapter.text = paths[_prefProvider]?.toString() ?? '';
  }

  Future<void> _save() => _settingsController.save(
    adapterPath: _adapter.text,
    loadAdapter: _loadAdapter,
    closeSettings: () {
      if (mounted) setState(() => _settings = false);
    },
  );

  void _schedule({bool immediate = false}) =>
      _sync.schedule(immediate: immediate);

  Future<void> _refresh() async {
    if (_disposed || !_canRead) return;
    unawaited(_work?.showChat(_sessionId));
    var requestEpoch = _selectionEpoch;
    if (_refreshing || _loadingOlder || _busy) {
      _refreshAgain = true;
      return;
    }
    _refreshing = true;
    _refreshAgain = false;
    _sync.cancelPolling();
    var statusVerified = false;
    var listFailed = false;
    try {
      if (_listDirty || !_recent(_lastList, 2200)) {
        try {
          final list = await _sync.syncSessionList(
            isCurrent: () =>
                mounted && _canRead && requestEpoch == _selectionEpoch,
            busy: () => _busy,
          );
          if (list == null) return;
          final sessions = list.sessions;
          final ids = list.ids;
          if (!list.sameList) setState(() {});
          final pending = _memory.pendingCreate;
          if (_listed && pending != null && ids.contains(pending['id'])) {
            _memory.pendingCreate = null;
            _select(pending['id'] as String, refresh: false);
            if (_single) return;
          } else if (_single) {
            if (!ids.contains(_sessionId)) return;
          } else if (!(widget.page && _inRoom) &&
              (_sessionId == null || !ids.contains(_sessionId))) {
            if (_sessionId != null &&
                widget.onChosen != null &&
                !widget.roomElsewhere &&
                !_inRoom) {
              _openRoom('');
            }
            _select(_firstSession(sessions), refresh: false, chosen: false);
          }
        } catch (_) {
          if (!mounted || !_canRead || requestEpoch != _selectionEpoch || _busy)
            return;
          _listDirty = true;
          if (_sessionId == null) rethrow;
          listFailed = true;
        }
      }
      final id = _sessionId;
      if (id == null) {
        final failed =
            _error?.startsWith('Could not refresh Management Agent') == true;
        if (failed || _syncWarning != null) {
          setState(() {
            _syncWarning = null;
            if (failed) _error = null;
          });
        }
        return;
      }
      requestEpoch = _selectionEpoch;
      final epoch = _selectionEpoch;
      final beforeCache = _memory.cache(id);
      final beforeMessages = beforeCache.messages;
      final beforeCount = beforeMessages.length;
      final beforeLast = beforeMessages.lastOrNull;
      final beforeLastKey = beforeLast?.key;
      final beforeLastKind = beforeLast?.kind;
      final beforeLastText = beforeLast?.text;
      final beforeLastActionId = beforeLast?.actionId;
      final beforeLastAttachmentsLen = beforeLast?.attachments.length ?? 0;
      final beforePrev = beforeCount >= 2
          ? beforeMessages[beforeCount - 2]
          : null;
      final beforePrevKey = beforePrev?.key;
      final beforePrevText = beforePrev?.text;
      final beforeHasOlder = beforeCache.hasOlder;
      final beforeHistoryLoaded = beforeCache.historyLoaded;
      final beforeGap = beforeCache.historyGap;
      final beforePruned = beforeCache.historyPruned;
      final beforeLocalLimit = beforeCache.localLimit;
      final beforeHasOutgoing = _memory.outgoing(id) != null;
      final beforeSyncWarning = _syncWarning;
      var statusChanged = false;
      final synced = await _sync.syncConversation(
        id: id,
        isCurrent: () => _isCurrent(id, epoch),
        busy: () => _busy,
        drawnCaughtUp: _drawnCaughtUp,
        syncDraft: _syncDraft,
        forgetTranscript: () {
          _forgetTranscript();
          _forceFollow = true;
        },
        statusApplied: (changed) {
          if (changed) {
            statusChanged = true;
            setState(() {});
          }
          _trackTurn();
          _suggest();
          _prepareAgent();
        },
        markStatusVerified: () {
          statusVerified = true;
        },
      );
      if (synced == null) return;
      final cache = synced.cache;
      final beforeVersion = synced.beforeVersion;
      final changed = synced.changed;
      final arrived = synced.arrived;
      if (!_isCurrent(id, epoch)) return;
      if (_syncWarning != null || listFailed) {
        setState(
          () => _syncWarning = listFailed
              ? 'Session list sync interrupted. Retrying automatically.'
              : null,
        );
      }
      final news =
          cache.version != beforeVersion ||
          _place.restoring ||
          arrived ||
          _drawnCaughtUp != _historyCaughtUp;
      if (news) {
        _noticeAnswers(cache.messages);
        // Whether the reader is at the end is known from their own scrolling,
        // never from a position captured when polling started.
        if (_forceFollow) _place.setFollowing(true);
        final follow = _place.following;
        final afterMessages = cache.messages;
        final tailOnly =
            !statusChanged &&
            !_place.restoring &&
            !arrived &&
            _drawnCaughtUp == _historyCaughtUp &&
            beforeSyncWarning == null &&
            !listFailed &&
            !_finding &&
            _rows.isNotEmpty &&
            _rows.last.kind == ManagementRowKind.message &&
            _rows.last.start == afterMessages.length - 1 &&
            _rows.last.end == afterMessages.length &&
            beforeCount > 0 &&
            afterMessages.length == beforeCount &&
            beforeLastKey != null &&
            beforeLastKind == 'assistant' &&
            afterMessages.last.key == beforeLastKey &&
            afterMessages.last.kind == 'assistant' &&
            afterMessages.last.text != beforeLastText &&
            afterMessages.last.actionId == beforeLastActionId &&
            afterMessages.last.attachments.length == beforeLastAttachmentsLen &&
            beforeHasOlder == cache.hasOlder &&
            beforeHistoryLoaded == cache.historyLoaded &&
            beforeGap == cache.historyGap &&
            beforePruned == cache.historyPruned &&
            beforeLocalLimit == cache.localLimit &&
            beforeHasOutgoing == (_memory.outgoing(id) != null) &&
            (beforeCount < 2 ||
                (afterMessages[beforeCount - 2].key == beforePrevKey &&
                    afterMessages[beforeCount - 2].text == beforePrevText));
        if (tailOnly) {
          _tailSessionId = id;
          _tailMessage = afterMessages.last;
          _tailVersion.value++;
        } else {
          _tailMessage = null;
          _tailSessionId = null;
          setState(() {});
        }
        if (_place.restoring) {
          _restoreScroll();
        } else if (follow) {
          _scrollToLatest(id, epoch);
        }
      }
      if (!_place.restoring) _settleHeld();
      // Without a frame nothing else notices that the place was reached.
      if (!changed && !news) _seePlace();
      _forceFollow = false;
      _sendNextQueued(id);
    } catch (_) {
      if (mounted && _canRead && !_busy && requestEpoch == _selectionEpoch) {
        _historyCaughtUp = false;
        setState(() {
          if (statusVerified) {
            _syncWarning = 'History sync interrupted. Cached messages retained; retrying automatically.';
          } else {
            _fresh = false;
            _syncWarning = null;
            _listDirty = true;
            _error = 'Could not refresh Management Agent. Cached history is read-only until reconnected.';
          }
        });
      }
    } finally {
      _refreshing = false;
      if (!_disposed && !_busy && !_loadingOlder)
        _schedule(immediate: _refreshAgain);
    }
  }

  Future<void> _run(Future<void> Function() action) async {
    if (_busy || !_canControl) return;
    _sync.cancelPolling();
    setState(() {
      _busy = true;
      _showReceiptArchive = false;
      _selectionEpoch++; // Invalidate reads that started before this mutation.
      _error = null;
    });
    try {
      await action();
    } catch (_) {
      if (mounted)
        setState(() {
          _fresh = false;
          _error = 'Request failed or its outcome is unknown. Inspect current state before retrying.';
        });
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _fresh = false;
          _settling = _error == null;
        });
        _listDirty = true;
        final requested = _queuedNavigationId;
        _queuedNavigationId = null;
        if (requested != null && _canRead) {
          _settings = false;
          _select(requested, refresh: false);
        }
        await _refresh();
        if (mounted) setState(() => _settling = false);
      }
    }
  }

  Future<void> _loadOlder() async {
    final id = _sessionId;
    if (id == null) return;
    final epoch = _selectionEpoch;
    await _sync.loadOlder(
      id: id,
      isCurrent: () => _isCurrent(id, epoch),
      busy: () => _busy,
      notify: () {
        if (mounted) setState(() {});
      },
      admitEarlierAnswers: (messages) {
        // Earlier answers were written long ago; they are not news.
        _draftController.knownAnswers?.addAll([
          for (final message in messages)
            if (message.kind == 'assistant' &&
                !_revealed.containsKey(message.key))
              ?message.key,
        ]);
      },
    );
  }

  Future<void> _create({bool chooseAgent = false, String? provider}) async {
    // Freeze the actual default provider and MCP policy in the retry ticket.
    // A failed response must never create a second conversation.
    if (!_canControl) return;
    if (_memory.pendingCreate == null) {
      final values = _mobile
          ? widget.mobileAccess!
          : managementJson((await widget.client.preferences())['preferences']);
      if (!mounted || !_canControl) return;
      var defaultProvider = values['defaultProvider'] as String?;
      ManagementJson? proposal;
      if (provider != null) {
        proposal = {
          'provider': provider,
          'title': 'New session',
          'mcpEnabled': _mobile
              ? widget.mobileAccess!['mcpEnabled'] == true
              : _mcpEnabled,
        };
      } else if (!chooseAgent) {
        if (defaultProvider == null) {
          await _loadPreferences();
          if (!mounted || !_canControl) return;
          defaultProvider = _prefProvider;
          if (defaultProvider == null) {
            final available = _providers
                .where((p) => _mobile || p['available'] == true)
                .map((p) => p['provider'])
                .whereType<String>()
                .toList();
            final current = _record?['provider'];
            defaultProvider = available.contains(current)
                ? current as String
                : available.firstOrNull;
          }
        }
        if (defaultProvider == null) {
          setState(() => _error = 'No available management Agent.');
          return;
        }
        proposal = {
          'provider': defaultProvider,
          'title': 'New session',
          'mcpEnabled': values['mcpEnabled'] == true,
        };
      } else {
        await _loadPreferences();
        if (!mounted || !_canControl) return;
        final locale = managementLocale(context);
        proposal = await showDialog<ManagementJson>(
          context: context,
          builder: (context) => ManagementLocaleScope(
            locale: locale,
            child: ManagementCreateSessionDialog(
              providers: _providers,
              defaultProvider: _prefProvider,
              mcpEnabled: _mcpEnabled,
              mcpAllowed:
                  !_mobile || widget.mobileAccess!['mcpEnabled'] == true,
            ),
          ),
        );
      }
      if (!mounted || !_canControl || proposal == null) return;
      _memory.pendingCreate = {'id': const Uuid().v4(), ...proposal};
    }
    final pending = _memory.pendingCreate!;
    final id = pending['id'] as String;
    final result = await widget.client.createSession(
      id: id,
      provider: pending['provider'] as String,
      title: pending['title'] as String,
      mcpEnabled: pending['mcpEnabled'] == true,
    );
    if (managementJson(result['record'])['id'] != id)
      throw const FormatException('Management creation identity mismatch');
    if (_memory.pendingCreate?['id'] == id) _memory.pendingCreate = null;
    if (!mounted) return;
    _listDirty = true;
    _settings = false;
    if (widget.onChoose != null) {
      _memory.sessionSummaries = [
        result,
        ..._sessions.where((row) => managementJson(row['record'])['id'] != id),
      ];
      return _select(id);
    }
    _select(id, refresh: false);
    setState(() {
      _view = result;
      _status = managementJson(result['live']);
      _sessions = [
        result,
        ..._sessions.where((row) => managementJson(row['record'])['id'] != id),
      ];
      _memory.sessionSummaries = List.of(_sessions);
    });
    if (!_touch) _draftFocus.requestFocus();
  }

  /// A chat with a view of its own stays the same chat. Its next Agent reads
  /// what was said so far.
  Future<void> _changeAgent(String provider) async {
    final id = _sessionId;
    final record = _record;
    if (id == null || record == null || record['provider'] == provider) return;
    final result = await widget.client.switchAgent(
      id: id,
      revision: record['revision'] as int,
      provider: provider,
    );
    if (managementJson(result['record'])['id'] != id)
      throw const FormatException('Management update identity mismatch');
    if (!mounted || _sessionId != id) return;
    setState(() {
      _view = result;
      _status = managementJson(result['live']);
      _preparing = null;
      _preparedId = null;
      _listDirty = true;
    });
    if (!_touch) _draftFocus.requestFocus();
    _prepareAgent();
  }

  Future<void> _editSession(ManagementJson record, String operation) async {
    if (!_canControl) return;
    final id = record['id'] as String;
    var title = record['title'] as String;
    var pinned = record['pinned'] == true;
    var archived = record['archived'] == true;
    switch (operation) {
      case 'rename':
        final locale = managementLocale(context);
        final result = await showDialog<String>(
          context: context,
          builder: (context) => ManagementLocaleScope(
            locale: locale,
            child: ManagementRenameSessionDialog(title: title),
          ),
        );
        if (!mounted || result == null) return;
        title = result;
      case 'pin':
        pinned = !pinned;
      case 'archive':
        archived = !archived;
      default:
        return;
    }
    if (!_canControl) return;
    final result = await widget.client.updateSession(
      id: id,
      revision: record['revision'] as int,
      title: title,
      pinned: pinned,
      archived: archived,
    );
    if (managementJson(result['record'])['id'] != id)
      throw const FormatException('Management update identity mismatch');
    if (mounted) _listDirty = true;
  }

  bool get _canSubmitDraft => _draftController.canSubmitDraft;

  void _prepareAgent() => _draftController.prepareAgent();

  bool get _canQueueDraft => _draftController.canQueueDraft;

  void _submitDraft() => _draftController.submitDraft();

  void _sendNextQueued(String id) => _draftController.sendNextQueued(id);

  void _resumeQueue(String id) => _draftController.resumeQueue(id);

  void _noticeAnswers(List<ManagementMessage> messages) =>
      _draftController.noticeAnswers(messages, _revealed);

  void _trackTurn() => _draftController.trackTurn();

  KeyEventResult _recallStep(int step) => _draftController.recallStep(step);

  Widget _configuration() => ManagementChatSettings(
    controller: _settingsController,
    adapter: _adapter,
    busy: _busy,
    onProviderChanged: (id) => setState(() {
      _prefProvider = id;
      _loadAdapter();
    }),
    onAdapterEdited: () => setState(() {}),
    onProbe: (id) =>
        unawaited(_run(() => _settingsController.probeProvider(id))),
    onRefreshProbe: () =>
        unawaited(_run(_settingsController.refreshProviderSnapshot)),
    onRefresh: () => unawaited(_run(_loadPreferences)),
    onSave: () => unawaited(_run(_save)),
  );

  // These are display-only projections of live/saved receipts. A malformed
  // item must never replace the entire panel with Flutter's ErrorWidget.
  List<ManagementJson> _reviewRows(Object? value) =>
      managementReviewRows(value);

  Widget _reviewCard(ManagementJson receipt, ManagementScope scope) =>
      buildManagementReviewCard(
        context,
        receipt: receipt,
        scope: scope,
        canDecide: !_busy && _fresh && _canReview,
        onDecide: (scope, turnId, actionId, approve) => unawaited(
          _run(() async {
            await widget.client.decide(scope, turnId, actionId, approve);
          }),
        ),
      );

  Widget _permissionCard(
    ManagementJson permission,
    ManagementScope scope,
    String turn,
  ) => buildManagementPermissionCard(
    permission: permission,
    scope: scope,
    turn: turn,
    enabled: !_busy && _fresh && _canReview,
    touch: _touch,
    onAnswer: (scope, turn, key, option) => unawaited(
      _run(() async {
        await widget.client.permission(scope, turn, key, option);
      }),
    ),
  );

  ButtonStyle get _compactIconStyle => IconButton.styleFrom(
    minimumSize: const Size(28, 28),
    padding: EdgeInsets.zero,
    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
    visualDensity: VisualDensity.standard,
  );

  ButtonStyle get _compactTextStyle => TextButton.styleFrom(
    minimumSize: const Size(0, 28),
    padding: const EdgeInsets.symmetric(horizontal: 5),
    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
    visualDensity: VisualDensity.standard,
  );

  Widget _refreshButton() => IconButton(
    tooltip: managementText(context, 'Refresh'),
    onPressed: _busy
        ? null
        : () {
            _listDirty = true;
            _tailMessage = null;
            _tailSessionId = null;
            _sync.lastHistory = null;
            unawaited(_refresh());
          },
    icon: const Icon(Icons.refresh, size: 18),
  );

  List<Widget> _panelButtons() => [
    if (widget.window case final window?) ...[
      if (window.onKeepOnTop case final keep?)
        IconButton(
          key: const Key('management-keep-on-top'),
          tooltip: managementText(context, 'Keep on Top'),
          isSelected: window.keepsOnTop,
          onPressed: () => keep(!window.keepsOnTop),
          icon: const Icon(Icons.push_pin_outlined, size: 18),
          selectedIcon: const Icon(Icons.push_pin, size: 18),
        ),
      IconButton(
        key: const Key('management-move-window'),
        tooltip: managementText(context, window.floating ? 'Dock' : 'Pop Out'),
        onPressed: window.onMove,
        icon: Icon(
          window.floating
              ? Icons.call_received
              : Icons.picture_in_picture_alt_outlined,
          size: 18,
        ),
      ),
    ],
    if (widget.onToggleSize != null)
      IconButton(
        tooltip: managementText(
          context,
          widget.expanded ? 'Compact panel' : 'Expand panel',
        ),
        onPressed: widget.onToggleSize,
        icon: Icon(
          widget.expanded ? Icons.fullscreen_exit : Icons.fullscreen,
          size: 18,
        ),
      ),
    if (!widget.page)
      IconButton(
        tooltip: managementText(context, 'Collapse'),
        onPressed: widget.onClose,
        icon: const Icon(Icons.close, size: 18),
      ),
  ];

  Widget _sessionSelector({Widget? status}) {
    final title = _inRoom
        ? managementText(context, 'Group Chat')
        : _record == null
        ? managementText(context, 'Choose session')
        : managementChatName(context, _recordRow!);
    return ManagementSessionSelector(
      title: title,
      status: status,
      inRoom: _inRoom,
      touch: _touch,
      sheet: _sheet,
      leading: widget.leading,
      openPlace: widget.openPlace,
      trailing: widget.trailing,
      showSessions: _showSessions,
      waitingCount: _waiting.values.fold(
        0,
        (sum, row) => sum + row.pending + row.results,
      ),
      iconStyle: _compactIconStyle,
      textStyle: _compactTextStyle,
      onToggleSessions: _toggleSessionList,
      openInTab: _inRoom ? widget.platform.openRoom : null,
      pendingCreate: _memory.pendingCreate != null,
      onCreate: _busy || !_canControl
          ? null
          : () => unawaited(_run(() => _create())),
      showRefresh: _sheet && _showSessions,
      refreshButton: _refreshButton,
      sessionMenu: () => _sessionMenu(_record),
      panelButtons: _panelButtons,
    );
  }

  String _sessionLabel(ManagementJson row) {
    final live = managementJson(row['live']);
    final pending = live['pendingApprovals'] as int? ?? 0;
    return "${managementChatName(context, row)}${pending > 0 ? ' · ${managementText(context, '{count} pending', {'count': pending})}' : ''}";
  }

  Widget _sessionMenu(ManagementJson? record) => ManagementSessionMenu(
    record: record,
    busy: _busy,
    touch: _touch,
    listed: () => _listed,
    canControl: () => _canControl,
    pendingCreate: () => _memory.pendingCreate != null,
    fresh: () => _fresh,
    active: () => _active,
    canRead: () => _canRead,
    sessionId: () => _sessionId,
    hasReceiptArchive: () => _view['receiptArchiveVersion'] == 1,
    single: () => _single,
    canRemove: () => widget.platform.removeChat != null,
    includeArchived: () => _memory.includeArchived,
    onNewWithOptions: () => unawaited(_run(() => _create(chooseAgent: true))),
    onFind: _openFind,
    onRemove: () => widget.platform.removeChat?.call(),
    onOperationHistory: () {
      _place.remember();
      setState(() {
        _showSessions = false;
        _showReceiptArchive = true;
      });
    },
    onToggleArchived: () {
      setState(() => _memory.includeArchived = !_memory.includeArchived);
      _listDirty = true;
      unawaited(_refresh());
    },
    onDiscardCreate: () {
      setState(() => _memory.pendingCreate = null);
      _listDirty = true;
      unawaited(_refresh());
    },
    onEdit: (operation) =>
        unawaited(_run(() => _editSession(record!, operation))),
  );

  Future<void> _sessionRowMenu(String id, Offset position) async {
    if (!_fresh || !_canControl || _busy) return;
    final overlay = Navigator.of(context).overlay?.context.findRenderObject();
    if (overlay is! RenderBox) return;
    final point = overlay.globalToLocal(position);
    final row = _sessions
        .where((row) => managementJson(row['record'])['id'] == id)
        .firstOrNull;
    if (row == null) return;
    final record = managementJson(row['record']);
    final live = managementJson(row['live']);
    final archived = record['archived'] == true;
    // The Host closes an idle Agent itself before archiving.
    final inactive = const [
      'stopped',
      'failed',
      'ready',
    ].contains(live['phase']);
    final operation = await showMenu<String>(
      context: context,
      position: RelativeRect.fromSize(
        Rect.fromLTWH(point.dx, point.dy, 0, 0),
        overlay.size,
      ),
      items: [
        for (final (value, label) in [
          ('pin', record['pinned'] == true ? 'Unpin' : 'Pin'),
          ('rename', 'Rename'),
        ])
          PopupMenuItem(
            value: value,
            child: Text(managementText(context, label)),
          ),
        PopupMenuItem(
          value: 'archive',
          enabled: archived || inactive,
          child: Text(
            managementText(
              context,
              archived ? 'Restore archived session' : 'Archive',
            ),
          ),
        ),
      ],
    );
    if (!mounted || !_fresh || !_canControl || _busy || operation == null)
      return;
    final latest = _sessions
        .where((row) => managementJson(row['record'])['id'] == id)
        .firstOrNull;
    if (latest == null) return;
    final current = managementJson(latest['record']);
    if (current['revision'] != record['revision'] ||
        current['archived'] != record['archived'])
      return;
    if (operation == 'archive' &&
        !archived &&
        !const [
          'stopped',
          'failed',
          'ready',
        ].contains(managementJson(latest['live'])['phase']))
      return;
    await _run(() => _editSession(current, operation));
  }

  Widget _sidebar({bool compact = false}) => ManagementChatSidebar(
    compact: compact,
    search: _search,
    sessions: _sessions,
    waitedFirst: _waitedFirst,
    waiting: _waiting,
    rooms: _rooms,
    sessionMenu: _sessionMenu(_record),
    inRoom: _inRoom,
    sessionId: _sessionId,
    touch: _touch,
    onCreate: _busy || !_canControl
        ? null
        : () => unawaited(_run(() => _create())),
    onSearchChanged: () => setState(() {}),
    onClearSearch: () => setState(_search.clear),
    onChosen: widget.onChosen,
    openRoom: _openRoom,
    onSelect: (id) => _select(id),
    onRowMenu: (id, position) => unawaited(_sessionRowMenu(id, position)),
    sessionLabel: _sessionLabel,
    phaseLabel: _phaseLabel,
  );

  /// Opening something settled is a request to read it in place.
  void _toggleRow(bool opening, VoidCallback change) {
    if (opening && !_working) _place.setFollowing(false);
    setState(change);
  }

  void _remember(Set<String> open, String key) {
    if (open.length >= 256) open.remove(open.first);
    open.add(key);
  }

  Widget _toolCard(
    String id,
    ManagementMessage message, {
    String? group,
    bool live = false,
  }) => buildManagementToolCard(
    sessionId: id,
    message: message,
    touch: _touch,
    hasDetails: _view['chatVersion'] == 1,
    expandedTools: _expandedTools,
    expandedToolGroups: _expandedToolGroups,
    toolDetails: _toolDetails,
    loadDetail: _toolDetail,
    toggleRow: _toggleRow,
    group: group,
    live: live,
  );

  Widget _toolRun(
    String id,
    List<ManagementMessage> messages, {
    required bool live,
  }) => buildManagementToolRun(
    sessionId: id,
    messages: messages,
    touch: _touch,
    live: live,
    expandedTools: _expandedTools,
    expandedToolGroups: _expandedToolGroups,
    toggleRow: _toggleRow,
    buildMessage: _messageRow,
    buildTool: (message, {group, live = false}) =>
        _toolCard(id, message, group: group, live: live),
  );

  Widget _workerCards(
    ManagementBotWork work,
    Iterable<ManagementAssignment> items,
  ) => buildManagementWorkerCards(
    work: work,
    items: items,
    openReports: _openReports,
    canOpen: widget.platform.openWorker != null,
    canControl: _mayWrite,
    toggleRow: _toggleRow,
    onOpen: (item) =>
        () => unawaited(_openWorker(item)),
    onReply: _replyAbout,
    onStop: (item) {
      if (_canControl) unawaited(_work!.stop(item));
    },
  );

  Future<void> _openWorker(ManagementAssignment item) async {
    if (await widget.platform.openWorker!(item) || !mounted) return;
    setState(() => _error = 'The Terminal of this worker is gone.');
  }

  /// The Bot passes it on, so it knows what its worker was told.
  void _replyAbout(ManagementAssignment item) {
    final start = managementText(context, 'About "{title}": ', {
      'title': item.title,
    });
    edit((draft) {
      final text = draft.text.isEmpty ? start : '${draft.text}\n$start';
      return TextEditingValue(
        text: text,
        selection: TextSelection.collapsed(offset: text.length),
      );
    });
  }

  Widget _changedFiles(String id, ManagementTranscriptRow row) =>
      buildManagementChangedFiles(
        sessionId: id,
        row: row,
        messages: _cache!.messages,
        touch: _touch,
        hasDetails: _view['chatVersion'] == 1,
        openChanges: _openChanges,
        toolDetails: _toolDetails,
        loadDetail: _toolDetail,
        toggleRow: _toggleRow,
      );

  Widget _messageRow(
    ManagementMessage message,
    String key, {
    bool endsAnswer = false,
    bool newest = false,
  }) {
    final branches =
        _view['chatVersion'] == 1 && _canSubmitDraft && message.place != null;
    return buildManagementMessageRow(
      context,
      message: message,
      key: key,
      touch: _touch,
      localFiles: !_mobile,
      branches: branches,
      canFork: branches && (widget.platform.openChat != null || !_single),
      canControl: _canControl,
      openThoughts: _openThoughts,
      openPrompts: _openPrompts,
      revealed: _revealed,
      toggleRow: _toggleRow,
      onFork: (target) => unawaited(_run(() => _fork(target))),
      onQuote: _quote,
      onEdit: _startEditing,
      onShowMessage: _showMessage,
      buildActionRow: _actionRow,
      endsAnswer: endsAnswer,
      newest: newest,
    );
  }

  Widget _actionRow(ManagementMessage message, String key) =>
      buildManagementActionRow(
        context,
        message: message,
        key: key,
        fresh: _fresh,
        canReview: _canReview,
        scope: _scope,
        status: _status,
        view: _view,
        touch: _touch,
        openPrompts: _openPrompts,
        toggleRow: _toggleRow,
        buildReviewCard: _reviewCard,
      );

  String _receiptText(ManagementJson receipt) =>
      managementReceiptText(context, receipt);

  Widget? _activity(String id, bool waitingForPerson) =>
      buildManagementActivityLine(
        context,
        sessionId: id,
        sending: _memory.outgoing(id) != null,
        live: _working && _shown,
        phase: _phase,
        waitingForPerson: waitingForPerson,
        messages: _cache?.messages ?? const <ManagementMessage>[],
        touch: _touch,
        openThoughts: _openThoughts,
        toggleRow: _toggleRow,
      );

  bool get _canChangeAgent => canChangeManagementAgent(
    fresh: _fresh,
    canControl: _canControl,
    busy: _busy,
    hasPendingCreate: _memory.pendingCreate != null,
    single: _single,
    turn: _turn,
  );

  void Function(ManagementAgentOption, String)? _setOption(bool archived) =>
      buildManagementOptionSetter(
        scope: _scope,
        fresh: _fresh,
        canControl: _canControl,
        busy: _busy,
        configPending: _configPending,
        archived: archived,
        phase: _phase,
        isStillReady: () {
          final scope = _scope;
          return scope != null &&
              _fresh &&
              _canControl &&
              !_busy &&
              !_configPending &&
              _phase == 'ready' &&
              _sessionId == scope.sessionId &&
              _generation == scope.generation;
        },
        run: _run,
        client: () => widget.client,
      );

  Future<void> _loadAgents() async {
    try {
      await _loadPreferences();
    } catch (_) {
      // The Agent of this chat is still listed.
    }
    if (mounted) setState(() => _agentsLoaded = true);
  }

  Future<void> _openPicker(BuildContext anchor, bool archived) =>
      showManagementAgentPicker(
        context: context,
        anchor: anchor,
        archived: archived,
        sessionId: _sessionId,
        pickerChanges: _pickerChanges,
        agentsLoaded: () => _agentsLoaded,
        providers: () => _providers,
        record: () => _record,
        status: () => _status,
        currentSessionId: () => _sessionId,
        mobile: _mobile,
        single: _single,
        touch: _touch,
        canControl: _canControl,
        canChangeAgent: () => _canChangeAgent,
        optionSetter: _setOption,
        unavailable: () => _modelUnavailable,
        agentIcon: widget.platform.agentIcon,
        setOpen: (open) {
          if (open) {
            setState(() {
              _pickerOpen = true;
              _agentsLoaded = false;
            });
          } else {
            _pickerOpen = false;
          }
        },
        loadAgents: _loadAgents,
        onSelectAgent: (agent, _) => unawaited(
          _run(() => _single ? _changeAgent(agent) : _create(provider: agent)),
        ),
      );

  String get _modelUnavailable => managementModelUnavailableLabel(
    context,
    active: _active,
    fresh: _fresh,
    phase: _phase,
  );

  /// Attachments and permissions at the left, who answers at the right.
  Widget _composerFooter(ManagementScope? scope, bool archived) =>
      buildManagementComposerFooter(
        context,
        status: _status,
        view: _view,
        provider: _record?['provider'],
        archived: archived,
        touch: _touch,
        canControl: _canControl,
        offline: !widget.connected,
        hasPickFiles: widget.platform.pickFiles != null,
        onPickFiles: widget.platform.pickFiles == null
            ? null
            : () => unawaited(_takeFiles(widget.platform.pickFiles!)),
        setOption: _setOption(archived),
        project: _memory.project(_sessionId ?? ''),
        onRemoveProject: () =>
            setState(() => _memory.saveProject(_sessionId!, null)),
        agentIcon: widget.platform.agentIcon,
        modelUnavailable: _modelUnavailable,
        onOpenPicker: (anchor) => _openPicker(anchor, archived),
        primaryAction: _primaryAction(scope),
      );

  /// [titled] where nothing else on screen names it.
  Widget _roomView({bool titled = false}) => ManagementRoomView(
    titled: titled,
    controller: _rooms!,
    memory: _memory,
    request: widget.groupRequest,
    canControl: _canControl,
    mayWrite: _mayWrite,
    offline: !widget.connected,
    canDecide: !_mobile,
    // A phone needs full control and a Host that says it takes these.
    otherComputers:
        !_mobile ||
        widget.mobileAccess!['canControl'] == true &&
            widget.mobileAccess!['remoteDispatch'] == true,
    touch: _touch,
    localFiles: !_mobile,
    onOpenChat: _select,
    openWorker: widget.platform.openWorker,
    openReview: widget.platform.openReview,
    agentIcon: widget.platform.agentIcon,
    canonicalAgentId: widget.platform.canonicalAgentId,
    agentDisplayName: widget.platform.agentDisplayName,
    agentTypeFilter: widget.platform.agentTypeFilter,
    pickFiles: widget.platform.pickFiles,
    pastedFiles: widget.platform.pastedFiles,
    hasPastedFiles: widget.platform.hasPastedFiles,
    composerBuilder: widget.composerBuilder,
    runCommand: widget.platform.runCommand,
    searchShortcutLabel: widget.platform.roomSearchShortcutLabel,
  );

  /// How a link leads from a chat to a message of the group chat. Null where
  /// there is no group chat to go to.
  ValueChanged<String>? get _openRoomMessage {
    final elsewhere = widget.platform.openRoomMessage;
    if (elsewhere != null) return elsewhere;
    if (_rooms?.supported != true || _single && widget.onChoose == null) {
      return null;
    }
    return (id) {
      _memory.wantMessage(id);
      _openRoom('');
    };
  }

  /// The one that only reads for a dialog. It has to hear of the link too.
  ManagementRoomsController? _peeking;

  bool _flushing = false;

  /// An answer given in a dialog of a chat that follows no group chat would
  /// otherwise wait until one is opened.
  Future<void> _sendWaitingAnswers() async {
    if (_flushing) return;
    _flushing = true;
    await _memory.waitingReady;
    if (mounted &&
        _rooms == null &&
        _peeking == null &&
        widget.connected &&
        _mayWrite &&
        _memory.roomAnswers.isNotEmpty) {
      final rooms =
          ManagementRoomsController(widget.client, const Stream.empty())
            ..keepOutgoing(
              _memory.roomOutgoing,
              answers: _memory.roomAnswers,
              kept: _memory.saveWaiting,
            );
      final notice = await rooms.flushAnswers();
      rooms.dispose();
      if (mounted && notice != null) {
        setState(() => _error = managementText(context, notice));
      }
    }
    _flushing = false;
  }

  /// Shows it above the chat. A phone follows no group chat here, so it reads
  /// the message by itself.
  Future<void> _peekRoomMessage(String id, ValueChanged<String> jump) async {
    final own = _rooms == null
        ? ManagementRoomsController(widget.client, const Stream.empty())
        : null;
    final open = widget.platform.openWorker;
    if (own != null) {
      _peeking = own
        ..keepOutgoing(
          _memory.roomOutgoing,
          answers: _memory.roomAnswers,
          kept: _memory.saveWaiting,
          ready: _memory.waitingReady,
        )
        ..hold(offline: !widget.connected, forbidden: !_mayWrite);
    }
    await showManagementRoomPeek(
      context,
      rooms: _rooms ?? own!,
      memory: _memory,
      messageId: id,
      canControl: _mayWrite,
      canDecide: !_mobile,
      touch: _touch,
      localFiles: !_mobile,
      openWorker: open == null ? null : (item) => unawaited(open(item)),
      onJump: jump,
    );
    if (identical(_peeking, own)) _peeking = null;
    own?.dispose();
    if (own != null && mounted) unawaited(_sendWaitingAnswers());
  }

  Widget _conversation({bool inlineSessionSelector = false}) =>
      ManagementMessageLinks(
        onOpen: switch (_openRoomMessage) {
          final jump? => (id) => unawaited(_peekRoomMessage(id, jump)),
          null => null,
        },
        child: _chat(inlineSessionSelector: inlineSessionSelector),
      );

  Widget _chat({required bool inlineSessionSelector}) {
    final id = _sessionId;
    final record = _record;
    final scope = _scope;
    final cache = _cache;
    if (id == null || record == null || cache == null) {
      return buildManagementEmptyChatState(
        listLoaded: _listLoaded,
        busy: _busy,
        canControl: _canControl,
        onCreate: () => unawaited(_run(() => _create())),
      );
    }
    if (_showReceiptArchive) {
      return buildManagementReceiptArchiveView(
        context,
        sessionId: id,
        selectionEpoch: _selectionEpoch,
        client: widget.client,
        fresh: _fresh,
        canRead: _canRead,
        hasReceiptArchive: _view['receiptArchiveVersion'] == 1,
        onBack: () {
          setState(() {
            _showReceiptArchive = false;
            _place.restoring = true;
          });
          _restoreScroll();
        },
      );
    }
    final pendingPrompt = _memory.pendingPrompt(id);
    final archived = record['archived'] == true;
    final attempted = record['launchAttempted'] == true;
    final native =
        record['nativeSessionId'] is String ||
        record['nativeSessionBound'] == true;
    final recoveryRequired = _view['recoveryRequired'] == true;
    final canResume = _view['canResume'] == true;
    final messages = cache.messages;
    final work = _work?.ofChat(id);
    final workers = {
      for (final item in work?.assignments ?? const <ManagementAssignment>[])
        if (item.chatId == id) item.id: item,
    };
    final historyRows = managementTranscriptRows(
      messages,
      openTurns: _openTurns,
      workers: {...workers.keys},
      live: _working && _shown,
    );
    final sent = _memory.outgoing(id);
    final outgoing = sent != null && !sent.arrivedIn(messages) ? sent : null;
    final actions = _shown && _mayReview
        ? _reviewRows(_status['actions'])
        : <ManagementJson>[];
    final permissions = _shown && _mayReview
        ? _reviewRows(_status['permissions'])
        : <ManagementJson>[];
    final turn = _turn;
    // An action has a line where it happened. Below the newest message are only
    // those that have none, unless the line is just not loaded.
    final told = {for (final message in messages) ?message.actionId};
    final complete = cache.historyLoaded && !cache.hasOlder;
    bool untold(ManagementJson action) =>
        !workers.containsKey(action['actionId']) &&
        !told.contains(action['actionId']) &&
        (complete || turn != null && action['turnId'] == turn);
    final savedReceipts = _shown
        ? _reviewRows(_view['recentActionReceipts'])
              .where(
                (saved) =>
                    untold(saved) &&
                    (saved['taskStatus'] is String ||
                        !actions.any(
                          (live) =>
                              live['actionId'] == saved['actionId'] &&
                              live['status'] == saved['status'],
                        )),
              )
              .toList()
        : <ManagementJson>[];
    final waitingForPerson =
        permissions.any((row) => row['submitted'] != true) ||
        actions.any((row) => row['status'] == 'pendingApproval') ||
        !_mayReview && (_status['pendingApprovals'] as int? ?? 0) > 0;
    final waitingActions = actions.where(
      (row) => row['status'] == 'pendingApproval',
    );
    final permission =
        permissions.where((row) => row['submitted'] != true).firstOrNull ??
        permissions.firstOrNull;
    final permissionCard = scope == null || turn == null || permission == null
        ? null
        : _permissionCard(permission, scope, turn);
    final activity = _activity(id, waitingForPerson);
    final reviewWidgets = <Widget>[
      if (outgoing != null)
        Padding(
          key: ValueKey('management-outgoing-$id'),
          padding: const EdgeInsets.only(
            bottom: ManagementTranscriptRow.stepGap,
          ),
          child: ManagementUserBubble(
            text: managementSplitEditorContext(outgoing.text).words,
            editorContext: managementSplitEditorContext(outgoing.text).context,
            attachments: outgoing.attachments,
            project: outgoing.project?.name,
            touch: _touch,
            localFiles: !_mobile,
            sending: true,
          ),
        ),
      ?activity,
      if (work != null && (work.paused || _work?.error != null))
        ManagementColumn(
          key: ValueKey('management-work-$id'),
          child: Row(
            children: [
              Expanded(
                child: ManagementText(
                  _work?.error ??
                      (work.pausedByUser
                          ? 'The user paused this Bot.'
                          : 'This Bot is paused after several workers failed in a row.'),
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
              if (work.paused)
                TextButton(
                  onPressed: () =>
                      unawaited(_work!.setPaused(work.botId, paused: false)),
                  child: const ManagementText('Resume'),
                ),
            ],
          ),
        ),
      if (scope != null)
        for (final receipt in actions.reversed)
          if (receipt['status'] != 'pendingApproval' && untold(receipt))
            _reviewCard(receipt, scope),
      if (savedReceipts.isNotEmpty)
        ExpansionTile(
          key: ValueKey('management-receipts-$id'),
          title: ManagementText(
            'Saved action receipts ({count})',
            values: {'count': savedReceipts.length},
          ),
          children: [
            for (final receipt in savedReceipts)
              if (receipt['actionId'] is! String ||
                  receipt['status'] is! String)
                managementInvalidReviewCard()
              else
                ListTile(
                  dense: true,
                  title: Text(
                    "${managementText(context, receipt['actionKind']?.toString() ?? '')} · ${managementText(context, receipt['status']?.toString() ?? '')}",
                  ),
                  subtitle: SelectableText(_receiptText(receipt)),
                  trailing: receipt['verifyBeforeRetry'] == true
                      ? const Icon(Icons.warning_amber, size: 18)
                      : null,
                ),
          ],
        ),
    ];
    final earlier = cache.hasOlder;
    // Keep row state associated with event identity when earlier pages shift
    // the list. Group headers use their first member's identity.
    String historyKey(int row) => 'history-$id-${historyRows[row].key}';

    final historyIndices = <String, int>{
      for (var i = 0; i < historyRows.length; i++) historyKey(i): i,
    };
    // Keep the first retained row of the initial page at logical offset zero.
    // Older pages extend before it; Flutter retains the current pixel offset
    // without estimating the heights of unseen preceding messages.
    final origin = _memory.historyOrigin(id);
    // A folded turn may have no row for it, so the next one stands in.
    final originAt = origin == null
        ? -1
        : messages.indexWhere((message) => message.key == origin);
    var split = originAt < 0
        ? -1
        : historyRows.indexWhere((row) => row.end > originAt);
    if (split < 0) {
      split = 0;
      if (messages.isNotEmpty && messages.first.key != null) {
        _memory.saveHistoryOrigin(id, messages.first.key!);
      }
    }
    final olderCount = split + (earlier ? 1 : 0);
    _rows = historyRows;
    _place.rowKeys = [
      for (var i = 0; i < historyRows.length; i++) historyKey(i),
    ];
    final matches = _finding
        ? managementFindMatches(messages, _find.text)
        : const <String>[];
    final tasks = managementTasks(_status['plan']);
    final rail = [
      for (final message in messages)
        if (message.kind == 'user' && message.key != null)
          (
            key: message.key!,
            text: message.text.isNotEmpty
                ? managementOwnAnswerWords(context, message.text)
                : message.attachments.map((item) => item.name).join(', '),
          ),
    ];

    final newest = historyRows.lastIndexWhere((row) => row.endsAnswer);
    final unreadAt = _unreadFrom == null
        ? -1
        : messages.indexWhere((message) => message.key == _unreadFrom);
    Widget historyRow(BuildContext context, int index) {
      if (index < historyRows.length) {
        final row = historyRows[index];
        final child = switch (row.kind) {
          ManagementRowKind.turn => ManagementTurnBar(
            state: row.state,
            elapsed: row.elapsed,
            startedAt: row.state == ManagementTurnState.running
                ? _turnStarted?.at
                : null,
            touch: _touch,
            open: row.hasWork ? row.open : null,
            onTap: row.hasWork
                ? () => _toggleRow(!row.open, () {
                    row.open
                        ? _openTurns.remove(row.key)
                        : _remember(_openTurns, row.key);
                  })
                : null,
          ),
          ManagementRowKind.tools when row.end - row.start > 1 => _toolRun(
            id,
            messages.sublist(row.start, row.end),
            live: row.live,
          ),
          ManagementRowKind.tools => _toolCard(
            id,
            messages[row.start],
            live: row.live,
          ),
          ManagementRowKind.changes => _changedFiles(id, row),
          ManagementRowKind.workers => _workerCards(
            work!,
            messages
                .getRange(row.start, row.end)
                .map((message) => workers[message.actionId])
                .nonNulls,
          ),
          ManagementRowKind.routine => ManagementReminderLine(
            reminder: messages[row.start].reminder,
            quiet: true,
            elapsed: row.elapsed,
            touch: _touch,
            open: row.open,
            onTap: () => _toggleRow(!row.open, () {
              row.open
                  ? _openTurns.remove(row.key)
                  : _remember(_openTurns, row.key);
            }),
          ),
          ManagementRowKind.routines => ManagementRoutinesLine(
            count: row.members.length,
            latest: messages
                .getRange(row.start, row.end)
                .map((message) => message.reminder?.at)
                .nonNulls
                .lastOrNull,
            touch: _touch,
            open: row.open,
            onTap: () => _toggleRow(!row.open, () {
              row.open
                  ? _openTurns.removeAll(row.members)
                  : _remember(_openTurns, row.key);
            }),
          ),
          ManagementRowKind.reminder => Padding(
            padding: const EdgeInsets.only(left: 20),
            child: SelectableText(
              messages[row.start].text,
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
          ManagementRowKind.message =>
            index == historyRows.length - 1 &&
                    row.end == messages.length &&
                    messages[row.start].kind == 'assistant' &&
                    messages[row.start].key != null
                ? ValueListenableBuilder<int>(
                    valueListenable: _tailVersion,
                    builder: (_, _, _) {
                      final base = messages[row.start];
                      final live =
                          _tailSessionId == id && _tailMessage?.key == base.key
                          ? _tailMessage!
                          : base;
                      return _messageRow(
                        live,
                        historyKey(index),
                        endsAnswer: row.endsAnswer,
                        newest: index == newest,
                      );
                    },
                  )
                : _messageRow(
                    messages[row.start],
                    historyKey(index),
                    endsAnswer: row.endsAnswer,
                    newest: index == newest,
                  ),
        };
        final column = ManagementColumn(
          key: ValueKey(historyKey(index)),
          child: Padding(
            padding: EdgeInsets.only(
              bottom:
                  index == historyRows.length - 1 &&
                      activity != null &&
                      outgoing == null
                  ? ManagementTranscriptRow.stepGap
                  : row.gap,
            ),
            child: ManagementRowAnchor(
              id: historyKey(index),
              anchors: _place.anchors,
              marked:
                  _found != null &&
                  row.kind != ManagementRowKind.turn &&
                  row.kind != ManagementRowKind.changes &&
                  row.kind != ManagementRowKind.workers &&
                  messages
                      .getRange(row.start, row.end)
                      .any((message) => message.key == _found),
              child: child,
            ),
          ),
        );
        if (unreadAt < row.start || unreadAt >= row.end) return column;
        return Column(
          key: column.key,
          children: [
            const ManagementColumn(
              child: ManagementUnreadLine(key: Key('management-chat-unread')),
            ),
            ManagementColumn(child: column.child),
          ],
        );
      }
      index -= historyRows.length;
      return ManagementColumn(
        key: reviewWidgets[index].key,
        child: reviewWidgets[index],
      );
    }

    final tray = buildManagementChatTray(
      tasks: tasks,
      tasksOpen: _tasksOpen,
      onToggleTasks: () => setState(() => _tasksOpen = !_tasksOpen),
      status: _status,
      queue: _memory.queue(id),
      draft: _draft,
      draftEmpty:
          _draft.text.isEmpty &&
          _attached.isEmpty &&
          _memory.project(id) == null,
      touch: _touch,
      queueOpen: _queueOpen,
      onToggleQueue: () => setState(() => _queueOpen = !_queueOpen),
      canSendNow: _canSendNow,
      onSendNow: (index) => _sendNow(id, index),
      onEditQueued: (index) => setState(() {
        _setDraft(id, _memory.queue(id).removeAt(index));
        _draftFocus.requestFocus();
      }),
      onDeleteQueued: (index) => setState(() {
        widget.platform.editorContext?.forget(id);
        _memory.queue(id).removeAt(index);
      }),
      onClearQueue: () => setState(() {
        widget.platform.editorContext?.forget(id);
        _memory.queue(id).clear();
      }),
      canResume: _canSubmitDraft,
      onResumeQueue: () => _resumeQueue(id),
    );
    // Something that cannot be read is no reason to take the composer away.
    final asks = permissionCard is ManagementPermissionCard;
    final reviewIndices = <Key, int>{
      for (var i = 0; i < reviewWidgets.length; i++)
        if (reviewWidgets[i].key case final key?)
          key: historyRows.length - split + i,
    };
    final statusControls = buildManagementChatStatusControls(
      context,
      record: record,
      status: _status,
      inlineSessionSelector: inlineSessionSelector,
      quiet: _single || _sheet,
      touch: _touch,
      compactIconStyle: _compactIconStyle,
      fresh: _fresh,
      settling: _settling,
      archived: archived,
      recoveryRequired: recoveryRequired,
      attempted: attempted,
      canResume: canResume,
      configPending: _configPending,
      busy: _busy,
      canControl: _canControl,
      listed: _listed,
      phase: _phase,
      phaseLabel: _phaseLabel(_phase),
      onRetry: () => unawaited(
        _run(() async {
          await widget.client.start(id);
        }),
      ),
      sessionMenu: () => _sessionMenu(_record),
    );
    return Focus(
      focusNode: _chatFocus,
      canRequestFocus: !_touch,
      onKeyEvent: (_, event) {
        final keyboard = HardwareKeyboard.instance;
        final command = defaultTargetPlatform == TargetPlatform.macOS
            ? keyboard.isMetaPressed
            : keyboard.isControlPressed;
        if (event is! KeyDownEvent ||
            event.logicalKey != LogicalKeyboardKey.keyF ||
            !command ||
            keyboard.isShiftPressed ||
            keyboard.isAltPressed) {
          return KeyEventResult.ignored;
        }
        _openFind();
        return KeyEventResult.handled;
      },
      child: Listener(
        onPointerDown: _touch ? null : (_) => _keepChatFocus(),
        child: LayoutBuilder(
          builder: (context, pane) => Column(
            children: [
              if (inlineSessionSelector)
                _sessionSelector(status: statusControls)
              else if (!_single)
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 8),
                  child: statusControls,
                ),
              ...buildManagementChatBanners(
                context,
                record: record,
                status: _status,
                cache: cache,
                pendingPrompt: pendingPrompt,
                single: _single,
                mobile: _mobile,
                canReview: _canReview,
                canControl: _canControl,
                fresh: _fresh,
                active: _active,
                busy: _busy,
                archived: archived,
                native: native,
                attempted: attempted,
                canResume: canResume,
                recoveryRequired: recoveryRequired,
                phase: _phase,
                onDismissUnknownPrompt: () =>
                    setState(() => _memory.acknowledgeUnknownPrompt(id)),
                onRetrySave: () => unawaited(
                  _run(() async {
                    await widget.client.flushHistory(id);
                  }),
                ),
              ),
              if (!_single) const Divider(height: 1),
              Expanded(
                child: ManagementTranscriptView(
                  scroll: _place,
                  id: id,
                  top: _single ? 48 : 16,
                  bottom: _single ? 32 : 24,
                  hasOlder: olderCount > 0,
                  dismissesKeyboard: _touch,
                  fades: true,
                  rail: rail,
                  onRail: _showMessage,
                  onUserScroll: () => _forceFollow = false,
                  news: () => _leftAt != null && messages.last.key != _leftAt,
                  onNearStart: () {
                    if (!earlier || _loadingOlder || _refreshing || _busy) {
                      return;
                    }
                    WidgetsBinding.instance.addPostFrameCallback((_) {
                      if (mounted && _sessionId == id) unawaited(_loadOlder());
                    });
                  },
                  behind:
                      messages.isEmpty &&
                          reviewWidgets.isEmpty &&
                          (_historyCaughtUp || !_canRead)
                      ? ManagementEmptyChat(
                          identity: _single ? widget.platform.identity : null,
                        )
                      : null,
                  older: SliverChildBuilderDelegate(
                    (context, index) {
                      if (index < split) {
                        return historyRow(context, split - 1 - index);
                      }
                      return TextButton(
                        key: ValueKey('management-history-older-$id'),
                        onPressed: _loadingOlder || _busy
                            ? null
                            : () => unawaited(_loadOlder()),
                        child: ManagementText(
                          _loadingOlder
                              ? 'Loading earlier messages…'
                              : 'Load earlier messages',
                        ),
                      );
                    },
                    childCount: olderCount,
                    findChildIndexCallback: (key) {
                      if (key == ValueKey('management-history-older-$id')) {
                        return earlier ? split : null;
                      }
                      final index = key is ValueKey<String>
                          ? historyIndices[key.value]
                          : null;
                      return index != null && index < split
                          ? split - 1 - index
                          : null;
                    },
                  ),
                  newer: SliverChildBuilderDelegate(
                    (context, index) => historyRow(context, split + index),
                    childCount:
                        historyRows.length - split + reviewWidgets.length,
                    findChildIndexCallback: (key) {
                      final index = key is ValueKey<String>
                          ? historyIndices[key.value]
                          : null;
                      return index != null && index >= split
                          ? index - split
                          : reviewIndices[key];
                    },
                  ),
                  children: [
                    if (_single) ...[
                      if (widget.platform.identity case final identity?
                          when identity.home)
                        Positioned(
                          top: 8,
                          left: 72,
                          right: 72,
                          child: Center(
                            child: ManagementChatPill(identity: identity),
                          ),
                        ),
                      Positioned(
                        top: 8,
                        right: 8,
                        child: DecoratedBox(
                          // Messages pass below it.
                          decoration: BoxDecoration(
                            color: Theme.of(context).colorScheme.surface,
                            borderRadius: BorderRadius.circular(20),
                          ),
                          child: statusControls,
                        ),
                      ),
                    ],
                    if (_finding)
                      Positioned(
                        right: _single ? 48 : 12,
                        top: 8,
                        child: ManagementFindBar(
                          controller: _find,
                          focusNode: _findFocus,
                          count: matches.length,
                          current: _found == null
                              ? null
                              : matches
                                    .indexOf(_found!)
                                    .clamp(0, matches.length),
                          loading:
                              _findingEarlier && _find.text.trim().isNotEmpty,
                          onStep: _stepFind,
                          onClose: _closeFind,
                        ),
                      ),
                  ],
                ),
              ),
              if (scope != null && waitingActions.isNotEmpty)
                ConstrainedBox(
                  constraints: BoxConstraints(maxHeight: pane.maxHeight / 2),
                  child: SingleChildScrollView(
                    primary: false,
                    padding: const EdgeInsets.fromLTRB(12, 4, 12, 0),
                    child: ManagementColumn(
                      child: Column(
                        children: [
                          for (final receipt in waitingActions)
                            _reviewCard(receipt, scope),
                        ],
                      ),
                    ),
                  ),
                ),
              if (permissionCard != null && !asks)
                Padding(
                  padding: const EdgeInsets.fromLTRB(12, 4, 12, 0),
                  child: ManagementColumn(child: permissionCard),
                ),
              ListenableBuilder(
                listenable: Listenable.merge([_suggestions, _draftFocus]),
                builder: (context, _) =>
                    _suggestions.items.isEmpty ||
                        (!_draftFocus.hasFocus && !_touch)
                    ? const SizedBox.shrink()
                    : Padding(
                        padding: const EdgeInsets.fromLTRB(12, 4, 12, 0),
                        child: ManagementColumn(
                          child: TextFieldTapRegion(
                            child: ManagementSuggestionList(
                              items: _suggestions.items,
                              selected: _suggestions.selected,
                              onChosen: _choose,
                              touch: _touch,
                            ),
                          ),
                        ),
                      ),
              ),
              if (tray.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.fromLTRB(12, 4, 12, 0),
                  child: ManagementColumn(
                    child: ManagementTray(sections: tray),
                  ),
                ),
              if (asks)
                ConstrainedBox(
                  constraints: BoxConstraints(maxHeight: pane.maxHeight * 0.6),
                  child: Padding(
                    padding: EdgeInsets.fromLTRB(
                      12,
                      tray.isEmpty ? 4 : 0,
                      12,
                      12,
                    ),
                    child: ManagementColumn(child: permissionCard),
                  ),
                )
              else
                Padding(
                  padding: EdgeInsets.fromLTRB(
                    12,
                    tray.isEmpty ? 4 : 0,
                    12,
                    12,
                  ),
                  child: ManagementColumn(
                    child: _composer(
                      withManagementEditorContextBar(
                        widget.platform.editorContext,
                        buildManagementComposerBox(
                          context,
                          editing: _editing != null,
                          busy: _busy,
                          onCancelEdit: _stopEditing,
                          attached: _attached,
                          localFiles: !_mobile,
                          picturesAsLinks: _status['imagesSupported'] == false,
                          onRemoveAttachment: (item) => setState(
                            () => _memory.saveAttachments(id, [
                              for (final kept in _attached)
                                if (!identical(kept, item)) kept,
                            ]),
                          ),
                          draftField: _draftField(id, archived),
                          configPending: _configPending,
                          configChangeError:
                              _status['configChangeError'] as String?,
                          offline: _mayWrite && !widget.connected,
                          footer: _composerFooter(scope, archived),
                        ),
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }

  String? _nextMessage(String id) => _draftController.nextMessage(id);

  bool _takeNextMessage(String id) => _draftController.takeNextMessage(id);

  Widget _draftField(String id, bool archived) => buildManagementDraftField(
    sessionId: id,
    draft: _draft,
    draftFocus: _draftFocus,
    touch: _touch,
    single: _single,
    archived: archived,
    enabled:
        !archived && (!_mobile || widget.mobileAccess!['canControl'] == true),
    chatV1: _view['chatVersion'] == 1,
    hasFindFiles: widget.platform.findFiles != null,
    phase: _phase,
    editing: _editing != null,
    busy: _busy,
    hasProject: _memory.project(id) != null,
    suggestions: _suggestions,
    onNewLine: _newLine,
    onInterruptAndSend: _interruptAndSend,
    onChooseSuggestion: _choose,
    onStopEditing: _stopEditing,
    onClearProject: () => setState(() => _memory.saveProject(id, null)),
    cancelTurn: _cancelTurn,
    takeNextMessage: () => _takeNextMessage(id),
    recallStep: _recallStep,
    onSubmitDraft: _submitDraft,
    nextMessage: () => _nextMessage(id),
    pastedFiles: widget.platform.pastedFiles,
    hasPastedFiles: widget.platform.hasPastedFiles,
    pastesPictures: _pastesPictures,
    onAttach: attach,
    onTakePictures: _takePictures,
  );

  bool get _canSendNow => _draftController.canSendNow;

  /// Stops the running turn. Null when there is nothing to stop.
  VoidCallback? get _cancelTurn {
    final scope = _scope;
    final turn = _turn;
    if ((_phase != 'running' && _phase != 'queued') ||
        _busy ||
        !_fresh ||
        !_canControl ||
        scope == null ||
        turn == null) {
      return null;
    }
    return () => unawaited(
      _run(() async {
        await widget.client.cancel(scope, turn);
      }),
    );
  }

  void _newLine() => _draftController.insertNewLine(edit);

  void _interruptAndSend() => _draftController.interruptAndSend();

  /// One round button: Send, or Stop while a turn runs and nothing is written.
  Widget _primaryAction(ManagementScope? scope) => buildManagementPrimaryAction(
    draft: _draft,
    hasAttachments: _attached.isNotEmpty,
    phase: _phase,
    working: _working,
    touch: _touch,
    editing: _editing != null,
    canSubmitDraft: _canSubmitDraft,
    canQueueDraft: _canQueueDraft,
    cancelTurn: _cancelTurn,
    onSubmitDraft: _submitDraft,
  );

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
              if (_error != null)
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
      child: files,
    );
    // Also for texts that are marked one by one, and what they open.
    return DefaultSelectionStyle.merge(
      selectionColor: ManagementColors.selection,
      child: panel,
    );
  }
}
