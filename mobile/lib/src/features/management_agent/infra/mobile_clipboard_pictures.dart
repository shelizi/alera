import 'dart:io';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

const mobileClipboardPictureChannel = MethodChannel(
  'dev.leynier.alera/clipboard_picture',
);

bool get supportsMobileClipboardPictures =>
    !kIsWeb &&
    (defaultTargetPlatform == TargetPlatform.android ||
        defaultTargetPlatform == TargetPlatform.iOS);

/// Looks only at the description of the clipboard, which the phone does not
/// tell the user about.
Future<bool> hasMobileClipboardPicture() async {
  try {
    return await mobileClipboardPictureChannel.invokeMethod<bool>('has') ??
        false;
  } on MissingPluginException {
    return false;
  } on PlatformException {
    return false;
  }
}

/// The copied picture, or nothing when there is text, which wins. The phone
/// leaves it as a file in the cache of the app, removed once it is read.
Future<List<ManagementAttachment>> pasteMobileClipboardPicture() async {
  if (await Clipboard.hasStrings() || !await hasMobileClipboardPicture()) {
    return const [];
  }
  final Map<String, Object?>? found;
  try {
    found = await mobileClipboardPictureChannel
        .invokeMapMethod<String, Object?>('read', {
          'maxBytes': ManagementAgentClient.maxUpload,
        });
  } on PlatformException catch (error) {
    if (error.code == 'too_large') throw const ManagementAttachmentTooLarge();
    rethrow;
  }
  final path = found?['path'];
  if (path is! String) throw const FormatException('Not a picture');
  final file = File(path);
  try {
    if (await file.length() > ManagementAgentClient.maxUpload) {
      throw const ManagementAttachmentTooLarge();
    }
    return [
      managementPicture(
        await file.readAsBytes(),
        found?['mimeType'] as String? ?? '',
      ),
    ];
  } finally {
    try {
      await file.delete();
    } on FileSystemException {
      // The phone removes what stays the next time a picture is pasted.
    }
  }
}
