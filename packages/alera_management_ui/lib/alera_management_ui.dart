import 'dart:async';
import 'dart:convert';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:uuid/uuid.dart';

import 'src/management_assignment_card.dart';
import 'src/management_bot_work_controller.dart';
import 'src/management_agent_options.dart';
import 'src/management_agent_picker.dart';
import 'src/management_attachments.dart';
import 'src/management_cache_time.dart';
import 'src/management_colors.dart';
import 'src/management_composer_editor.dart';
import 'src/management_available_agents.dart';
import 'src/management_changed_files.dart';
import 'src/management_chat_find.dart';
import 'src/management_chat_name.dart';
export 'src/management_chat_name.dart';
import 'src/management_chat_platform.dart';
import 'src/management_file_access.dart';
import 'src/management_empty_chat.dart';
import 'src/management_localizations.dart';
import 'src/management_message_links.dart';
import 'src/management_message_rows.dart';
import 'src/management_next_message.dart';
import 'src/management_permission_card.dart';
import 'src/management_picture_paste.dart';
import 'src/management_host_reason.dart';
import 'src/management_native_problem.dart';
import 'src/management_project_tag.dart';
import 'src/management_queue_cards.dart';
import 'src/management_room_entrance.dart';
import 'src/management_recall.dart';
import 'src/management_room_view.dart';
import 'src/management_room_peek.dart';
import 'src/management_rooms_controller.dart';
import 'src/management_send_button.dart';
import 'src/management_suggestions.dart';
import 'src/management_tool_detail_view.dart';
import 'src/management_tool_line.dart';
import 'src/management_transcript_line.dart';
import 'src/management_transcript_rows.dart';
import 'src/management_transcript_scroll.dart';
import 'src/management_unread_line.dart';
import 'src/management_transcript_view.dart';
import 'src/management_turn_bar.dart';
import 'src/management_turn_status.dart';

export 'src/management_agent_type_filter.dart';
export 'src/management_bot_labels.dart'
    show managementBotIcons, managementBotProviderName;
export 'src/management_bot_work_controller.dart';
export 'src/management_chat_platform.dart';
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

String _adapterExitLabel(Object? outcome) => switch (outcome) {
  'graceful' => 'normal exit',
  'exitedWithError' => 'nonzero exit',
  'forced' => 'forced termination',
  'forcedHostDeadline' => 'Host shutdown deadline',
  _ => 'cleanup unconfirmed',
};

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

String _managementStatusText(BuildContext context, String source) {
  const prefixes = {
    'Turn: ': 'Turn: {reason}',
    'Management action: ': 'Management action: {status}',
  };
  for (final entry in prefixes.entries) {
    if (source.startsWith(entry.key)) {
      final value = managementText(context, source.substring(entry.key.length));
      return managementText(context, entry.value, {
        'reason': value,
        'status': value,
      });
    }
  }
  return managementText(context, source);
}

/// Small foreground-only dock monitor. Its read request carries no session
/// transcript or approval payload. Reconnection errors hide stale counts.
class ManagementAttentionButton extends StatefulWidget {
  const ManagementAttentionButton({
    super.key,
    required this.load,
    required void Function(String? target) this.onTap,
    this.active = true,
    this.open = false,
    this.compact = false,
    this.connectionIdentity,
  }) : builder = null;
  const ManagementAttentionButton.builder({
    super.key,
    required this.load,
    required Widget Function(
      BuildContext context,
      ManagementAttention attention,
    )
    this.builder,
    this.active = true,
    this.connectionIdentity,
  }) : onTap = null,
       open = false,
       compact = false;
  final Future<ManagementJson> Function() load;
  final void Function(String? target)? onTap;
  final bool active;
  final bool open;
  final bool compact;
  final Object? connectionIdentity;

  /// Draws something else than the button, such as a page that shows itself
  /// where something waits.
  final Widget Function(BuildContext context, ManagementAttention attention)?
  builder;
  @override
  State<ManagementAttentionButton> createState() =>
      _ManagementAttentionButtonState();
}

class _ManagementAttentionButtonState extends State<ManagementAttentionButton>
    with WidgetsBindingObserver {
  final _attention = ManagementAttention();
  Timer? _timer;
  bool _busy = false;
  bool _foreground = true;
  int _epoch = 0;
  bool get _enabled => widget.active && _foreground;
  @override
  void initState() {
    super.initState();
    final lifecycle = WidgetsBinding.instance.lifecycleState;
    _foreground = lifecycle == null || lifecycle == AppLifecycleState.resumed;
    WidgetsBinding.instance.addObserver(this);
    WidgetsBinding.instance.addPostFrameCallback((_) => unawaited(_refresh()));
  }

  @override
  void didUpdateWidget(covariant ManagementAttentionButton old) {
    super.didUpdateWidget(old);
    if (old.active != widget.active ||
        !identical(old.connectionIdentity, widget.connectionIdentity)) {
      _epoch++;
      _timer?.cancel();
      _attention.invalidate(
        forget: !identical(old.connectionIdentity, widget.connectionIdentity),
      );
      if (_enabled) unawaited(_refresh());
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (!mounted) return;
    setState(() {
      _foreground = state == AppLifecycleState.resumed;
      _epoch++;
      _attention.invalidate();
    });
    _timer?.cancel();
    if (_enabled) unawaited(_refresh());
  }

  Future<void> _refresh() async {
    if (!mounted || !_enabled || _busy) return;
    _timer?.cancel();
    _busy = true;
    final epoch = _epoch;
    try {
      final value = await widget.load();
      if (!mounted || epoch != _epoch || !_enabled) return;
      setState(() => _attention.update(value));
    } catch (_) {
      if (mounted && epoch == _epoch)
        setState(() => _attention.invalidate(forget: true));
    } finally {
      _busy = false;
      if (mounted && _enabled) {
        _timer = Timer(
          Duration(seconds: epoch == _epoch ? 3 : 0),
          () => unawaited(_refresh()),
        );
      }
    }
  }

  @override
  void dispose() {
    _epoch++;
    _timer?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (widget.builder case final builder?) return builder(context, _attention);
    final count = _attention.pendingCount + _attention.unreadCount;
    final icon = Badge(
      isLabelVisible: count > 0,
      label: Text(count > 99 ? '99+' : '$count'),
      child: Icon(
        // On a phone this sits beside the Agents tab, which has the robot.
        !widget.compact
            ? Icons.support_agent
            : widget.open
            ? Icons.smart_toy
            : Icons.smart_toy_outlined,
        size: widget.compact ? 16 : 24,
      ),
    );
    void tap() {
      final target = widget.open ? null : _attention.target;
      if (target != null) setState(() => _attention.acknowledge(target));
      widget.onTap!(target);
    }

    return widget.compact
        ? Tooltip(
            message: managementText(
              context,
              'Management Agent · {pending} pending · {unread} new results',
              {
                'pending': _attention.pendingCount,
                'unread': _attention.unreadCount,
              },
            ),
            child: InkWell(
              onTap: tap,
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8),
                child: icon,
              ),
            ),
          )
        : IconButton(
            tooltip: managementText(
              context,
              'Management Agent · {pending} pending · {unread} new results',
              {
                'pending': _attention.pendingCount,
                'unread': _attention.unreadCount,
              },
            ),
            onPressed: tap,
            icon: icon,
          );
  }
}

/// How much waits for the user in all conversations, beside their icon.
class _WaitingBadge extends StatelessWidget {
  const _WaitingBadge({super.key, required this.count, required this.child});
  final int count;
  final Widget child;

  @override
  Widget build(BuildContext context) => count == 0
      ? child
      : Semantics(
          label: managementText(context, '{count} waiting in conversations', {
            'count': count,
          }),
          child: ExcludeSemantics(
            child: Row(
              mainAxisSize: MainAxisSize.min,
              spacing: 2,
              children: [
                child,
                Badge(
                  backgroundColor: ManagementColors.waiting,
                  textColor: ManagementColors.onWaiting,
                  label: Text(count > 99 ? '99+' : '$count'),
                ),
              ],
            ),
          ),
        );
}

/// On-demand archive pages are kept separate from the frequently refreshed
/// recent receipts. Unmounting on scope or policy change discards every page.
class _ManagementReceiptArchive extends StatefulWidget {
  const _ManagementReceiptArchive({
    super.key,
    required this.client,
    required this.sessionId,
  });
  final ManagementAgentClient client;
  final String sessionId;
  @override
  State<_ManagementReceiptArchive> createState() =>
      _ManagementReceiptArchiveState();
}

