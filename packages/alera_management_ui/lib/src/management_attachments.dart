import 'dart:async';
import 'dart:io';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_file_access.dart';
import 'management_file_preview.dart';
import 'management_localizations.dart';
import 'management_picture_slider.dart';

/// Files of a message, as thumbnails where a picture can be read here. Those of
/// a sent message have a place of their own below the names of the other files.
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
  Widget build(BuildContext context) {
    final access = ManagementFileScope.of(context);
    final pictures = <ManagementAttachment>[];
    final names = <ManagementAttachment>[];
    for (final item in items) {
      final shows = onRemove == null && _shows(item, access);
      (shows ? pictures : names).add(item);
    }
    if (pictures.isEmpty) return _row(context, names);
    final first = pictures.first;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: alignment == WrapAlignment.end
          ? CrossAxisAlignment.end
          : CrossAxisAlignment.start,
      spacing: 6,
      children: [
        if (names.isNotEmpty) _row(context, names),
        if (pictures.length == 1)
          _item(context, first)
        else
          ManagementPictureSlider(
            id: '${first.messageId}/${first.ref ?? first.path ?? first.id ?? first.name}',
            height: _height,
            pictures: [for (final item in pictures) _item(context, item)],
          ),
      ],
    );
  }

  Widget _row(BuildContext context, List<ManagementAttachment> items) => Wrap(
    spacing: 6,
    runSpacing: 6,
    alignment: alignment,
    children: [for (final item in items) _item(context, item)],
  );

  Widget _item(BuildContext context, ManagementAttachment item) => Tooltip(
    message: item.image && picturesAsLinks
        ? managementText(
            context,
            '{name}: this Agent cannot see pictures, so it gets a link to the file.',
            {'name': item.name},
          )
        : item.path ?? item.name,
    child: _opening(context, item, _chip(context, item)),
  );

  /// Whether there is more of [item] to see here than its name.
  bool _shows(ManagementAttachment item, ManagementFileAccess? access) =>
      !item.deleted &&
      item.image &&
      (_picture(item) != null || _loads(item, access));

  /// Whether the Host has to send [item] first.
  static bool _loads(ManagementAttachment item, ManagementFileAccess? access) =>
      !item.deleted &&
      item.image &&
      item.ref != null &&
      access != null &&
      !access.local;

  Widget _opening(
    BuildContext context,
    ManagementAttachment item,
    Widget child,
  ) {
    final access = ManagementFileScope.of(context);
    if (access == null || !access.opens(item)) return child;
    return Semantics(
      button: true,
      child: InkWell(
        borderRadius: BorderRadius.circular(8),
        onTap: () => unawaited(openManagementFile(context, access, item)),
        child: child,
      ),
    );
  }

  ImageProvider? _picture(ManagementAttachment item) {
    if (item.deleted || !item.image) return null;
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
    return _sized(source);
  }

  static ImageProvider _sized(ImageProvider source) => ResizeImage(
    source,
    width: 960,
    height: 540,
    policy: ResizeImagePolicy.fit,
  );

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
    Widget named({required bool removes}) => Container(
      constraints: const BoxConstraints(maxWidth: 240, minHeight: 32),
      padding: EdgeInsets.only(
        left: 8,
        right: removes
            ? 2
            // Beside the button in the corner.
            : remove == null
            ? 8
            : 28,
      ),
      decoration: BoxDecoration(
        color: colors.secondaryContainer,
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: colors.outlineVariant),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          item.deleted
              ? Icon(
                  Icons.delete_outline,
                  size: 16,
                  color: colors.onSurfaceVariant,
                )
              : item.ready || item.bytes == null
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
              item.deleted
                  ? '${item.name} (${managementText(context, 'File removed')})'
                  : item.name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: item.deleted
                  ? theme.textTheme.bodySmall?.copyWith(
                      color: colors.onSurfaceVariant,
                    )
                  : theme.textTheme.bodySmall,
            ),
          ),
          if (removes) ?remove,
        ],
      ),
    );
    if (picture == null) {
      final access = ManagementFileScope.of(context);
      if (access == null || !_loads(item, access)) {
        return named(removes: remove != null);
      }
      return FutureBuilder(
        future: access.picture(item),
        builder: (context, loaded) => switch (loaded) {
          AsyncSnapshot(:final data?) => _shown(
            _sized(MemoryImage(data)),
            item,
            named(removes: remove != null),
          ),
          AsyncSnapshot(connectionState: ConnectionState.done) => named(
            removes: remove != null,
          ),
          _ => SizedBox(
            height: _height,
            child: Align(
              alignment: Alignment.bottomLeft,
              child: named(removes: remove != null),
            ),
          ),
        },
      );
    }
    return Stack(
      children: [
        _shown(picture, item, named(removes: false)),
        if (remove != null)
          Positioned(
            right: 2,
            top: 2,
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: colors.secondaryContainer,
                shape: BoxShape.circle,
              ),
              child: remove,
            ),
          ),
      ],
    );
  }

  /// The same before and after a picture is there, so nothing moves.
  double get _height => onRemove == null ? 180 : 56;

  Widget _shown(
    ImageProvider picture,
    ManagementAttachment item,
    Widget other,
  ) => ClipRRect(
    borderRadius: BorderRadius.circular(8),
    child: Opacity(
      // Dimmed until it is uploaded. One from the Host already was.
      opacity: item.ready || item.bytes == null ? 1 : 0.5,
      child: Image(
        image: picture,
        height: _height,
        fit: onRemove == null ? BoxFit.scaleDown : BoxFit.cover,
        semanticLabel: item.name,
        errorBuilder: (_, _, _) => other,
      ),
    ),
  );
}
