import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/presentation/search_menu.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

typedef ComparedBranches = ({
  MobileWorkspaceGitRef base,
  MobileWorkspaceGitRef head,
});

/// Asks for two of [branches], of which there have to be at least two.
Future<ComparedBranches?> askComparedBranches(
  BuildContext context, {
  required List<MobileWorkspaceGitRef> branches,
  required String? current,
}) => showDialog(
  context: context,
  builder: (_) => _CompareBranchesDialog(branches: branches, current: current),
);

class const _CompareBranchesDialog({
  required final List<MobileWorkspaceGitRef> branches,
  required final String? current,
}) extends StatefulWidget {
  @override
  State<_CompareBranchesDialog> createState() => _CompareBranchesDialogState();
}

class _CompareBranchesDialogState extends State<_CompareBranchesDialog> {
  MobileWorkspaceGitRef? _local(String? name) => widget.branches
      .where((branch) => !branch.remote && branch.name == name)
      .firstOrNull;

  late MobileWorkspaceGitRef _base =
      _local('main') ?? _local(widget.current) ?? widget.branches.first;
  late MobileWorkspaceGitRef _head = switch (_local(widget.current)) {
    final current? when current != _base => current,
    _ => widget.branches.firstWhere((branch) => branch != _base),
  };

  void _swap() {
    final base = _base;
    setState(() {
      _base = _head;
      _head = base;
    });
  }

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final muted = text.bodySmall?.copyWith(color: AleraTokens.foregroundMuted);
    return AlertDialog(
      title: const Tr('Compare Branches'),
      content: SizedBox(
        width: AleraWebTokens.viewOptionsWidth,
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .stretch,
          children: [
            const Tr(
              'Compare changes on the second branch since its merge base with '
              'the first branch.',
            ),
            const SizedBox(height: AleraTokens.space16),
            _field(
              'Base branch',
              _base,
              (branch) => setState(() => _base = branch),
            ),
            Center(
              child: IconButton(
                tooltip: context.tr('Swap branches'),
                onPressed: _swap,
                icon: const Icon(LucideIcons.arrowUpDown),
              ),
            ),
            _field(
              'Compare branch',
              _head,
              (branch) => setState(() => _head = branch),
            ),
            const SizedBox(height: AleraTokens.space12),
            Tr('Mode: Merge base to compare branch (A...B)', style: muted),
            if (_base == _head)
              Padding(
                padding: const EdgeInsets.only(top: AleraTokens.space8),
                child: Tr(
                  'Select two different existing branches.',
                  style: muted?.copyWith(color: AleraTokens.warning),
                ),
              ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Tr('Cancel'),
        ),
        FilledButton(
          onPressed: _base == _head
              ? null
              : () => Navigator.pop(context, (base: _base, head: _head)),
          child: const Tr('Compare'),
        ),
      ],
    );
  }

  Widget _field(
    String label,
    MobileWorkspaceGitRef value,
    ValueChanged<MobileWorkspaceGitRef> onChanged,
  ) => LayoutBuilder(
    builder: (context, box) => SearchMenu(
      size: Size(box.maxWidth, 260),
      rows: (search, close) => [
        for (final branch in widget.branches)
          if (branch.name.toLowerCase().contains(search))
            (_) => MenuChoice(
              text: branch.name,
              selected: branch == value,
              onTap: () {
                close();
                onChanged(branch);
              },
            ),
      ],
      button: (context, toggle) => InkWell(
        key: ValueKey(label),
        onTap: toggle,
        child: InputDecorator(
          decoration: InputDecoration(
            labelText: context.tr(label),
            border: const OutlineInputBorder(),
            suffixIcon: const Icon(LucideIcons.chevronDown),
          ),
          child: Text(value.name, maxLines: 1, overflow: .ellipsis),
        ),
      ),
    ),
  );
}
