import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/quotas/application/agent_quotas.dart';
import 'package:alera_web/src/features/quotas/domain/quota_reading.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

Color quotaColor(QuotaLevel level) => switch (level) {
  .unknown => AleraTokens.foregroundFaint,
  .failed || .low => AleraTokens.error,
  .middling => AleraTokens.warning,
  .plenty => AleraTokens.success,
};

class const QuotaIcon(
  final String provider, {
  super.key,
  final double size = AleraTokens.space16,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      const {'kimi', 'minimax', 'zai'}.contains(provider)
      ? SvgPicture.asset(
          'assets/agents/$provider.svg',
          package: 'alera_mobile',
          width: size,
          height: size,
        )
      : AgentIdentityIcon(
          agentType: provider,
          size: size,
          showTooltip: false,
          assetPackage: 'alera_mobile',
        );
}

/// Everything known about the quotas, opened from the status bar.
class const QuotaCard({
  super.key,
  required final String runtimeId,

  /// Only this account, or null for all of them with their pins.
  final String? only,
}) extends StatelessWidget {
  static const _width = 380.0;
  static const _maxHeight = 480.0;

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: const BoxConstraints(maxWidth: _width, maxHeight: _maxHeight),
    child: QuotaList(runtimeId: runtimeId, only: only),
  );
}

/// The accounts with their quotas, below each other.
class const QuotaList({
  super.key,
  required final String runtimeId,

  /// Only this account, or null for all of them.
  final String? only,

  /// Whether they fill a page of a phone, which has no status bar to pin them
  /// to, and not a card.
  final bool page = false,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<QuotaList> createState() => _QuotaListState();
}

class _QuotaListState extends ConsumerState<QuotaList> {
  Timer? _relativeTimeTimer;

  @override
  void initState() {
    super.initState();
    _relativeTimeTimer = Timer.periodic(const Duration(seconds: 1), (_) {
      if (mounted) setState(() {});
    });
  }

  @override
  void dispose() {
    _relativeTimeTimer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final runtimeId = widget.runtimeId;
    final only = widget.only;
    final page = widget.page;
    final quotas = ref.watch(agentQuotasProvider(runtimeId));
    final all = quotas.value ?? const <QuotaSnapshot>[];
    final shown = [
      for (final snapshot in all)
        if (only == null || quotaKey(snapshot) == only) snapshot,
    ];
    final unpinned = ref.watch(
      workbenchLayoutControllerProvider.select(
        (layout) => layout.unpinnedQuotas,
      ),
    );
    // One account asked for by name is shown whatever its state.
    final unset = [
      for (final snapshot in shown)
        if (only == null && snapshot.isUnset) snapshot,
    ];
    final cards = [
      for (final snapshot in shown)
        if (!unset.contains(snapshot)) snapshot,
    ];
    return ListView.separated(
      shrinkWrap: !page,
      padding: EdgeInsets.all(page ? AleraTokens.space16 : AleraTokens.space12),
      itemCount: shown.isEmpty ? 1 : cards.length + (unset.isEmpty ? 0 : 1),
      separatorBuilder: (_, _) =>
          const Divider(color: AleraTokens.borderSubtle),
      itemBuilder: (_, index) {
        if (shown.isEmpty) {
          return Tr(
            quotas.isLoading
                ? 'Refreshing quotas'
                : quotas.hasError
                ? 'Quota refresh failed'
                : page && quotas.value == null
                ? 'Update Alera on the computer to use this here.'
                : 'No quota data',
          );
        }
        if (index == cards.length) return _UnsetProviders(unset);
        final key = quotaKey(cards[index]);
        return _Account(
          runtimeId: runtimeId,
          snapshot: cards[index],
          account: quotaAccountLabel(cards[index], all),
          busy: quotas.isLoading,
          pinned: only != null || page ? null : !unpinned.contains(key),
          page: page,
        );
      },
    );
  }
}

/// The providers that were never set up on the Host, folded into one entry.
class const _UnsetProviders(final List<QuotaSnapshot> unset)
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final muted = Theme.of(context).textTheme.bodySmall
        ?.copyWith(color: AleraTokens.foregroundMuted);
    return ExpansionTile(
      title: Text(
        context.tr('Other providers: {count}', {
          'count': unsetProviderCount(unset),
        }),
        style: Theme.of(context).textTheme.titleSmall,
      ),
      shape: const Border(),
      collapsedShape: const Border(),
      tilePadding: EdgeInsets.zero,
      expandedCrossAxisAlignment: .stretch,
      children: [
        for (final snapshot in unset)
          Padding(
            padding: const EdgeInsets.only(bottom: AleraTokens.space8),
            child: Row(
              crossAxisAlignment: .start,
              spacing: AleraTokens.space8,
              children: [
                QuotaIcon(snapshot.provider),
                Expanded(
                  child: Column(
                    crossAxisAlignment: .start,
                    children: [
                      Text(
                        quotaProviderLabels[snapshot.provider] ??
                            snapshot.provider,
                      ),
                      Tr(snapshot.error ?? 'Not set up', style: muted),
                    ],
                  ),
                ),
              ],
            ),
          ),
      ],
    );
  }
}

