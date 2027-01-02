import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/badges/alera_badge.dart';
import 'package:alera/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera/src/design_system/feedback/alera_status_dot.dart';
import 'package:alera/src/design_system/forms/alera_setting_row.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_settings_group.dart';
import 'package:alera/src/features/peer_access/application/peer_access_providers.dart';
import 'package:alera/src/features/peer_access/domain/peer_access_status.dart';
import 'package:alera/src/features/settings/presentation/panes/peer_access_choices.dart';
import 'package:alera/src/features/settings/presentation/panes/peer_access_dialogs.dart';
import 'package:alera/src/features/settings/presentation/panes/peer_access_sections.dart';
import 'package:alera/src/features/settings/presentation/panes/peer_access_setup.dart';
import 'package:alera/src/features/settings/presentation/panes/peer_hosts_group.dart';
import 'package:alera/src/features/settings/presentation/rows/settings_rows.dart';
import 'package:alera/src/features/settings/presentation/settings_search_target.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class const PeerAccessSettingsPane({
  super.key,
  final Map<String, GlobalKey> groupKeys = const <String, GlobalKey>{},
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<PeerAccessSettingsPane> createState() =>
      _PeerAccessSettingsPaneState();
}

class _PeerAccessSettingsPaneState
    extends ConsumerState<PeerAccessSettingsPane> {
  PeerAccessSettings? _baseline;
  PeerAccessSettings? _draft;
  bool _busy = false;
  String? _error;
  String? _notice;
  bool _noticeIsWarning = false;
  bool _agentsOpen = false;
  bool _projectsOpen = false;
  String? _searchTarget;
  bool _auditExpanded = false;
  bool _auditAll = false;
  bool _auditLoading = false;
  String? _auditError;
  List<PeerAuditRecord> _auditItems = const <PeerAuditRecord>[];

  // Installed Agents come and go without an event while the page is open.
  Timer? _rereads;

  @override
  void initState() {
    super.initState();
    _rereads = Timer.periodic(const Duration(seconds: 30), (_) {
      // Nothing is read for a window nobody sees.
      switch (WidgetsBinding.instance.lifecycleState) {
        case AppLifecycleState.hidden || AppLifecycleState.paused:
          return;
        default:
          ref.invalidate(peerAccessStatusProvider);
      }
    });
  }

  @override
  void dispose() {
    _rereads?.cancel();
    super.dispose();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final target = SettingsSearchTarget.of(context);
    if (target != _searchTarget) {
      _searchTarget = target;
      _agentsOpen = _agentsOpen || target == 'agents';
      _projectsOpen = _projectsOpen || target == 'access';
    }
  }

  void _syncDraft(PeerAccessSettings latest) {
    final dirty = _baseline != null && _draft != null && _draft != _baseline;
    if (_baseline == latest) {
      return;
    }
    _baseline = latest;
    if (!dirty) {
      _draft = latest;
    }
  }

  bool get _isDirty =>
      _baseline != null && _draft != null && _draft != _baseline;

  String _formatError(BuildContext context, Object error) {
    if (error is TerminalHostConflictException) {
      final key = peerErrorMessageKey(error.code);
      if (key != null) {
        return context.tr(key);
      }
      return error.message;
    }
    return error.toString();
  }

  void _applyActiveWorkNotice(
    BuildContext context,
    PeerAccessMutationResult result,
  ) {
    switch (result.activeWorkAction) {
      case 'stop':
        _notice = context.trTemplate(
          'Stopped {count} active task(s).',
          <String, String>{
            'count': result.stoppedAssignmentIds.length.toString(),
          },
        );
        _noticeIsWarning = false;
      case 'keep':
        _notice = context.trTemplate(
          'Kept {count} active task(s) running.',
          <String, String>{'count': result.activeWork.length.toString()},
        );
        _noticeIsWarning = false;
      case 'asked':
        _notice = context.tr(
          'Asked in the group chat whether to stop or keep active work.',
        );
        _noticeIsWarning = false;
      case 'failed':
        _notice = context.tr(
          'Access was updated, but handling active work failed. Check recent activity and the group chat.',
        );
        _noticeIsWarning = true;
      default:
        _notice = context.tr('Changes saved.');
        _noticeIsWarning = false;
    }
    if (result.cancelledWaiting > 0) {
      final cancelled = context.trTemplate(
        'Cancelled {count} task(s) that waited for files.',
        <String, String>{'count': result.cancelledWaiting.toString()},
      );
      _notice = '$_notice $cancelled';
    }
  }

  Future<void> _toggleEnabled(PeerAccessStatus status, bool enabled) async {
    if (_busy) {
      return;
    }
    if (!enabled) {
      await _disableNow(status);
      return;
    }
    if (!status.cloudEnabled || !status.signedIn) {
      return;
    }
    final draft = _draft ?? status.settings;
    final risky = <PeerAccessProfile>[
      for (final profile in status.profiles)
        if (profile.hasRisks && draft.choosesProfile(profile.id)) profile,
    ];
    final choice = await confirmPeerAccessRisks(
      context,
      settings: draft,
      risky: risky,
    );
    if (choice == null || !mounted) {
      return;
    }
    var next = draft.copyWith(enabled: true);
    // Limiting first means the other one is not agreed to yet.
    if (!choice.limitProjects && !choice.limitAgents) {
      next = next.agreeingTo(risky);
    }
    setState(() {
      _draft = next;
      _error = null;
      _notice = null;
    });
    if (choice.limitProjects) {
      _setAllProjects(status, false);
    }
    if (choice.limitAgents) {
      await _setAllAgents(status, false);
    }
  }

  /// Limiting starts from what is open now, so nothing changes before a box
  /// is unticked.
  void _setAllProjects(PeerAccessStatus status, bool all) {
    final draft = _draft ?? status.settings;
    if (draft.allProjects == all) {
      return;
    }
    setState(() {
      _draft = draft.copyWith(
        allProjects: all,
        projectIds: all
            ? null
            : <String>{for (final project in status.projects) project.id},
      );
      _projectsOpen = _projectsOpen || !all;
      _error = null;
    });
  }

  Future<void> _setAllAgents(PeerAccessStatus status, bool all) async {
    var draft = _draft ?? status.settings;
    if (draft.allAgents == all) {
      return;
    }
    if (!all) {
      setState(() {
        _draft = draft
            .agreeingTo(status.profiles.where(draft.allowsProfile))
            .copyWith(allAgents: false);
        _agentsOpen = true;
        _error = null;
      });
      return;
    }
    draft = draft.copyWith(allAgents: true);
    setState(() {
      _draft = draft;
      _error = null;
    });
    final risky = <PeerAccessProfile>[
      for (final profile in status.profiles)
        if (!draft.allowsProfile(profile)) profile,
    ];
    if (!draft.enabled || risky.isEmpty) {
      return;
    }
    final choice = await confirmPeerAccessRisks(
      context,
      settings: draft,
      risky: risky,
      accessAlreadyOn: true,
    );
    // Without agreeing only these stay stopped.
    if (choice != null && mounted) {
      setState(() => _draft = (_draft ?? draft).agreeingTo(risky));
    }
  }

  Future<void> _disableNow(PeerAccessStatus status) async {
    final draft = _draft ?? status.settings;
    if (!status.settings.enabled) {
      setState(() {
        _draft = draft.copyWith(enabled: false);
        _error = null;
      });
      return;
    }
    final choice = await choosePeerActiveWorkAction(
      context,
      title: context.tr('Active Work Handling'),
      message: context.tr(
        'Access is being closed while remote tasks may still be running. Choose what to do with active tasks.',
      ),
    );
    if (choice == null || !mounted) {
      return;
    }
    await _runMutation(() async {
      final result = await ref
          .read(peerAccessRepositoryProvider)
          .update(
            expected: status.settings,
            settings: status.settings.copyWith(enabled: false),
            activeWork: choice.toDecision,
          );
      if (!mounted) {
        return;
      }
      _baseline = result.status.settings;
      _draft = result.status.settings;
      _applyActiveWorkNotice(context, result);
      if (_auditExpanded) {
        await _loadAudit();
      }
    });
  }

  Future<void> _saveDraft(PeerAccessStatus status) async {
    final draft = _draft;
    if (_busy || draft == null) {
      return;
    }
    PeerActiveWorkDecision? activeWork;
    if (isPeerSettingsClosing(status.settings, draft)) {
      final choice = await choosePeerActiveWorkAction(
        context,
        title: context.tr('Active Work Handling'),
        message: context.tr(
          'Access is being closed while remote tasks may still be running. Choose what to do with active tasks.',
        ),
      );
      if (choice == null || !mounted) {
        return;
      }
      activeWork = choice.toDecision;
    }
    await _runMutation(() async {
      final result = await ref
          .read(peerAccessRepositoryProvider)
          .update(
            expected: status.settings,
            settings: draft,
            activeWork: activeWork,
          );
      if (!mounted) {
        return;
      }
      _baseline = result.status.settings;
      _draft = result.status.settings;
      _applyActiveWorkNotice(context, result);
      if (_auditExpanded) {
        await _loadAudit();
      }
    });
  }

  Future<void> _toggleProfile(PeerAccessProfile profile) async {
    final draft = _draft;
    if (_busy || draft == null) {
      return;
    }
    final nextProfiles = Map<String, Set<String>>.from(draft.profiles);
    if (nextProfiles.containsKey(profile.id)) {
      nextProfiles.remove(profile.id);
      setState(() {
        _draft = draft.copyWith(profiles: nextProfiles);
        _error = null;
      });
      return;
    }
    if (profile.hasRisks) {
      final agreed = await confirmPeerProfileRisks(context, profile);
      if (!agreed || !mounted) {
        return;
      }
    }
    nextProfiles[profile.id] = profile.risks.toSet();
    setState(() {
      _draft = draft.copyWith(profiles: nextProfiles);
      _error = null;
    });
  }

  Future<void> _reviewProfileRisks(PeerAccessProfile profile) async {
    final draft = _draft;
    if (_busy || draft == null) {
      return;
    }
    final agreed = await confirmPeerProfileRisks(context, profile);
    if (!agreed || !mounted) {
      return;
    }
    final nextProfiles = Map<String, Set<String>>.from(draft.profiles);
    nextProfiles[profile.id] = profile.risks.toSet();
    setState(() {
      _draft = draft.copyWith(profiles: nextProfiles);
      _error = null;
    });
  }

  Future<void> _answerQuestion(
    PeerPairingQuestion question,
    bool agreed,
  ) async {
    await _runMutation(() async {
      await ref
          .read(peerAccessRepositoryProvider)
          .answer(
            requestId: question.requestId,
            code: question.code,
            agreed: agreed,
          );
      if (mounted && _auditExpanded) {
        await _loadAudit();
      }
    });
    if (agreed && mounted && _error == null) {
      await _showPaired(question.name);
    }
  }

  /// Says at once what is still missing, with the boxes to check.
  Future<void> _showPaired(String name) async {
    final status = await ref.read(peerAccessRepositoryProvider).status();
    if (!mounted) {
      return;
    }
    final next = await showPeerPairedDialog(
      context,
      name: name,
      status: status,
    );
    if (next == null || !mounted) {
      return;
    }
    await _runMutation(() async {
      final result = await ref
          .read(peerAccessRepositoryProvider)
          .update(expected: status.settings, settings: next);
      if (!mounted) {
        return;
      }
      _baseline = result.status.settings;
      _draft = result.status.settings;
      _applyActiveWorkNotice(context, result);
    });
  }

  Future<void> _saveName(String name) => _runMutation(() async {
    await ref.read(peerAccessRepositoryProvider).setName(name);
    if (mounted) {
      _notice = context.tr('Changes saved.');
      _noticeIsWarning = false;
    }
  });

  Future<void> _limitSource(PeerAccessStatus status, PeerSource source) async {
    final limits = await editPeerSourceLimitsDialog(
      context,
      source: source,
      status: status,
    );
    if (limits == null || !mounted) {
      return;
    }
    await _runMutation(() async {
      await ref
          .read(peerAccessRepositoryProvider)
          .limitSource(
            runtimeId: source.runtimeId,
            projectIds: limits.projectIds,
            profileIds: limits.profileIds,
          );
      if (mounted && _auditExpanded) {
        await _loadAudit();
      }
    });
  }

  Future<void> _revokeOrForget(
    PeerSource source, {
    required bool forget,
  }) async {
    final choice = await choosePeerActiveWorkAction(
      context,
      title: context.trTemplate(
        forget ? 'Forget {name}?' : 'Revoke {name}?',
        <String, String>{'name': source.name},
      ),
      message: context.tr(
        forget
            ? 'This computer is removed from the list and loses access immediately. Choose what to do with any active work it dispatched.'
            : 'This computer loses access immediately. Choose what to do with any active work it dispatched.',
      ),
    );
    if (choice == null || !mounted) {
      return;
    }
    await _runMutation(() async {
      final repo = ref.read(peerAccessRepositoryProvider);
      final result = forget
          ? await repo.forgetSource(
              runtimeId: source.runtimeId,
              activeWork: choice.toDecision,
            )
          : await repo.revoke(
              runtimeId: source.runtimeId,
              activeWork: choice.toDecision,
            );
      if (!mounted) {
        return;
      }
      _applyActiveWorkNotice(context, result);
      if (_auditExpanded) {
        await _loadAudit();
      }
    });
  }

  Future<void> _runMutation(Future<void> Function() action) async {
    setState(() {
      _busy = true;
      _error = null;
      _notice = null;
    });
    try {
      await action();
    } catch (error) {
      if (mounted) {
        setState(() => _error = _formatError(context, error));
      }
    } finally {
      if (mounted) {
        setState(() => _busy = false);
      }
    }
  }

  Future<void> _loadAudit() async {
    setState(() {
      _auditLoading = true;
      _auditError = null;
    });
    try {
      final items = await ref.read(peerAccessRepositoryProvider).audit();
      if (!mounted) {
        return;
      }
      setState(() => _auditItems = items);
    } catch (error) {
      if (mounted) {
        setState(() => _auditError = _formatError(context, error));
      }
    } finally {
      if (mounted) {
        setState(() => _auditLoading = false);
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final statusAsync = ref.watch(peerAccessStatusProvider);
    return statusAsync.when(
      // A later read that fails keeps the page and what is not saved on it.
      skipError: true,
      loading: () => const Center(child: CircularProgressIndicator()),
      error: (error, _) => AleraEmptyState(
        icon: AleraIcons.public,
        title: context.tr('Other computer access unavailable'),
        message: _formatError(context, error),
      ),
      data: (status) {
        _syncDraft(status.settings);
        final draft = _draft ?? status.settings;
        // A request expires, so a waiting one is shown first.
        final pairing = KeyedSubtree(
          key: widget.groupKeys['pairing'],
          child: PeerPairingGroup(
            question: status.question,
            busy: _busy,
            onAnswer: _answerQuestion,
          ),
        );
        final page = SingleChildScrollView(
          child: Column(
            crossAxisAlignment: .stretch,
            children: <Widget>[
              if (_notice != null) ...<Widget>[
                _buildBanner(
                  context,
                  message: _notice!,
                  color: _noticeIsWarning
                      ? AleraTokens.warning
                      : AleraTokens.success,
                  icon: _noticeIsWarning
                      ? AleraIcons.warning
                      : AleraIcons.success,
                ),
                const SizedBox(height: AleraTokens.space12),
              ],
              if (statusAsync.error case final error?) ...<Widget>[
                _buildBanner(
                  context,
                  message: _formatError(context, error),
                  color: AleraTokens.error,
                  icon: AleraIcons.error,
                ),
                const SizedBox(height: AleraTokens.space12),
              ],
              if (_error != null && !_isDirty) ...<Widget>[
                _buildBanner(
                  context,
                  message: _error!,
                  color: AleraTokens.error,
                  icon: AleraIcons.error,
                ),
                const SizedBox(height: AleraTokens.space12),
              ],
              if (status.question != null) ...<Widget>[
                pairing,
                const SizedBox(height: AleraTokens.space16),
              ],
              // A paired computer can be given nothing until these are done.
              if (status.sources.isNotEmpty)
                for (final line in peerMissingSetup(status)) ...<Widget>[
                  _buildBanner(
                    context,
                    message: context.tr(line),
                    color: AleraTokens.warning,
                    icon: AleraIcons.warning,
                  ),
                  const SizedBox(height: AleraTokens.space12),
                ],
              if (status.systemName case final systemName?) ...<Widget>[
                PeerComputerName(
                  customName: status.customName,
                  systemName: systemName,
                  busy: _busy,
                  onSave: _saveName,
                ),
                const SizedBox(height: AleraTokens.space16),
              ],
              KeyedSubtree(
                key: widget.groupKeys['hosts'],
                child: PeerHostsGroup(
                  cloudEnabled: status.cloudEnabled,
                  signedIn: status.signedIn,
                ),
              ),
              const SizedBox(height: AleraTokens.space16),
              KeyedSubtree(
                key: widget.groupKeys['access'],
                child: _buildAccessGroup(context, status, draft),
              ),
              const SizedBox(height: AleraTokens.space16),
              KeyedSubtree(
                key: widget.groupKeys['agents'],
                child: PeerAgentsGroup(
                  status: status,
                  draft: draft,
                  busy: _busy,
                  open: _agentsOpen,
                  onToggle: () => setState(() => _agentsOpen = !_agentsOpen),
                  onAllChanged: (all) => _setAllAgents(status, all),
                  onToggleProfile: _toggleProfile,
                  onReviewProfileRisks: _reviewProfileRisks,
                ),
              ),
              const SizedBox(height: AleraTokens.space16),
              if (status.question == null) ...<Widget>[
                pairing,
                const SizedBox(height: AleraTokens.space16),
              ],
              KeyedSubtree(
                key: widget.groupKeys['sources'],
                child: PeerSourcesGroup(
                  sources: status.sources,
                  busy: _busy,
                  onLimitSource: (source) => _limitSource(status, source),
                  onRevokeSource: (source) =>
                      _revokeOrForget(source, forget: false),
                  onForgetSource: (source) =>
                      _revokeOrForget(source, forget: true),
                ),
              ),
              const SizedBox(height: AleraTokens.space16),
              KeyedSubtree(
                key: widget.groupKeys['audit'],
                child: PeerAuditGroup(
                  expanded: _auditExpanded,
                  showAll: _auditAll,
                  onShowAll: () => setState(() => _auditAll = true),
                  loading: _auditLoading,
                  items: _auditItems,
                  error: _auditError,
                  onToggle: () {
                    setState(() {
                      _auditExpanded = !_auditExpanded;
                      _auditAll = false;
                    });
                    if (_auditExpanded) {
                      _loadAudit();
                    }
                  },
                  onRefresh: _loadAudit,
                ),
              ),
            ],
          ),
        );
        return Column(
          crossAxisAlignment: .stretch,
          children: <Widget>[
            Expanded(child: page),
            if (_isDirty)
              PeerSaveBar(
                busy: _busy,
                error: _error,
                onSave: () => _saveDraft(status),
                onDiscard: () => setState(() {
                  _draft = status.settings;
                  _error = null;
                }),
              ),
          ],
        );
      },
    );
  }

  Widget _buildBanner(
    BuildContext context, {
    required String message,
    required Color color,
    required IconData icon,
  }) {
    return Container(
      padding: const EdgeInsets.all(AleraTokens.space12),
      decoration: BoxDecoration(
        color: AleraTokens.surface,
        borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
        border: Border.all(color: color),
      ),
      child: Row(
        crossAxisAlignment: .start,
        children: <Widget>[
          Icon(icon, size: AleraTokens.iconLg, color: color),
          const SizedBox(width: AleraTokens.space8),
          Expanded(
            child: Text(
              message,
              style: Theme.of(context).textTheme.bodySmall
                  ?.copyWith(color: color),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildAccessGroup(
    BuildContext context,
    PeerAccessStatus status,
    PeerAccessSettings draft,
  ) {
    final theme = Theme.of(context);
    final canEnable = status.cloudEnabled && status.signedIn;
    final statusBadge = status.open
        ? AleraBadge(
            label: context.tr('Accepting Work'),
            foregroundColor: AleraTokens.success,
          )
        : status.settings.enabled
        ? AleraBadge(
            label: context.tr('Not Accepting'),
            foregroundColor: AleraTokens.warning,
          )
        : AleraBadge(label: context.tr('Not Accepting'));
    final relayDescription = switch (status.relayState) {
      'connected' => 'Connected to the encrypted relay.',
      'connecting' => 'Connecting to the relay.',
      'retrying' => 'The relay is unavailable. Reconnecting automatically.',
      'blocked' => 'Authorization failed. Review your Alera account sign-in.',
      'disabled' => 'The relay is not connected.',
      _ => 'This runtime does not report relay connection health.',
    };
    return AleraSettingsGroup(
      title: 'Access From Other Computers',
      description: 'Accept work from other Alera computers on your account.',
      children: <Widget>[
        Padding(
          padding: const EdgeInsets.all(AleraTokens.space16),
          child: Row(
            crossAxisAlignment: .start,
            children: <Widget>[
              const Icon(
                AleraIcons.warning,
                size: AleraTokens.iconLg,
                color: AleraTokens.warning,
              ),
              const SizedBox(width: AleraTokens.space8),
              Expanded(
                child: Column(
                  crossAxisAlignment: .start,
                  children: <Widget>[
                    Text(
                      context.tr('Security Notice'),
                      style: theme.textTheme.labelMedium?.copyWith(
                        color: AleraTokens.warning,
                      ),
                    ),
                    const SizedBox(height: AleraTokens.space2),
                    Text(
                      context.tr(
                        'Agents dispatched by another computer run as the current user on this computer. Project limits are not a sandbox.',
                      ),
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: AleraTokens.foregroundMuted,
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
        if (!status.cloudEnabled)
          AleraSettingRow(
            title: 'Private Cloud Disabled',
            description: 'Enable your own private cloud server before accepting work from other computers.',
            child: const Icon(
              AleraIcons.insecure,
              size: AleraTokens.iconLg,
              color: AleraTokens.warning,
            ),
          )
        else if (!status.signedIn)
          AleraSettingRow(
            title: 'Sign In Required',
            description: 'Sign in to your Alera account before accepting work from other computers.',
            child: const Icon(
              AleraIcons.account,
              size: AleraTokens.iconLg,
              color: AleraTokens.warning,
            ),
          ),
        SettingsSwitchRow(
          title: 'Accept Work From Other Computers',
          description: 'Allow approved computers on your Alera account to dispatch work to this computer.',
          value: draft.enabled,
          onChanged: (_busy || (!draft.enabled && !canEnable))
              ? null
              : (enabled) => _toggleEnabled(status, enabled),
        ),
        AleraSettingRow(
          title: 'Relay Status',
          description:
              status.settings.enabled &&
                  !status.projects.any(
                    (project) => status.settings.offersProject(project.id),
                  )
              ? 'Enabled, but no project is selected so nothing is offered.'
              : switch (status.relay['lastError']) {
                  final String error when status.relayState != 'connected' =>
                    '${context.tr(relayDescription)} $error',
                  _ => relayDescription,
                },
          child: Row(
            mainAxisAlignment: .end,
            children: <Widget>[
              statusBadge,
              const SizedBox(width: AleraTokens.space8),
              AleraStatusDot(active: status.relayState == 'connected'),
            ],
          ),
        ),
        SettingsIntegerRow(
          title: 'Max Concurrent Tasks',
          description:
              'Maximum remote tasks running at the same time (1 to 8).',
          value: draft.maxConcurrent,
          min: kMinPeerConcurrent,
          max: kMaxPeerConcurrent,
          step: 1,
          onChanged: (value) =>
              setState(() => _draft = draft.copyWith(maxConcurrent: value)),
        ),
        SettingsIntegerRow(
          title: 'Daily Task Limit',
          description: 'Maximum remote tasks accepted per day (1 to 1000).',
          value: draft.dailyLimit,
          min: kMinPeerDailyLimit,
          max: kMaxPeerDailyLimit,
          step: 1,
          onChanged: (value) =>
              setState(() => _draft = draft.copyWith(dailyLimit: value)),
        ),
        PeerAllowedProjects(
          projects: <({String id, String name})>[
            for (final project in status.projects)
              (id: project.id, name: project.name),
          ],
          selected: draft.projectIds,
          all: draft.allProjects,
          onAllChanged: (all) => _setAllProjects(status, all),
          busy: _busy,
          open: _projectsOpen,
          onToggle: () => setState(() => _projectsOpen = !_projectsOpen),
          onChanged: (next) => setState(() {
            _draft = draft.copyWith(projectIds: next);
            _error = null;
          }),
        ),
      ],
    );
  }
}
