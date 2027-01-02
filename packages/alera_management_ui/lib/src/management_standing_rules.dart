import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';
import 'management_rooms_controller.dart';

/// Narrower windows get the whole screen.
const _fullScreenBelow = 600.0;

String _oneLine(String text) => text.replaceAll(RegExp(r'\s+'), ' ').trim();

String _name(ManagementLeadRule rule) =>
    rule.topic.trim().isEmpty ? _oneLine(rule.text) : _oneLine(rule.topic);

/// The one line in the lead's settings that leads to the rules.
class ManagementStandingRulesRow extends StatelessWidget {
  const ManagementStandingRulesRow({
    super.key,
    required this.rooms,
    required this.onSource,
    required this.sourceBlocked,
  });
  final ManagementRoomsController rooms;

  /// Opens the message a rule comes from.
  final void Function(String message) onSource;

  /// Whether leaving the settings now would lose what was entered there.
  final bool Function() sourceBlocked;

  Future<void> _open(BuildContext context) async {
    final locale = managementLocale(context);
    final source = await showDialog<String>(
      context: context,
      useSafeArea: false,
      builder: (_) => ManagementLocaleScope(
        locale: locale,
        child: ManagementStandingRules(
          rooms: rooms,
          sourceBlocked: sourceBlocked,
        ),
      ),
    );
    if (source != null) onSource(source);
  }

  @override
  Widget build(BuildContext context) => ListTile(
    key: const Key('management-lead-rules'),
    contentPadding: EdgeInsets.zero,
    title: const ManagementText('Standing Rules'),
    trailing: Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        ManagementText(
          '{count} in Force',
          values: {'count': rooms.lead?.freshChat?.rules.length ?? 0},
        ),
        const Icon(Icons.chevron_right, size: 20),
      ],
    ),
    onTap: () => unawaited(_open(context)),
  );
}

/// All rules in force, one short row each. Removing one takes effect at once
/// and is no part of what the settings save.
class ManagementStandingRules extends StatefulWidget {
  const ManagementStandingRules({
    super.key,
    required this.rooms,
    required this.sourceBlocked,
  });
  final ManagementRoomsController rooms;
  final bool Function() sourceBlocked;

  @override
  State<ManagementStandingRules> createState() =>
      _ManagementStandingRulesState();
}

class _ManagementStandingRulesState extends State<ManagementStandingRules> {
  final _search = TextEditingController();
  String? _open;

