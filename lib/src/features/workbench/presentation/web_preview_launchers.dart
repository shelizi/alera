import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/menus/alera_dropdown_entry.dart';
import 'package:alera/src/features/workbench/application/web_preview_files.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/domain/web_preview_target.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/presentation/workbench_dialog_launchers.dart';
import 'package:alera/src/shared/infra/uri/uri_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

enum _WebLinkAction { preview, browser }

/// Lets the user choose where a link of a Terminal, a chat or a document
/// opens. Whether it opened in a tab, which is in [workspace] or the one in
/// front.
Future<bool> showWebLinkMenu(
  BuildContext context, {
  required Offset position,
  required String link,
  Workspace? workspace,
}) async {
  final target = WebPreviewTarget.url(link);
  if (target == null) return false;
  final providers = ProviderScope.containerOf(context, listen: false);
  final place =
      workspace ?? providers.read(workbenchControllerProvider).activeWorkspace;
  final overlay =
      Navigator.of(context).overlay!.context.findRenderObject()! as RenderBox;
  final chosen = await showMenu<_WebLinkAction>(
    context: context,
    position: .fromRect(
      overlay.globalToLocal(position) & .zero,
      Offset.zero & overlay.size,
    ),
    items: [
      if (place != null)
        const AleraDropdownEntry(
          value: _WebLinkAction.preview,
          label: 'Preview in Alera',
          leading: Icon(AleraIcons.preview, size: 16),
        ),
      const AleraDropdownEntry(
        value: _WebLinkAction.browser,
        label: 'Open in Default Browser',
        leading: Icon(AleraIcons.external, size: 16),
      ),
    ],
  );
  switch (chosen) {
    case null:
      return false;
    case .browser:
      try {
        await providers.read(externalUriLauncherProvider).open(target.uri);
      } catch (_) {
        if (context.mounted) {
          _say(context, 'Could not open the default browser.');
        }
      }
      return false;
    case .preview:
      try {
        await providers
            .read(workbenchControllerProvider.notifier)
            .openWebPreviewTab(workspace: place!, target: target);
        return true;
      } catch (_) {
        if (context.mounted) _say(context, 'Could not open the preview.');
        return false;
      }
  }
}

/// Asks for an address, or an HTML file of [workspace], and opens it in a tab.
Future<void> showNewWebPreviewDialog(
  BuildContext context,
  WidgetRef ref, {
  required Workspace workspace,
  String? groupId,
}) async {
  final controller = ref.read(workbenchControllerProvider.notifier);
  final text = await showRenameDialog(
    context,
    title: context.tr('New Web Preview'),
    labelText: context.tr('Web Address Or HTML File'),
    initialValue: '',
    confirmLabel: context.tr('Open'),
  );
  if (text == null) return;
  final file = WebPreviewTarget.file(text.trim());
  final target =
      file != null &&
          await WebPreviewFiles(workspacePath: workspace.path)
                  .resolve(entry: file.path, requested: file.path) !=
              null
      ? file
      : WebPreviewTarget.typed(text);
  if (target == null) {
    if (context.mounted) {
      _say(context, 'Enter a web address or an HTML file of this workspace.');
    }
    return;
  }
  try {
    await controller.openWebPreviewTab(
      workspace: workspace,
      target: target,
      targetGroupId: groupId,
    );
  } catch (_) {
    if (context.mounted) _say(context, 'Could not open the preview.');
  }
}

void _say(BuildContext context, String message) =>
    AleraToast.show(context, message: message, tone: .error);