class _ManagementReceiptArchiveState extends State<_ManagementReceiptArchive> {
  final _query = TextEditingController();
  ManagementJson? _page;
  final List<String?> _back = [];
  String? _before;
  bool _busy = false;
  bool _searching = false;
  String? _error;
  static final _uuid = RegExp(
    r'^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
  );
  @override
  void initState() {
    super.initState();
    unawaited(_load(reset: true));
  }

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  Future<void> _load({
    String? before,
    String? action,
    bool reset = false,
    bool goBack = false,
  }) async {
    if (_busy) return;
    if (action != null && !_uuid.hasMatch(action)) {
      setState(() => _error = 'Enter a complete Action ID.');
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final page = await widget.client.actionReceipts(
        widget.sessionId,
        beforeActionId: before,
        actionId: action,
      );
      if (!mounted) return;
      final items = managementItems(page['items']);
      if (page['managementSessionId'] != widget.sessionId ||
          items.length > 16 ||
          items.any(
            (r) =>
                r['actionId'] is! String ||
                !_uuid.hasMatch(r['actionId'] as String),
          ) ||
          items.map((r) => r['actionId']).toSet().length != items.length ||
          (action != null &&
              (items.length > 1 ||
                  items.any((r) => r['actionId'] != action))) ||
          (page['hasOlder'] == true &&
              (items.isEmpty ||
                  page['nextBeforeActionId'] != items.last['actionId'] ||
                  page['nextBeforeActionId'] == before))) {
        throw const FormatException('Invalid receipt archive');
      }
      setState(() {
        if (reset || action != null || page['cursorExpired'] == true) {
          _back.clear();
        } else if (goBack) {
          if (_back.isNotEmpty) _back.removeLast();
        } else if (before != null) {
          _back.add(_before);
        }
        _before = before;
        _searching = action != null;
        _page = page;
      });
    } catch (_) {
      if (mounted)
        setState(
          () => _error =
              'Could not read saved receipts. Refresh history to retry.',
        );
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final items = managementItems(_page?['items']);
    final next = _page?['nextBeforeActionId'] as String?;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_page == null && !_busy)
          OutlinedButton(
            onPressed: () => unawaited(_load(reset: true)),
            child: const ManagementText('Newest'),
          )
        else if (_page != null) ...[
          TextField(
            controller: _query,
            decoration: InputDecoration(
              labelText: managementText(context, 'Action ID'),
              suffixIcon: IconButton(
                tooltip: managementText(context, 'Find exact receipt'),
                icon: const Icon(Icons.search),
                onPressed: _busy
                    ? null
                    : () => unawaited(
                        _load(action: _query.text.trim(), reset: true),
                      ),
              ),
            ),
            onSubmitted: (text) =>
                unawaited(_load(action: text.trim(), reset: true)),
          ),
          Wrap(
            spacing: 4,
            children: [
              TextButton(
                onPressed: _busy ? null : () => unawaited(_load(reset: true)),
                child: const ManagementText('Newest'),
              ),
              TextButton(
                onPressed: _busy || _searching || _back.isEmpty
                    ? null
                    : () => unawaited(_load(before: _back.last, goBack: true)),
                child: const ManagementText('Newer'),
              ),
              TextButton(
                onPressed:
                    _busy ||
                        _searching ||
                        _page?['hasOlder'] != true ||
                        next == null
                    ? null
                    : () => unawaited(_load(before: next)),
                child: const ManagementText('Older'),
              ),
            ],
          ),
          if (_page?['cursorExpired'] == true)
            const ManagementText(
              'Older records were pruned. Select Newest to reload.',
            )
          else if (items.isEmpty)
            const ManagementText('No saved receipt found in this session.'),
          for (final receipt in items)
            ListTile(
              dense: true,
              title: Text(
                "${managementText(context, receipt['actionKind']?.toString() ?? '')} · ${managementText(context, receipt['status']?.toString() ?? '')}",
              ),
              subtitle: SelectableText(
                [
                  receipt['actionId'],
                  receipt['createdAt'],
                  receipt['note'],
                  if (receipt['taskStatus'] is String)
                    managementText(
                      context,
                      'Native turn: {status} (success not verified)',
                      {
                        'status': managementText(
                          context,
                          receipt['taskStatus'].toString(),
                        ),
                      },
                    ),
                ].whereType<String>().join('\n'),
              ),
            ),
        ],
        if (_busy) const LinearProgressIndicator(),
        if (_error != null) ManagementText(_error!),
      ],
    );
  }
}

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
  bool get _canControl =>
      widget.connected &&
      widget.active &&
      (!_mobile || widget.mobileAccess!['canControl'] == true);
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

  /// The message being edited, and the draft it pushed aside. The chat goes
  /// back only when the edited message is sent.
  ({ManagementMessage message, ManagementDraftMessage aside})? _editing;

  bool _finding = false;
  final _find = TextEditingController();
  final _findFocus = FocusNode();
  String? _found;

  List<ManagementTranscriptRow> _rows = const [];

  /// Answers that arrived while this chat was open, by how much of each is
  /// shown. Anything loaded as history is complete from the start.
  final _revealed = <String, int>{};
  Set<String>? _knownAnswers;
  final _recall = ManagementRecall();

  /// Set once per turn, so the clock never jumps between two polls.
  ({String turn, DateTime at})? _turnStarted;

  /// A finished request is being confirmed. Nothing is known to be wrong.
  bool _settling = false;
  List<ManagementJson> _sessions = [];
  ManagementJson _status = {};
  ManagementJson _view = {};
  ManagementJson? _preferences;
  List<ManagementJson> _providers = [];
  String? _sessionId;
  String? _queuedNavigationId;
  String? _prefProvider;
  bool _mcpEnabled = true;
  bool _mcpAutoApprove = true;
  String _mobileAccess = 'disabled';
  bool _historySearchEnabled = true;
  bool _settings = false;
  bool _showSessions = false;

  /// Listed first since the list was opened, so no row moves under a finger.
  Set<String> _waitedFirst = const {};
  bool _showReceiptArchive = false;
  final _draftFocus = FocusNode();

  /// Keeps the shortcuts of the chat after a click beside its text fields.
  final _chatFocus = FocusNode(skipTraversal: true);
  bool _busy = false;
  bool _refreshing = false;
  bool _refreshAgain = false;
  bool _loadingOlder = false;
  bool _fresh = false;
  bool _disposed = false;
  bool _listLoaded = false;
  bool _listDirty = true;
  bool _forceFollow = false;
  bool _historyCaughtUp = false;

  /// What the chat on screen was built with.
  bool _drawnCaughtUp = false;
  int _selectionEpoch = 0;
  String? _preparedId;
  Future<String?>? _preparing;
  DateTime? _lastList;
  DateTime? _lastHistory;
  int? _lastSavedCursor;
  String? _error;
  String? _syncWarning;
  Timer? _timer;
  Timer? _probeTimer;
  bool _probePolling = false;
  int _probePolls = 0;
  int _probeEpoch = 0;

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
    _onScreen = _shows(WidgetsBinding.instance.lifecycleState);
    _lifecycle = AppLifecycleListener(
      onStateChange: (state) {
        _onScreen = _shows(state);
        _attendPlace();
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
    }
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
    _rooms?.client = widget.client;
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
    if (!_canRead ||
        oldWidget.mobileAccess?['mode'] != widget.mobileAccess?['mode'] ||
        oldWidget.connected != widget.connected ||
        oldWidget.active != widget.active) {
      _fresh = false;
      _showReceiptArchive = false;
      _syncWarning = null;
      _selectionEpoch++;
      // The Host may have closed an idle Agent in the meantime.
      _preparedId = null;
      _preparing = null;
      _status = {};
      _view = {};
      _listDirty = true;
      _lastHistory = null;
      _historyCaughtUp = false;
      _timer?.cancel();
      _probeTimer?.cancel();
      _probeEpoch++;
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
    _work?.dispose();
    _place.remember();
    _timer?.cancel();
    _probeEpoch++;
    _probeTimer?.cancel();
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
      _canControl &&
      !_settings &&
      !_gone &&
      _record != null &&
      _record!['archived'] != true;

  @override
  bool get attachable => editable && _view['chatVersion'] == 1;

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

  List<ManagementAttachment> get _attached =>
      _sessionId == null ? const [] : _memory.attachments(_sessionId!);

  void _suggest() {
    final id = _sessionId;
    final search = widget.platform.findFiles;
    final names =
        id != null &&
        _status['takesProject'] == true &&
        managementProjectCompletion(_draft.value) != null;
    if (names && !_namesProject) unawaited(_loadProjects());
    _namesProject = names;
    _suggestions.update(
      _draft.value,
      managementCommands(_status['commands']),
      id == null || search == null ? null : (query) => search(id, query),
      projects: names ? _projects : null,
    );
  }

  /// To choose from after a `#`, as in the group chat.
  List<ManagementProjectRef> _projects = const [];
  bool _namesProject = false;

  Future<void> _loadProjects() async {
    try {
      final (rooms, _) = await widget.client.rooms();
      _projects = [
        for (final room in rooms)
          if (room.projectId.isNotEmpty) (id: room.projectId, name: room.name),
      ];
      if (mounted) _suggest();
    } catch (_) {
      // The name can still be written.
    }
  }

  void _choose(ManagementSuggestion item) {
    if ((_suggestions.projectOf(item), _sessionId) case (
      final project?,
      final id?,
    )) {
      setState(() => _memory.saveProject(id, project));
      _draft.value = _suggestions.withoutName(_draft.value);
      _draftFocus.requestFocus();
      return;
    }
    _draft.value = _suggestions.choose(_draft.value, item);
    _draftFocus.requestFocus();
  }

  void _setDraft(String id, ManagementDraftMessage message) {
    _memory
      ..saveDraft(id, message.text)
      ..saveAttachments(id, message.attachments)
      ..saveProject(id, message.project);
    if (_sessionId == id) _syncDraft(id);
  }

  void _quote(String text) {
    final before = _draft.text.trimRight();
    final quote = text.trim().split('\n').map((line) => '> $line').join('\n');
    final next = '${before.isEmpty ? '' : '$before\n\n'}$quote\n\n';
    _draft.value = TextEditingValue(
      text: next,
      selection: TextSelection.collapsed(offset: next.length),
    );
    _draftFocus.requestFocus();
  }

  /// A phone is not told where files of the computer are, so it cannot send
  /// those again.
  static ManagementDraftMessage _again(ManagementMessage message) =>
      ManagementDraftMessage(message.text, [
        for (final file in message.attachments)
          if (file.ready) file,
      ], message.project);

  void _startEditing(ManagementMessage message) {
    final id = _sessionId!;
    setState(() {
      _editing = (
        message: message,
        aside:
            _editing?.aside ??
            ManagementDraftMessage(
              _draft.text,
              _memory.attachments(id),
              _memory.project(id),
            ),
      );
      _setDraft(id, _again(message));
    });
    _draftFocus.requestFocus();
  }

  void _stopEditing() {
    final editing = _editing;
    if (editing == null) return;
    setState(() {
      _editing = null;
      _setDraft(_sessionId!, editing.aside);
    });
  }

  /// Takes the edited message and everything after it back, then sends the
  /// new version. Without both, the text stays in the composer.
  void _submitEdit(String id, ManagementDraftMessage message) {
    final editing = _editing!;
    final revision = _record!['revision'] as int;
    unawaited(
      _run(() async {
        var handedOver = false;
        try {
          final view = await widget.client.rewind(
            id: id,
            revision: revision,
            place: editing.message.place!,
          );
          if (!mounted || _sessionId != id) return;
          final record = managementJson(view['record']);
          _memory.observeEpoch(id, record['historyEpoch'] as int? ?? 0);
          _forgetTranscript();
          final page = await widget.client.history(id);
          if (!mounted || _sessionId != id) return;
          final cache = _memory.cache(id)..appendTail(page);
          setState(() {
            _editing = null;
            _view = view;
            _status = managementJson(view['live']);
            _fresh = true;
            _preparing = null;
            _preparedId = null;
            _memory.setOutgoing(
              id,
              ManagementOutgoing(
                message.text,
                cache.messages,
                message.attachments,
                message.project,
              ),
            );
          });
          _place.restoring = false;
          _place.setFollowing(true);
          _scrollToLatest(id, _selectionEpoch);
          handedOver = await _deliver(id, message);
          if (handedOver &&
              _memory.draft(id).isEmpty &&
              _memory.attachments(id).isEmpty &&
              _memory.project(id) == null) {
            _setDraft(id, editing.aside);
          }
        } finally {
          if (!handedOver) _giveBack(id, message);
        }
      }),
    );
  }

  /// The Host removed messages, so what was read before is not valid.
  void _forgetTranscript() {
    _lastHistory = null;
    _lastSavedCursor = null;
    _historyCaughtUp = false;
    _knownAnswers = null;
    _revealed.clear();
    _toolDetails.clear();
    _found = null;
  }

  /// Continues in a new chat, before [message] of the person with its text in
  /// the composer, or after an answer.
  Future<void> _fork(ManagementMessage message) async {
    final id = _sessionId!;
    final own = message.kind == 'user';
    final messages = _cache!.messages;
    final at = messages.indexWhere((m) => m.key == message.key);
    if (at < 0) return;
    final next = own
        ? message
        : messages.skip(at).where((m) => m.startsTurn).firstOrNull;
    final title = managementText(context, '{title} (Fork)', {
      'title': (_record!['title'] as String).characters.take(100).toString(),
    });
    final target = const Uuid().v4();
    await widget.client.fork(
      source: id,
      id: target,
      title: title,
      before: next?.place,
    );
    if (own) {
      _memory
        ..saveDraft(target, message.text)
        ..saveAttachments(target, _again(message).attachments)
        ..saveProject(target, message.project);
    }
    if (!mounted) return;
    _listDirty = true;
    final open = widget.platform.openChat;
    if (open != null) {
      open(target, title);
    } else {
      _queuedNavigationId = target;
    }
  }

  /// Sends a queued message first. A running turn is stopped for it.
  void _sendNow(String id, int index) {
    final queue = _memory.queue(id);
    if (index >= queue.items.length) return;
    final scope = _scope;
    final turn = _turn;
    if (_canSubmitDraft) {
      queue.moveToFront(index);
      _resumeQueue(id);
      return;
    }
    if (scope == null || turn == null || !_fresh || _busy) return;
    setState(() {
      queue
        ..moveToFront(index)
        ..paused = false
        ..interrupting = true;
    });
    unawaited(
      _run(() async {
        try {
          await widget.client.cancel(scope, turn);
        } catch (_) {
          // The turn may just have ended. The message is next either way.
        }
      }),
    );
  }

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
      live: _working && _fresh,
    )) {
      if (row.kind == ManagementRowKind.turn &&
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
      _lastHistory = null;
      _lastSavedCursor = null;
      _historyCaughtUp = false;
      _place.restoring = true;
      _forceFollow = _held = false;
      _unreadFrom = _leftAt = null;
      _place.userScrolling = false;
      _knownAnswers = null;
      _revealed.clear();
      _recall.reset();
      _turnStarted = null;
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

  /// Reads back to what was on screen when the app was closed.
  Future<void> _reachPlace(String id, int epoch) async {
    if (!_memory.places.isReady) await _memory.places.ready;
    final cache = _memory.cache(id);
    final place = _memory.places.chat(id);
    if (place == null) return;
    for (var pages = 0; pages < 10 && cache.hasOlder; pages++) {
      if (!_isCurrent(id, epoch) ||
          cache.messages.any((message) => message.key == place.message)) {
        return;
      }
      final before = cache.beforeSequence!;
      final page = await widget.client.history(id, before: before, limit: 128);
      if (!_isCurrent(id, epoch)) return;
      cache.appendTail(page, before: before);
    }
  }

  void _scrollToLatest(String id, int epoch) =>
      _place.scrollToLatest(() => _isCurrent(id, epoch));

  Future<void> _loadPreferences() async {
    if (_mobile) {
      final access = widget.mobileAccess!;
      if (!_canControl) return;
      final providers = (access['providers'] as List? ?? const [])
          .whereType<String>()
          .map((p) => <String, Object?>{'provider': p})
          .toList();
      setState(() {
        _preferences = {
          'preferences': {
            'defaultProvider': access['defaultProvider'],
            'mcpEnabled': access['mcpEnabled'],
            'adapterPaths': <String, Object?>{},
          },
        };
        _providers = providers;
        _prefProvider = access['defaultProvider'] as String?;
        _mcpEnabled = access['mcpEnabled'] == true;
      });
      return;
    }
    final prefs = await widget.client.preferences();
    final snapshot = await widget.client.providerSnapshot();
    final providers = managementItems(snapshot['items']);
    if (!mounted || !_canControl) return;
    if (snapshot['preferencesRevision'] != null &&
        snapshot['preferencesRevision'] != prefs['revision']) {
      throw StateError('Adapter settings changed during discovery.');
    }
    final values = managementJson(prefs['preferences']);
    setState(() {
      _preferences = prefs;
      _providers = providers;
      _prefProvider = values['defaultProvider'] as String?;
      _mcpEnabled = values['mcpEnabled'] == true;
      _mcpAutoApprove = values['mcpAutoApprove'] != false;
      _mobileAccess = values['mobileAccess'] as String? ?? 'disabled';
      _historySearchEnabled = values['historySearchEnabled'] != false;
      _loadAdapter();
    });
    _probeEpoch++;
    _probePolls = 0;
    _scheduleProbePoll();
  }

  Widget _composer(Widget composer) =>
      widget.composerBuilder?.call(context, this, composer) ?? composer;

  bool get _hasCheckingProbe => _providers.any(
    (p) =>
        p['probe'] is Map && managementJson(p['probe'])['status'] == 'checking',
  );

  bool get _hasUnansweredProgram =>
      _providers.any(ManagementNativeProblem.passing);

  void _scheduleProbePoll() {
    _probeTimer?.cancel();
    if (!mounted ||
        !_settings ||
        _mobile ||
        !_canControl ||
        !(_hasCheckingProbe || _hasUnansweredProgram) ||
        _probePolls >= 30)
      return;
    _probeTimer = Timer(
      Duration(seconds: _hasCheckingProbe ? 2 : 10),
      () => unawaited(_pollProbe()),
    );
  }

  Future<void> _updateProviderSnapshot() async {
    final epoch = _probeEpoch;
    final revision = _preferences?['revision'];
    final result = await widget.client.providerSnapshot();
    if (!mounted ||
        !_settings ||
        !_canControl ||
        epoch != _probeEpoch ||
        _preferences?['revision'] != revision)
      return;
    if (result['preferencesRevision'] != null &&
        result['preferencesRevision'] != revision) {
      setState(() {
        _providers = [
          for (final p in _providers)
            {
              ...p,
              'probe': {'status': 'notTested', 'handshakeVerified': false},
              'handshakeVerified': false,
            },
        ];
        _preferences = null;
        _error =
            'Saved adapter settings changed. Refresh adapters before testing.';
      });
      return;
    }
    setState(() => _providers = managementItems(result['items']));
  }

  Future<void> _pollProbe() async {
    if (!mounted ||
        !_settings ||
        _mobile ||
        !_canControl ||
        !(_hasCheckingProbe || _hasUnansweredProgram))
      return;
    if (_busy || _refreshing || _loadingOlder || _probePolling) {
      _scheduleProbePoll();
      return;
    }
    _probePolling = true;
    _probePolls++;
    try {
      await _updateProviderSnapshot();
    } catch (_) {
      /* Manual refresh remains available after a bounded retry. */
    } finally {
      _probePolling = false;
      _scheduleProbePoll();
    }
  }

  void _loadAdapter() {
    final paths = managementJson(
      managementJson(_preferences!['preferences'])['adapterPaths'],
    );
    _adapter.text = paths[_prefProvider]?.toString() ?? '';
  }

  Future<void> _save() async {
    if (_mobile || !_canControl) return;
    final saved = _preferences;
    if (saved == null) return;
    final values = managementJson(saved['preferences']);
    final paths = managementJson(values['adapterPaths']);
    if (_prefProvider != null) {
      final path = _adapter.text.trim();
      if (path.isEmpty) {
        paths.remove(_prefProvider);
      } else {
        paths[_prefProvider!] = path;
      }
    }
    await widget.client.savePreferences(saved['revision'] as int, {
      'defaultProvider': _prefProvider,
      'mcpEnabled': _mcpEnabled,
      'mcpAutoApprove': _mcpAutoApprove,
      'adapterPaths': paths,
      'mobileAccess': _mobileAccess,
      'historySearchEnabled': _historySearchEnabled,
    });
    await _loadPreferences();
    if (mounted) setState(() => _settings = false);
  }

  void _schedule({bool immediate = false}) {
    _timer?.cancel();
    if (_disposed || !_canRead) return;
    final delay = immediate
        ? 0
        : !_fresh || _syncWarning != null
        ? 1800
        : _working || _phase == 'starting'
        ? (_mobile ? 300 : 150)
        : _active
        ? (_mobile ? 650 : 450)
        : 1800;
    _timer = Timer(Duration(milliseconds: delay), () => unawaited(_refresh()));
  }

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
    _timer?.cancel();
    var statusVerified = false;
    var listFailed = false;
    try {
      if (_listDirty || !_recent(_lastList, 2200)) {
        try {
          final archived = _memory.includeArchived;
          final sessions = await widget.client.sessions(
            includeArchived: archived,
          );
          if (!mounted || !_canRead || requestEpoch != _selectionEpoch) return;
          if (_busy || archived != _memory.includeArchived) {
            _refreshAgain = true;
            return;
          }
          final ids = <String>{};
          for (final item in sessions) {
            final id = managementJson(item['record'])['id'];
            if (id is! String || !ids.add(id))
              throw const FormatException('Invalid session list');
          }
          final sameList =
              _listLoaded && managementSameAnswer(_sessions, sessions);
          _sessions = sessions;
          _memory.sessionSummaries = List.of(sessions);
          _listLoaded = true;
          _listDirty = false;
          _lastList = DateTime.now();
          if (!sameList) setState(() {});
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
      final view = await widget.client.status(id);
      if (!_isCurrent(id, epoch) || _busy) {
        _refreshAgain = true;
        return;
      }
      _syncDraft(id);
      final record = managementJson(view['record']);
      if (record['id'] != id)
        throw const FormatException('Management session changed');
      final live = managementJson(view['live']);
      final gen = live['generation'] as String?;
      if ((gen != null && live['managementSessionId'] != id) ||
          (gen == null &&
              [
                'ready',
                'starting',
                'queued',
                'running',
                'cancelling',
              ].contains(live['phase']))) {
        throw const FormatException('Management generation identity mismatch');
      }
      final savedThrough = live['historySavedThroughCursor'] as int?;
      final rewound = _memory.observeEpoch(
        id,
        record['historyEpoch'] as int? ?? 0,
      );
      if (rewound) {
        _forgetTranscript();
        _forceFollow = true;
      }
      final cache = _memory.cache(id);
      final beforeVersion = cache.version;
      statusVerified = true;
      // Asked several times a second, and mostly nothing is new. Everything the
      // chat draws from this answer has to count here.
      var changed =
          !_fresh ||
          _drawnCaughtUp != _historyCaughtUp ||
          !managementSameStatus(_view, view);
      _status = live;
      _view = view;
      _fresh = true;
      // Kept until the Host reports the start, so a message sent in between
      // joins it instead of asking again.
      if (live['phase'] != 'stopped') _preparing = null;
      // A verified status may carry a newer durable title while the
      // lightweight session list is throttled or temporarily unavailable.
      final revision = record['revision'];
      if (revision is int && revision >= 0) {
        final index = _sessions.indexWhere((row) {
          final previous = managementJson(row['record']);
          final oldRevision = previous['revision'];
          return previous['id'] == id &&
              oldRevision is int &&
              oldRevision >= 0 &&
              revision > oldRevision;
        });
        if (index >= 0) {
          _sessions = List.of(_sessions);
          _sessions[index] = {..._sessions[index], 'record': record};
          _memory.sessionSummaries = List.of(_sessions);
          changed = true;
        }
      }
      if (_error?.startsWith('Could not refresh Management Agent') == true) {
        _error = null;
        changed = true;
      }
      if (changed) setState(() {});
      _trackTurn();
      _suggest();
      _prepareAgent();
      if (!cache.historyLoaded) {
        final page = await widget.client.history(id);
        if (!_isCurrent(id, epoch)) return;
        cache.appendTail(page);
        await _reachPlace(id, epoch);
        if (!_isCurrent(id, epoch)) return;
        await _readWholeTurns(id, epoch);
        if (!_isCurrent(id, epoch)) return;
        _historyCaughtUp = true;
      } else if (!_historyCaughtUp ||
          cache.generation != gen ||
          _lastSavedCursor != savedThrough ||
          !_recent(_lastHistory, 3000)) {
        _historyCaughtUp = false;
        for (var i = 0; i < 4; i++) {
          final after = cache.afterSequence;
          final page = await widget.client.history(id, after: after);
          if (!_isCurrent(id, epoch)) return;
          cache.appendForward(page, after: after);
          if (page['hasMore'] != true) {
            _historyCaughtUp = true;
            break;
          }
        }
      }
      if (_historyCaughtUp) {
        _lastHistory = DateTime.now();
        _lastSavedCursor = savedThrough;
        cache.selectGeneration(gen);
        if (gen != null) {
          final scope = ManagementScope(id, gen);
          final latest = live['latestCursor'] as int? ?? 0;
          // Poll only missing live events; native replay and saved/live
          // duplicates are removed by the per-session cache.
          for (var i = 0; i < 4 && cache.liveCursor < latest; i++) {
            final after = cache.liveCursor;
            final page = await widget.client.events(scope, after);
            if (!_isCurrent(id, epoch)) return;
            cache.appendLive(page, after: after);
            if (page['hasMore'] != true) break;
          }
          if (cache.liveCursor < latest) _refreshAgain = true;
        }
      } else {
        _refreshAgain = true;
      }
      if (!_isCurrent(id, epoch)) return;
      if (_syncWarning != null || listFailed) {
        setState(
          () => _syncWarning = listFailed
              ? 'Session list sync interrupted. Retrying automatically.'
              : null,
        );
      }
      final arrived = _settleOutgoing(id, cache.messages);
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
        setState(() {});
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
    _timer?.cancel();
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

  /// A page ends anywhere, often inside an answer whose start is then missing.
  /// Reads on until the oldest row is a message that began a turn.
  Future<void> _readWholeTurns(String id, int epoch) async {
    final cache = _memory.cache(id);
    for (var pages = 0; pages < 4 && cache.hasOlder; pages++) {
      if (cache.messages.firstOrNull?.startsTurn == true) return;
      final before = cache.beforeSequence!;
      final page = await widget.client.history(id, before: before, limit: 128);
      if (!_isCurrent(id, epoch)) return;
      cache.appendTail(page, before: before);
    }
  }

  Future<void> _loadOlder() async {
    final id = _sessionId;
    final cache = _cache;
    if (id == null ||
        cache == null ||
        !_canRead ||
        !cache.hasOlder ||
        _loadingOlder ||
        _refreshing ||
        _busy)
      return;
    final epoch = _selectionEpoch;
    final before = cache.beforeSequence!;
    _timer?.cancel();
    setState(() => _loadingOlder = true);
    try {
      final page = await widget.client.history(id, before: before);
      if (!_isCurrent(id, epoch)) return;
      cache.appendTail(page, before: before);
      await _readWholeTurns(id, epoch);
      if (!_isCurrent(id, epoch)) return;
      // Earlier answers were written long ago; they are not news.
      _knownAnswers?.addAll([
        for (final message in cache.messages)
          if (message.kind == 'assistant' &&
              !_revealed.containsKey(message.key))
            ?message.key,
      ]);
      // Older rows grow before the center sliver. The viewport keeps its
      // offset without measuring or estimating the entire preceding page.
      setState(() {});
    } catch (_) {
      if (_isCurrent(id, epoch))
        setState(() => _error = 'Earlier history could not be loaded.');
    } finally {
      if (mounted) {
        setState(() => _loadingOlder = false);
        _schedule(immediate: _refreshAgain);
      }
    }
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
            child: _CreateManagementSessionDialog(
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
            child: _RenameManagementSessionDialog(title: title),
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

  /// Returns whether the message was handed to the Host.
  Future<bool> _send(
    ManagementScope scope,
    ManagementDraftMessage message,
  ) async {
    if (!_canControl ||
        !_fresh ||
        _configPending ||
        _sessionId != scope.sessionId ||
        _generation != scope.generation)
      return false;
    final pending = _memory.beginPrompt(scope, message.text);
    if (pending == null) return false;
    try {
      final reply = await widget.client.prompt(
        scope,
        message.text,
        message.attachments,
        message.project?.id,
      );
      if (reply['accepted'] != true)
        throw const FormatException('Prompt admission was not confirmed');
      _memory.finishPrompt(pending, accepted: true);
      _memory.outgoing(scope.sessionId)?.acceptedAt = DateTime.now();
      if (mounted && _sessionId == scope.sessionId) _forceFollow = true;
      return true;
    } catch (_) {
      _memory.finishPrompt(pending, accepted: false);
      rethrow;
    }
  }

  bool get _canSubmitDraft {
    final record = _record;
    return !_busy &&
        _canControl &&
        _fresh &&
        !_configPending &&
        _sessionId != null &&
        record != null &&
        record['archived'] != true &&
        _memory.pendingPrompt(_sessionId!) == null &&
        ((_phase == 'ready' && _scope != null) ||
            (_phase == 'starting' && _generation != null) ||
            (['stopped', 'failed', 'stopping'].contains(_phase) &&
                _view['recoveryRequired'] != true &&
                (record['launchAttempted'] != true ||
                    _view['canResume'] == true)));
  }

  /// Opens the Agent as soon as someone is about to write, so models are
  /// listed and the first reply is quick. Browsing alone opens nothing.
  void _prepareAgent() {
    final id = _sessionId;
    if (!_draftFocus.hasFocus ||
        id == null ||
        _preparedId == id ||
        _phase != 'stopped' ||
        !_canSubmitDraft) {
      return;
    }
    _preparedId = id;
    // Best effort. Sending starts the Agent itself and reports problems.
    final preparing = widget.client
        .start(id)
        .then<String?>(
          (started) => started['managementSessionId'] == id
              ? started['generation'] as String?
              : null,
          onError: (Object _) => null,
        );
    _preparing = preparing;
    unawaited(
      preparing.then((_) {
        if (!_disposed) unawaited(_refresh());
      }),
    );
  }

  /// Whether a message can wait for the Agent instead of going out now.
  bool get _canQueueDraft {
    final id = _sessionId;
    final record = _record;
    return id != null &&
        record != null &&
        record['archived'] != true &&
        _canControl &&
        (_fresh || _settling || _memory.outgoing(id) != null) &&
        _memory.pendingPrompt(id)?.uncertain != true &&
        (_working ||
            _phase == 'starting' ||
            _memory.outgoing(id) != null ||
            !_memory.queue(id).isEmpty);
  }

  void _submitDraft() {
    final id = _sessionId;
    final text = _draft.text;
    if (id == null ||
        (text.trim().isEmpty && _attached.isEmpty) ||
        // A phone keyboard keeps the last word open until something else is
        // tapped, so there Send itself means that the word is finished.
        (!_touch &&
            _draft.value.composing.isValid &&
            !_draft.value.composing.isCollapsed)) {
      return;
    }
    final queue = _memory.queue(id);
    final message = ManagementDraftMessage(
      text,
      _attached,
      _memory.project(id),
    );
    final editing = _editing;
    final now =
        _canSubmitDraft && (editing != null || queue.isEmpty || queue.paused);
    if (!now && (editing != null || !_canQueueDraft)) return;
    if (utf8.encode(text).length > 65536) {
      setState(() => _error = 'Prompt exceeds the 64 KiB limit.');
      return;
    }
    if (!now && queue.isFull) {
      setState(
        () => _error = 'The queue is full. Wait for a turn to end or delete a queued message.',
      );
      return;
    }
    _recall.reset();
    _suggestions.clear();
    _setDraft(id, const ManagementDraftMessage(''));
    // The keyboard would cover half of the answer.
    if (_touch) _draftFocus.unfocus();
    if (editing != null) {
      _submitEdit(id, message);
    } else if (now) {
      queue.paused = false;
      _submitMessage(id, message);
    } else {
      setState(() => queue.add(message));
      unawaited(_handOver(id));
    }
  }

  /// Shows the message at once and hands it to the Agent. A message that was
  /// not handed over comes back to the composer.
  void _submitMessage(String id, ManagementDraftMessage message) {
    _memory.setOutgoing(
      id,
      ManagementOutgoing(
        message.text,
        _cache!.messages,
        message.attachments,
        message.project,
      ),
    );
    _place.restoring = false;
    _place.setFollowing(true);
    unawaited(
      _run(() async {
        var handedOver = false;
        try {
          handedOver = await _deliver(id, message);
        } finally {
          if (!handedOver) _giveBack(id, message);
        }
      }),
    );
    _scrollToLatest(id, _selectionEpoch);
  }

  void _giveBack(String id, ManagementDraftMessage message) {
    _memory.setOutgoing(id, null);
    if (_memory.draft(id).isEmpty &&
        _memory.attachments(id).isEmpty &&
        _memory.project(id) == null) {
      if (_disposed) {
        _memory
          ..saveDraft(id, message.text)
          ..saveAttachments(id, message.attachments)
          ..saveProject(id, message.project);
      } else {
        _setDraft(id, message);
      }
    } else {
      _memory.queue(id).restore(message);
    }
  }

  bool _settleOutgoing(String id, List<ManagementMessage> messages) {
    final outgoing = _memory.outgoing(id);
    if (outgoing == null) return false;
    final accepted = outgoing.acceptedAt;
    // An accepted message whose event was dropped must not wait forever.
    if (!outgoing.arrivedIn(messages) &&
        (accepted == null || _recent(accepted, 5000))) {
      return false;
    }
    _memory.setOutgoing(id, null);
    return true;
  }

  bool _handingOver = false;

  /// Gives a working Agent what waits here, when it takes that. It decides
  /// itself when it reads a message.
  Future<void> _handOver(String id) async {
    if (_handingOver) return;
    _handingOver = true;
    final epoch = _selectionEpoch;
    final queue = _memory.queue(id);
    try {
      while (_isCurrent(id, epoch) &&
          _canControl &&
          _phase == 'running' &&
          _status['takesMore'] == true) {
        final scope = _scope;
        final message = scope == null ? null : queue.takeForNow();
        if (message == null) return;
        try {
          final files = [
            for (final file in message.attachments)
              file.ready
                  ? file
                  : await widget.client.upload(id, const Uuid().v4(), file),
          ];
          await widget.client.promptMeanwhile(
            scope!,
            message.text,
            files,
            message.project?.id,
          );
          _listDirty = true;
        } catch (error) {
          // Without an answer it may have arrived, so nobody sends it again
          // but the user.
          queue.restore(message, pause: managementHostReason(error) == null);
          return;
        } finally {
          if (mounted) setState(() {});
        }
      }
    } finally {
      _handingOver = false;
    }
  }

  void _sendNextQueued(String id) {
    final queue = _memory.queue(id);
    unawaited(_handOver(id));
    if (_editing != null) return;
    if (queue.isEmpty || queue.paused || _memory.outgoing(id) != null) return;
    if (_phase == 'failed' || _phase == 'stopped') {
      setState(() => queue.paused = true);
      return;
    }
    final cache = _memory.cache(id);
    if (_phase != 'ready' ||
        !_canSubmitDraft ||
        !_historyCaughtUp ||
        cache.liveCursor < (_status['latestCursor'] as int? ?? 0)) {
      return;
    }
    final ended = cache.messages.where((m) => m.turnEnd != null).lastOrNull;
    if (ended != null && ended.turnEnd != 'end_turn' && !queue.interrupting) {
      setState(() => queue.paused = true);
      return;
    }
    _submitMessage(id, queue.removeAt(0));
  }

  void _resumeQueue(String id) {
    final queue = _memory.queue(id);
    if (queue.isEmpty || !_canSubmitDraft) return;
    queue.paused = false;
    _submitMessage(id, queue.removeAt(0));
  }

  /// Marks answers that arrive while the chat is open, so they are revealed at
  /// an even pace. Saved history is simply there.
  void _noticeAnswers(List<ManagementMessage> messages) {
    final keys = {
      for (final message in messages)
        if (message.kind == 'assistant') ?message.key,
    };
    final known = _knownAnswers;
    if (known != null) {
      for (final key in keys) {
        if (!known.contains(key)) _revealed[key] = 0;
      }
    }
    _knownAnswers = keys;
  }

  void _trackTurn() {
    final turn = _turn;
    final elapsed = _status['turnElapsedMs'];
    if (turn == null || elapsed is! int) {
      _turnStarted = null;
    } else if (_turnStarted?.turn != turn) {
      _turnStarted = (
        turn: turn,
        at: DateTime.now().subtract(Duration(milliseconds: elapsed)),
      );
    }
  }

  KeyEventResult _recallStep(int step) =>
      _recall.step(
        _draft,
        step,
        () => [
          for (final message in _cache?.messages ?? const <ManagementMessage>[])
            if (message.kind == 'user') message.text,
          ?_memory.outgoing(_sessionId ?? '')?.text,
        ],
      )
      ? KeyEventResult.handled
      : KeyEventResult.ignored;

  Future<bool> _deliver(String id, ManagementDraftMessage draft) async {
    final epoch = _selectionEpoch;
    final files = [
      for (final file in draft.attachments)
        file.ready
            ? file
            : await widget.client.upload(id, const Uuid().v4(), file),
    ];
    if (!_isCurrent(id, epoch) || !_canControl) return false;
    final message = ManagementDraftMessage(draft.text, files, draft.project);
    // A send is explicitly tied to this session, this text and the
    // generation returned by Start (or the already starting adapter).
    if (_phase == 'ready') {
      final scope = _scope;
      return scope != null && await _send(scope, message);
    }
    String? generation = _generation;
    final deadline = DateTime.now().add(const Duration(seconds: 60));
    // A message sent while the Agent is already being opened joins that
    // start. A second one would be refused.
    final preparing = _phase == 'stopped' ? _preparing : null;
    final prepared = preparing == null ? null : await preparing;
    if (!_isCurrent(id, epoch) || !_canControl) return false;
    if (prepared != null) {
      generation = prepared;
    } else if (_phase != 'starting') {
      // An idle adapter may be closing right now. Its conversation is
      // loaded again as soon as that finishes.
      var closing = _phase == 'stopping';
      while (closing && DateTime.now().isBefore(deadline)) {
        await Future<void>.delayed(const Duration(milliseconds: 450));
        if (!_isCurrent(id, epoch) || !_canControl) return false;
        final view = await widget.client.status(id);
        closing = managementJson(view['live'])['phase'] == 'stopping';
      }
      if (!_isCurrent(id, epoch) || !_canControl) return false;
      final started = await widget.client.start(id);
      if (!_isCurrent(id, epoch) || !_canControl) return false;
      if (started['managementSessionId'] != id ||
          started['generation'] is! String) {
        throw const FormatException('Management start identity mismatch');
      }
      generation = started['generation'] as String;
    }
    while (DateTime.now().isBefore(deadline)) {
      if (!_isCurrent(id, epoch) || !_canControl) return false;
      final view = await widget.client.status(id);
      if (!_isCurrent(id, epoch) || !_canControl) return false;
      final record = managementJson(view['record']);
      final live = managementJson(view['live']);
      if (record['id'] != id ||
          live['managementSessionId'] != id ||
          live['generation'] != generation ||
          record['archived'] == true) {
        throw const FormatException('Management start scope changed');
      }
      setState(() {
        _view = view;
        _status = live;
        _fresh = true;
      });
      if (live['phase'] == 'ready') {
        return _send(ManagementScope(id, generation!), message);
      }
      if (live['phase'] != 'starting') {
        throw StateError('Management Agent did not become ready');
      }
      await Future<void>.delayed(const Duration(milliseconds: 250));
    }
    throw TimeoutException('Management Agent startup timed out');
  }

  String _providerName(Object? id) => switch (id) {
    'claude' => 'Claude Code',
    'codex' => 'Codex',
    'agy' => 'Antigravity',
    'devin' => 'Devin',
    'grok' => 'Grok',
    'pi' => 'Pi Agent',
    'vibe' => 'Mistral Vibe',
    _ => 'Choose Agent',
  };

  Widget _configuration() {
    final provider = _providers
        .where((p) => p['provider'] == _prefProvider)
        .firstOrNull;
    final probe = provider?['probe'] is Map
        ? managementJson(provider!['probe'])
        : <String, Object?>{};
    final savedPaths = _preferences == null
        ? <String, Object?>{}
        : managementJson(
            managementJson(_preferences!['preferences'])['adapterPaths'],
          );
    final savedPath = savedPaths[_prefProvider]?.toString() ?? '';
    final probeStatus = probe['status']?.toString() ?? 'notTested';
    final discovery = provider?['discovery'] is Map
        ? managementJson(provider!['discovery'])
        : <String, Object?>{};
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        DropdownButtonFormField<String>(
          key: ValueKey('management-provider-${_prefProvider ?? "none"}'),
          initialValue: _prefProvider,
          decoration: InputDecoration(
            labelText: managementText(context, 'Default Agent'),
            isDense: true,
          ),
          isExpanded: true,
          items: _providers
              .map(
                (p) => DropdownMenuItem(
                  value: p['provider'] as String,
                  child: Text(
                    '${_providerName(p['provider'])}${p['available'] == true ? '' : ' (${managementText(context, ManagementNativeProblem.of(p) == null ? 'adapter not found' : 'not ready')})'}',
                  ),
                ),
              )
              .toList(),
          onChanged: _busy || _preferences == null
              ? null
              : (id) => setState(() {
                  _prefProvider = id;
                  _loadAdapter();
                }),
        ),
        const SizedBox(height: 8),
        TextField(
          controller: _adapter,
          enabled: !_busy && _prefProvider != null,
          onChanged: (_) => setState(() {}),
          decoration: InputDecoration(
            labelText: managementText(context, 'ACP adapter path (optional)'),
            hintText: managementText(context, 'Use installed PATH by default'),
            isDense: true,
          ),
        ),
        if (provider?['connection'] case final String connection)
          ManagementText(
            connection == 'native'
                ? 'Connected directly to the installed program.'
                : 'Connected through the ACP adapter.',
          ),
        if (provider?['connection'] == 'acp' &&
            provider?['configuredPath'] is String &&
            const {'claude', 'codex'}.contains(_prefProvider))
          const ManagementText(
            'You chose this adapter. Clear its path to connect directly to the installed program.',
          ),
        if (switch (probe['signIn']) {
              'subscription' => 'Signed in with a subscription.',
              'usage' => 'Signed in with an API key, billed by usage.',
              'provider' => 'Billed by a cloud provider.',
              _ => null,
            }
            case final String signIn)
          ManagementText(signIn),
        if (ManagementNativeProblem.of(provider) case final problem?)
          ManagementNativeProblem(
            problem: problem,
            agent: _providerName(_prefProvider),
          )
        else if (provider?['available'] == false) ...[
          ManagementText(switch (discovery['status']) {
            'cliOnly' => 'CLI found, but its separate ACP adapter is missing.',
            'configuredPathUnavailable' => 'The saved ACP adapter path is unavailable. Correct it or clear it to use PATH.',
            _ => 'ACP adapter not found. Install it separately or enter an existing adapter path.',
          }),
          if (discovery['adapterPackage'] is String)
            Text(
              managementText(
                context,
                'ACP package: {package}. Install separately, then refresh or save its absolute adapter path.',
                {'package': discovery['adapterPackage']},
              ),
            ),
        ],
        if (_prefProvider == 'pi')
          const ManagementText(
            'Pi needs an explicit Pi SDK installation and the ACP adapter. Install @earendil-works/pi-coding-agent (>=1.3.0 <2) alongside @openma/pi-acp, sign in with Pi, then test the saved adapter.',
          ),
        if (provider != null && probe.isNotEmpty) ...[
          Text(
            managementText(context, 'ACP initialize: {status}', {
              'status': managementText(context, probeStatus),
            }),
          ),
          if (probe['shutdownOutcome'] is String)
            Text(
              managementText(context, 'Adapter exit: {outcome}', {
                'outcome': managementText(
                  context,
                  _adapterExitLabel(probe['shutdownOutcome']),
                ),
              }),
            ),
          if (probe['handshakeVerified'] == true)
            Text(
              managementText(context, 'Protocol {version} · Resume: {resume}', {
                'version': probe['protocolVersion'],
                'resume': managementText(
                  context,
                  probe['loadSession'] == true ? 'supported' : 'not advertised',
                ),
              }),
            ),
          if (probe['handshakeVerified'] == true)
            Text(
              managementText(context, 'MCP HTTP: {http} · SSE: {sse}', {
                'http': managementText(
                  context,
                  probe['mcpHttp'] == true ? 'supported' : 'not advertised',
                ),
                'sse': managementText(
                  context,
                  probe['mcpSse'] == true ? 'supported' : 'not advertised',
                ),
              }),
            ),
          if (probe['checkedAt'] is String)
            Text(
              managementText(context, 'Last checked: {time}', {
                'time': probe['checkedAt'],
              }),
            ),
          if (probe['remoteCode'] != null)
            Text(
              managementText(context, 'Adapter error code: {code}', {
                'code': probe['remoteCode'],
              }),
            ),
          const ManagementText(
            'Tests the saved adapter only. Conversation creation, login and prompt are not verified.',
          ),
          Wrap(
            children: [
              OutlinedButton(
                onPressed:
                    _busy ||
                        _prefProvider == null ||
                        _preferences == null ||
                        _adapter.text.trim() != savedPath ||
                        probeStatus == 'checking' ||
                        provider['available'] != true
                    ? null
                    : () => unawaited(
                        _run(() async {
                          final id = _prefProvider!;
                          final result = await widget.client.probeProvider(
                            id,
                            _preferences!['revision'] as int,
                          );
                          if (!mounted) return;
                          setState(
                            () => _providers = [
                              for (final p in _providers)
                                if (p['provider'] == id)
                                  {
                                    ...p,
                                    'probe': result,
                                    'handshakeVerified': false,
                                  }
                                else
                                  p,
                            ],
                          );
                          _probePolls = 0;
                          _scheduleProbePoll();
                        }),
                      ),
                child: const ManagementText('Test ACP connection'),
              ),
              TextButton(
                onPressed: _busy
                    ? null
                    : () => unawaited(
                        _run(() async {
                          await _updateProviderSnapshot();
                          _probePolls = 0;
                          _scheduleProbePoll();
                        }),
                      ),
                child: const ManagementText('Refresh test result'),
              ),
            ],
          ),
          if (_adapter.text.trim() != savedPath)
            const ManagementText('Save adapter path before testing.'),
        ],
        SwitchListTile(
          dense: true,
          contentPadding: EdgeInsets.zero,
          title: const ManagementText('Enable management MCP'),
          subtitle: const ManagementText('Applies to newly created sessions'),
          value: _mcpEnabled,
          onChanged: _busy
              ? null
              : (value) => setState(() => _mcpEnabled = value),
        ),
        DropdownButtonFormField<String>(
          key: ValueKey('management-mobile-access-$_mobileAccess'),
          initialValue: _mobileAccess,
          isExpanded: true,
          decoration: InputDecoration(
            labelText: managementText(
              context,
              'Paired mobile management access',
            ),
            isDense: true,
          ),
          items: const [
            DropdownMenuItem(
              value: 'disabled',
              child: ManagementText('Disabled'),
            ),
            DropdownMenuItem(
              value: 'readOnly',
              child: ManagementText('Read only'),
            ),
            DropdownMenuItem(
              value: 'control',
              child: ManagementText('Conversation control'),
            ),
            DropdownMenuItem(
              value: 'review',
              child: ManagementText('Control and approve actions'),
            ),
          ],
          onChanged: _busy || _preferences == null
              ? null
              : (value) => setState(() => _mobileAccess = value ?? 'disabled'),
        ),
        const ManagementText(
          'Applies to authenticated paired or relay devices on this Host. Only the last level allows remote approval of reviewed actions and ACP permissions.',
        ),
        SwitchListTile(
          dense: true,
          contentPadding: EdgeInsets.zero,
          title: const ManagementText('Allow Agent history search'),
          subtitle: const ManagementText(
            'Index bounded previous user-message summaries locally and share matching titles and session identities with the configured management Agent.',
          ),
          value: _historySearchEnabled,
          onChanged: _busy || _preferences == null
              ? null
              : (value) => setState(() => _historySearchEnabled = value),
        ),
        SwitchListTile(
          dense: true,
          contentPadding: EdgeInsets.zero,
          title: const ManagementText('Use Alera MCP directly'),
          subtitle: const ManagementText(
            'Automatically allow known Alera MCP tools and apply validated actions. Other tools keep their own permissions.',
          ),
          value: _mcpAutoApprove,
          onChanged: _busy || _preferences == null
              ? null
              : (value) => setState(() => _mcpAutoApprove = value),
        ),
        Row(
          children: [
            TextButton(
              onPressed: _busy ? null : () => unawaited(_run(_loadPreferences)),
              child: const ManagementText('Refresh adapters'),
            ),
            const Spacer(),
            FilledButton(
              onPressed: _busy || _preferences == null
                  ? null
                  : () => unawaited(_run(_save)),
              child: const ManagementText('Save'),
            ),
          ],
        ),
      ],
    );
  }

  // These are display-only projections of live/saved receipts. A malformed
  // item must never replace the entire panel with Flutter's ErrorWidget.
  // Keep a placeholder (rather than silently hiding a potentially pending
  // operation); incomplete identities never receive mutation controls.
  List<ManagementJson> _reviewRows(Object? value) {
    if (value == null) return const [];
    if (value is! List) return const [<String, Object?>{}];
    return [
      for (final row in value)
        if (row is Map && row.keys.every((key) => key is String))
          managementJson(row)
        else
          const <String, Object?>{},
    ];
  }

  Widget _invalidReviewCard() => const Card(
    child: Padding(
      padding: EdgeInsets.all(10),
      child: ManagementText(
        'Unsupported action. Update the client before approving.',
      ),
    ),
  );

  Widget _reviewCard(ManagementJson receipt, ManagementScope scope) {
    try {
      return _buildReviewCard(receipt, scope);
    } on FormatException {
      return _invalidReviewCard();
    } on TypeError {
      return _invalidReviewCard();
    }
  }

  Widget _buildReviewCard(ManagementJson receipt, ManagementScope scope) {
    if (receipt['action'] is! Map ||
        receipt['actionId'] is! String ||
        receipt['turnId'] is! String) {
      return _invalidReviewCard();
    }
    final action = managementJson(receipt['action']);
    final status = receipt['status']?.toString() ?? '';
    final pending = status == 'pendingApproval';
    final actionId = receipt['actionId'] as String;
    final turnId = receipt['turnId'] as String;
    final kind = action['kind'];
    // OpenTerminal and Settings use top-level workspace and changes,
    // respectively. Session and input actions have a target.
    final targetDetails = action['target'] is Map
        ? managementJson(action['target'])
        : const <String, Object?>{};
    final target =
        kind == 'resumeSession' ||
            kind == 'agentMessage' ||
            kind == 'startWorker' ||
            kind == 'terminalInput'
        ? targetDetails
        : action;
    final workspace = target['workspace'] is Map
        ? managementJson(target['workspace'])
        : const <String, Object?>{};
    final changes = action['changes'];
    final completeTarget =
        workspace['name'] is String && workspace['path'] is String;
    final completeSettings =
        changes is List &&
        changes.isNotEmpty &&
        changes.every((change) => change is Map && change['path'] is String);
    final completeMessage =
        kind != 'agentMessage' ||
        (action['text'] is String &&
            (action['text'] as String).isNotEmpty &&
            utf8.encode(action['text'] as String).length <= 4096 &&
            targetDetails['sessionId'] is String &&
            targetDetails['tabId'] is String &&
            targetDetails['sessionInstanceId'] is int &&
            targetDetails['conversationId'] is String &&
            targetDetails['stateStartedAt'] is String &&
            targetDetails['provider'] is String);
    final completeWorker =
        kind != 'startWorker' ||
        (action['text'] is String &&
            (action['text'] as String).trim().isNotEmpty &&
            targetDetails['provider'] is String &&
            targetDetails['profileName'] is String);
    final mode = action['mode'];
    final terminalText = action['text'];
    final completeTerminal =
        kind != 'terminalInput' ||
        (terminalText is String &&
            utf8.encode(terminalText).length <= 4096 &&
            !terminalText.runes.any(
              (rune) => rune < 32 || (rune >= 127 && rune <= 159),
            ) &&
            const ['type', 'submit', 'interrupt'].contains(mode) &&
            (mode != 'type' || terminalText.isNotEmpty) &&
            (mode != 'interrupt' || terminalText.isEmpty) &&
            targetDetails['sessionId'] is String &&
            targetDetails['tabId'] is String &&
            targetDetails['sessionInstanceId'] is int);
    final known =
        [
          'settings',
          'openTerminal',
          'resumeSession',
          'agentMessage',
          'startWorker',
          'terminalInput',
        ].contains(kind) &&
        completeMessage &&
        completeWorker &&
        completeTerminal &&
        (kind == 'settings' ? completeSettings : completeTarget);
    final children = <Widget>[
      ManagementText(
        _actionTitle(kind),
        style: const TextStyle(fontWeight: FontWeight.w600),
      ),
    ];
    if (kind == 'settings' && known) {
      for (final change in managementItems(changes)) {
        children.add(
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 4),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  change['path'].toString(),
                  style: const TextStyle(fontWeight: FontWeight.w500),
                ),
                SelectableText(
                  '${change['expectedValue']}  →  ${change['value']}',
                ),
              ],
            ),
          ),
        );
      }
    } else if (known) {
      children.add(
        SelectableText('${workspace['name']} · ${workspace['path']}'),
      );
      if (kind == 'resumeSession') {
        children.add(
          SelectableText(
            '${target['provider']} / ${target['accountLabel'] ?? target['accountId']}\n${target['profileName']}\n${target['providerSessionId']}\n${managementText(context, 'Account ID: {id}', {'id': target['accountId']})}',
          ),
        );
      }
    }
    if (known && kind == 'agentMessage') {
      children.addAll([
        SelectableText(
          '${targetDetails['provider']} · ${targetDetails['tabId']}\n${managementText(context, 'Session: {id}', {'id': targetDetails['sessionId']})}\n${managementText(context, 'PTY instance: {id}', {'id': targetDetails['sessionInstanceId']})}\n${managementText(context, 'Conversation: {id}', {'id': targetDetails['conversationId']})}\n${managementText(context, 'Status since: {time}', {'time': targetDetails['stateStartedAt']})}',
        ),
        const ManagementText('Exact instruction (submit once):'),
        SelectableText(action['text'] as String),
        const ManagementText(
          'A delivered receipt does not confirm Agent task completion.',
        ),
      ]);
    }
    if (known && kind == 'startWorker') {
      children.addAll([
        SelectableText(
          '${targetDetails['profileName']} · ${targetDetails['provider']}',
        ),
        if (targetDetails['model'] case final String model)
          SelectableText(
            managementText(context, 'Model: {name}', {'name': model}),
          ),
        if (targetDetails['effort'] case final String effort)
          SelectableText(
            managementText(context, 'Thinking level: {name}', {'name': effort}),
          ),
        const ManagementText('Task (sent once):'),
        SelectableText(action['text'] as String),
        const ManagementText(
          'A delivered receipt does not confirm Agent task completion.',
        ),
      ]);
    }
    if (known && kind == 'terminalInput') {
      children.addAll([
        SelectableText(
          "${targetDetails['provider'] ?? 'Terminal'} · ${targetDetails['tabId']}\n${managementText(context, 'Session: {id}', {'id': targetDetails['sessionId']})}\n${managementText(context, 'PTY instance: {id}', {'id': targetDetails['sessionInstanceId']})}",
        ),
        ManagementText(switch (mode) {
          'type' => 'Type text without Enter',
          'submit' => 'Submit with Enter',
          _ => 'Interrupt Terminal',
        }, style: const TextStyle(fontWeight: FontWeight.w600)),
        if ((terminalText as String).isNotEmpty) SelectableText(terminalText),
        const ManagementText(
          'A delivered receipt does not confirm Agent task completion.',
        ),
      ]);
    }
    if (!known)
      children.add(
        const ManagementText(
          'Unsupported action. Update the client before approving.',
        ),
      );
    children.add(
      Text(
        pending
            ? managementText(
                context,
                'Pending approval · expires in {seconds}s',
                {'seconds': receipt['expiresInSeconds']},
              )
            : managementText(context, status),
      ),
    );
    final result = receipt['result'];
    if (result is Map && result['message'] is String) {
      children.add(Text(result['message'] as String));
    }
    if (result is Map && result['note'] is String) {
      children.add(Text(result['note'] as String));
    }
    if (pending)
      children.add(
        Row(
          mainAxisAlignment: MainAxisAlignment.end,
          children: [
            TextButton(
              onPressed: _busy || !_fresh || !_canReview
                  ? null
                  : () => unawaited(
                      _run(() async {
                        await widget.client.decide(
                          scope,
                          turnId,
                          actionId,
                          false,
                        );
                      }),
                    ),
              child: const ManagementText('Decline'),
            ),
            const SizedBox(width: 8),
            FilledButton(
              onPressed: _busy || !_fresh || !_canReview || !known
                  ? null
                  : () => unawaited(
                      _run(() async {
                        await widget.client.decide(
                          scope,
                          turnId,
                          actionId,
                          true,
                        );
                      }),
                    ),
              child: const ManagementText('Approve'),
            ),
          ],
        ),
      );
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(10),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: children,
        ),
      ),
    );
  }

  Widget _permissionCard(
    ManagementJson permission,
    ManagementScope scope,
    String turn,
  ) {
    try {
      return _buildPermissionCard(permission, scope, turn);
    } on FormatException {
      return _invalidReviewCard();
    } on TypeError {
      return _invalidReviewCard();
    } on JsonUnsupportedObjectError {
      return _invalidReviewCard();
    }
  }

  Widget _buildPermissionCard(
    ManagementJson permission,
    ManagementScope scope,
    String turn,
  ) {
    final key = permission['key'];
    if (permission['params'] is! Map || key is! String || key.isEmpty) {
      return _invalidReviewCard();
    }
    return ManagementPermissionCard(
      key: ValueKey('permission-$key'),
      permission: permission,
      enabled: !_busy && _fresh && _canReview,
      touch: _touch,
      onAnswer: (option) => unawaited(
        _run(() async {
          await widget.client.permission(scope, turn, key, option);
        }),
      ),
    );
  }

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
            _lastHistory = null;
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
    return Padding(
      padding: EdgeInsets.symmetric(
        horizontal: _touch ? 8 : 4,
        vertical: _sheet
            ? 0
            : _touch
            ? 4
            : 1,
      ),
      child: IconButtonTheme(
        data: IconButtonThemeData(
          style: _sheet
              ? IconButton.styleFrom(visualDensity: VisualDensity.compact)
              : _touch
              ? null
              : _compactIconStyle,
        ),
        child: Row(
          children: [
            if (_sheet) ?widget.leading,
            Expanded(
              child: TextButton.icon(
                key: const Key('management-session-selector'),
                style: !_touch
                    ? _compactTextStyle
                    : _sheet && widget.openPlace != null
                    // Two lines in the height of one.
                    ? TextButton.styleFrom(
                        padding: const EdgeInsets.fromLTRB(12, 4, 16, 4),
                      )
                    : null,
                onPressed: _toggleSessionList,
                icon: _showSessions
                    ? const Icon(Icons.arrow_back, size: 18)
                    : _WaitingBadge(
                        key: const Key('management-sessions-waiting'),
                        count: _waiting.values.fold(
                          0,
                          (sum, row) => sum + row.pending + row.results,
                        ),
                        child: const Icon(Icons.history, size: 18),
                      ),
                label: Align(
                  alignment: Alignment.centerLeft,
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        _showSessions
                            ? managementText(context, 'Back to conversation')
                            : title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                      if (_sheet) ?widget.openPlace,
                    ],
                  ),
                ),
              ),
            ),
            if (status != null) status,
            if (widget.platform.openRoom case final open? when _inRoom)
              IconButton(
                key: const Key('management-room-open-tab'),
                tooltip: managementText(context, 'Open in a Tab'),
                onPressed: open,
                icon: const Icon(Icons.open_in_new, size: 18),
              ),
            IconButton(
              tooltip: managementText(
                context,
                _memory.pendingCreate == null
                    ? 'New session (default Agent)'
                    : 'Retry creating session',
              ),
              onPressed: _busy || !_canControl
                  ? null
                  : () => unawaited(_run(() => _create())),
              icon: const Icon(Icons.add, size: 18),
            ),
            if (_sheet && _showSessions)
              _refreshButton()
            else if (!_inRoom)
              _sessionMenu(_record),
            if (_sheet) ...[..._panelButtons(), ?widget.trailing],
          ],
        ),
      ),
    );
  }

  String _sessionLabel(ManagementJson row) {
    final live = managementJson(row['live']);
    final pending = live['pendingApprovals'] as int? ?? 0;
    return "${managementChatName(context, row)}${pending > 0 ? ' · ${managementText(context, '{count} pending', {'count': pending})}' : ''}";
  }

  Widget _sessionMenu(ManagementJson? record) {
    // Popup routes live outside the mobile ManagementLocaleScope.
    // Resolve UI labels before the menu is mounted in the Navigator overlay.
    final locale = managementLocale(context);
    String label(String source) => managementTranslate(locale, source);
    return PopupMenuButton<String>(
      tooltip: managementText(context, 'Session options'),
      enabled: !_busy,
      padding: _touch ? const EdgeInsets.all(8) : EdgeInsets.zero,
      icon: const Icon(Icons.more_vert, size: 18),
      itemBuilder: (context) => [
        if (_listed && _canControl && _memory.pendingCreate == null)
          PopupMenuItem(
            value: 'newWithOptions',
            child: Text(label('New session with options')),
          ),
        if (record != null && _canControl && _fresh) ...[
          PopupMenuItem(value: 'rename', child: Text(label('Rename'))),
          if (_listed)
            PopupMenuItem(
              value: 'pin',
              child: Text(label(record['pinned'] == true ? 'Unpin' : 'Pin')),
            ),
          if (_listed)
            PopupMenuItem(
              value: 'archive',
              enabled: _fresh && !_active,
              child: Text(
                label(
                  record['archived'] == true
                      ? 'Restore archived session'
                      : 'Archive',
                ),
              ),
            ),
        ],
        if (record != null &&
            _fresh &&
            _canRead &&
            record['id'] == _sessionId &&
            _view['receiptArchiveVersion'] == 1)
          PopupMenuItem(value: 'find', child: Text(label('Find in Chat'))),
        if (record != null &&
            _fresh &&
            _canRead &&
            record['id'] == _sessionId &&
            _view['receiptArchiveVersion'] == 1)
          PopupMenuItem(
            value: 'operationHistory',
            child: Text(label('Operation history')),
          ),
        if (_single && widget.platform.removeChat != null)
          PopupMenuItem(value: 'remove', child: Text(label('Remove Chat'))),
        if (_listed)
          CheckedPopupMenuItem(
            value: 'showArchived',
            checked: _memory.includeArchived,
            child: Text(label('Show archived')),
          ),
        if (_listed && _memory.pendingCreate != null)
          PopupMenuItem(
            value: 'discardCreate',
            child: Text(label('Discard pending creation')),
          ),
      ],
      onSelected: (operation) {
        if (operation == 'newWithOptions') {
          unawaited(_run(() => _create(chooseAgent: true)));
        } else if (operation == 'find') {
          _openFind();
        } else if (operation == 'remove') {
          widget.platform.removeChat?.call();
        } else if (operation == 'operationHistory') {
          if (_fresh &&
              _canRead &&
              record?['id'] == _sessionId &&
              _sessionId != null &&
              _view['receiptArchiveVersion'] == 1) {
            _place.remember();
            setState(() {
              _showSessions = false;
              _showReceiptArchive = true;
            });
          }
        } else if (operation == 'showArchived') {
          setState(() => _memory.includeArchived = !_memory.includeArchived);
          _listDirty = true;
          unawaited(_refresh());
        } else if (operation == 'discardCreate') {
          setState(() => _memory.pendingCreate = null);
          _listDirty = true;
          unawaited(_refresh());
        } else if (record != null && _canControl && _fresh) {
          unawaited(_run(() => _editSession(record, operation)));
        }
      },
    );
  }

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

  Widget _sidebar({bool compact = false}) {
    final query = _search.text.toLowerCase().trim();
    final rows = _sessions.where((row) {
      final record = managementJson(row['record']);
      return "${managementChatName(context, row)} ${record['title']} ${_providerName(record['provider'])} ${record['provider']} ${record['id']}"
          .toLowerCase()
          .contains(query);
    }).toList();
    if (compact && _waitedFirst.isNotEmpty) {
      bool first(ManagementJson row) =>
          _waitedFirst.contains(managementJson(row['record'])['id']);
      rows.replaceRange(0, rows.length, [
        ...rows.where(first),
        ...rows.where((row) => !first(row)),
      ]);
    }
    final waiting = _waiting;
    return SizedBox(
      width: compact ? double.infinity : 222,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (!compact)
            Padding(
              padding: const EdgeInsets.only(left: 10, right: 4),
              child: Row(
                children: [
                  const Expanded(
                    child: ManagementText(
                      'Sessions',
                      style: TextStyle(fontWeight: FontWeight.w600),
                    ),
                  ),
                  IconButton(
                    tooltip: managementText(context, 'New session'),
                    onPressed: _busy || !_canControl
                        ? null
                        : () => unawaited(_run(() => _create())),
                    icon: const Icon(Icons.add, size: 18),
                  ),
                  _sessionMenu(_record),
                ],
              ),
            ),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 8),
            child: TextField(
              controller: _search,
              onChanged: (_) => setState(() {}),
              autofocus: compact && !_touch,
              decoration: InputDecoration(
                prefixIcon: const Icon(Icons.search, size: 18),
                suffixIcon: _search.text.isEmpty
                    ? null
                    : IconButton(
                        tooltip: managementText(context, 'Clear search'),
                        icon: const Icon(Icons.close, size: 16),
                        onPressed: () => setState(_search.clear),
                      ),
                hintText: managementText(context, 'Search sessions'),
                isDense: true,
              ),
            ),
          ),
          if (_rooms case final rooms?)
            ManagementRoomEntrance(
              controller: rooms,
              query: query,
              onOpen: () {
                widget.onChosen?.call(null);
                _openRoom(rooms.project ?? '');
              },
            ),
          Padding(
            padding: const EdgeInsets.fromLTRB(12, 6, 12, 2),
            child: Text(
              managementText(
                context,
                query.isEmpty
                    ? '{count} sessions'
                    : '{count} of {total} sessions',
                {'count': rows.length, 'total': _sessions.length},
              ),
              style: Theme.of(context).textTheme.labelSmall,
            ),
          ),
          Expanded(
            child: rows.isEmpty
                ? Center(
                    child: ManagementText(
                      query.isEmpty
                          ? 'No sessions yet'
                          : 'No matching sessions',
                    ),
                  )
                : ListView.builder(
                    // Choosing a conversation may build another panel.
                    key: PageStorageKey(
                      'management-sessions${compact ? '-compact' : ''}',
                    ),
                    padding: const EdgeInsets.symmetric(vertical: 6),
                    itemCount: rows.length,
                    itemBuilder: (context, index) {
                      final row = rows[index];
                      final record = managementJson(row['record']);
                      final live = managementJson(row['live']);
                      final id = record['id'] as String;
                      final pending = live['pendingApprovals'] as int? ?? 0;
                      final waits = waiting[id];
                      return GestureDetector(
                        behavior: HitTestBehavior.opaque,
                        onSecondaryTapDown: (details) => unawaited(
                          _sessionRowMenu(id, details.globalPosition),
                        ),
                        onLongPressStart: (details) => unawaited(
                          _sessionRowMenu(id, details.globalPosition),
                        ),
                        child: ListTile(
                          dense: true,
                          selected: !_inRoom && id == _sessionId,
                          selectedTileColor: Theme.of(context)
                              .colorScheme
                              .secondaryContainer,
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(8),
                          ),
                          key: ValueKey(id),
                          title: Row(
                            children: [
                              if (record['pinned'] == true)
                                Padding(
                                  padding: const EdgeInsets.only(right: 4),
                                  child: Icon(
                                    Icons.push_pin,
                                    size: 13,
                                    semanticLabel: managementText(
                                      context,
                                      'Pinned',
                                    ),
                                  ),
                                ),
                              Flexible(
                                child: Text(
                                  waits != null
                                      ? managementChatName(context, row)
                                      : _sessionLabel(row),
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                ),
                              ),
                            ],
                          ),
                          subtitle: Text(
                            "${managementRowBot(row)['home'] == true ? '${managementText(context, 'Home Chat')} · ' : ''}${_providerName(record['provider'])} · ${managementText(context, _phaseLabel(live['phase']?.toString()))}${record['archived'] == true ? ' · ${managementText(context, 'archived')}' : ''}",
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                          trailing: waits != null
                              ? Text(
                                  waits.pending > 0
                                      ? managementText(
                                          context,
                                          '{count} waiting',
                                          {'count': waits.pending},
                                        )
                                      : managementText(
                                          context,
                                          '{count} new results',
                                          {'count': waits.results},
                                        ),
                                  key: ValueKey(('waiting', id)),
                                  style: Theme.of(context).textTheme.labelSmall
                                      ?.copyWith(
                                        color: ManagementColors.waiting,
                                      ),
                                )
                              : pending > 0
                              ? Icon(
                                  Icons.notification_important_outlined,
                                  size: 16,
                                  color: Theme.of(context).colorScheme.error,
                                )
                              : null,
                          onTap: () => _select(id),
                        ),
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }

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
  }) {
    final key = 'tool-$id-${message.tool!.key}';
    final open = _expandedTools.contains(key);
    return ManagementToolLine(
      key: ValueKey(key),
      message: message,
      touch: _touch,
      open: open,
      live: live,
      onTap: () => _toggleRow(!open, () {
        if (group != null && !_expandedToolGroups.contains(group)) {
          _remember(_expandedToolGroups, group);
        }
        open ? _expandedTools.remove(key) : _remember(_expandedTools, key);
      }),
      details: message.tool!.id == null || _view['chatVersion'] != 1
          ? null
          : (summary) => ManagementToolDetailView(
              key: ValueKey('detail-$key'),
              load: () => _toolDetail(id, message.tool!),
              updates: message.tool!.updates,
              initial: _toolDetails[message.tool!.key],
              fallback: summary,
            ),
    );
  }

  Widget _toolRun(
    String id,
    List<ManagementMessage> messages, {
    required bool live,
  }) {
    final keys = [
      for (final m in messages)
        if (m.tool case final tool?) 'tool-$id-${tool.key}',
    ];
    final anchor = keys.first;
    // Any existing member anchor keeps expansion when another call arrives or
    // earlier history is prepended. An open detail stays visible.
    final open = keys.any(
      (key) =>
          _expandedToolGroups.contains(key) || _expandedTools.contains(key),
    );
    return ManagementToolRunLine(
      key: ValueKey('group-$anchor'),
      calls: messages,
      touch: _touch,
      live: live,
      open: open,
      onTap: () => _toggleRow(!open, () {
        if (open) {
          _expandedToolGroups.removeAll(keys);
          _expandedTools.removeAll(keys);
        } else {
          _remember(_expandedToolGroups, anchor);
        }
      }),
      children: [
        for (final message in messages)
          message.tool == null
              ? _messageRow(message, message.key ?? anchor)
              : _toolCard(id, message, group: anchor, live: live),
      ],
    );
  }

  Widget _workerCards(
    ManagementBotWork work,
    Iterable<ManagementAssignment> items,
  ) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: ManagementTranscriptRow.stepGap,
    children: [
      for (final item in items)
        ManagementAssignmentCard(
          key: ValueKey('worker-${item.id}'),
          item: item,
          waitingReason: work.waitingReasons[item.id],
          expanded: _openReports.contains(item.id),
          onExpanded: (open) => _toggleRow(open, () {
            open
                ? _remember(_openReports, item.id)
                : _openReports.remove(item.id);
          }),
          actions: (
            open: widget.platform.openWorker == null || item.tabId == null
                ? null
                : () => unawaited(_openWorker(item)),
            reply: _canControl ? () => _replyAbout(item) : null,
            stop: _canControl && item.state.active
                ? () => unawaited(_work!.stop(item))
                : null,
          ),
        ),
    ],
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

  Widget _changedFiles(String id, ManagementTranscriptRow row) {
    final files = managementChangedFiles(
      _cache!.messages.getRange(row.start, row.end),
    );
    String key(String path) => '$id-${row.key}:$path';
    return ManagementChangedFilesCard(
      files: files,
      touch: _touch,
      isOpen: (path) => _openChanges.contains(key(path)),
      onToggle: (path) {
        final open = _openChanges.contains(key(path));
        _toggleRow(!open, () {
          open
              ? _openChanges.remove(key(path))
              : _remember(_openChanges, key(path));
        });
      },
      details: _view['chatVersion'] != 1
          ? null
          : (item) => [
              for (final call in item.calls)
                if (call.id != null)
                  ManagementToolDetailView(
                    key: ValueKey('change-$id-${call.key}-${item.file.path}'),
                    load: () => _toolDetail(id, call),
                    updates: call.updates,
                    initial: _toolDetails[call.key],
                    path: item.file.path,
                    fallback: const ManagementText('No details were kept.'),
                  ),
            ],
    );
  }

  Widget _messageRow(
    ManagementMessage message,
    String key, {
    bool endsAnswer = false,
    bool newest = false,
  }) {
    final branches =
        _view['chatVersion'] == 1 && _canSubmitDraft && message.place != null;
    final canFork = branches && (widget.platform.openChat != null || !_single);
    final fork = (
      tooltip: message.kind == 'user' ? 'Fork before Here' : 'Fork from Here',
      icon: Icons.call_split,
      onPressed: () => unawaited(_run(() => _fork(message))),
    );
    final quote = (
      tooltip: 'Quote',
      icon: Icons.format_quote,
      onPressed: () => _quote(message.text),
    );
    switch (message.kind) {
      case 'thought':
        final open = _openThoughts.contains(message.key);
        return ManagementThought(
          text: message.text,
          touch: _touch,
          open: open,
          onTap: () => _toggleRow(!open, () {
            open
                ? _openThoughts.remove(message.key)
                : _remember(_openThoughts, message.key!);
          }),
        );
      case 'notice':
        final open = _openPrompts.contains(key);
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            ManagementTranscriptLine(
              label: managementText(context, 'Alera reported about workers'),
              icon: Icons.notifications_none,
              touch: _touch,
              open: open,
              onTap: () => _toggleRow(!open, () {
                open ? _openPrompts.remove(key) : _remember(_openPrompts, key);
              }),
            ),
            if (open)
              Padding(
                padding: const EdgeInsets.only(left: 20, top: 4),
                child: SelectableText(
                  message.text,
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
          ],
        );
      case 'user':
        final open = _openPrompts.contains(key);
        return ManagementUserBubble(
          localFiles: !_mobile,
          attachments: message.attachments,
          project: message.project?.name,
          actions: [
            if (branches)
              (
                tooltip: 'Edit and Send Again',
                icon: Icons.edit_outlined,
                onPressed: () => _startEditing(message),
              ),
            if (canFork) fork,
          ],
          text: message.text,
          touch: _touch,
          expanded: open,
          onExpanded: (value) => _toggleRow(value, () {
            value ? _remember(_openPrompts, key) : _openPrompts.remove(key);
          }),
        );
      case 'assistant':
        final answer = message.key;
        return ManagementAnswer(
          text: message.text,
          touch: _touch,
          newest: newest,
          actions: !endsAnswer
              ? null
              : [
                  if (_canControl) quote,
                  if (canFork) fork,
                  if (answer != null)
                    (
                      tooltip: 'Scroll to Top of Message',
                      icon: Icons.vertical_align_top,
                      onPressed: () => _showMessage(answer),
                    ),
                ],
          shown: _revealed[answer] ?? message.text.length,
          onShown: (count) {
            if (answer != null) _revealed[answer] = count;
          },
        );
      case 'status' when message.actionId != null:
        return _actionRow(message, key);
      default:
        return ManagementTranscriptLine(
          label: _managementStatusText(context, message.text),
          icon: Icons.info_outline,
          touch: false,
        );
    }
  }

  /// A reviewed action where it happened. Its line opens to what was asked for
  /// and what became of it.
  Widget _actionRow(ManagementMessage message, String key) {
    ManagementJson? named(Object? rows) => _fresh
        ? _reviewRows(rows)
              .where((row) => row['actionId'] == message.actionId)
              .firstOrNull
        : null;
    final scope = _scope;
    final live = !_canReview || scope == null
        ? null
        : named(_status['actions']);
    final saved = named(_view['recentActionReceipts']);
    final target = live?['action'];
    final kind =
        (target is Map ? target['kind'] : null) ?? saved?['actionKind'];
    final open = _openPrompts.contains(key);
    final details = live != null || saved != null;
    final label = _managementStatusText(context, message.text);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ManagementTranscriptLine(
          key: ValueKey('management-action-${message.actionId}'),
          label: kind is String
              ? '${managementText(context, _actionTitle(kind))} · $label'
              : label,
          icon: saved?['verifyBeforeRetry'] == true
              ? Icons.warning_amber
              : Icons.info_outline,
          touch: _touch && details,
          open: details ? open : null,
          onTap: !details
              ? null
              : () => _toggleRow(!open, () {
                  open
                      ? _openPrompts.remove(key)
                      : _remember(_openPrompts, key);
                }),
        ),
        if (open && live != null) _reviewCard(live, scope!),
        if (open && saved != null)
          Padding(
            padding: const EdgeInsets.only(left: 20, top: 4),
            child: SelectableText(
              _receiptText(saved),
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
      ],
    );
  }

  String _actionTitle(Object? kind) => switch (kind) {
    'settings' => 'Review settings changes',
    'openTerminal' => 'Open Terminal',
    'resumeSession' => 'Resume Agent session',
    'agentMessage' => 'Review Agent instruction',
    'startWorker' => 'Start an Agent for a task',
    'terminalInput' => 'Review Terminal input',
    _ => 'Management action',
  };

  String _receiptText(ManagementJson receipt) => [
    receipt['updatedAt'],
    receipt['actionId'],
    receipt['note'],
    switch (receipt['taskStatus']) {
      'startObserved' => managementText(
        context,
        'Matching native turn started; end not confirmed.',
      ),
      'turnEnded' => managementText(
        context,
        'Matching native turn ended; work success is not verified.',
      ),
      'interrupted' => managementText(
        context,
        'Matching native turn was interrupted.',
      ),
      'notObserved' => managementText(context, 'Agent turn not verified.'),
      _ => null,
    },
    if (receipt['reportAvailable'] == true)
      managementText(
        context,
        'A bounded Agent report is available to the management conversation.',
      ),
  ].whereType<String>().join('\n');

  /// The end of a running turn: what is happening now.
  Widget? _activity(String id, bool waitingForPerson) {
    final sending = _memory.outgoing(id) != null;
    final live = _working && _fresh;
    if (!sending && !live) return null;
    final messages = _cache?.messages ?? const <ManagementMessage>[];
    final thoughts = live
        ? messages.sublist(managementLiveThoughts(messages))
        : const <ManagementMessage>[];
    final label = switch (_phase) {
      'starting' || 'stopped' || 'stopping' || 'failed' => 'Starting Agent…',
      'cancelling' => 'Stopping…',
      _ when waitingForPerson => 'Waiting for your approval',
      _ when thoughts.isNotEmpty => 'Thinking…',
      _ => 'Working…',
    };
    final open = thoughts.any((m) => _openThoughts.contains(m.key));
    return ManagementActivityLine(
      key: ValueKey('management-activity-$id'),
      label: managementText(context, label),
      touch: _touch,
      waiting: waitingForPerson,
      thought: [for (final m in thoughts) m.text.trim()].join('\n\n'),
      open: open,
      onTap: thoughts.isEmpty
          ? null
          : () => _toggleRow(!open, () {
              for (final m in thoughts) {
                open
                    ? _openThoughts.remove(m.key)
                    : _remember(_openThoughts, m.key!);
              }
            }),
    );
  }

  bool get _canChangeAgent =>
      _fresh &&
      _canControl &&
      !_busy &&
      _memory.pendingCreate == null &&
      !(_single && _turn != null);

  void Function(ManagementAgentOption, String)? _setOption(bool archived) {
    final scope = _scope;
    if (!_fresh ||
        !_canControl ||
        _busy ||
        _configPending ||
        archived ||
        _phase != 'ready' ||
        scope == null) {
      return null;
    }
    return (option, value) {
      if (!_fresh ||
          !_canControl ||
          _busy ||
          _configPending ||
          _phase != 'ready' ||
          _sessionId != scope.sessionId ||
          _generation != scope.generation ||
          value == option.value) {
        return;
      }
      unawaited(
        _run(() async {
          final reply = await widget.client.setConfigOption(
            scope,
            option.id,
            value,
          );
          if (reply['accepted'] != true) {
            throw const FormatException('Configuration change not admitted');
          }
        }),
      );
    };
  }

  Future<void> _loadAgents() async {
    try {
      await _loadPreferences();
    } catch (_) {
      // The Agent of this chat is still listed.
    }
    if (mounted) setState(() => _agentsLoaded = true);
  }

  Future<void> _openPicker(BuildContext anchor, bool archived) async {
    final id = _sessionId;
    setState(() {
      _pickerOpen = true;
      _agentsLoaded = false;
    });
    if (_canControl) unawaited(_loadAgents());
    await showManagementPopover(
      anchor,
      width: 340,
      builder: (popover) => ValueListenableBuilder(
        valueListenable: _pickerChanges,
        builder: (_, _, _) {
          final current = _record?['provider'] as String?;
          final setOption = _setOption(archived);
          void close() {
            final route = ModalRoute.of(popover);
            if (route?.isCurrent == true) Navigator.of(popover).pop();
          }

          return ManagementAgentPicker(
            agents: !_agentsLoaded
                ? null
                : {
                    for (final item in _providers)
                      if (_mobile || item['available'] == true)
                        if (item['provider'] case final String provider)
                          provider,
                    ?current,
                  }.toList(),
            agent: current,
            icon: widget.platform.agentIcon,
            agentName: _providerName,
            agentTooltip: (agent) => _single || agent == current
                ? _providerName(agent)
                : managementText(context, 'New session with {agent}', {
                    'agent': _providerName(agent),
                  }),
            options: ManagementAgentOption.listFrom(_status['configOptions']),
            unavailable: _modelUnavailable,
            touch: _touch,
            onAgent: !_canChangeAgent || _sessionId != id
                ? null
                : (agent) {
                    if (agent == current) return;
                    close();
                    unawaited(
                      _run(
                        () => _single
                            ? _changeAgent(agent)
                            : _create(provider: agent),
                      ),
                    );
                  },
            onOption: setOption == null || _sessionId != id
                ? null
                : (option, value) {
                    if (option.isModel) close();
                    setOption(option, value);
                  },
          );
        },
      ),
    );
    _pickerOpen = false;
  }

  String get _modelUnavailable => managementText(
    context,
    !_active && _fresh
        ? 'Model: loads when you write'
        : _fresh && _phase == 'ready'
        ? 'Model: no options reported'
        : 'Model: waiting for Agent',
  );

  /// Attachments and permissions at the left, who answers at the right.
  Widget _composerFooter(ManagementScope? scope, bool archived) {
    final options = ManagementAgentOption.listFrom(_status['configOptions']);
    final model = options.where((o) => o.isModel).firstOrNull;
    final effort = options.where((o) => o.isEffort).firstOrNull;
    final mode = options
        .where((o) => o.isMode && o.choices.length > 1)
        .firstOrNull;
    final setOption = _setOption(archived);
    final provider = _record?['provider'];
    final agent = _providerName(provider);
    final size = _touch ? 40.0 : 28.0;
    return Row(
      children: [
        if (widget.platform.pickFiles != null && _view['chatVersion'] == 1)
          IconButton(
            tooltip: managementText(context, 'Attach Files'),
            iconSize: 18,
            padding: EdgeInsets.zero,
            constraints: BoxConstraints.tightFor(width: size, height: size),
            style: IconButton.styleFrom(
              tapTargetSize: MaterialTapTargetSize.shrinkWrap,
              foregroundColor: Theme.of(context).colorScheme.onSurfaceVariant,
            ),
            onPressed: _canControl && !archived
                ? () => unawaited(_takeFiles(widget.platform.pickFiles!))
                : null,
            icon: const Icon(Icons.add),
          ),
        if (mode != null)
          ManagementModeButton(
            key: ValueKey('management-config-${mode.id}'),
            option: mode,
            touch: _touch,
            onChosen: setOption == null
                ? null
                : (value) => setOption(mode, value),
          ),
        if (_memory.project(_sessionId ?? '') case final about?)
          Flexible(
            child: ManagementProjectTag(
              name: about.name,
              onRemove: () =>
                  setState(() => _memory.saveProject(_sessionId!, null)),
            ),
          ),
        const SizedBox(width: 6),
        Expanded(
          child: Align(
            alignment: Alignment.centerRight,
            child: Builder(
              builder: (anchor) => ManagementModelPill(
                key: const ValueKey('management-quick-agent'),
                agent: agent,
                icon: provider is String
                    ? widget.platform.agentIcon?.call(provider, 12)
                    : null,
                model: model?.valueName,
                effort: effort?.valueName,
                tooltip: [
                  managementText(context, 'Agent: {agent}', {'agent': agent}),
                  if (model == null) _modelUnavailable,
                ].join('\n'),
                touch: _touch,
                onPressed: () => unawaited(_openPicker(anchor, archived)),
              ),
            ),
          ),
        ),
        ManagementContextRing(usage: _status['usage']),
        if (ManagementCache.fromJson(_view['cache']) case final cache?)
          Flexible(
            child: ManagementCacheTime(cache: cache, sized: !_touch),
          ),
        const SizedBox(width: 4),
        _primaryAction(scope),
      ],
    );
  }

  /// [titled] where nothing else on screen names it.
  Widget _roomView({bool titled = false}) => ManagementRoomView(
    titled: titled,
    controller: _rooms!,
    memory: _memory,
    request: widget.groupRequest,
    canControl: _canControl,
    canDecide: !_mobile,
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

  /// Shows it above the chat. A phone follows no group chat here, so it reads
  /// the message by itself.
  Future<void> _peekRoomMessage(String id, ValueChanged<String> jump) async {
    final own = _rooms == null
        ? ManagementRoomsController(widget.client, const Stream.empty())
        : null;
    final open = widget.platform.openWorker;
    await showManagementRoomPeek(
      context,
      rooms: _rooms ?? own!,
      memory: _memory,
      messageId: id,
      canControl: _canControl,
      canDecide: !_mobile,
      touch: _touch,
      localFiles: !_mobile,
      openWorker: open == null ? null : (item) => unawaited(open(item)),
      onJump: jump,
    );
    own?.dispose();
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
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              ManagementText(
                _listLoaded
                    ? 'Create a management session to get started.'
                    : 'Loading management sessions…',
              ),
              const SizedBox(height: 10),
              FilledButton.icon(
                onPressed: _busy || !_listLoaded || !_canControl
                    ? null
                    : () => unawaited(_run(() => _create())),
                icon: const Icon(Icons.add),
                label: const ManagementText('New session'),
              ),
            ],
          ),
        ),
      );
    }
    if (_showReceiptArchive) {
      return Column(
        children: [
          Row(
            children: [
              IconButton(
                tooltip: managementText(context, 'Back to conversation'),
                icon: const Icon(Icons.arrow_back, size: 18),
                onPressed: () {
                  setState(() {
                    _showReceiptArchive = false;
                    _place.restoring = true;
                  });
                  _restoreScroll();
                },
              ),
              const Expanded(child: ManagementText('Operation history')),
            ],
          ),
          const Divider(height: 1),
          Expanded(
            child: _fresh && _canRead && _view['receiptArchiveVersion'] == 1
                ? SingleChildScrollView(
                    padding: const EdgeInsets.all(10),
                    child: _ManagementReceiptArchive(
                      key: ValueKey('receipt-archive-$id-$_selectionEpoch'),
                      client: widget.client,
                      sessionId: id,
                    ),
                  )
                : const Center(child: ManagementText('Reconnecting')),
          ),
        ],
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
      live: _working && _fresh,
    );
    final sent = _memory.outgoing(id);
    final outgoing = sent != null && !sent.arrivedIn(messages) ? sent : null;
    final actions = _fresh && _canReview
        ? _reviewRows(_status['actions'])
        : <ManagementJson>[];
    final permissions = _fresh && _canReview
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
    final savedReceipts = _fresh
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
        !_canReview && (_status['pendingApprovals'] as int? ?? 0) > 0;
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
            text: outgoing.text,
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
                _invalidReviewCard()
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
                ? message.text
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
          ManagementRowKind.message => _messageRow(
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

    final tray = <Widget>[
      if (tasks.any((task) => task.status != 'completed'))
        ManagementTasksTray(
          tasks: tasks,
          open: _tasksOpen,
          onToggle: () => setState(() => _tasksOpen = !_tasksOpen),
        ),
      if (_status['unread'] case final List<Object?> unread
          when unread.isNotEmpty)
        ManagementUnreadMessages(
          texts: [
            for (final item in unread.map(managementJson))
              [
                if (managementProjectRef(item['project']) case final about?)
                  '# ${about.name}',
                item['text'] ?? '',
              ].join(' '),
          ],
        ),
      if (!_memory.queue(id).isEmpty)
        ListenableBuilder(
          listenable: _draft,
          builder: (context, _) => ManagementQueueCards(
            queue: _memory.queue(id),
            touch: _touch,
            open: _queueOpen,
            onToggle: () => setState(() => _queueOpen = !_queueOpen),
            onSendNow: _canSendNow ? (index) => _sendNow(id, index) : null,
            onEdit:
                _draft.text.isEmpty &&
                    _attached.isEmpty &&
                    _memory.project(id) == null
                ? (index) => setState(() {
                    _setDraft(id, _memory.queue(id).removeAt(index));
                    _draftFocus.requestFocus();
                  })
                : null,
            onDelete: (index) =>
                setState(() => _memory.queue(id).removeAt(index)),
            onClear: () => setState(_memory.queue(id).clear),
            onResume: _canSubmitDraft ? () => _resumeQueue(id) : null,
          ),
        ),
    ];
    // Something that cannot be read is no reason to take the composer away.
    final asks = permissionCard is ManagementPermissionCard;
    final reviewIndices = <Key, int>{
      for (var i = 0; i < reviewWidgets.length; i++)
        if (reviewWidgets[i].key case final key?)
          key: historyRows.length - split + i,
    };
    final phaseText = managementText(
      context,
      _fresh || _settling ? _phaseLabel(_phase) : 'Reconnecting',
    );
    final statusText =
        "${_providerName(record['provider'])} · $phaseText${archived ? ' · ${managementText(context, 'archived')}' : ''}";
    final quiet = _single || _sheet;
    final statusControls = IconButtonTheme(
      data: IconButtonThemeData(style: _touch ? null : _compactIconStyle),
      child: Row(
        mainAxisSize: inlineSessionSelector || quiet
            ? MainAxisSize.min
            : MainAxisSize.max,
        children: [
          if (quiet) ...[
            // A chat that works as expected needs no word about it.
            if (archived || !_fresh && !_settling || _phase == 'failed')
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8),
                child: Text(
                  archived ? managementText(context, 'archived') : phaseText,
                  style: Theme.of(context).textTheme.bodySmall?.copyWith(
                    color: _phase == 'failed' && _fresh
                        ? Theme.of(context).colorScheme.error
                        : Theme.of(context).colorScheme.onSurfaceVariant,
                  ),
                ),
              ),
          ] else if (inlineSessionSelector)
            Tooltip(
              message: statusText,
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 68),
                child: Text(
                  archived ? managementText(context, 'archived') : phaseText,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.labelSmall,
                ),
              ),
            )
          else
            Expanded(
              child: Text(
                statusText,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
          if (!quiet && _status['mcpConnected'] == true)
            Tooltip(
              message: managementText(context, 'MCP connected'),
              child: const Icon(Icons.link, size: 16),
            ),
          if (!quiet &&
              _fresh &&
              _phase == 'ready' &&
              _status.containsKey('configOptions') &&
              managementItems(_status['configOptions']).isEmpty &&
              !_configPending)
            Tooltip(
              message: managementText(context, 'Model selection unavailable'),
              child: const Icon(Icons.info_outline, size: 16),
            ),
          // The Host opens and closes Agents by itself. Only a failure needs
          // a person, and only to ask for another attempt.
          if (_phase == 'failed' &&
              !archived &&
              !recoveryRequired &&
              (!attempted || canResume))
            FilledButton(
              style: _touch
                  ? null
                  : FilledButton.styleFrom(
                      minimumSize: const Size(0, 28),
                      padding: const EdgeInsets.symmetric(horizontal: 6),
                      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                    ),
              onPressed: _busy || !_fresh || !_canControl
                  ? null
                  : () => unawaited(
                      _run(() async {
                        await widget.client.start(id);
                      }),
                    ),
              child: const ManagementText('Try Again'),
            ),
          if (!_listed) _sessionMenu(_record),
        ],
      ),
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
              if (_single && record['mcpEnabled'] == false)
                Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 8,
                    vertical: 4,
                  ),
                  child: ManagementText(
                    'This chat was created without Alera tools. Start a new chat of this Bot to use them.',
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ),
              if (recoveryRequired)
                const Padding(
                  padding: EdgeInsets.all(8),
                  child: ManagementText(
                    'The original conversation creation is uncertain. Create a separate session instead of silently starting another.',
                  ),
                ),
              // Known only from the Host, not while the connection is gone.
              if (_fresh &&
                  native &&
                  attempted &&
                  !canResume &&
                  !_active &&
                  !archived &&
                  !recoveryRequired)
                const Padding(
                  padding: EdgeInsets.all(8),
                  child: ManagementText(
                    'This adapter cannot resume the original conversation. Saved history is read-only.',
                  ),
                ),
              if (_mobile &&
                  !_canReview &&
                  (_status['pendingApprovals'] as int? ?? 0) > 0)
                const Padding(
                  padding: EdgeInsets.all(6),
                  child: ManagementText('Pending review on the desktop.'),
                ),
              if (pendingPrompt != null && pendingPrompt.uncertain)
                Row(
                  children: [
                    Expanded(
                      child: ManagementText(
                        'Previous prompt outcome is unknown. Inspect the conversation before retrying.',
                      ),
                    ),
                    TextButton(
                      onPressed: _fresh && !_busy
                          ? () => setState(
                              () => _memory.acknowledgeUnknownPrompt(id),
                            )
                          : null,
                      child: const ManagementText('Dismiss warning'),
                    ),
                  ],
                ),
              if (!_active &&
                  _status['shutdownOutcome'] is String &&
                  _status['shutdownOutcome'] != 'graceful')
                Padding(
                  padding: const EdgeInsets.all(8),
                  child: Text(
                    managementText(
                      context,
                      'Adapter exit was not confirmed graceful: {outcome}. Native history may be incomplete; Your next message uses the original session only.',
                      {
                        'outcome': managementText(
                          context,
                          _adapterExitLabel(_status['shutdownOutcome']),
                        ),
                      },
                    ),
                  ),
                ),
              if (_phase == 'failed' && native && canResume)
                Padding(
                  padding: const EdgeInsets.all(8),
                  child: ManagementText(
                    _status['failureStage'] == 'sessionLoad'
                        ? 'Original session could not be loaded. Saved history is retained; Try Again retries only that conversation.'
                        : 'The original session is retained. Try Again retries only that conversation.',
                  ),
                ),
              if (ManagementNativeProblem.of(_status) case final problem?)
                Padding(
                  padding: const EdgeInsets.all(8),
                  child: ManagementNativeProblem(
                    problem: problem,
                    agent: _providerName(_record?['provider']),
                    usesAdapter: _status['connection'] == 'acp',
                  ),
                )
              else if (_status['error'] is String)
                Padding(
                  padding: const EdgeInsets.all(8),
                  child: Text(_status['error'] as String),
                ),
              if (_status['historyError'] == true)
                Row(
                  children: [
                    const Expanded(
                      child: ManagementText(
                        'Some live history has not been saved.',
                      ),
                    ),
                    TextButton(
                      onPressed: _busy || _active || !_fresh || !_canControl
                          ? null
                          : () => unawaited(
                              _run(() async {
                                await widget.client.flushHistory(id);
                              }),
                            ),
                      child: const ManagementText('Retry save'),
                    ),
                  ],
                ),
              if (cache.historyGap || cache.historyPruned || cache.localLimit)
                Padding(
                  padding: const EdgeInsets.all(6),
                  child: ManagementText(
                    cache.localLimit
                        ? 'Local history window limit reached. Newest messages are retained.'
                        : 'Some earlier history is unavailable or has been pruned.',
                    style: Theme.of(context).textTheme.bodySmall,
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
                      Container(
                        padding: const EdgeInsets.all(6),
                        decoration: BoxDecoration(
                          color: Theme.of(context)
                              .colorScheme
                              .surfaceContainerHighest,
                          borderRadius: BorderRadius.circular(14),
                          border: Border.all(
                            color: Theme.of(context).colorScheme.outline,
                          ),
                        ),
                        child: Material(
                          type: MaterialType.transparency,
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              if (_editing != null)
                                Padding(
                                  padding: const EdgeInsets.fromLTRB(
                                    8,
                                    2,
                                    2,
                                    0,
                                  ),
                                  child: Row(
                                    children: [
                                      Expanded(
                                        child: ManagementText(
                                          'Sending replaces this message and removes everything after it. Changed files stay as they are.',
                                          style: Theme.of(context)
                                              .textTheme
                                              .bodySmall,
                                        ),
                                      ),
                                      TextButton(
                                        onPressed: _busy ? null : _stopEditing,
                                        child: const ManagementText(
                                          'Cancel Edit',
                                        ),
                                      ),
                                    ],
                                  ),
                                ),
                              if (_attached.isNotEmpty)
                                Padding(
                                  padding: const EdgeInsets.fromLTRB(
                                    6,
                                    6,
                                    6,
                                    0,
                                  ),
                                  child: ManagementAttachmentChips(
                                    items: _attached,
                                    localFiles: !_mobile,
                                    picturesAsLinks:
                                        _status['imagesSupported'] == false,
                                    onRemove: (item) => setState(
                                      () => _memory.saveAttachments(id, [
                                        for (final kept in _attached)
                                          if (!identical(kept, item)) kept,
                                      ]),
                                    ),
                                  ),
                                ),
                              _draftField(id, archived),
                              if (_configPending ||
                                  _status['configChangeError'] is String)
                                Padding(
                                  padding: const EdgeInsets.fromLTRB(
                                    8,
                                    0,
                                    8,
                                    4,
                                  ),
                                  child: ManagementText(
                                    _configPending
                                        ? 'Changing model settings…'
                                        : _status['configChangeError']
                                              as String,
                                    style: Theme.of(context).textTheme.bodySmall
                                        ?.copyWith(
                                          color: Theme.of(context)
                                              .colorScheme
                                              .onSurfaceVariant,
                                        ),
                                  ),
                                ),
                              _composerFooter(scope, archived),
                            ],
                          ),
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

  /// What the Agent expects next. It stands faintly in the empty composer.
  String? _nextMessage(String id) {
    final text = _status['suggestion'];
    return text is String &&
            text.isNotEmpty &&
            _draft.text.isEmpty &&
            _attached.isEmpty &&
            _editing == null &&
            _phase == 'ready' &&
            _canSubmitDraft &&
            _memory.outgoing(id) == null &&
            _memory.queue(id).isEmpty
        ? text
        : null;
  }

  bool _takeNextMessage(String id) {
    final text = _nextMessage(id);
    if (text == null) return false;
    managementWriteNextMessage(_draft, text);
    return true;
  }

  Widget _draftField(String id, bool archived) => Focus(
    canRequestFocus: false,
    onKeyEvent: (_, event) {
      final keyboard = HardwareKeyboard.instance;
      if (_touch ||
          keyboard.isShiftPressed ||
          (_draft.value.composing.isValid &&
              !_draft.value.composing.isCollapsed)) {
        return KeyEventResult.ignored;
      }
      final key = event.logicalKey;
      if (keyboard.isControlPressed ||
          keyboard.isAltPressed ||
          keyboard.isMetaPressed) {
        if (key != LogicalKeyboardKey.enter) return KeyEventResult.ignored;
        if (event is KeyDownEvent) {
          keyboard.isAltPressed ? _newLine() : _interruptAndSend();
        }
        return KeyEventResult.handled;
      }
      if (_suggestions.items.isNotEmpty && event is! KeyUpEvent) {
        switch (key) {
          case LogicalKeyboardKey.arrowUp:
            _suggestions.move(-1);
            return KeyEventResult.handled;
          case LogicalKeyboardKey.arrowDown:
            _suggestions.move(1);
            return KeyEventResult.handled;
          case LogicalKeyboardKey.escape:
            _suggestions.dismiss();
            return KeyEventResult.handled;
          case LogicalKeyboardKey.enter || LogicalKeyboardKey.tab
              when key == LogicalKeyboardKey.tab ||
                  !_suggestions.completes(_draft.value):
            _choose(_suggestions.items[_suggestions.selected]);
            return KeyEventResult.handled;
        }
      }
      if (_editing != null &&
          event is KeyDownEvent &&
          key == LogicalKeyboardKey.escape) {
        if (!_busy) _stopEditing();
        return KeyEventResult.handled;
      }
      if (event is KeyDownEvent &&
          key == LogicalKeyboardKey.escape &&
          _memory.project(id) != null) {
        setState(() => _memory.saveProject(id, null));
        return KeyEventResult.handled;
      }
      if (event is KeyDownEvent &&
          key == LogicalKeyboardKey.escape &&
          _cancelTurn != null) {
        _cancelTurn!();
        return KeyEventResult.handled;
      }
      if (event is KeyDownEvent &&
          managementTakesNextMessage(key) &&
          _takeNextMessage(id)) {
        return KeyEventResult.handled;
      }
      if (event is! KeyUpEvent && key == LogicalKeyboardKey.arrowUp) {
        return _recallStep(-1);
      }
      if (event is! KeyUpEvent && key == LogicalKeyboardKey.arrowDown) {
        return _recallStep(1);
      }
      if (key != LogicalKeyboardKey.enter) return KeyEventResult.ignored;
      if (event is KeyDownEvent) _submitDraft();
      return KeyEventResult.handled;
    },
    child: Actions(
      actions: {
        if (widget.platform.pastedFiles case final files?
            when _view['chatVersion'] == 1)
          PasteTextIntent: ManagementPasteFilesAction(
            files,
            attach,
            failed: _pastesPictures
                ? (error) => _takePictures(() => Future.error(error))
                : null,
          ),
      },
      // The suggestion goes as soon as something is written.
      child: ListenableBuilder(
        listenable: _draft,
        builder: (context, _) => TextField(
          key: ValueKey('management-agent-input-$id'),
          focusNode: _draftFocus,
          controller: _draft,
          minLines: 2,
          maxLines: _touch ? 8 : 14,
          style: managementBody(context),
          contentInsertionConfiguration: _pastesPictures
              ? managementPictureInsertion(_takePictures)
              : null,
          contextMenuBuilder: (_, field) => _pastesPictures
              ? ManagementPasteMenu(
                  field: field,
                  hasFiles: widget.platform.hasPastedFiles!,
                  files: widget.platform.pastedFiles!,
                  take: _takePictures,
                )
              : managementTextMenu(field),
          enabled:
              !archived &&
              (!_mobile || widget.mobileAccess!['canControl'] == true),
          decoration: InputDecoration(
            hintText:
                _nextMessage(id) ??
                managementText(
                  context,
                  _phase == 'cancelling'
                      ? 'Queue a message to run after the stop'
                      : widget.platform.findFiles == null
                      ? 'Ask anything, / for commands'
                      : _single
                      ? 'Ask anything, @ or /'
                      : 'Ask anything, @ to mention files, / for commands',
                ),
            suffixIcon: _touch && _nextMessage(id) != null
                ? ManagementNextMessageButton(
                    key: const Key('management-chat-suggestion'),
                    onPressed: () => _takeNextMessage(id),
                  )
                : null,
            filled: false,
            border: InputBorder.none,
            enabledBorder: InputBorder.none,
            focusedBorder: InputBorder.none,
            disabledBorder: InputBorder.none,
            contentPadding: const EdgeInsets.fromLTRB(8, 6, 8, 6),
            isDense: true,
          ),
        ),
      ),
    ),
  );

  bool get _canSendNow =>
      _editing == null &&
      _canControl &&
      !_busy &&
      _fresh &&
      _phase != 'cancelling';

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

  void _newLine() => edit((draft) {
    final selection = draft.selection.isValid
        ? draft.selection
        : TextSelection.collapsed(offset: draft.text.length);
    return TextEditingValue(
      text: draft.text.replaceRange(selection.start, selection.end, '\n'),
      selection: TextSelection.collapsed(offset: selection.start + 1),
    );
  });

  /// Sends what is written before the running turn is over. With an empty
  /// composer it is the first message that waits.
  void _interruptAndSend() {
    final id = _sessionId;
    if (id == null || !_working) return _submitDraft();
    if (!_canSendNow) return;
    final queue = _memory.queue(id);
    final waiting = queue.items.length;
    if (_draft.text.trim().isEmpty && _attached.isEmpty) {
      if (waiting > 0) _sendNow(id, 0);
      return;
    }
    _submitDraft();
    if (queue.items.length > waiting) _sendNow(id, waiting);
  }

  /// One round button: Send, or Stop while a turn runs and nothing is written.
  Widget _primaryAction(ManagementScope? scope) => ListenableBuilder(
    listenable: _draft,
    builder: (context, _) {
      final empty = _draft.text.trim().isEmpty && _attached.isEmpty;
      final stop = empty && (_phase == 'running' || _phase == 'queued');
      return ManagementSendButton(
        stops: stop,
        touch: _touch,
        sendTooltip: _working && !_touch
            ? managementText(
                context,
                'Queue Message ({shortcut} to interrupt and send)',
                {
                  'shortcut': defaultTargetPlatform == TargetPlatform.macOS
                      ? '⌘ Enter'
                      : 'Ctrl+Enter',
                },
              )
            : null,
        onPressed: stop
            ? _cancelTurn
            : !empty &&
                  (_canSubmitDraft || (_editing == null && _canQueueDraft))
            ? _submitDraft
            : null,
      );
    },
  );

  @override
  Widget build(BuildContext context) {
    _drawnCaughtUp = _historyCaughtUp;
    _look();
    final panel = ManagementFileScope(
      access: _files,
      child: Material(
        color: Theme.of(context).colorScheme.surface,
        elevation: _single || widget.page ? 0 : 12,
        borderRadius: _single || widget.page ? null : BorderRadius.circular(12),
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
                                _probeEpoch++;
                                _probeTimer?.cancel();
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
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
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
              const Expanded(child: _GoneChat())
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
                                ? const _GoneChat()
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
                              ? const _GoneChat()
                              : _conversation(
                                  inlineSessionSelector: inlineSessionSelector,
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
    );
    // Also for texts that are marked one by one, and what they open.
    return DefaultSelectionStyle.merge(
      selectionColor: ManagementColors.selection,
      child: panel,
    );
  }
}

class _GoneChat extends StatelessWidget {
  const _GoneChat();

  @override
  Widget build(BuildContext context) => const Center(
    child: Padding(
      padding: EdgeInsets.all(24),
      child: ManagementText(
        'This chat was archived or removed, so it cannot be shown here. Archived chats are listed in Management Agent.',
        textAlign: TextAlign.center,
      ),
    ),
  );
}

class _CreateManagementSessionDialog extends StatefulWidget {
  const _CreateManagementSessionDialog({
    required this.providers,
    required this.defaultProvider,
    required this.mcpEnabled,
    this.mcpAllowed = true,
  });
  final bool mcpAllowed;
  final List<ManagementJson> providers;
  final String? defaultProvider;
  final bool mcpEnabled;
  @override
  State<_CreateManagementSessionDialog> createState() =>
      _CreateManagementSessionDialogState();
}

class _CreateManagementSessionDialogState
    extends State<_CreateManagementSessionDialog> {
  final _title = TextEditingController();
  String get _submittedTitle =>
      _title.text.trim().isEmpty ? 'New session' : _title.text.trim();
  bool get _titleValid =>
      utf8.encode(_submittedTitle).length <= 256 &&
      !_submittedTitle.runes.any((c) => c <= 31 || (c >= 127 && c <= 159));
  String? _provider;
  late bool _mcp;
  @override
  void initState() {
    super.initState();
    _mcp = widget.mcpEnabled;
    _provider =
        widget.providers.any((p) => p['provider'] == widget.defaultProvider)
        ? widget.defaultProvider
        : null;
  }

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const ManagementText('New management session'),
      content: SizedBox(
        width: 340,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            TextField(
              controller: _title,
              maxLength: 80,
              onChanged: (_) => setState(() {}),
              decoration: InputDecoration(
                labelText: managementText(context, 'Session title'),
                hintText: managementText(context, 'New session'),
                helperText: managementText(
                  context,
                  'Leave blank for Agent-generated title.',
                ),
                helperMaxLines: 3,
                errorText: _titleValid
                    ? null
                    : managementText(
                        context,
                        'Title must be at most 256 UTF-8 bytes and contain no control characters.',
                      ),
                errorMaxLines: 3,
              ),
            ),
            DropdownButtonFormField<String>(
              initialValue: _provider,
              isExpanded: true,
              decoration: InputDecoration(
                labelText: managementText(context, 'Agent'),
              ),
              items: [
                for (final p in widget.providers)
                  DropdownMenuItem(
                    value: p['provider'] as String,
                    child: Text(
                      "${p['provider']}${p['available'] == false ? ' (${managementText(context, 'adapter not found')})' : ''}",
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
              ],
              onChanged: (id) => setState(() => _provider = id),
            ),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: const ManagementText('Management MCP'),
              value: _mcp,
              onChanged: widget.mcpAllowed
                  ? (v) => setState(() => _mcp = v)
                  : null,
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const ManagementText('Cancel'),
        ),
        FilledButton(
          onPressed: _provider == null || !_titleValid
              ? null
              : () => Navigator.pop(context, {
                  'provider': _provider,
                  'title': _submittedTitle,
                  'mcpEnabled': _mcp,
                }),
          child: const ManagementText('Create'),
        ),
      ],
    );
  }
}

class _RenameManagementSessionDialog extends StatefulWidget {
  const _RenameManagementSessionDialog({required this.title});
  final String title;
  @override
  State<_RenameManagementSessionDialog> createState() =>
      _RenameManagementSessionDialogState();
}

class _RenameManagementSessionDialogState
    extends State<_RenameManagementSessionDialog> {
  late final TextEditingController _title;
  @override
  void initState() {
    super.initState();
    _title = TextEditingController(text: widget.title);
  }

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const ManagementText('Rename session'),
    content: TextField(
      controller: _title,
      maxLength: 80,
      autofocus: true,
      onChanged: (_) => setState(() {}),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: const ManagementText('Cancel'),
      ),
      FilledButton(
        onPressed: _title.text.trim().isEmpty
            ? null
            : () => Navigator.pop(context, _title.text.trim()),
        child: const ManagementText('Save'),
      ),
    ],
  );
}
