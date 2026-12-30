import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera_mobile/src/features/accounts/application/cloud_accounts_controller.dart';
import 'package:alera_mobile/src/features/accounts/domain/cloud_device.dart';
import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Displays the same account device list shown on desktop and web so mobile
/// users can inspect device names, last connected IPs, and timestamps.
class const AccountDevicesScreen({
  super.key,
  required final String accountId,
  required final String email,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<AccountDevicesScreen> createState() =>
      _AccountDevicesScreenState();
}

class _AccountDevicesScreenState extends ConsumerState<AccountDevicesScreen> {
  Future<List<CloudDevice>>? _future;

  @override
  void initState() {
    super.initState();
    _reload();
  }

  void _reload() {
    setState(() {
      _future = ref
          .read(cloudAccountsControllerProvider.notifier)
          .listDevices(widget.accountId);
    });
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(
        title: const MobileText('Devices'),
        actions: <Widget>[
          IconButton(
            tooltip: mobileText(context, 'Refresh'),
            onPressed: _reload,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: FutureBuilder<List<CloudDevice>>(
          future: _future,
          builder: (context, snapshot) {
            if (snapshot.hasError) {
              final error = snapshot.error;
              final message =
                  error is AleraCloudException && error.statusCode == 404
                  ? mobileText(
                      context,
                      'Update the private server to view devices here.',
                    )
                  : error.toString();
              return AleraEmptyState(
                title: mobileText(context, 'Devices'),
                message: message,
                icon: Icons.warning_amber_outlined,
                action: FilledButton(
                  onPressed: _reload,
                  child: const MobileText('Retry'),
                ),
              );
            }
            final devices = snapshot.data;
            if (devices == null) {
              return const Center(child: CircularProgressIndicator());
            }
            if (devices.isEmpty) {
              return AleraEmptyState(
                title: mobileText(context, 'Devices'),
                message: mobileText(context, 'No devices found.'),
                icon: Icons.devices_outlined,
                action: FilledButton(
                  onPressed: _reload,
                  child: const MobileText('Refresh'),
                ),
              );
            }
            final sections = <(String, Iterable<CloudDevice>)>[
              ('Waiting for Approval', devices.where((d) => !d.approved)),
              ('Hosts', devices.where((d) => d.approved && d.isHost)),
              (
                'Browsers and Phones',
                devices.where((d) => d.approved && !d.isHost),
              ),
            ];
            return RefreshIndicator(
              onRefresh: () async {
                _reload();
                await _future;
              },
              child: ListView(
                padding: AleraTokens.pagePadding,
                children: <Widget>[
                  Text(
                    widget.email,
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                  const SizedBox(height: AleraTokens.space8),
                  for (final (title, items) in sections)
                    if (items.isNotEmpty) ...<Widget>[
                      Padding(
                        padding: const EdgeInsets.symmetric(
                          vertical: AleraTokens.space8,
                        ),
                        child: MobileText(
                          title,
                          style: Theme.of(context).textTheme.titleSmall,
                        ),
                      ),
                      for (final device in items) _deviceCard(context, device),
                    ],
                ],
              ),
            );
          },
        ),
      ),
    );
  }

  Widget _deviceCard(BuildContext context, CloudDevice device) {
    final unknown = mobileText(context, 'Unknown');
    final ip = device.lastIp ?? unknown;
    final added = device.createdAt == null
        ? unknown
        : _formatTimestamp(device.createdAt!);
    final lastConnected = device.lastSeenAt == null
        ? unknown
        : _formatTimestamp(device.lastSeenAt!);
    final type = device.isHost
        ? 'Desktop'
        : device.isBrowser
        ? 'Browser'
        : 'Phone';
    final state = device.online
        ? 'Online'
        : device.publicKey == null
        ? 'Has not finished signing in'
        : !device.approved
        ? 'Approve it in the Alera desktop app'
        : 'Approved';
    final metadata =
        '${mobileText(context, 'IP')}: $ip\n'
        '${mobileText(context, 'Added at')}: $added\n'
        '${mobileText(context, 'Last connected')}: $lastConnected';
    return Card(
      child: ListTile(
        leading: Icon(
          device.isHost
              ? Icons.computer
              : device.isBrowser
              ? Icons.language
              : Icons.smartphone,
        ),
        title: Text(device.name),
        subtitle: Text(
          '${mobileText(context, type)} · ${mobileText(context, state)}\n$metadata',
        ),
        isThreeLine: true,
      ),
    );
  }
}

String _formatTimestamp(DateTime value) {
  final local = value.toLocal();
  final date =
      '${local.year}-${local.month.toString().padLeft(2, '0')}-'
      '${local.day.toString().padLeft(2, '0')}';
  final time =
      '${local.hour.toString().padLeft(2, '0')}:'
      '${local.minute.toString().padLeft(2, '0')}';
  return '$date $time';
}
