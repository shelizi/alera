import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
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
  Timer? _expiry;

  @override
  void initState() {
    super.initState();
    unawaited(_refresh());
  }

  @override
  void dispose() {
    _expiry?.cancel();
    super.dispose();
  }

  void _scheduleExpiry(MobileHistoryAccess access) {
    _expiry?.cancel();
    if (!access.usable) return;
    _expiry = Timer(access.expiresAt!.difference(DateTime.now()), () {
      if (!mounted) return;
      setState(() {
        _access = null;
        _location = null;
        _profiles = [];
        _notice = 'Authorization expired. Renew it on the Host.';
      });
    });
  }

  Future<void> _refresh() async {
    setState(() {
      _busy = true;
      _access = null;
      _location = null;
      _notice = null;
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
      if (!mounted) return;
      setState(() => _access = access);
      _scheduleExpiry(access);
      if (!access.usable) return;
      final location = await (client as MobileAgentHistoryRecoveryClient)
          .locateAgentHistory(widget.source);
      final profiles = access.resumeEnabled && !location.found
          ? (await client.listAgentProfiles())
                .where((profile) => profile.agentType == widget.source.provider)
                .toList()
          : <AgentProfileSummary>[];
      if (!mounted || _access?.usable != true) return;
      setState(() {
        _location = location;
        _profiles = profiles;
        if (location.found) _pending = null;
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
    if (_busy ||
        access?.usable != true ||
        access?.resumeEnabled != true ||
        _location?.found != false ||
        (_pending == null && profile == null)) {
      return;
    }
    final pending = _pending;
    final approved = await showDialog<bool>(
      context: context,
      builder: (_) => AleraConfirmDialog(
        title: pending == null ? 'Resume exact session' : 'Retry exact resume',
        message:
            'Start the original ${widget.source.provider} conversation using its Host-verified ${widget.source.accountLabel}? Confirm the configured CLI account is correct. No new prompt will be sent.',
        confirmLabel: pending == null ? 'Resume' : 'Retry',
      ),
    );
    if (!mounted ||
        approved != true ||
        _busy ||
        _access?.usable != true ||
        _access?.resumeEnabled != true ||
        _location?.found != false) {
      return;
    }
    final request =
        pending ?? MobileHistoryResumeRequest.create(widget.source, profile!);
    setState(() {
      _pending = request;
      _busy = true;
      _notice = null;
    });
    try {
      final client = await ref.read(
        workspaceClientProvider(widget.hostId).future,
      );
      if (client is! MobileAgentHistoryRecoveryClient) {
        throw StateError('Recovery unavailable.');
      }
      final location = await (client as MobileAgentHistoryRecoveryClient)
          .resumeAgentHistory(request);
      if (!mounted || _access?.usable != true) return;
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
    if (located == null || !located.found || _access?.usable != true) return;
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
    final allowed = access?.usable == true && access?.resumeEnabled == true;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Session recovery'),
        actions: [
          IconButton(
            tooltip: 'Locate existing Tab',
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
                child: Text(_notice!),
              ),
            if (access != null && access.usable && location?.found == true) ...[
              const Text(
                'Existing verified Tab found. No additional Agent needs to be started.',
              ),
              if (location?.title != null) Text(location!.title!),
              SelectableText('Tab: ${location!.tabId}'),
              FilledButton(
                onPressed: _busy ? null : _findTab,
                child: const Text('Find existing Tab'),
              ),
            ],
            if (location?.found == false) ...[
              const Text('No verified existing Tab found.'),
              if (!allowed)
                const Text(
                  'Resume is disabled. The Host must explicitly grant --enable --allow-resume for this device and workspace.',
                ),
              if (allowed && _pending == null) ...[
                AleraDropdownField<String>(
                  value: _profileId,
                  labelText: 'Agent Profile',
                  hintText: 'Select matching Profile',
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
                  const Text('No matching Claude/Codex Profile configured.'),
              ],
              if (allowed)
                FilledButton(
                  onPressed: _busy || (_pending == null && _profileId == null)
                      ? null
                      : _resume,
                  child: Text(
                    _pending == null
                        ? 'Resume exact session'
                        : 'Retry same resume',
                  ),
                ),
            ],
            if (access != null && !access.usable)
              const Text('History access disabled or expired.'),
          ],
        ),
      ),
    );
  }
}
