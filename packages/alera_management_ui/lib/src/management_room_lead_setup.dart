import 'dart:async';

import 'package:alera_management/alera_management.dart';

import 'management_available_agents.dart';
import 'management_room_act.dart';

/// What a lead starts with, in the language of the user.
typedef ManagementLeadDefaults = ({String name, String instructions});

/// A look for an Agent that the user asked for.
enum ManagementLeadLook { checking, nothing }

/// Gives the group chat its lead, and changes what it is.
class ManagementRoomLeadSetup {
  ManagementRoomLeadSetup({
    required this.client,
    required this.state,
    required this.offers,
    required this.act,
    required this.reload,
    required this.notify,
    required this.error,
    required this.say,
    this.agents,
  });

  final ManagementAgentClient Function() client;

  /// What the Host last told of the group chat.
  final ManagementRoomState? Function() state;
  final bool Function(String feature) offers;
  final ManagementRoomAct act;

  /// Reads the lead again.
  final Future<void> Function() reload;
  final void Function() notify;

  /// The problem that the group chat shows now, and how to set it.
  final String? Function() error;
  final void Function(String? problem) say;

  /// Needed where [client] cannot list them.
  final Future<List<String>> Function()? agents;

  static const noAgent =
      'No Agent is ready to use. Install and sign in to one first.';

  bool _offered = false;
  Timer? _again;
  bool _closed = false;

  ManagementRoomLead? get _lead => state()?.lead;

  /// The Agent that is taking over the lead right now.
  String? get goesTo => _goesTo;
  String? _goesTo;

  /// What came of the last check by hand. Null before it.
  ManagementLeadLook? get look => _look;
  ManagementLeadLook? _look;

  void close() {
    _closed = true;
    _again?.cancel();
  }

  /// What the lead can be. Its Agent stays a choice even when it is not ready,
  /// so the rest can still be changed.
  Future<List<String>> availableAgents() async {
    var found = const <String>[];
    try {
      found = await (agents?.call() ?? managementAvailableAgents(client()));
    } catch (_) {
      // Shown as none, which says what to check.
    }
    final current = _lead?.provider;
    return [...found, if (current != null && !found.contains(current)) current];
  }

  /// The group chat has a lead from the start. A failure is not repeated with
  /// every change, only a while later.
  Future<void> offer(ManagementLeadDefaults defaults) async {
    if (_offered || !(state()?.canSaveLead ?? false) || _lead != null) return;
    _offered = true;
    if (offers('ensureLead')) return _ensure(defaults);
    final found = await availableAgents();
    // Another app may have been faster.
    if (_closed || _lead != null) return;
    final provider = const [
      'claude',
      'codex',
    ].where(found.contains).followedBy(found).firstOrNull;
    if (provider != null) return switchTo(provider, defaults);
    say(noAgent);
    notify();
  }

  /// The Host chooses the Agent, so two apps never make two leads.
  Future<void> _ensure(
    ManagementLeadDefaults defaults, {
    bool recheck = false,
  }) async {
    ManagementRoomLead? made;
    try {
      made = await client().ensureRoomLead(
        name: defaults.name,
        instructions: defaults.instructions,
        recheck: recheck && offers('recheckLead'),
      );
    } catch (_) {
      // Tried again below, like without an Agent.
    }
    if (_closed) return;
    if (made != null || _lead != null) {
      if (error() == noAgent) say(null);
      return reload();
    }
    // The Host may still look for one, or say why it found none.
    await reload();
    if (_closed) return;
    if (state()?.leadMissing?.looking != true) say(noAgent);
    _again?.cancel();
    _again = Timer(const Duration(seconds: 30), () {
      _offered = false;
      notify();
    });
    notify();
  }

  /// The user installed or repaired an Agent and does not want to wait for the
  /// next look.
  Future<void> checkAgain(ManagementLeadDefaults defaults) async {
    if (_look == .checking || _lead != null) return;
    _look = .checking;
    _again?.cancel();
    notify();
    if (offers('ensureLead')) {
      // The shell of the user may still be asked where programs are.
      for (var look = 0; look < 10; look++) {
        if (look > 0) await Future<void>.delayed(const Duration(seconds: 2));
        if (_closed) return;
        await _ensure(defaults, recheck: look == 0);
        if (_closed) return;
        if (_lead != null || state()?.leadMissing?.looking != true) break;
      }
    } else {
      _offered = false;
      await offer(defaults);
      if (_closed) return;
    }
    _look = .nothing;
    notify();
  }

