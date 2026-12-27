import 'package:alera_mobile/remote_client.dart';
import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:vscode_material_icon_theme/vscode_material_icon_theme.dart';

/// The icon of a file or folder by its name, as in the desktop app.
class const FileIcon({
  super.key,
  required final String path,
  final bool isDirectory = false,
  final bool isOpen = false,
  final double size = AleraTokens.space16,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final name = path.split('/').last.toLowerCase();
    Widget fallback(BuildContext _, [Object? _, StackTrace? _]) => Icon(
      !isDirectory
          ? LucideIcons.file
          : isOpen
          ? LucideIcons.folderOpen
          : LucideIcons.folder,
      size: size,
      color: AleraTokens.foregroundMuted,
    );
    return SvgPicture(
      isDirectory
          ? directoryToIcon(name, isExpanded: isOpen)
          : fileToIcon(name),
      width: size,
      height: size,
      excludeFromSemantics: true,
      placeholderBuilder: fallback,
      errorBuilder: fallback,
    );
  }
}
