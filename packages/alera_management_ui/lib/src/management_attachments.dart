import 'dart:io';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// Files of a message, as thumbnails where a picture can be read here.
class ManagementAttachmentChips extends StatelessWidget {
  const ManagementAttachmentChips({
    super.key,
    required this.items,
    required this.localFiles,
    this.onRemove,
    this.picturesAsLinks = false,
    this.alignment = WrapAlignment.start,
  });
  final List<ManagementAttachment> items;

  /// Paths belong to the computer of the Host, so a phone cannot read them.
  final bool localFiles;
  final ValueChanged<ManagementAttachment>? onRemove;

  /// The Agent cannot look at pictures and gets their location instead.
  final bool picturesAsLinks;
  final WrapAlignment alignment;

  @override
  Widget build(BuildContext context) => Wrap(
    spacing: 6,
    runSpacing: 6,
    alignment: alignment,
    children: [
      for (final item in items)
        Tooltip(
          message: item.image && picturesAsLinks
              ? managementText(
                  context,
                  '{name}: this Agent cannot see pictures, so it gets a link to the file.',
                  {'name': item.name},
                )
              : item.path ?? item.name,
          child: _chip(context, item),
        ),
    ],
  );

  ImageProvider? _picture(ManagementAttachment item) {
    if (!item.image) return null;
    final bytes = item.bytes;
    final path = item.path;
    final ImageProvider source;
    if (bytes != null) {
      source = MemoryImage(bytes);
    } else if (localFiles && path != null) {
      source = FileImage(File(path));
    } else {
      return null;
    }
    return ResizeImage(source, width: 256, policy: ResizeImagePolicy.fit);
  }

  Widget _chip(BuildContext context, ManagementAttachment item) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final picture = _picture(item);
    final remove = onRemove == null
        ? null
        : SizedBox.square(
            dimension: 24,
            child: IconButton(
              tooltip: managementText(context, 'Remove Attachment'),
              padding: EdgeInsets.zero,
              iconSize: 14,
              onPressed: () => onRemove!(item),
              icon: const Icon(Icons.close),
            ),
          );
    final named = Container(
      constraints: const BoxConstraints(maxWidth: 240, minHeight: 32),
      padding: EdgeInsets.only(left: 8, right: remove == null ? 8 : 2),
      decoration: BoxDecoration(
        color: colors.surfaceContainerHigh,
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: colors.outlineVariant),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          item.ready || item.bytes == null
              ? Icon(
                  item.image
                      ? Icons.image_outlined
                      : Icons.insert_drive_file_outlined,
                  size: 16,
                  color: colors.onSurfaceVariant,
                )
              : Icon(
                  Icons.cloud_upload_outlined,
                  size: 16,
                  color: colors.primary,
                ),
          const SizedBox(width: 6),
          Flexible(
            child: Text(
              item.name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall,
            ),
          ),
          ?remove,
        ],
      ),
    );
    if (picture == null) return named;
    return Stack(
      children: [
        ClipRRect(
          borderRadius: BorderRadius.circular(8),
          child: Opacity(
            opacity: item.ready ? 1 : 0.5,
            child: Image(
              image: picture,
              height: onRemove == null ? 120 : 56,
              fit: BoxFit.cover,
              semanticLabel: item.name,
              errorBuilder: (_, _, _) => named,
            ),
          ),
        ),
        if (remove != null)
          Positioned(
            right: 2,
            top: 2,
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: colors.surfaceContainerHigh,
                shape: BoxShape.circle,
              ),
              child: remove,
            ),
          ),
      ],
    );
  }
}
