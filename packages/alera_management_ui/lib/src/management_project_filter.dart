import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_agent_picker.dart';
import 'management_localizations.dart';
import 'management_remote_hosts.dart';
import 'management_transcript_line.dart';

typedef ManagementProjectChoice = ({String id, String name, int unread});

/// Chooses one project or, with an empty ID, all of them. The list opens
/// below [child] with a search field.
class ManagementProjectFilter extends StatelessWidget {
  const ManagementProjectFilter({
    super.key,
    required this.projects,
    required this.chosen,
    required this.touch,
    required this.onChosen,
    required this.child,
    this.tooltip,
    this.onPairComputer,
  });
  final List<ManagementProjectChoice> projects;

  /// Empty for all projects.
  final String chosen;
  final bool touch;
  final ValueChanged<String> onChosen;
  final String? tooltip;
  final Widget child;

  /// Offered below the list while there is no other computer to choose.
  final VoidCallback? onPairComputer;

  /// Opens the list below [context].
  Future<void> open(BuildContext context) async {
    String? id;
    var pair = false;
    await showManagementPopover(
      context,
      width: 320,
      below: true,
      builder: (context) => _ProjectList(
        projects: projects,
        chosen: chosen,
        touch: touch,
        onChosen: (chosen) {
          id = chosen;
          Navigator.of(context).pop();
        },
        onPairComputer: onPairComputer == null
            ? null
            : () {
                pair = true;
                Navigator.of(context).pop();
              },
      ),
    );
    if (pair && context.mounted) onPairComputer?.call();
    if (id case final id? when context.mounted) onChosen(id);
  }

  @override
  Widget build(BuildContext context) {
    final button = Semantics(
      button: true,
      child: InkWell(
        borderRadius: BorderRadius.circular(8),
        onTap: () => unawaited(open(context)),
        child: child,
      ),
    );
    final tooltip = this.tooltip;
    return tooltip == null ? button : Tooltip(message: tooltip, child: button);
  }
}

class _ProjectList extends StatefulWidget {
  const _ProjectList({
    required this.projects,
    required this.chosen,
    required this.touch,
    required this.onChosen,
    required this.onPairComputer,
  });
  final List<ManagementProjectChoice> projects;
  final String chosen;
  final bool touch;
  final ValueChanged<String> onChosen;
  final VoidCallback? onPairComputer;

  @override
  State<_ProjectList> createState() => _ProjectListState();
}

class _ProjectListState extends State<_ProjectList> {
  late final double _height = widget.touch ? 48 : 32;
  late List<ManagementProjectChoice> _found = widget.projects;

  /// The row that Enter takes. All projects are the first one.
  late int? _at = _rowOfChosen;
  late final _scroll = ScrollController(
    initialScrollOffset: math.max(0, (_rowOfChosen - 3) * _height),
  );

  int get _rowOfChosen =>
      1 + widget.projects.indexWhere((project) => project.id == widget.chosen);

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  void _search(String text) {
    final wanted = text.trim().toLowerCase();
    setState(() {
      _found = [
        for (final project in widget.projects)
          if (project.name.toLowerCase().contains(wanted)) project,
      ];
      _at = wanted.isEmpty
          ? _rowOfChosen
          : _found.isEmpty
          ? null
          : 1;
    });
    _reveal();
  }

  void _move(int by) {
    setState(() => _at = ((_at ?? -by) + by).clamp(0, _found.length));
    _reveal();
  }

  void _reveal() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (!mounted || !_scroll.hasClients) return;
    final position = _scroll.position;
    final top = (_at ?? 0) * _height;
    if (top < position.pixels) {
      position.jumpTo(top);
    } else if (top + _height > position.pixels + position.viewportDimension) {
      position.jumpTo(top + _height - position.viewportDimension);
    }
  });

  void _take() {
    final at = _at;
    if (at != null) widget.onChosen(at == 0 ? '' : _found[at - 1].id);
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.arrowUp): () => _move(-1),
        const SingleActivator(LogicalKeyboardKey.arrowDown): () => _move(1),
        const SingleActivator(LogicalKeyboardKey.escape): () =>
            Navigator.of(context).pop(),
      },
      child: Material(
        color: colors.secondaryContainer,
        elevation: 8,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(12),
          side: BorderSide(color: colors.outline),
        ),
        clipBehavior: Clip.antiAlias,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            TextField(
              key: const Key('management-project-search'),
              autofocus: !widget.touch,
              style: managementBody(context),
              textInputAction: TextInputAction.search,
              decoration: InputDecoration(
                hintText: managementText(context, 'Search projects…'),
                isDense: true,
                filled: false,
                prefixIcon: const Icon(Icons.search, size: 16),
                prefixIconConstraints: BoxConstraints(
                  minWidth: 36,
                  minHeight: widget.touch ? 48 : 36,
                ),
                border: InputBorder.none,
                enabledBorder: InputBorder.none,
                focusedBorder: InputBorder.none,
                contentPadding: const EdgeInsets.all(10),
              ),
              onChanged: _search,
              // The focus goes with the list.
              onEditingComplete: () {},
              onSubmitted: (_) => _take(),
            ),
            Divider(height: 1, color: colors.outlineVariant),
            Flexible(
              child: ListView.builder(
                key: const Key('management-project-list'),
                controller: _scroll,
                primary: false,
                shrinkWrap: true,
                padding: EdgeInsets.zero,
                itemExtent: _height,
                itemCount: _found.length + 1,
                itemBuilder: (context, index) => _row(
                  context,
                  index,
                  index == 0
                      ? (
                          id: '',
                          name: managementText(context, 'All Projects'),
                          unread: 0,
                        )
                      : _found[index - 1],
                ),
              ),
            ),
            if (_found.isEmpty)
              Padding(
                padding: const EdgeInsets.fromLTRB(12, 8, 12, 12),
                child: ManagementText(
                  'No projects match your search.',
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: colors.onSurfaceVariant,
                  ),
                ),
              ),
            if (widget.onPairComputer case final pair?) ...[
              Divider(height: 1, color: colors.outlineVariant),
              TextButton(
                key: const Key('management-project-pair'),
                onPressed: pair,
                child: ManagementText('Pair Another Computer…'),
              ),
            ],
          ],
        ),
      ),
    );
  }

  Widget _row(BuildContext context, int index, ManagementProjectChoice row) {
    final colors = Theme.of(context).colorScheme;
    final chosen = row.id == widget.chosen;
    // A finger points at nothing, so only the choice is marked there.
    final marked = widget.touch ? chosen : index == _at;
    return Semantics(
      selected: chosen,
      child: InkWell(
        key: ValueKey('management-project-${row.id}'),
        canRequestFocus: false,
        onTap: () => widget.onChosen(row.id),
        child: Ink(
          color: marked ? colors.onSurface.withValues(alpha: 0.1) : null,
          padding: const EdgeInsets.symmetric(horizontal: 12),
          child: Row(
            spacing: 8,
            children: [
              Expanded(
                child: Text(
                  row.name,
                  maxLines: widget.touch && managementIsRemoteProject(row.id)
                      ? 2
                      : 1,
                  overflow: TextOverflow.ellipsis,
                  style: managementBody(context),
                ),
              ),
              if (row.unread > 0) Badge.count(count: row.unread),
              if (chosen)
                Icon(Icons.check, size: 16, color: colors.onSurfaceVariant),
            ],
          ),
        ),
      ),
    );
  }
}
