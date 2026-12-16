import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard_batch.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// One Host, many workspaces. The page retains exact observed run identities
/// when filtering and only sends the existing verified interrupt request.
class MobileAgentDashboardBatchScreen extends ConsumerStatefulWidget {
  const MobileAgentDashboardBatchScreen({
    super.key,
    required this.hostId,
    required this.view,
    required this.scopeCurrent,
  });

  final String hostId;
  final MobileAgentDashboardViewState view;
  final bool Function() scopeCurrent;

  @override
  ConsumerState<MobileAgentDashboardBatchScreen> createState() =>
      _MobileAgentDashboardBatchScreenState();
}

class _MobileAgentDashboardBatchScreenState
    extends ConsumerState<MobileAgentDashboardBatchScreen> {
  final _query = TextEditingController();
  final _selected = <DashboardAgentIdentity, MobileAgentDashboardEntry>{};
  DashboardBatchMode _mode = DashboardBatchMode.completed;
  bool _busy = false;
  MobileText? _feedback;
  int _confirmed = 0;
  int _requested = 0;

  List<MobileAgentDashboardEntry> _entries(WorkspaceListData data) =>
      buildMobileAgentDashboard(
        workspaces: data.workspaces,
        projects: data.projects,
        presence: data.agentPresence,
        pinnedTerminalTabs: data.pinnedTerminalTabs,
      ).expand((group) => group.entries).toList();

  bool get _current => mounted && widget.scopeCurrent();

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  void _toggle(MobileAgentDashboardEntry entry, bool selected) {
    if (_busy || !_current) return;
    setState(() {
      _feedback = null;
      if (!selected) {
        _selected.remove(entry.identity);
      } else if (_selected.length < dashboardBatchLimit ||
          _selected.containsKey(entry.identity)) {
        _selected[entry.identity] = entry;
      }
    });
  }

  void _selectVisible(List<MobileAgentDashboardEntry> visible) {
    if (_busy || !_current) return;
    setState(() {
      for (final entry in visible) {
        if (_selected.length >= dashboardBatchLimit &&
            !_selected.containsKey(entry.identity)) {
          break;
        }
        _selected[entry.identity] = entry;
      }
      _feedback = null;
    });
  }

  void _applyCompletion(DashboardCompletionAction action) {
    if (_busy ||
        !_current ||
        _mode != DashboardBatchMode.completed ||
        _selected.isEmpty) {
      return;
    }
    final data = ref
        .read(workspaceListControllerProvider(widget.hostId))
        .asData
        ?.value;
    if (data == null) return;
    final current = _entries(data);
    final selected = List<MobileAgentDashboardEntry>.of(_selected.values);
    final applied = applyDashboardCompletionBatch(
      view: widget.view,
      observed: selected,
      current: current,
      action: action,
    );
    setState(() {
      _feedback = MobileText(
        applied == selected.length
            ? 'Updated {count} of {total} completions locally.'
            : 'Updated {count} of {total} completions locally. Changed runs were skipped.',
        values: {'count': applied, 'total': selected.length},
      );
      _selected.clear();
    });
  }

  Future<void> _interrupt() async {
    if (_busy ||
        !_current ||
        _mode != DashboardBatchMode.active ||
        _selected.isEmpty) {
      return;
    }
    final host = widget.hostId;
    final workspace = ref.read(workspaceClientProvider(host)).asData?.value;
    final terminal = ref.read(terminalClientProvider(host)).asData?.value;
    final data = ref.read(workspaceListControllerProvider(host)).asData?.value;
    if (workspace == null ||
        !workspace.supportsWorkspaceSidebarParity ||
        terminal == null ||
        terminal is! MobileVerifiedAgentInterruptClient ||
        !(terminal as MobileVerifiedAgentInterruptClient)
            .supportsVerifiedAgentInterrupt ||
        data == null) {
      return;
    }
    final selected = List<MobileAgentDashboardEntry>.unmodifiable(
      _selected.values,
    );
    final current = _entries(data);
    if (selected.any(
      (entry) =>
          currentDashboardBatchEntry(
            entry,
            current,
            DashboardBatchMode.active,
          ) ==
          null,
    )) {
      setState(
        () => _feedback = const MobileText(
          'Selection changed. Clear or reselect the current runs.',
        ),
      );
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _busy = true;
      _feedback = null;
      _confirmed = 0;
      _requested = selected.length;
    });
    try {
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: const MobileText('Interrupt selected agents?'),
          scrollable: true,
          content: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                mobileText(
                  context,
                  'Interrupt {count} reviewed Agent tasks across workspaces. Terminals stay open.',
                  {'count': selected.length},
                ),
              ),
              const SizedBox(height: 8),
              for (final entry in selected)
                ListTile(
                  dense: true,
                  contentPadding: EdgeInsets.zero,
                  title: Text('${entry.agentName} · ${entry.workspace.name}'),
                  subtitle: Text(
                    '${entry.projectName} · ${entry.presence.state}\n${entry.goal}',
                    maxLines: 3,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
              const MobileText(
                'Requests stop on a changed run or an unconfirmed response. No automatic retries.',
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: const MobileText('Interrupt tasks'),
            ),
          ],
        ),
      );
      if (confirmed != true ||
          !_current ||
          !mounted ||
          ModalRoute.of(context)?.isCurrent != true) {
        return;
      }
      bool sameConnection() =>
          _current &&
          identical(
            ref.read(workspaceClientProvider(host)).asData?.value,
            workspace,
          ) &&
          identical(
            ref.read(terminalClientProvider(host)).asData?.value,
            terminal,
          );
      final receipt = await interruptDashboardBatch(
        observed: selected,
        workspaceClient: workspace,
        terminalClient: terminal,
        stillCurrent: sameConnection,
        onProgress: (count) {
          if (_current) setState(() => _confirmed = count);
        },
      );
      if (!_current) return;
      setState(() {
        _selected.clear();
        _feedback = MobileText(
          receipt.complete
              ? 'Interrupt acknowledged for {count} tasks. Waiting for Agent status.'
              : receipt.uncertain
              ? 'Interrupt acknowledged for {count} of {total}. Last request unconfirmed. Refresh before another attempt.'
              : 'Interrupt acknowledged for {count} of {total}. Run changed or connection unavailable. Refresh before another attempt.',
          values: {'count': receipt.confirmed, 'total': receipt.requested},
        );
      });
      ref.invalidate(workspaceListControllerProvider(host));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _refresh() async {
    if (_busy || !_current) return;
    final provider = workspaceListControllerProvider(widget.hostId);
    ref.invalidate(provider);
    try {
      await ref.read(provider.future);
    } on Object {
      /* error shown by provider */
    }
  }

  @override
  Widget build(BuildContext context) {
    final snapshot = ref.watch(workspaceListControllerProvider(widget.hostId));
    final workspace = ref
        .watch(workspaceClientProvider(widget.hostId))
        .asData
        ?.value;
    final terminal = ref
        .watch(terminalClientProvider(widget.hostId))
        .asData
        ?.value;
    final canInterrupt =
        workspace?.supportsWorkspaceSidebarParity == true &&
        terminal is MobileVerifiedAgentInterruptClient &&
        (terminal as MobileVerifiedAgentInterruptClient)
            .supportsVerifiedAgentInterrupt;
    final data = snapshot.asData?.value;
    final entries = data == null
        ? const <MobileAgentDashboardEntry>[]
        : _entries(data);
    final eligible = entries
        .where((entry) => eligibleDashboardBatchEntry(entry, _mode))
        .toList();
    final terms = _query.text
        .toLowerCase()
        .split(RegExp(r'\s+'))
        .where((term) => term.isNotEmpty)
        .toList();
    final visible = eligible.where((entry) => entry.matches(terms)).toList();
    final selectedCount = _selected.length;
    final stale = _selected.values
        .where(
          (entry) => currentDashboardBatchEntry(entry, entries, _mode) == null,
        )
        .length;
    final hidden = _selected.keys
        .where((id) => !visible.any((entry) => entry.identity == id))
        .length;
    final ready =
        !_busy &&
        data != null &&
        selectedCount > 0 &&
        (_mode == DashboardBatchMode.completed || (canInterrupt && stale == 0));

    return PopScope(
      canPop: !_busy,
      child: Scaffold(
        appBar: AppBar(
          title: const MobileText('Manage agents'),
          actions: [
            IconButton(
              tooltip: mobileText(context, 'Refresh selection'),
              onPressed: _busy ? null : _refresh,
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        body: SafeArea(
          child: LayoutBuilder(
            builder: (context, constraints) {
              final footer = _mode == DashboardBatchMode.completed
                  ? Padding(
                      padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          FilledButton(
                            onPressed: ready
                                ? () => _applyCompletion(
                                    DashboardCompletionAction.read,
                                  )
                                : null,
                            child: const MobileText('Mark selected read'),
                          ),
                          Wrap(
                            alignment: WrapAlignment.spaceBetween,
                            children: [
                              TextButton(
                                onPressed: ready
                                    ? () => _applyCompletion(
                                        DashboardCompletionAction.unread,
                                      )
                                    : null,
                                child: const MobileText('Mark unread'),
                              ),
                              TextButton(
                                onPressed: ready
                                    ? () => _applyCompletion(
                                        DashboardCompletionAction.hide,
                                      )
                                    : null,
                                child: const MobileText('Read & hide'),
                              ),
                              TextButton(
                                onPressed: ready
                                    ? () => _applyCompletion(
                                        DashboardCompletionAction.show,
                                      )
                                    : null,
                                child: const MobileText('Show cards'),
                              ),
                            ],
                          ),
                        ],
                      ),
                    )
                  : Padding(
                      padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
                      child: FilledButton.icon(
                        onPressed: ready ? _interrupt : null,
                        icon: const Icon(Icons.pause_circle_outline),
                        label: const MobileText('Review interrupts'),
                      ),
                    );
              final compact = constraints.maxHeight < 280;
              return Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Expanded(
                    child: CustomScrollView(
                      keyboardDismissBehavior:
                          ScrollViewKeyboardDismissBehavior.onDrag,
                      slivers: [
                        SliverToBoxAdapter(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              Padding(
                                padding: const EdgeInsets.fromLTRB(
                                  12,
                                  4,
                                  12,
                                  0,
                                ),
                                child: Wrap(
                                  spacing: 8,
                                  children: [
                                    for (final mode
                                        in DashboardBatchMode.values)
                                      ChoiceChip(
                                        label: Text(
                                          mode == DashboardBatchMode.completed
                                              ? mobileText(context, 'Completed')
                                              : mobileText(
                                                  context,
                                                  'Active tasks',
                                                ),
                                        ),
                                        selected: _mode == mode,
                                        onSelected:
                                            _busy ||
                                                (mode ==
                                                        DashboardBatchMode
                                                            .active &&
                                                    !canInterrupt)
                                            ? null
                                            : (_) => setState(() {
                                                _mode = mode;
                                                _selected.clear();
                                                _feedback = null;
                                              }),
                                      ),
                                  ],
                                ),
                              ),
                              Padding(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 12,
                                ),
                                child: TextField(
                                  controller: _query,
                                  readOnly: _busy,
                                  onChanged: (_) => setState(() {}),
                                  textInputAction: TextInputAction.search,
                                  decoration: InputDecoration(
                                    hintText: mobileText(
                                      context,
                                      'Filter agents and workspaces',
                                    ),
                                    prefixIcon: const Icon(Icons.search),
                                    suffixIcon: _query.text.isEmpty
                                        ? null
                                        : IconButton(
                                            tooltip: mobileText(
                                              context,
                                              'Clear agent filter',
                                            ),
                                            onPressed: _busy
                                                ? null
                                                : () => setState(_query.clear),
                                            icon: const Icon(Icons.clear),
                                          ),
                                  ),
                                ),
                              ),
                              Padding(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 12,
                                ),
                                child: Wrap(
                                  alignment: WrapAlignment.spaceBetween,
                                  crossAxisAlignment: WrapCrossAlignment.center,
                                  children: [
                                    Text(
                                      mobileText(
                                        context,
                                        '{count} eligible · {selected} selected',
                                        {
                                          'count': visible.length,
                                          'selected': selectedCount,
                                        },
                                      ),
                                    ),
                                    TextButton(
                                      onPressed:
                                          _busy ||
                                              data == null ||
                                              selectedCount >=
                                                  dashboardBatchLimit ||
                                              visible.isEmpty
                                          ? null
                                          : () => _selectVisible(visible),
                                      child: const MobileText('Select visible'),
                                    ),
                                    TextButton(
                                      onPressed: _busy || selectedCount == 0
                                          ? null
                                          : () => setState(_selected.clear),
                                      child: const MobileText('Clear'),
                                    ),
                                  ],
                                ),
                              ),
                              if (hidden > 0 ||
                                  stale > 0 ||
                                  selectedCount >= dashboardBatchLimit)
                                Padding(
                                  padding: const EdgeInsets.symmetric(
                                    horizontal: 12,
                                  ),
                                  child: Text(
                                    [
                                      if (hidden > 0)
                                        mobileText(
                                          context,
                                          '{count} outside filter',
                                          {'count': hidden},
                                        ),
                                      if (stale > 0)
                                        mobileText(
                                          context,
                                          '{count} changed selections',
                                          {'count': stale},
                                        ),
                                      if (selectedCount >= dashboardBatchLimit)
                                        mobileText(
                                          context,
                                          'Maximum {count} selected',
                                          {'count': dashboardBatchLimit},
                                        ),
                                    ].join(' · '),
                                    style: Theme.of(context)
                                        .textTheme
                                        .bodySmall,
                                  ),
                                ),
                              if (_feedback != null)
                                Padding(
                                  padding: const EdgeInsets.fromLTRB(
                                    12,
                                    4,
                                    12,
                                    4,
                                  ),
                                  child: _feedback!,
                                ),
                              if (_busy) ...[
                                LinearProgressIndicator(
                                  value: _requested > 0
                                      ? _confirmed / _requested
                                      : null,
                                ),
                                Padding(
                                  padding: const EdgeInsets.symmetric(
                                    horizontal: 12,
                                  ),
                                  child: Text(
                                    mobileText(
                                      context,
                                      '{count} / {total} acknowledged',
                                      {
                                        'count': _confirmed,
                                        'total': _requested,
                                      },
                                    ),
                                  ),
                                ),
                              ] else if (snapshot.isLoading)
                                const LinearProgressIndicator(minHeight: 2),
                            ],
                          ),
                        ),
                        if (data == null || visible.isEmpty)
                          SliverToBoxAdapter(
                            child: Padding(
                              padding: const EdgeInsets.all(16),
                              child: Center(
                                child: Text(
                                  data == null
                                      ? (snapshot.hasError
                                            ? mobileText(
                                                context,
                                                'Could not load agents. Refresh to retry.',
                                              )
                                            : mobileText(
                                                context,
                                                'Loading agents…',
                                              ))
                                      : mobileText(
                                          context,
                                          'No eligible agents match',
                                        ),
                                ),
                              ),
                            ),
                          )
                        else
                          SliverList.builder(
                            itemCount: visible.length,
                            itemBuilder: (context, index) {
                              final entry = visible[index];
                              final selected = _selected[entry.identity];
                              final checked =
                                  selected != null &&
                                  matchesDashboardBatchObservation(
                                    selected,
                                    entry,
                                    _mode,
                                  );
                              return CheckboxListTile(
                                key: ValueKey(('batch-agent', entry.identity)),
                                value: checked,
                                onChanged:
                                    _busy ||
                                        (!checked &&
                                            selectedCount >=
                                                dashboardBatchLimit &&
                                            selected == null)
                                    ? null
                                    : (value) => _toggle(entry, value == true),
                                title: Text(
                                  '${entry.agentName} · ${entry.workspace.name}',
                                  maxLines: 2,
                                  overflow: TextOverflow.ellipsis,
                                ),
                                subtitle: Text(
                                  [
                                    entry.projectName,
                                    entry.presence.state,
                                    if (_mode == DashboardBatchMode.completed)
                                      widget.view.isUnread(entry)
                                          ? mobileText(context, 'Unread')
                                          : mobileText(context, 'Read'),
                                    if (widget.view.isHidden(entry))
                                      mobileText(context, 'Hidden'),
                                    if (selected != null && !checked)
                                      mobileText(
                                        context,
                                        'Run changed · select again',
                                      ),
                                    if (entry.goal.isNotEmpty) entry.goal,
                                  ].join(' · '),
                                  maxLines: 3,
                                  overflow: TextOverflow.ellipsis,
                                ),
                                controlAffinity:
                                    ListTileControlAffinity.leading,
                              );
                            },
                          ),
                        if (compact) SliverToBoxAdapter(child: footer),
                      ],
                    ),
                  ),
                  if (!compact) footer,
                ],
              );
            },
          ),
        ),
      ),
    );
  }
}
