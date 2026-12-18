import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/design_system/menus/alera_action_sheet.dart';
import 'package:flutter/material.dart';

/// Where a prompt attachment comes from.
enum PromptAttachmentSource { photoLibrary, files, workspaceFile }

/// Attachment source picker, shared by the Codex composer and the terminal.
///
/// A source the host cannot serve is omitted rather than disabled: an entry
/// that only ever reports an error is worse than an absent one.
Future<PromptAttachmentSource?> showPromptAttachmentSheet(
  BuildContext context, {
  required bool allowPhotoLibrary,
  required bool allowFiles,
  required bool allowWorkspaceFile,
}) {
  return showAleraActionSheet<PromptAttachmentSource>(
    context,
    entries: <AleraActionSheetEntry<PromptAttachmentSource>>[
      if (allowPhotoLibrary)
        AleraActionSheetEntry<PromptAttachmentSource>(
          value: .photoLibrary,
          label: mobileText(context, 'Photo Library'),
          leading: const Icon(Icons.image_outlined),
        ),
      if (allowFiles)
        AleraActionSheetEntry<PromptAttachmentSource>(
          value: .files,
          label: mobileText(context, 'Files'),
          leading: const Icon(Icons.attach_file),
        ),
      if (allowWorkspaceFile)
        AleraActionSheetEntry<PromptAttachmentSource>(
          value: .workspaceFile,
          label: mobileText(context, 'Workspace File'),
          leading: const Icon(Icons.folder_open_outlined),
        ),
    ],
  );
}
