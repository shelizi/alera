import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/badges/alera_badge.dart';
import 'package:alera/src/design_system/forms/alera_setting_row.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/design_system/layout/alera_settings_group.dart';
import 'package:alera/src/features/peer_access/application/peer_access_providers.dart';
import 'package:alera/src/features/peer_access/domain/peer_host.dart';
import 'package:alera/src/features/settings/presentation/panes/peer_host_dialogs.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The other computers this one can give work to, and pairing with them.
class const PeerHostsGroup({
  super.key,
  required final bool cloudEnabled,
  required final bool signedIn,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<PeerHostsGroup> createState() => _PeerHostsGroupState();
}

class _PeerHostsGroupState extends ConsumerState<PeerHostsGroup> {
  PeerHostList? _list;
  final Map<String, PeerHostLook> _looks = <String, PeerHostLook>{};
  bool _busy = false;
  String? _error;

  bool get _ready => widget.cloudEnabled && widget.signedIn;

  @override
  void initState() {
    super.initState();
    if (_ready) {
      unawaited(_reload());
    }
  }

  @override
  void didUpdateWidget(PeerHostsGroup old) {
    super.didUpdateWidget(old);
    if (_ready && (!old.cloudEnabled || !old.signedIn)) {
      unawaited(_reload());
    }
  }

  Future<void> _run(Future<void> Function() action) async {
    if (_busy) {
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await action();
    } catch (error) {
      if (mounted) {
        setState(() => _error = _words(error));
      }
    } finally {
      if (mounted) {
        setState(() => _busy = false);
      }
    }
  }

  // The Host words these for the asking side; the sentences by code are for
  // the accepting one.
  String _words(Object error) => context.tr(
    error is TerminalHostConflictException ? error.message : error.toString(),
  );

  Future<void> _reload() => _run(() async {
    final repository = ref.read(peerAccessRepositoryProvider);
    final list = await repository.hosts();
    if (!mounted) {
      return;
    }
    setState(() {
      _list = list;
      _looks.clear();
    });
    // Only those without an answer yet: a look ends a file transfer that runs
    // to the same computer.
    for (final host in list.hosts) {
      if (host.state == 'confirmed' && host.online && host.offered == null) {
        await _look(host.runtimeId);
        if (!mounted) {
          return;
        }
      }
    }
  });

  Future<void> _look(String runtimeId) async {
    final look = await ref.read(peerAccessRepositoryProvider).look(runtimeId);
    if (mounted) {
      setState(() => _looks[runtimeId] = look);
    }
  }

  Future<void> _connect(PeerHost host) => _run(() async {
    final repository = ref.read(peerAccessRepositoryProvider);
    final ask = await repository.connect(host.runtimeId);
    if (!mounted) {
      return;
    }
    final agreed = await comparePeerDigits(context, ask);
    await repository.confirm(ask, agreed: agreed);
    if (!mounted || !agreed) {
      return;
    }
    final list = await repository.hosts();
    if (!mounted) {
      return;
    }
    setState(() => _list = list);
    await _look(host.runtimeId);
  });

  Future<void> _forget(PeerHost host) async {
    final agreed = await showDialog<bool>(
      context: context,
      builder: (dialog) => AleraConfirmDialog(
        title: dialog.trTemplate('Forget {name}?', {'name': host.name}),
        message: 'This computer stops asking it for work. Work already sent there may go on and cannot be followed until you pair again.',
        confirmLabel: 'Forget',
        destructive: true,
      ),
    );
    if (agreed != true || !mounted) {
      return;
    }
    await _run(() async {
      final repository = ref.read(peerAccessRepositoryProvider);
      await repository.forgetHost(host.runtimeId);
      final list = await repository.hosts();
      if (mounted) {
        setState(() {
          _list = list;
          _looks.remove(host.runtimeId);
        });
      }
    });
  }

  /// What has to be done before any computer can be paired.
  String? get _blocked {
    if (!widget.cloudEnabled) {
      return 'Enable your own private cloud server and sign in, both under Account, to pair computers.';
    }
    if (!widget.signedIn) {
      return 'Sign in to your Alera account under Account to pair computers.';
    }
    return switch (_list?.server) {
      null || 'ok' => null,
      'serverOutdated' => 'Your private server is too old to pair computers. Update the server, then refresh.',
      'thisDeviceNotApproved' => 'This computer is not approved in the account yet. Approve it under Account, then refresh.',
      _ => 'The server cannot be reached. Check that it runs, then refresh.',
    };
  }

  @override
  Widget build(BuildContext context) {
    final blocked = _blocked;
    final hosts = _list?.hosts ?? const <PeerHost>[];
    return AleraSettingsGroup(
      title: 'Computers You Can Give Work To',
      description: 'Other computers of your account. On each one, turn on Accept Work From Other Computers and choose a project first.',
      children: <Widget>[
        if (blocked != null)
          AleraSettingRow(
            title: 'Pairing Is Not Available',
            description: blocked,
            child: const SizedBox.shrink(),
          ),
        if (_error != null)
          Padding(
            padding: const EdgeInsets.all(AleraTokens.space16),
            child: Text(
              _error!,
              style: Theme.of(context).textTheme.bodySmall
                  ?.copyWith(color: AleraTokens.error),
            ),
          ),
        if (blocked == null && hosts.isEmpty)
          AleraSettingRow(
            title: 'Other Computers',
            description: _list == null ? 'Looking for computers…' : 'No other computer is signed in to this account. Sign in on the other computer, then refresh.',
            child: const SizedBox.shrink(),
          ),
        for (final host in hosts) _row(context, host),
        if (_ready)
          Padding(
            padding: const EdgeInsets.all(AleraTokens.space16),
            child: Align(
              alignment: .centerRight,
              child: OutlinedButton(
                onPressed: _busy ? null : _reload,
                child: Text(context.tr('Refresh List')),
              ),
            ),
          ),
      ],
    );
  }

  Widget _row(BuildContext context, PeerHost host) {
    final look = _looks[host.runtimeId];
    final standing = peerHostStanding(host, look);
    final (label, detail, color) = _standingWords(standing);
    final connects = switch (standing) {
      .unpaired => 'Connect',
      .waiting ||
      .expired ||
      .keyChanged ||
      .refused ||
      .needsUpdate => 'Connect Again',
      _ => null,
    };
    final looks = host.state == 'confirmed' && standing != .checking;
    final offered = look?.offered ?? host.offered ?? 0;
    return Padding(
      padding: const EdgeInsets.all(AleraTokens.space16),
      child: Column(
        crossAxisAlignment: .start,
        children: <Widget>[
          Wrap(
            spacing: AleraTokens.space8,
            runSpacing: AleraTokens.space4,
            crossAxisAlignment: .center,
            children: <Widget>[
              Text(host.name, style: Theme.of(context).textTheme.bodyMedium),
              AleraBadge(label: context.tr(label), foregroundColor: color),
            ],
          ),
          const SizedBox(height: AleraTokens.space4),
          Text(
            context.trTemplate(detail, {'count': '$offered'}),
            style: Theme.of(context).textTheme.bodySmall
                ?.copyWith(color: AleraTokens.foregroundMuted),
          ),
          const SizedBox(height: AleraTokens.space8),
          Wrap(
            spacing: AleraTokens.space8,
            runSpacing: AleraTokens.space4,
            children: <Widget>[
              if (connects != null)
                FilledButton(
                  onPressed: _busy || !host.online
                      ? null
                      : () => _connect(host),
                  child: Text(context.tr(connects)),
                ),
              if (looks)
                OutlinedButton(
                  onPressed: _busy
                      ? null
                      : () => _run(() => _look(host.runtimeId)),
                  child: Text(context.tr('Refresh')),
                ),
              if (host.isKnown)
                TextButton(
                  onPressed: _busy ? null : () => _forget(host),
                  child: Text(context.tr('Forget')),
                ),
            ],
          ),
        ],
      ),
    );
  }

  (String, String, Color) _standingWords(
    PeerHostStanding standing,
  ) => switch (standing) {
    .unpaired => (
      'Not Paired',
      'Connect and compare six digits on both computers.',
      AleraTokens.foregroundMuted,
    ),
    .checking => (
      'Checking',
      'Asking this computer how it stands.',
      AleraTokens.foregroundMuted,
    ),
    .waiting => (
      'Waiting For Approval',
      'Approve the request on that computer under Settings, Other Computers. A request ends after five minutes.',
      AleraTokens.warning,
    ),
    .expired => (
      'Request Expired',
      'It was not approved in time. Connect again and approve it on that computer.',
      AleraTokens.warning,
    ),
    .paired => (
      'Paired',
      'Projects offered: {count}. Choose one in the group chat to give it work.',
      AleraTokens.success,
    ),
    .needsUpdate => (
      'Needs Update',
      'It refused the connection or needs a newer Alera. Update Alera there and refresh.',
      AleraTokens.warning,
    ),
    .notAccepting => (
      'Not Accepting Work',
      'Turn on Accept Work From Other Computers there and choose a project.',
      AleraTokens.warning,
    ),
    .refused => (
      'Access Refused',
      'It no longer accepts work from this computer. Remove this computer from its list there, then connect again.',
      AleraTokens.error,
    ),
    .keyChanged => (
      'New Key',
      'Its key changed. Connect again and compare the digits.',
      AleraTokens.warning,
    ),
    .removed => (
      'Removed From Account',
      'It is no longer a computer of this account.',
      AleraTokens.foregroundMuted,
    ),
    .offline => (
      'Offline',
      'Open Alera there and let it accept work from other computers.',
      AleraTokens.foregroundMuted,
    ),
    .busy => ('Busy', 'It is busy. Refresh in a moment.', AleraTokens.warning),
    .unreachable => (
      'Unreachable',
      'Its state could not be read. Refresh.',
      AleraTokens.warning,
    ),
  };
}
