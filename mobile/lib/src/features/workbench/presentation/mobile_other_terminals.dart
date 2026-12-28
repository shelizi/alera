import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs_provider.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_search_index.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/host_section_activity.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_existing_tab_actions.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_existing_tab_row.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Below the Agents of a Host, every terminal that is not one of them. It
/// starts closed, and a search looks through it as well. Finding them asks for
/// the tabs of every worktree, so nothing is read before someone looks.
class const MobileOtherTerminals({
  super.key,
  required final String hostId,
  required final String query,

  /// Tabs that already have a row above.
  required final Set<String> shown,
  required final MobileExistingTabActions actions,

  /// Empty for all projects.
  final String projectId = '',
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<MobileOtherTerminals> createState() =>
      _MobileOtherTerminalsState();
}

class _MobileOtherTerminalsState extends ConsumerState<MobileOtherTerminals> {
  bool _open = false;

  /// Stays once it was needed, so closing the group does not read it again.
  bool _wanted = false;
  bool? _sectionActive;
  List<MobileExistingTabEntry>? _indexedEntries;
  MobileSearchIndex<MobileExistingTabEntry>? _index;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final active =
        context
            .dependOnInheritedWidgetOfExactType<HostSectionActivity>()
            ?.active ??
        true;
    final returning = _sectionActive == false && active;
    _sectionActive = active;
    if (!returning || !_wanted) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && HostSectionActivity.canNavigate(context)) _catchUp();
    });
  }

  @override
  void didUpdateWidget(MobileOtherTerminals oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.hostId == widget.hostId) return;
    _open = _wanted = false;
    _indexedEntries = null;
    _index = null;
  }

  void _catchUp() => unawaited(
    ref
        .read(mobileExistingTabsProvider(widget.hostId).notifier)
        .refreshChanges(),
  );

  void _toggle() {
    if (!_open && _wanted) _catchUp();
    setState(() => _open = !_open);
  }

  List<MobileExistingTabEntry> _matches(MobileExistingTabsCatalog catalog) {
    if (!identical(_indexedEntries, catalog.entries)) {
      _indexedEntries = catalog.entries;
      _index = MobileSearchIndex(
        catalog.entries,
        (entry) => entry.searchDocument,
      );
    }
    return [
      for (final entry in _index!.search(widget.query))
        if (!widget.shown.contains(entry.tab.id) &&
            (widget.projectId.isEmpty ||
                entry.workspace.projectId == widget.projectId))
          entry,
    ];
  }

  void _act(MobileExistingTabEntry entry, MobileTabAction action) =>
      unawaited(switch (action) {
        MobileTabAction.openAgent => widget.actions.openAgentInWorktree(
          entry.workspace,
          projectName: entry.projectName,
        ),
        MobileTabAction.close => widget.actions.closeTab(entry),
      });

  @override
  Widget build(BuildContext context) {
    final searching = MobileSearchIndex.terms(widget.query).isNotEmpty;
    final open = _open || searching;
    _wanted |= open;
    final provider = mobileExistingTabsProvider(widget.hostId);
    final catalog = _wanted ? ref.watch(provider) : null;
    final workspace = ref.watch(workspaceClientProvider(widget.hostId));
    final terminal = ref.watch(terminalClientProvider(widget.hostId));
    final value = catalog?.value;
    // What another connection said is not shown as if it were true now.
    final known =
        value != null &&
        catalog?.hasError == false &&
        !workspace.isLoading &&
        !terminal.isLoading &&
        identical(value.workspaceSource, workspace.value) &&
        identical(value.terminalSource, terminal.value);
    final entries = known ? _matches(value) : const <MobileExistingTabEntry>[];
    final busy = open && (catalog!.isLoading || (value?.refreshing ?? false));
    final canAct = !widget.actions.changesTabs;
    final failed = known ? value.unavailableWorkspaces.length : 0;
    final keys = {
      for (final (index, entry) in entries.indexed) entry.tab.id: index,
    };
    return SliverMainAxisGroup(
      slivers: [
        SliverToBoxAdapter(
          child: _Header(
            label: known
                ? '${mobileText(context, 'Other Terminals')} (${entries.length})'
                : mobileText(context, 'Other Terminals'),
            open: open,
            busy: busy,
            onToggle: searching ? null : _toggle,
          ),
        ),
        if (open && catalog!.hasError && !catalog.isLoading)
          SliverToBoxAdapter(
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space12,
              ),
              child: Row(
                children: [
                  const Expanded(child: MobileText('Could not load terminals')),
                  TextButton(
                    onPressed: () => ref.invalidate(provider),
                    child: const MobileText('Retry'),
                  ),
                ],
              ),
            ),
          ),
        if (open && failed > 0)
          SliverToBoxAdapter(
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space12,
              ),
              child: MobileText(
                '{count} workspaces could not be checked. Pull to refresh.',
                values: {'count': failed},
                style: Theme.of(context).textTheme.bodySmall
                    ?.copyWith(color: AleraTokens.warning),
              ),
            ),
          ),
        if (open)
          SliverList.builder(
            itemCount: entries.length,
            findChildIndexCallback: (key) =>
                key is ValueKey ? keys[key.value] : null,
            itemBuilder: (context, index) {
              final entry = entries[index];
              return MobileExistingTabRow(
                key: ValueKey(entry.tab.id),
                entry: entry,
                canOpenAgent: widget.actions.canOpenAgents(workspace.value),
                onOpen: canAct
                    ? () => unawaited(widget.actions.openTab(entry))
                    : null,
                onAction: (action) => _act(entry, action),
              );
            },
          ),
      ],
    );
  }
}

class const _Header({
  required final String label,
  required final bool open,
  required final bool busy,

  /// Null while a search keeps it open.
  required final VoidCallback? onToggle,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    expanded: open,
    child: InkWell(
      key: const ValueKey('other-terminals'),
      onTap: onToggle,
      child: Container(
        constraints: const BoxConstraints(minHeight: AleraTokens.minTapTarget),
        padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space12),
        child: Row(
          children: [
            Expanded(
              child: Text(
                label,
                style: Theme.of(context).textTheme.labelMedium
                    ?.copyWith(color: AleraTokens.foregroundMuted),
              ),
            ),
            if (busy)
              const SizedBox.square(
                dimension: AleraTokens.space16,
                child: CircularProgressIndicator(
                  strokeWidth: AleraTokens.strokeSm,
                ),
              ),
            if (onToggle != null)
              Icon(
                open ? AleraIcons.chevronUp : AleraIcons.chevronDown,
                color: AleraTokens.foregroundMuted,
              ),
          ],
        ),
      ),
    ),
  );
}
