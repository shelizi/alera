import 'dart:async';
import 'dart:typed_data';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

/// A picture as the device hands it over, named after what it really is.
/// Throws a [FormatException] for anything else.
ManagementAttachment managementPicture(Uint8List bytes, String mimeType) {
  bool starts(List<int> magic, [int at = 0]) =>
      bytes.length >= at + magic.length &&
      magic.indexed.every((part) => bytes[at + part.$1] == part.$2);
  final ending = starts(const [0x89, 0x50, 0x4e, 0x47])
      ? 'png'
      : starts(const [0xff, 0xd8, 0xff])
      ? 'jpg'
      : starts(const [0x47, 0x49, 0x46, 0x38])
      ? 'gif'
      : starts(const [0x52, 0x49, 0x46, 0x46]) &&
            starts(const [0x57, 0x45, 0x42, 0x50], 8)
      ? 'webp'
      // An Agent gets other pictures, such as those of a camera, as files.
      : bytes.isEmpty
      ? null
      : RegExp(r'^image/([a-z0-9]{2,8})$')
            .firstMatch(mimeType.toLowerCase())
            ?.group(1);
  if (ending == null) throw const FormatException('Not a picture');
  return ManagementAttachment.upload('image.$ending', bytes);
}

/// Runs a choice of files and shows why it failed.
typedef ManagementTakeFiles = void Function(
  Future<List<ManagementAttachment>> Function() choose,
);

/// Pictures that the keyboard of a phone inserts, such as from its clipboard.
ContentInsertionConfiguration managementPictureInsertion(
  ManagementTakeFiles take,
) => ContentInsertionConfiguration(
  allowedMimeTypes: const [
    'image/png',
    'image/jpeg',
    'image/jpg',
    'image/gif',
    'image/webp',
  ],
  onContentInserted: (content) => take(
    () async => [
      managementPicture(content.data ?? Uint8List(0), content.mimeType),
    ],
  ),
);

/// The usual menu of a text field.
Widget managementTextMenu(EditableTextState field) =>
    SystemContextMenu.isSupportedByField(field)
    ? SystemContextMenu.editableText(editableTextState: field)
    : AdaptiveTextSelectionToolbar.editableText(editableTextState: field);

/// The menu of a text field on a phone, with Paste also when the clipboard
/// holds only a picture. Text is pasted as usual and wins over a picture.
class ManagementPasteMenu extends StatefulWidget {
  const ManagementPasteMenu({
    super.key,
    required this.field,
    required this.hasFiles,
    required this.files,
    required this.take,
  });
  final EditableTextState field;

  /// Must not read the content, because the device tells about every read.
  final Future<bool> Function() hasFiles;
  final Future<List<ManagementAttachment>> Function() files;
  final ManagementTakeFiles take;

  @override
  State<ManagementPasteMenu> createState() => _ManagementPasteMenuState();
}

class _ManagementPasteMenuState extends State<ManagementPasteMenu> {
  bool _has = false;

  @override
  void initState() {
    super.initState();
    unawaited(_look());
  }

  Future<void> _look() async {
    try {
      final has = await widget.hasFiles();
      if (mounted && has) setState(() => _has = true);
    } catch (_) {
      // The menu stays as it is without a picture.
    }
  }

  @override
  Widget build(BuildContext context) {
    final field = widget.field;
    if (!_has || field.clipboardStatus.value != ClipboardStatus.notPasteable) {
      return managementTextMenu(field);
    }
    final items = [
      for (final item in field.contextMenuButtonItems)
        if (item.type != ContextMenuButtonType.paste) item,
    ];
    final at = items.lastIndexWhere(
      (item) =>
          item.type == ContextMenuButtonType.cut ||
          item.type == ContextMenuButtonType.copy,
    );
    items.insert(
      at + 1,
      ContextMenuButtonItem(
        type: ContextMenuButtonType.paste,
        onPressed: () {
          field.hideToolbar();
          widget.take(widget.files);
        },
      ),
    );
    return AdaptiveTextSelectionToolbar.buttonItems(
      buttonItems: items,
      anchors: field.contextMenuAnchors,
    );
  }
}
