import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:flutter/material.dart';

Future<bool> showSleepWorkspaceDialog(
  BuildContext context, {
  required WorkspaceSummary workspace,
}) async {
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (context) => AleraConfirmDialog(
      title: mobileText(context, 'Sleep Workspace?'),
      message: mobileText(
        context,
        'This closes all tabs and terminal sessions for "{name}". The workspace, branch, and files will be preserved.',
        {'name': workspace.name},
      ),

      confirmLabel: mobileText(context, 'Sleep'),
      cancelLabel: mobileText(context, 'Cancel'),
      destructive: true,
    ),
  );
  return confirmed == true;
}
