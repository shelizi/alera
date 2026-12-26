import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Says why Bots and the group chat cannot be shown.
class const ManagementUnavailable({
  super.key,
  required final String message,
  required final VoidCallback onRefresh,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => AleraEmptyState(
    icon: LucideIcons.lock,
    message: managementText(context, message),
    action: OutlinedButton(
      onPressed: onRefresh,
      child: const ManagementText('Refresh'),
    ),
  );
}