class const _Account({
  required final String runtimeId,
  required final QuotaSnapshot snapshot,
  required final String? account,
  required final bool busy,

  /// Null where pins are not offered.
  required final bool? pinned,
  required final bool page,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<_Account> createState() => _AccountState();
}

class _AccountState extends ConsumerState<_Account> {
  bool _busy = false;

  AgentQuotas get _quotas =>
      ref.read(agentQuotasProvider(widget.runtimeId).notifier);

  Future<void> _run(Future<void> Function() change) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await change();
    } on Object catch (error) {
      if (mounted) showError(context, error);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _useReset(CodexResetCredits credits) async {
    final confirmed = await confirmAction(
      context,
      title: 'Use a Codex Reset?',
      message: 'This spends one reset now and cannot be undone.',
      action: 'Use Reset',
    );
    if (confirmed && mounted) {
      await _run(() => _quotas.useCodexReset(credits.offerRevision));
    }
  }

  @override
  Widget build(BuildContext context) {
    final _Account(:snapshot, :account, :pinned) = widget;
    final text = Theme.of(context).textTheme;
    final muted = text.bodySmall?.copyWith(color: AleraTokens.foregroundMuted);
    final name = quotaProviderLabels[snapshot.provider] ?? snapshot.provider;
    final updatedAt = _quotaUpdatedAtLabel(
      context,
      snapshot,
      DateTime.now().toUtc(),
    );
    final state = switch (snapshot.status) {
      'error' => 'Error',
      'unavailable' => 'Unavailable',
      'stale' => 'Stale',
      _ when snapshot.dataQuality == 'estimated' => 'Estimated',
      _ => 'Live',
    };
    final readings = quotaReadings(snapshot);
    final credits = snapshot.rateLimitResetCredits;
    return Column(
      crossAxisAlignment: .stretch,
      spacing: AleraTokens.space6,
      children: [
        Row(
          spacing: AleraTokens.space8,
          children: [
            QuotaIcon(snapshot.provider),
            Expanded(
              child: Text(
                account == null
                    ? name
                    : '$name - ${quotaAccountText(context, account)}',
                overflow: .ellipsis,
                style: text.titleSmall,
              ),
            ),
            Tr(
              state,
              style: text.labelSmall?.copyWith(
                color: switch (state) {
                  'Live' => AleraTokens.success,
                  'Error' || 'Unavailable' => AleraTokens.error,
                  _ => AleraTokens.foregroundMuted,
                },
              ),
            ),
            IconAction(
              tooltip: 'Refresh',
              icon: LucideIcons.refreshCw,
              size: widget.page
                  ? AleraWebTokens.phoneButtonSize
                  : AleraTokens.space24,
              iconSize: AleraWebTokens.iconMd,
              onPressed: _busy || widget.busy
                  ? null
                  : () =>
                        unawaited(_run(() => _quotas.refreshAccount(snapshot))),
            ),
            if (pinned != null)
              IconAction(
                tooltip: pinned
                    ? 'Remove From Status Bar'
                    : 'Show in Status Bar',
                icon: pinned ? LucideIcons.pin : LucideIcons.pinOff,
                size: AleraTokens.space24,
                iconSize: AleraWebTokens.iconMd,
                onPressed: () => ref
                    .read(workbenchLayoutControllerProvider.notifier)
                    .pinQuota(quotaKey(snapshot), pinned: !pinned),
              ),
          ],
        ),
        if (updatedAt != null) Text(updatedAt, style: muted),
        if (snapshot.error case final error?) Tr(error, style: muted),
        if (readings.isEmpty && snapshot.error == null)
          Tr('No quota data', style: muted),
        for (final reading in readings) _reading(reading, muted),
        QuotaForecastSection(
          key: ValueKey('forecast:${quotaKey(snapshot)}'),
          snapshot: snapshot,
          translate: context.tr,
          loadHistory: (forecast) => _quotas.history(snapshot, forecast),
        ),
        if (credits != null && credits.availableCount > 0)
          Row(
            children: [
              Expanded(
                child: Tr(
                  'Resets available: {count}',
                  values: {'count': credits.availableCount},
                  style: muted,
                ),
              ),
              TextButton(
                onPressed: _busy || !credits.canConsume
                    ? null
                    : () => unawaited(_useReset(credits)),
                child: const Tr('Use Reset'),
              ),
            ],
          ),
      ],
    );
  }

  Widget _reading(QuotaReading reading, TextStyle? muted) {
    final color = quotaColor(quotaLevel(widget.snapshot, reading.remaining));
    final reset = switch (reading.resetsAt) {
      final at? => switch (timeUntil(at, DateTime.now())) {
        final left? => context.tr('Resets in {time}', {'time': left}),
        null => null,
      },
      null => reading.resetDescription,
    };
    return Column(
      crossAxisAlignment: .stretch,
      spacing: AleraTokens.space2,
      children: [
        Row(
          spacing: AleraTokens.space8,
          children: [
            Expanded(child: Tr(reading.label, overflow: .ellipsis)),
            Text(
              context.tr('{value} left', {'value': reading.value}),
              style: AleraTokens.monoStyle.copyWith(color: color),
            ),
          ],
        ),
        if (reading.remaining case final remaining?)
          LinearProgressIndicator(
            value: remaining / 100,
            color: color,
            backgroundColor: AleraTokens.border,
            borderRadius: .circular(AleraTokens.space2),
          ),
        if (reset != null) Text(reset, style: muted),
      ],
    );
  }
}

String? _quotaUpdatedAtLabel(
  BuildContext context,
  QuotaSnapshot snapshot,
  DateTime now,
) {
  if (snapshot.status != 'ok' && snapshot.status != 'stale') return null;
  if (snapshot.updatedAt.millisecondsSinceEpoch <= 0) return null;

  final elapsed = now.toUtc().difference(snapshot.updatedAt.toUtc());
  final seconds = elapsed.inSeconds < 1 ? 1 : elapsed.inSeconds;
  if (seconds < 60) {
    return context.tr(
      seconds == 1 ? 'Updated 1 second ago' : 'Updated {seconds} seconds ago',
      {'seconds': '$seconds'},
    );
  }
  final minutes = seconds ~/ 60;
  if (minutes < 60) {
    return context.tr(
      minutes == 1 ? 'Updated 1 minute ago' : 'Updated {minutes} minutes ago',
      {'minutes': '$minutes'},
    );
  }
  final hours = seconds ~/ 3600;
  return context.tr(
    hours == 1 ? 'Updated 1 hour ago' : 'Updated {hours} hours ago',
    {'hours': '$hours'},
  );
}

/// An account is named by the user or the provider (OpenCode's Go and Zen), so
/// only the name this app gives is translated.
String quotaAccountText(BuildContext context, String account) =>
    account == 'Default' ? context.tr(account) : account;
