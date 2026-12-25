import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/account/application/web_account_session.dart';
import 'package:alera_web/src/features/devices/presentation/devices_page.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_page.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

class const HostPickerPage({super.key}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<HostPickerPage> createState() => _HostPickerPageState();
}

class _HostPickerPageState extends ConsumerState<HostPickerPage> {
  static const _listWidth = 560.0;

  /// The place to return to after a reload. Offered once, so refreshing the
  /// list later never moves the user.
  late String? _returnTo = ref
      .read(workbenchPlaceControllerProvider)
      ?.runtimeId;

  void _open(CloudRuntimeProfile host, {bool animated = true}) {
    final place = ref.read(workbenchPlaceControllerProvider.notifier)
      ..openHost(host.id);
    final page = WorkbenchPage(initialHost: host);
    unawaited(
      Navigator.of(context)
          .push<void>(
            animated
                ? MaterialPageRoute(builder: (_) => page)
                : PageRouteBuilder(
                    transitionDuration: .zero,
                    pageBuilder: (_, _, _) => page,
                  ),
          )
          .then((_) => place.close()),
    );
  }

  Future<void> _signOut() async {
    if (ref.read(documentDraftsProvider.notifier).hasUnsaved &&
        !await confirmAction(
          context,
          title: 'Discard Edits?',
          message: 'You have unsaved edits. Signing out discards them.',
          action: 'Sign Out',
        )) {
      return;
    }
    if (mounted) {
      await ref.read(webAccountControllerProvider.notifier).signOut();
    }
  }

  @override
  Widget build(BuildContext context) {
    ref.listen(onlineHostsProvider, (_, hosts) {
      if (_returnTo == null || hosts.isLoading || !hosts.hasValue) return;
      final host = hosts.requireValue
          .where((host) => host.id == _returnTo)
          .firstOrNull;
      _returnTo = null;
      if (host != null) _open(host, animated: false);
    });
    final session = ref.watch(webAccountControllerProvider);
    if (session == null) return const SizedBox.shrink();
    final hosts = ref.watch(onlineHostsProvider);
    final approved = hosts.hasValue && !hosts.isLoading && !hosts.hasError;
    // Extra detail only: an older server without it still lists online Hosts.
    final devices = approved
        ? ref.watch(accountDevicesProvider).value ?? const <CloudDevice>[]
        : const <CloudDevice>[];
    final waiting = devices.where((device) => !device.approved).length;
    final onlineIds = {for (final host in hosts.value ?? const []) host.id};
    final offline = [
      for (final device in devices)
        if (device.isHost && device.approved && !onlineIds.contains(device.id))
          device,
    ];
    void refresh() => ref
      ..invalidate(onlineHostsProvider)
      ..invalidate(accountDevicesProvider);
    return Scaffold(
      appBar: AppBar(
        title: const Text('My Hosts'),
        actions: [
          if (approved)
            IconButton(
              tooltip: 'Manage Devices',
              onPressed: () => unawaited(
                Navigator.of(context).push<void>(
                  MaterialPageRoute(builder: (_) => const DevicesPage()),
                ),
              ),
              icon: Badge.count(
                count: waiting,
                isLabelVisible: waiting > 0,
                child: const Icon(LucideIcons.settings2),
              ),
            ),
          IconButton(
            tooltip: 'Refresh',
            onPressed: refresh,
            icon: const Icon(LucideIcons.refreshCw),
          ),
          TextButton(
            onPressed: () => unawaited(_signOut()),
            child: const Text('Sign Out'),
          ),
          const SizedBox(width: AleraTokens.space8),
        ],
      ),
      body: switch (hosts) {
        AsyncValue(isLoading: true) => const Center(
          child: CircularProgressIndicator(),
        ),
        AsyncValue(error: BrowserApprovalRequired()) => AleraEmptyState(
          icon: LucideIcons.shieldCheck,
          title: 'Approve This Browser',
          message:
              'Approve it from Manage Devices in a browser you already use, or '
              'ask an administrator. Compare the key fingerprint first.\n\n'
              'Device ${session.identity.deviceId}\n'
              '${session.identity.fingerprint}',
          action: FilledButton(
            onPressed: refresh,
            child: const Text('Check Again'),
          ),
        ),
        AsyncValue(error: final error?) => AleraEmptyState(
          icon: LucideIcons.triangleAlert,
          message: '$error',
          action: FilledButton(onPressed: refresh, child: const Text('Retry')),
        ),
        AsyncValue(value: final hosts?)
            when hosts.isNotEmpty || offline.isNotEmpty =>
          Align(
            alignment: .topCenter,
            child: SizedBox(
              width: _listWidth,
              child: ListView(
                padding: AleraTokens.pagePadding,
                children: [
                  for (final host in hosts)
                    Card(
                      child: ListTile(
                        leading: const Icon(LucideIcons.monitor),
                        title: Text(host.name),
                        subtitle: const Text('Online'),
                        trailing: const AleraStatusDot(active: true),
                        onTap: () => _open(host),
                      ),
                    ),
                  for (final host in offline)
                    Card(
                      child: ListTile(
                        enabled: false,
                        leading: const Icon(LucideIcons.monitorOff),
                        title: Text(host.name),
                        subtitle: const Text('Offline'),
                        trailing: const AleraStatusDot(active: false),
                      ),
                    ),
                ],
              ),
            ),
          ),
        _ => AleraEmptyState(
          icon: LucideIcons.monitorOff,
          message:
              'No approved Host is online. Sign in on the desktop app, enable '
              'the private cloud and turn on the mobile gateway.',
          action: FilledButton(
            onPressed: refresh,
            child: const Text('Refresh'),
          ),
        ),
      },
    );
  }
}
