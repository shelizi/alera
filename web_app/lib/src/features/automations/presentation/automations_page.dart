import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/automation_client.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/automations/application/host_automations.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The automations of a Host: run, pause, edit and add them.
class const AutomationsPage({super.key, required final String runtimeId})
    extends ConsumerStatefulWidget {
  @override
  ConsumerState<AutomationsPage> createState() => _AutomationsPageState();
}

class _AutomationsPageState extends ConsumerState<AutomationsPage> {
  static const _searchWidth = 260.0;
  static const _states = {
    'draft': 'Draft',
    'active': 'Active',
    'paused': 'Paused',
    'blocked': 'Blocked',
  };

  String _query = '';
  String? _state;
  bool _trashed = false;
  bool _opening = false;

  void _refresh() {
    if (mounted) ref.invalidate(hostAutomationsProvider);
  }

  bool _matches(MobileAutomation item) =>
      (_state == null || item.state == _state) &&
      '${item.name}\n${item.slug}\n${item.description}'.toLowerCase().contains(
        _query,
      );

  /// Loads what a dialog needs. A second click meanwhile opens nothing.
  Future<void> _open(Future<void> Function(MobileRuntimeClient) show) async {
    if (_opening) return;
    setState(() => _opening = true);
    try {
      await show(
        await ref.read(hostConnectionProvider(widget.runtimeId).future),
      );
    } on Object catch (error) {
      if (mounted) showError(context, error);
    } finally {
      if (mounted) setState(() => _opening = false);
    }
  }

  Future<void> _create() => _open((client) async {
    final options = await loadMobileAutomationEditorOptions(client);
    if (!mounted) return;
    final definition = await showMobileAutomationEditor(
      context,
      options: options,
    );
    if (definition == null) return;
    await MobileRuntimeAutomationRepository(client).upsert(definition);
    _refresh();
  });

  Future<void> _details(MobileAutomation automation) => _open((client) async {
    final repository = MobileRuntimeAutomationRepository(client);
    final detail = await repository.show(automation.id);
    if (!mounted) return;
    await showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (_) => MobileAutomationDetailSheet(
        detail: detail,
        repository: repository,
        client: client,
        onChanged: _refresh,
      ),
    );
  });

  @override
  Widget build(BuildContext context) {
    final automations = ref.watch(
      hostAutomationsProvider(widget.runtimeId, includeTrashed: _trashed),
    );
    return Material(
      color: AleraTokens.surface,
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          Container(
            height: AleraWebTokens.headerHeight,
            color: AleraTokens.surfaceVariant,
            padding: const EdgeInsets.only(
              left: AleraTokens.space16,
              right: AleraTokens.space6,
            ),
            child: Row(
              children: [
                Expanded(
                  child: Tr(
                    'Automations',
                    style: Theme.of(context).textTheme.titleSmall,
                  ),
                ),
                IconAction(
                  tooltip: 'Refresh',
                  icon: LucideIcons.refreshCw,
                  onPressed: _refresh,
                ),
              ],
            ),
          ),
          const Divider(height: 1, color: AleraTokens.borderSubtle),
          Padding(
            padding: const EdgeInsets.all(AleraTokens.space12),
            child: Wrap(
              spacing: AleraTokens.space8,
              runSpacing: AleraTokens.space8,
              crossAxisAlignment: .center,
              children: [
                SizedBox(
                  width: _searchWidth,
                  child: TextField(
                    decoration: InputDecoration(
                      hintText: context.tr('Search automations'),
                    ),
                    onChanged: (text) =>
                        setState(() => _query = text.trim().toLowerCase()),
                  ),
                ),
                for (final MapEntry(:key, :value) in _states.entries)
                  FilterChip(
                    label: Tr(value),
                    selected: _state == key,
                    onSelected: (only) =>
                        setState(() => _state = only ? key : null),
                  ),
                FilterChip(
                  label: const Tr('Include Trash'),
                  selected: _trashed,
                  onSelected: (trashed) => setState(() => _trashed = trashed),
                ),
                FilledButton.icon(
                  onPressed: automations.hasValue && !_opening
                      ? () => unawaited(_create())
                      : null,
                  icon: const Icon(LucideIcons.plus, size: AleraTokens.space16),
                  label: const Tr('New Automation'),
                ),
              ],
            ),
          ),
          const Divider(height: 1, color: AleraTokens.borderSubtle),
          Expanded(
            child: switch (automations) {
              AsyncValue(isLoading: false, error: final error?) =>
                AleraEmptyState(
                  icon: LucideIcons.calendarClock,
                  message: context.tr(errorText(error)),
                ),
              AsyncValue(value: final all?) => _list(all),
              _ => const Center(child: ManagementSpinner.indeterminate()),
            },
          ),
        ],
      ),
    );
  }

  Widget _list(List<MobileAutomation> all) {
    final shown = all.where(_matches).toList();
    if (shown.isEmpty) {
      return AleraEmptyState(
        icon: LucideIcons.calendarClock,
        message: all.isEmpty
            ? context.tr('No automations are saved on this Host.')
            : context.tr('No automations match.'),
      );
    }
    return ListView.separated(
      padding: const EdgeInsets.all(AleraTokens.space12),
      itemCount: shown.length,
      separatorBuilder: (_, _) => const SizedBox(height: AleraTokens.space8),
      itemBuilder: (context, index) => MobileAutomationCard(
        key: ValueKey(shown[index].id),
        clientFuture: ref.watch(
          hostConnectionProvider(widget.runtimeId).future,
        ),
        automation: shown[index],
        onChanged: _refresh,
        onOpen: () => unawaited(_details(shown[index])),
      ),
    );
  }
}