  /// The name of the rule that was removed last.
  String? _disabled;
  String? _problem;

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  Future<void> _disable(ManagementLeadRule rule) async {
    final locale = managementLocale(context);
    final agreed = await showDialog<bool>(
      context: context,
      builder: (context) => ManagementLocaleScope(
        locale: locale,
        child: Builder(
          builder: (context) => AlertDialog(
            title: const ManagementText('Remove This Rule?'),
            content: ManagementText(
              'The lead stops following "{name}" at once. Cancelling the settings does not bring it back. To bring it back, tell the lead again.',
              values: {'name': _name(rule)},
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context, false),
                child: const ManagementText('Cancel'),
              ),
              FilledButton(
                key: const Key('management-lead-rule-off-confirm'),
                onPressed: () => Navigator.pop(context, true),
                child: const ManagementText('Remove'),
              ),
            ],
          ),
        ),
      ),
    );
    if (agreed != true || !mounted) return;
    setState(() {
      _problem = null;
      _disabled = null;
    });
    final done = await widget.rooms.setFreshChat('retireRule', rule.id);
    if (!mounted) return;
    setState(() {
      if (done) {
        _disabled = _name(rule);
        _open = null;
      } else {
        _problem =
            widget.rooms.error ?? 'The rule could not be removed. Try again.';
      }
    });
  }

  void _source(ManagementLeadRule rule) {
    if (widget.sourceBlocked()) {
      setState(
        () => _problem =
            'Save or cancel your changes before you open the message.',
      );
    } else {
      Navigator.pop(context, rule.sourceMessageId);
    }
  }

  @override
  Widget build(BuildContext context) {
    final narrow = MediaQuery.sizeOf(context).width < _fullScreenBelow;
    final header = Padding(
      padding: const EdgeInsets.fromLTRB(4, 4, 16, 0),
      child: Row(
        children: [
          IconButton(
            key: const Key('management-rules-back'),
            tooltip: managementText(context, 'Back'),
            onPressed: () => Navigator.pop(context),
            icon: const Icon(Icons.arrow_back),
          ),
          Expanded(
            child: Semantics(
              header: true,
              child: ManagementText(
                'Standing Rules',
                style: Theme.of(context).textTheme.titleMedium,
              ),
            ),
          ),
        ],
      ),
    );
    final page = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        header,
        Expanded(
          child: ListenableBuilder(
            listenable: widget.rooms,
            builder: (context, _) => _list(context),
          ),
        ),
      ],
    );
    return narrow
        ? Dialog.fullscreen(child: SafeArea(child: page))
        : Dialog(
            child: SizedBox(
              width: 720,
              height: MediaQuery.sizeOf(context).height * 0.85,
              child: page,
            ),
          );
  }

  Widget _list(BuildContext context) {
    final theme = Theme.of(context);
    final rules = widget.rooms.lead?.freshChat?.rules ?? const [];
    final wanted = _search.text.trim().toLowerCase();
    final shown = [
      for (final rule in rules)
        if ('${rule.topic}\n${rule.text}'.toLowerCase().contains(wanted)) rule,
    ];
    final small = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 8, 16, 4),
          child: TextField(
            key: const Key('management-rules-search'),
            controller: _search,
            onChanged: (_) => setState(() {}),
            decoration: InputDecoration(
              isDense: true,
              prefixIcon: const Icon(Icons.search, size: 18),
              hintText: managementText(context, 'Search Rules'),
            ),
          ),
        ),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 4),
          child: ManagementText(
            'Removing takes effect at once. Saving or cancelling the settings does not change it.',
            style: small,
          ),
        ),
        if (_disabled case final name?)
          Semantics(
            liveRegion: true,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16),
              child: ManagementText(
                'Removed "{name}".',
                values: {'name': name},
                style: small?.copyWith(color: theme.colorScheme.primary),
              ),
            ),
          ),
        if (_problem case final problem?)
          Semantics(
            liveRegion: true,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16),
              child: ManagementText(
                problem,
                style: small?.copyWith(color: theme.colorScheme.error),
              ),
            ),
          ),
        Expanded(
          child: shown.isEmpty
              ? Center(
                  child: ManagementText(
                    rules.isEmpty
                        ? 'The lead has recorded no rules yet.'
                        : 'No rule matches your search.',
                    style: small,
                  ),
                )
              : ListView.separated(
                  itemCount: shown.length,
                  separatorBuilder: (_, _) => const Divider(height: 1),
                  itemBuilder: (context, at) => _row(context, shown[at], small),
                ),
        ),
      ],
    );
  }

  Widget _row(BuildContext context, ManagementLeadRule rule, TextStyle? small) {
    final open = _open == rule.id;
    final date = rule.createdAt;
    return Column(
      key: ValueKey(rule.id),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Semantics(
          button: true,
          expanded: open,
          child: InkWell(
            key: Key('management-lead-rule-${rule.id}'),
            onTap: () => setState(() => _open = open ? null : rule.id),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 6),
              child: ConstrainedBox(
                constraints: const BoxConstraints(minHeight: 36),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisAlignment: MainAxisAlignment.center,
                  children: [
                    Text(
                      _name(rule),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                    if (!open && rule.topic.trim().isNotEmpty)
                      Text(
                        _oneLine(rule.text),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: small,
                      ),
                  ],
                ),
              ),
            ),
          ),
        ),
        if (open)
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                SelectableText(rule.text),
                const SizedBox(height: 4),
                Wrap(
                  spacing: 8,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    if (date != null)
                      Text(
                        MaterialLocalizations.of(context)
                            .formatShortDate(date.toLocal()),
                        style: small,
                      ),
                    if (rule.sourceMessageId.isNotEmpty)
                      TextButton(
                        key: Key('management-lead-rule-source-${rule.id}'),
                        onPressed: () => _source(rule),
                        child: const ManagementText('Source Message'),
                      ),
                    TextButton(
                      key: Key('management-lead-rule-off-${rule.id}'),
                      onPressed: widget.rooms.freshChatBusy
                          ? null
                          : () => unawaited(_disable(rule)),
                      child: const ManagementText('Remove'),
                    ),
                  ],
                ),
              ],
            ),
          ),
      ],
    );
  }
}
