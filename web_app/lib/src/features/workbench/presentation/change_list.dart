import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/hover_builder.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/workbench/domain/source_control.dart';
import 'package:alera_web/src/features/workbench/presentation/file_icon.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/path_drag.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The letter of a change with the desktop's colors.
class const ChangeStatus(final String status, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final (letter, color) = switch (status) {
      'added' => ('A', AleraTokens.success),
      'untracked' => ('U', AleraTokens.success),
      'deleted' => ('D', AleraTokens.error),
      'renamed' => ('R', AleraTokens.warning),
      'copied' => ('C', AleraTokens.warning),
      'conflicted' => ('!', AleraTokens.error),
      _ => ('M', AleraTokens.warning),
    };
    return SizedBox(
      width: AleraTokens.space16,
      child: Text(
        letter,
        textAlign: .center,
        style: AleraTokens.monoStyle.copyWith(color: color),
      ),
    );
  }
}

/// The changed files in their groups, as a flat list or a tree.
class const ChangeList({
  super.key,
  required final List<ChangeLine> lines,
  required final Set<String> collapsed,
  required final ValueChanged<String> onToggle,
  required final ValueChanged<ChangeRow> onOpen,
  final void Function(ChangeRow change, Offset position)? onMenu,

  /// Null while nothing can be staged or unstaged.
  final void Function(List<String> paths, {required bool stage})? onStage,
  final ValueChanged<List<String>>? onDiscard,

  /// All changes that are shown, for the actions of a group or a folder.
  required final List<ChangeRow> changes,

  /// Only to look at, for a worktree that is not the open one.
  final bool readOnly = false,
}) extends StatelessWidget {
  static const _rowHeight = 26.0;

  /// A finger needs more than a pointer, and room between two buttons.
  static const _touchSize = 40.0;

  @override
  Widget build(BuildContext context) => ListView.builder(
    itemExtent: isTouchDevice ? _touchSize : _rowHeight,
    itemCount: lines.length,
    itemBuilder: (context, index) => switch (lines[index]) {
      final ChangeGroupLine line => _group(context, line),
      final ChangeFolderLine line => _folder(context, line),
      final ChangeFileLine line => _file(context, line),
    },
  );

  Iterable<ChangeRow> _below(MobileGitDiffArea? area, [String folder = '']) =>
      changes.where(
        (change) =>
            (area == null || change.$2 == area) &&
            (folder.isEmpty || change.$1.relativePath.startsWith('$folder/')),
      );

  /// On a touch screen discarding is not a button beside Stage: it is in the
  /// menu of the row, which holding it or "⋯" opens.
  List<Widget> _actions(
    Iterable<ChangeRow> changes, {
    String of = '',
    ValueChanged<Offset>? more,
  }) {
    if (readOnly) return const [];
    List<String> paths(bool Function(MobileGitDiffArea area) wanted) => [
      for (final (item, area) in changes)
        if (wanted(area)) item.relativePath,
    ];
    final staged = paths((area) => area == .staged);
    final stageable = paths((area) => area != .staged);
    final discardable = paths((area) => area == .unstaged);
    final onStage = this.onStage;
    final onDiscard = this.onDiscard;
    return [
      if (isTouchDevice && more != null)
        Builder(
          builder: (context) => _action(
            'More Actions',
            LucideIcons.ellipsis,
            () => more(_corner(context)),
          ),
        ),
      if (!isTouchDevice && discardable.isNotEmpty)
        _action(
          'Discard$of',
          LucideIcons.undo2,
          onDiscard == null ? null : () => onDiscard(discardable),
        ),
      if (staged.isNotEmpty)
        _action(
          'Unstage$of',
          LucideIcons.minus,
          onStage == null ? null : () => onStage(staged, stage: false),
        ),
      if (stageable.isNotEmpty)
        _action(
          'Stage$of',
          LucideIcons.plus,
          onStage == null ? null : () => onStage(stageable, stage: true),
        ),
    ];
  }

  Widget _action(String tooltip, IconData icon, VoidCallback? onPressed) =>
      IconAction(
        tooltip: tooltip,
        icon: icon,
        size: isTouchDevice ? _touchSize : AleraTokens.space24,
        iconSize: AleraWebTokens.iconMd,
        onPressed: onPressed,
      );

  static Offset _corner(BuildContext context) =>
      (context.findRenderObject()! as RenderBox).localToGlobal(.zero);

  /// The menu of a group or a folder, null where there is nothing to discard
  /// or no touch screen.
  ValueChanged<Offset>? _discardMenu(
    BuildContext context,
    Iterable<ChangeRow> changes,
    String of,
  ) {
    final onDiscard = this.onDiscard;
    final paths = [
      for (final (item, area) in changes)
        if (area == .unstaged) item.relativePath,
    ];
    if (!isTouchDevice || readOnly || onDiscard == null || paths.isEmpty) {
      return null;
    }
    return (position) => unawaited(
      showContextMenu(context, position, [
        .new(
          label: 'Discard$of',
          icon: LucideIcons.undo2,
          onSelected: () => onDiscard(paths),
        ),
      ]),
    );
  }

  Widget _group(BuildContext context, ChangeGroupLine line) {
    final text = Theme.of(context).textTheme.labelSmall
        ?.copyWith(color: AleraTokens.foregroundMuted, fontWeight: .w600);
    final more = _discardMenu(context, _below(line.area), ' All');
    return InkWell(
      onTap: () => onToggle(line.key),
      onLongPress: more == null ? null : () => more(_corner(context)),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
        child: Row(
          spacing: AleraTokens.space4,
          children: [
            _chevron(line.key),
            Expanded(
              child: Tr(
                line.area?.label ?? 'Changes',
                overflow: .ellipsis,
                style: text,
              ),
            ),
            ..._actions(_below(line.area), of: ' All', more: more),
            Text('${line.count}', style: text),
          ],
        ),
      ),
    );
  }

  Widget _chevron(String key) => Icon(
    collapsed.contains(key)
        ? LucideIcons.chevronRight
        : LucideIcons.chevronDown,
    size: AleraWebTokens.iconMd,
    color: AleraTokens.foregroundMuted,
  );

  EdgeInsets _indent(int depth) => EdgeInsets.only(
    left: AleraTokens.space12 + AleraTokens.space12 * depth,
    right: AleraTokens.space8,
  );

  Widget _folder(BuildContext context, ChangeFolderLine line) {
    final changes = _below(line.area, line.row.path);
    final more = _discardMenu(context, changes, ' Folder');
    return InkWell(
      onTap: () => onToggle(line.key),
      onLongPress: more == null ? null : () => more(_corner(context)),
      child: HoverBuilder(
        builder: (context, hovered) => Padding(
          padding: _indent(line.row.depth),
          child: Row(
            spacing: AleraTokens.space4,
            children: [
              _chevron(line.key),
              FileIcon(
                path: line.row.path,
                isDirectory: true,
                isOpen: !collapsed.contains(line.key),
                size: AleraWebTokens.iconMd,
              ),
              Expanded(
                child: Text(
                  line.row.name,
                  overflow: .ellipsis,
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
              if (hovered || isTouchDevice)
                ..._actions(changes, of: ' Folder', more: more),
            ],
          ),
        ),
      ),
    );
  }

  Widget _file(BuildContext context, ChangeFileLine line) {
    final (item, area) = line.change;
    final path = item.relativePath;
    final cut = path.lastIndexOf('/');
    final text = Theme.of(context).textTheme.bodySmall;
    final status = area == .untracked ? 'untracked' : item.status;
    final onMenu = this.onMenu;
    final menu = readOnly || onMenu == null
        ? null
        : (Offset position) => onMenu(line.change, position);
    final row = Tooltip(
      message: '$path - ${context.tr(area.label)}',
      child: InkWell(
        onTap: () => onOpen(line.change),
        onLongPress: isTouchDevice && onMenu != null
            ? () => onMenu(line.change, _corner(context))
            : null,
        child: HoverBuilder(
          builder: (context, hovered) => Padding(
            padding: _indent(line.depth ?? 0),
            child: Row(
              spacing: AleraTokens.space6,
              children: [
                FileIcon(path: path, size: AleraWebTokens.iconMd),
                Expanded(
                  child: Text.rich(
                    TextSpan(
                      text: path.substring(cut + 1),
                      style: status == 'deleted'
                          ? const TextStyle(decoration: .lineThrough)
                          : null,
                      children: [
                        if (line.depth == null && cut > 0)
                          TextSpan(
                            text: '  ${path.substring(0, cut)}',
                            style: const TextStyle(
                              color: AleraTokens.foregroundFaint,
                            ),
                          ),
                      ],
                    ),
                    maxLines: 1,
                    overflow: .ellipsis,
                    style: text,
                  ),
                ),
                if (hovered || isTouchDevice)
                  ..._actions([line.change], more: menu),
                ChangeStatus(status),
              ],
            ),
          ),
        ),
      ),
    );
    return GestureDetector(
      key: ValueKey((path, area)),
      onSecondaryTapDown: onMenu == null
          ? null
          : (tap) => onMenu(line.change, tap.globalPosition),
      child: readOnly ? row : PathDraggable(path: path, child: row),
    );
  }
}
