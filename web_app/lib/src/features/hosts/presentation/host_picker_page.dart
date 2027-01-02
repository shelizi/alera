import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/account/application/web_account_session.dart';
import 'package:alera_web/src/features/account/presentation/account_admin_button.dart';
import 'package:alera_web/src/features/devices/presentation/devices_page.dart';
import 'package:alera_web/src/features/hosts/domain/host_labels.dart';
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

  static const _recheckInterval = Duration(seconds: 5);

  late final Timer _recheck;

  @override
  void initState() {
    super.initState();
    _recheck = Timer.periodic(_recheckInterval, (_) => _recheckWaiting());
  }

  @override
  void dispose() {
    _recheck.cancel();
    super.dispose();
  }

  /// Approval and a returning Host happen elsewhere, and nothing announces
  /// them. Asks again only while this page shows that it waits for one.
  void _recheckWaiting() {
    if (ModalRoute.of(context)?.isCurrent != true) return;
    final hosts = ref.read(onlineHostsProvider);
    if (hosts.isLoading) return;
    // A list that failed with the network is asked again too, or it would say
    // so until someone refreshes it.
    final error = hosts.error;
    final waiting = error != null
        ? error is BrowserApprovalRequired || isRetryableHostFailure(error)
        : hosts.value!.isEmpty || _offline(hosts.value!).isNotEmpty;
    if (waiting) _refresh();
  }

  void _refresh() => ref
    ..invalidate(onlineHostsProvider)
    ..invalidate(accountDevicesProvider);

  List<CloudDevice> _offline(List<CloudRuntimeProfile> online) {
    final onlineIds = {for (final host in online) host.id};
    return [
      for (final device in ref.read(accountDevicesProvider).value ?? const [])
        if (device.isHost && device.approved && !onlineIds.contains(device.id))
          device,
    ];
  }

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
    final approved = hosts.hasValue && !hosts.hasError;
    // Extra detail only: an older server without it still lists online Hosts.
    final devices = approved
        ? ref.watch(accountDevicesProvider).value ?? const <CloudDevice>[]
        : const <CloudDevice>[];
    final waiting = devices.where((device) => !device.approved).length;
    final offline = approved
        ? _offline(hosts.requireValue)
        : const <CloudDevice>[];
    final labels = hostLabels([
      if (approved)
        for (final host in hosts.requireValue) (id: host.id, name: host.name),
      for (final host in offline) (id: host.id, name: host.name),
    ]);
    return Scaffold(
      appBar: AppBar(
        title: const Tr('My Hosts'),
        actions: [
          if (approved)
            IconButton(
              tooltip: context.tr('Manage Devices'),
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
          if (approved) const AccountAdminButton(),
          IconButton(
            tooltip: context.tr('Refresh'),
            onPressed: _refresh,
            icon: const Icon(LucideIcons.refreshCw),
          ),
          TextButton(
            onPressed: () => unawaited(_signOut()),
            child: const Tr('Sign Out'),
          ),
          const SizedBox(width: AleraTokens.space8),
        ],
      ),
      body: switch (hosts) {
        // A repeated check keeps the page that is already there.
        AsyncValue(isLoading: true, hasValue: false, hasError: false) =>
          const Center(child: ManagementSpinner.indeterminate()),
        AsyncValue(error: BrowserApprovalRequired()) => AleraEmptyState(
          icon: LucideIcons.shieldCheck,
          title: context.tr('Approve This Browser'),
          message: context.tr(
            'Alera on your desktop asks about it, and lists it in Settings > Account > Devices. Compare the key fingerprint first.\n\nDevice {deviceId}\n{fingerprint}',
            {
              'deviceId': session.identity.deviceId,
              'fingerprint': session.identity.fingerprint,
            },
          ),
          action: FilledButton(
            onPressed: _refresh,
            child: const Tr('Check Again'),
          ),
        ),
        AsyncValue(error: final error?) => AleraEmptyState(
          icon: LucideIcons.triangleAlert,
          message: context.tr(errorText(error)),
          action: FilledButton(onPressed: _refresh, child: const Tr('Retry')),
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
                        title: Text(labels[host.id] ?? host.name),
                        subtitle: const Tr('Online'),
                        trailing: const AleraStatusDot(active: true),
                        onTap: () => _open(host),
                      ),
                    ),
                  for (final host in offline)
                    Card(
                      child: ListTile(
                        enabled: false,
                        leading: const Icon(LucideIcons.monitorOff),
                        title: Text(labels[host.id] ?? host.name),
                        subtitle: const Tr('Offline'),
                        trailing: const AleraStatusDot(active: false),
                      ),
                    ),
                ],
              ),
            ),
          ),
        _ => AleraEmptyState(
          icon: LucideIcons.monitorOff,
          message: context.tr(
            'No approved Host is online. Sign in on the desktop app, enable the private cloud and turn on the mobile gateway.',
          ),
          action: FilledButton(onPressed: _refresh, child: const Tr('Refresh')),
        ),
      },
    );
  }
}
