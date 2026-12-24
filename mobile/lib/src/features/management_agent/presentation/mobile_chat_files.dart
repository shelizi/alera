import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/design_system/menus/alera_action_sheet.dart';
import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:image_picker/image_picker.dart';

/// Lets a person choose pictures or files of the phone for a chat.
Future<List<ManagementAttachment>> pickMobileChatFiles(
  BuildContext context,
) async {
  final photos = await showAleraActionSheet<bool>(
    context,
    entries: [
      AleraActionSheetEntry(
        value: true,
        label: managementText(context, 'Photos'),
        leading: const Icon(Icons.photo_library_outlined),
      ),
      AleraActionSheetEntry(
        value: false,
        label: managementText(context, 'Files'),
        leading: const Icon(Icons.folder_open),
      ),
    ],
  );
  if (photos == null) return const [];
  final files = photos
      ? await ImagePicker().pickMultiImage()
      : await openFiles();
  for (final file in files) {
    // Checked before reading, so a large video never fills the memory.
    if (await file.length() > ManagementAgentClient.maxUpload) {
      throw const ManagementAttachmentTooLarge();
    }
  }
  return [
    for (final file in files)
      ManagementAttachment.upload(file.name, await file.readAsBytes()),
  ];
}
