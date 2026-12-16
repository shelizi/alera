import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_history_resume_tracker.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_existing_tabs_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

class const MobileAgentHistoryRecoveryScreen({
  super.key,
  required final String hostId,
  required final MobileHistorySource source,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<MobileAgentHistoryRecoveryScreen> createState() =>
      _MobileAgentHistoryRecoveryScreenState();
}

class _MobileAgentHistoryRecoveryScreenState
    extends ConsumerState<MobileAgentHistoryRecoveryScreen> {
  static final _logger = Logger('MobileHistoryRecovery');
  MobileHistoryAccess? _access;
  MobileHistoryLocation? _location;
  MobileHistoryResumeRequest? _pending;
  List<AgentProfileSummary> _profiles = [];
  String? _profileId;
  String? _notice;
  bool _busy = true;
  bool _confirming = false;
  MobileWorkspaceClient? _verifiedClient;
  late final MobileHistoryResumeTracker _tracker;

  bool _connectionCurrent(MobileWorkspaceClient client) =>
      mounted &&
      identical(
        ref.read(workspaceClientProvider(widget.hostId)).asData?.value,
        client,
      );

  @override
  void initState() {
    super.initState();
    _tracker = ref.read(mobileHistoryResumeTrackerProvider);
    _pending = _tracker.pending(widget.hostId, widget.source);
    unawaited(_refresh());
  }

  Future<void> _refresh() async {
    setState(() {
      _busy = true;
      _access = null;
      _location = null;
      _notice = null;
      _verifiedClient = null;
      _pending = _tracker.pending(widget.hostId, widget.source);
    });
    try {
      final client = await ref.read(
        workspaceClientProvider(widget.hostId).future,
      );
      if (client is! MobileAgentHistoryRecoveryClient ||
          !(client as MobileAgentHistoryRecoveryClient)
              .supportsAgentHistoryRecovery ||
          client is! MobileAgentHistoryClient) {
        throw UnsupportedError('Host history recovery unavailable.');
      }
      final access = await (client as MobileAgentHistoryClient)
          .loadHistoryAccess(widget.source.workspaceId);
      if (!_connectionCurrent(client)) return;
      if (access.workspaceId != widget.source.workspaceId) {
        throw StateError('History access scope changed.');
      }
      setState(() => _access = access);
      if (!access.usable) return;
      final location = await (client as MobileAgentHistoryRecoveryClient)
          .locateAgentHistory(widget.source);
      if (!_connectionCurrent(client) ||
          !location.source.matches(widget.source)) {
        throw StateError('History recovery source changed.');
      }
      final profiles = access.resumeEnabled && !location.found
          ? (await client.listAgentProfiles())
                .where((profile) => profile.agentType == widget.source.provider)
                .toList()
          : <AgentProfileSummary>[];
      if (!_connectionCurrent(client) || _access?.usable != true) return;
      setState(() {
        _verifiedClient = client;
        _location = location;
        _profiles = profiles;
        if (location.found && _pending != null) {
          _tracker.acknowledge(widget.hostId, _pending!);
          _pending = null;
        }
        if (!profiles.any((profile) => profile.id == _profileId)) {
          _profileId = profiles.length == 1 ? profiles.single.id : null;
        }
      });
    } on Object catch (error, trace) {
      _logger.warning(
        'History recovery lookup failed (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted) {
        setState(() {
          _access = null;
          _location = null;
          _notice = 'Could not verify the native session and authorization. Refresh to check again.';
        });
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _resume() async {
    final access = _access;
    final profile = _profileId;
    final verified = _verifiedClient;
    if (_busy ||
        _confirming ||
        verified == null ||
        !_connectionCurrent(verified) ||
        access?.usable != true ||
        access?.resumeEnabled != true ||
        _location?.found != false ||
        (_pending == null && profile == null)) {
      return;
    }
    final pending = _pending;
    _confirming = true;
    final approved = await showDialog<bool>(
      context: context,
      builder: (context) => AleraConfirmDialog(
        cancelLabel: mobileText(context, 'Cancel'),
        title: pending == null
            ? mobileText(context, 'Resume exact session')
            : mobileText(context, 'Retry exact resume'),
        message: mobileText(
          context,
          'Start the original {provider} conversation using its Host-verified {account}? Confirm the configured CLI account is correct. No new prompt will be sent.',
          {
            'provider': widget.source.provider,
            'account': widget.source.accountLabel,
          },
        ),
        confirmLabel: pending == null
            ? mobileText(context, 'Resume')
            : mobileText(context, 'Retry'),
      ),
    );
    _confirming = false;
    if (!mounted ||
        !_connectionCurrent(verified) ||
        !identical(verified, _verifiedClient) ||
        approved != true ||
        _busy ||
        _access?.usable != true ||
        _access?.resumeEnabled != true ||
        _location?.found != false) {
      return;
    }
    late final MobileHistoryResumeRequest request;
    try {
      request =
          pending ?? _tracker.reserve(widget.hostId, widget.source, profile!);
    } on StateError {
      setState(
        () => _notice =
            'Too many unconfirmed resumes. Locate earlier requests first.',
      );
      return;
    }
    setState(() {
      _pending = request;
      _busy = true;
      _notice = null;
    });
    try {
      final client = await ref.read(
        workspaceClientProvider(widget.hostId).future,
      );
      if (client is! MobileAgentHistoryRecoveryClient ||
          !identical(client, verified) ||
          !_connectionCurrent(client)) {
        throw StateError('Recovery unavailable.');
      }
      final location = await (client as MobileAgentHistoryRecoveryClient)
          .resumeAgentHistory(request);
      if (!location.found || !location.source.matches(request.source)) {
        throw StateError('Resume receipt changed.');
      }
      if (!_connectionCurrent(client) || _access?.usable != true) return;
      _tracker.acknowledge(widget.hostId, request);
      setState(() {
        _location = location;
        _pending = null;
        _notice = 'Exact saved Session confirmed. No new prompt was sent.';
      });
    } on Object catch (error, trace) {
      _logger.warning(
        'History resume not confirmed (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted) {
        setState(() {
          _location = null;
          _notice = 'Resume not confirmed. Locate the existing Tab before retrying the same request.';
        });
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _findTab() async {
    final located = _location;
    if (_busy ||
        located == null ||
        !located.found ||
        _access?.usable != true ||
        _verifiedClient == null ||
        !_connectionCurrent(_verifiedClient!)) {
      return;
    }
    await Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => MobileExistingTabsScreen(
          hostId: widget.hostId,
          historyLocation: located,
        ),
      ),
    );
    if (mounted) await _refresh();
  }

  @override
  Widget build(BuildContext context) {
    final access = _access;
    final location = _location;
    final client = ref
        .watch(workspaceClientProvider(widget.hostId))
        .asData
        ?.value;
    final connected =
        _verifiedClient != null && identical(client, _verifiedClient);
    final allowed =
        connected && access?.usable == true && access?.resumeEnabled == true;
    return PopScope(
      canPop: !_busy,
      child: Scaffold(
        appBar: AppBar(
          title: const MobileText('Session recovery'),
          actions: [
            IconButton(
              tooltip: mobileText(context, 'Locate existing Tab'),
              onPressed: _busy ? null : _refresh,
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        body: SafeArea(
          child: ListView(
            padding: AleraTokens.contentPadding,
            children: [
              Text('${widget.source.provider} · ${widget.source.accountLabel}'),
              const SizedBox(height: AleraTokens.space8),
              SelectableText(widget.source.providerSessionId),
              if (_busy) const LinearProgressIndicator(),
              if (_notice != null)
                Padding(
                  padding: AleraTokens.contentPadding,
                  child: MobileText(_notice!),
                ),
              if (connected &&
                  access != null &&
                  access.usable &&
                  location?.found == true) ...[
                const MobileText(
                  'Existing verified Tab found. No additional Agent needs to be started.',
                ),
                if (location?.title != null) Text(location!.title!),
                SelectableText(
                  mobileText(context, 'Tab: {id}', {'id': location!.tabId}),
                ),
                FilledButton(
                  onPressed: _busy ? null : _findTab,
                  child: const MobileText('Find existing Tab'),
                ),
              ],
              if (connected && location?.found == false) ...[
                const MobileText('No verified existing Tab found.'),
                if (!allowed)
                  const MobileText(
                    'Resume is unavailable for the current Host connection.',
                  ),
                if (allowed && _pending == null) ...[
                  AleraDropdownField<String>(
                    value: _profileId,
                    labelText: mobileText(context, 'Agent Profile'),
                    hintText: mobileText(context, 'Select matching Profile'),
                    entries: [
                      for (final profile in _profiles)
                        AleraDropdownFieldEntry(
                          value: profile.id,
                          label: profile.name,
                        ),
                    ],
                    enabled: !_busy,
                    onChanged: (value) => setState(() => _profileId = value),
                  ),
                  if (_profiles.isEmpty)
                    const MobileText(
                      'No matching Claude/Codex Profile configured.',
                    ),
                ],
                if (allowed)
                  FilledButton(
                    onPressed: _busy || (_pending == null && _profileId == null)
                        ? null
                        : _resume,
                    child: Text(
                      _pending == null
                          ? mobileText(context, 'Resume exact session')
                          : mobileText(context, 'Retry same resume'),
                    ),
                  ),
              ],
              if (access != null && (!access.usable || !connected))
                const MobileText(
                  'History access unavailable. Check the Host connection.',
                ),
            ],
          ),
        ),
      ),
    );
  }
}