  /// Leaves everything but the Agent as it is. Without a lead it creates one,
  /// and an archived lead comes back.
  Future<void> switchTo(
    String provider,
    ManagementLeadDefaults defaults,
  ) async {
    final lead = _lead;
    if (_goesTo != null ||
        lead?.archived == false && provider == lead?.provider) {
      return;
    }
    _goesTo = provider;
    await act(
      () async {
        await client().saveRoomLead(
          name: lead?.name ?? defaults.name,
          instructions: lead?.instructions ?? defaults.instructions,
          provider: provider,
          asksFirst: lead?.asksFirst ?? false,
        );
        await reload();
      },
      lead == null
          ? 'The lead could not be set up. Choose an Agent at the bottom right.'
          : 'The lead could not be changed. Wait until it has answered, then try again.',
    );
    _goesTo = null;
    notify();
  }

  /// Null when it could not be changed.
  Future<ManagementRoomLeadOptions?> setOption(
    String option,
    String value,
  ) async {
    ManagementRoomLeadOptions? answer;
    await act(
      () async => answer = await client().setRoomLeadOption(option, value),
      'The model could not be changed. Wait until the lead has answered, then try again.',
    );
    if (answer != null) unawaited(reload());
    return answer;
  }

  /// The caller explains a failure, because it still holds what was entered.
  /// [workerLimit] is null when it stays as it is, and 0 for no limit.
  /// [dispatchOrder] is null when it stays as it is.
  Future<bool> save({
    required String instructions,
    required bool asksFirst,
    int? workerLimit,
    String? reportFormat,
    bool? quotaAutoResume,
    String? quotaHandover,
    int? quotaHandoverAfterMinutes,
    bool? quotaPacing,
    Map<String, int>? diskSpaceThresholds,
    List<ManagementDispatchOrderEntry>? dispatchOrder,
    bool? restrictDispatch,
    List<ManagementDispatchOrderEntry>? leadOrder,
  }) async {
    final lead = _lead;
    final provider = lead?.provider;
    if (lead == null || provider == null) return false;
    // The lead cannot change while it answers, but the limit, format, and order can.
    final same =
        lead.instructions == instructions && lead.asksFirst == asksFirst;
    try {
      if ((workerLimit == null &&
              reportFormat == null &&
              quotaAutoResume == null &&
              quotaHandover == null &&
              quotaHandoverAfterMinutes == null &&
              quotaPacing == null &&
              diskSpaceThresholds == null &&
              dispatchOrder == null &&
              restrictDispatch == null &&
              leadOrder == null) ||
          !same) {
        await client().saveRoomLead(
          name: lead.name,
          instructions: instructions,
          provider: provider,
          asksFirst: asksFirst,
        );
      }
      if (workerLimit != null) {
        await client().setBotWorkerLimit(workerLimit == 0 ? null : workerLimit);
      }
      if (reportFormat != null) {
        await client().setBotReportFormat(reportFormat);
      }
      if (quotaAutoResume != null) {
        await client().setBotQuotaAutoResume(enabled: quotaAutoResume);
      }
      if (quotaHandover != null || quotaHandoverAfterMinutes != null) {
        await client().setBotQuotaHandover(
          mode: quotaHandover,
          afterMinutes: quotaHandoverAfterMinutes,
        );
      }
      if (quotaPacing != null) {
        await client().setBotQuotaPacing(enabled: quotaPacing);
      }
      if (diskSpaceThresholds != null) {
        await client().setBotDiskSpaceThresholds(diskSpaceThresholds);
      }
      if (leadOrder != null) await client().setLeadOrder(leadOrder);
      if (dispatchOrder != null || restrictDispatch != null) {
        await client().setBotDispatchOrder(
          dispatchOrder,
          restrictDispatch: restrictDispatch,
        );
      }
    } catch (_) {
      return false;
    }
    unawaited(reload());
    return true;
  }
}
