import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/date_text.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/version/presentation/version_info.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// What is known about the Host of the page. A part nobody knows is left out.
class const HostDetailsDialog({
  super.key,
  required final CloudRuntimeProfile host,
}) extends ConsumerWidget {
  static const _width = 400.0;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final connection = ref.watch(hostConnectionProvider(host.id));
    final client = connection.hasError ? null : connection.value;
    final catalog = ref.watch(hostCatalogProvider(host.id)).value;
    // An older server does not tell.
    final device = ref
        .watch(accountDevicesProvider)
        .value
        ?.where((device) => device.isHost && device.id == host.id)
        .firstOrNull;
    return AlertDialog(
      scrollable: true,
      title: const Tr('Host Details'),
      content: SizedBox(
        width: _width,
        child: SelectionArea(
          child: Column(
            crossAxisAlignment: .stretch,
            spacing: AleraTokens.space8,
            children: [
              VersionRow('Name', host.name),
              VersionRow(
                'Connection',
                context.tr(client == null ? 'Offline' : 'Online'),
              ),
              HostVersionRow(client: client),
              VersionRow('Runtime ID', host.id),
              if (device?.lastSeenAt case final seen?)
                VersionRow(
                  'Last connected',
                  dateTimeText(context, seen.toLocal()),
                ),
              if (device?.lastIp case final address?) VersionRow('IP', address),
              if (catalog != null) ...[
                VersionRow('Projects', '${catalog.projects.length}'),
                VersionRow('Workspaces', '${_open(catalog)}'),
                if (client?.supportsWorkspaceArchive ?? false)
                  VersionRow(
                    'Archived Workspaces',
                    '${catalog.archived.length}',
                  ),
              ],
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Tr('Close'),
        ),
      ],
    );
  }

  static int _open(HostCatalog catalog) =>
      catalog.workspaces.where((workspace) => !workspace.isArchived).length;
}
