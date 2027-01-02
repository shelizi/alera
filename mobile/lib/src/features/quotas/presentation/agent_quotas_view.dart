import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/quotas/application/agent_quota_controller.dart';
import 'package:alera_mobile/src/features/quotas/domain/quota_settings.dart';
import 'package:alera_mobile/src/features/quotas/domain/quota_snapshot.dart';
import 'package:alera_mobile/src/features/quotas/presentation/agent_quota_provider_icon.dart';
import 'package:alera_mobile/src/features/quotas/presentation/quota_forecast_section.dart';
import 'package:alera_mobile/src/features/quotas/presentation/quota_display_labels.dart';
import 'package:alera_mobile/src/features/quotas/presentation/quota_ordering.dart';
import 'package:alera_mobile/src/features/quotas/presentation/quota_status_pill.dart';
import 'package:alera_mobile/src/features/quotas/presentation/unset_quota_providers.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/settings/application/host_settings_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The quota cards of one host, shared by the full screen and the workspace
/// side panel. [dense] fits a meter on one line and leaves out what the panel
/// bar already says.
class const AgentQuotasView({
  super.key,
  required final String hostId,
  final bool dense = false,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final hostId = this.hostId;
    final dense = this.dense;
    final quotas = ref.watch(agentQuotaControllerProvider(hostId));
    final settings = ref.watch(hostSettingsControllerProvider(hostId)).value;
    final quotaValue = quotas.value;
    if (quotaValue != null) {
      return _QuotaList(
        hostId: hostId,
        state: quotaValue,
        settings: settings?.agentQuotas,
        dense: dense,
        onRefresh: ref
            .read(agentQuotaControllerProvider(hostId).notifier)
            .refresh,
      );
    }
    return quotas.hasError
        ? _QuotaError(error: quotas.error!, hostId: hostId)
        : const Center(child: CircularProgressIndicator());
  }
}

class const _QuotaList({
  required final String hostId,
  required final QuotaSnapshotState state,
  required final QuotaSettings? settings,
  required final bool dense,
  required final Future<void> Function() onRefresh,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<_QuotaList> createState() => _QuotaListState();
}

class _QuotaListState extends ConsumerState<_QuotaList> {
  Timer? _relativeTimeTimer;
  var _tickerEnabled = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final tickerEnabled = TickerMode.valuesOf(context).enabled;
    if (tickerEnabled == _tickerEnabled &&
        (_relativeTimeTimer != null) == tickerEnabled) {
      return;
    }
    _tickerEnabled = tickerEnabled;
    _relativeTimeTimer?.cancel();
    _relativeTimeTimer = tickerEnabled
        ? Timer.periodic(const Duration(seconds: 1), (_) {
            if (mounted && _tickerEnabled) setState(() {});
          })
        : null;
  }

  @override
  void dispose() {
    _relativeTimeTimer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final state = widget.state;
    final hostId = widget.hostId;
    final settings = widget.settings;
    final dense = widget.dense;
    final onRefresh = widget.onRefresh;
    final all = sortedQuotaSnapshots(state.snapshots, settings: settings);
    final snapshots = [
      for (final snapshot in all)
        if (!snapshot.isUnset) snapshot,
    ];
    final unset = [
      for (final snapshot in all)
        if (snapshot.isUnset) snapshot,
    ];
    return RefreshIndicator(
      onRefresh: onRefresh,
      child: ListView(
        physics: const AlwaysScrollableScrollPhysics(),
        padding: dense
            ? const EdgeInsets.all(AleraTokens.space8)
            : AleraTokens.pagePadding,
        children: <Widget>[
          if (!dense) ...<Widget>[
            Text(
              mobileText(context, 'Updated {time}', {
                'time': quotaRelativeTime(context, state.fetchedAt),
              }),
              style: Theme.of(context).textTheme.bodySmall
                  ?.copyWith(color: AleraTokens.foregroundMuted),
            ),
            const SizedBox(height: AleraTokens.spaceMd),
          ],
          if (all.isEmpty)
            const _EmptyQuotas()
          else
            for (final snapshot in snapshots) ...<Widget>[
              _QuotaCard(hostId: hostId, snapshot: snapshot, dense: dense),
              SizedBox(
                height: dense ? AleraTokens.space8 : AleraTokens.spaceMd,
              ),
            ],
          if (unset.isNotEmpty) UnsetQuotaProviders(unset: unset),
        ],
      ),
    );
  }
}

class const _QuotaCard({
  required final String hostId,
  required final QuotaSnapshot snapshot,
  required final bool dense,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<_QuotaCard> createState() => _QuotaCardState();
}

class _QuotaCardState extends ConsumerState<_QuotaCard> {
  var _tryingTui = false;
  var _usingReset = false;
  var _refreshing = false;
  Timer? _expiryTimer;

  @override
  void initState() {
    super.initState();
    _scheduleExpiryRefresh();
  }

  @override
  void didUpdateWidget(covariant _QuotaCard oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.snapshot.rateLimitResetCredits?.nextExpiresAt !=
        widget.snapshot.rateLimitResetCredits?.nextExpiresAt) {
      _scheduleExpiryRefresh();
    }
  }

  @override
  void dispose() {
    _expiryTimer?.cancel();
    super.dispose();
  }

  void _scheduleExpiryRefresh() {
    _expiryTimer?.cancel();
    final expiry = widget.snapshot.rateLimitResetCredits?.nextExpiresAt;
    if (expiry == null) return;
    final remaining = expiry.difference(DateTime.now().toUtc());
    if (remaining <= Duration.zero) return;
    final interval = remaining > const Duration(days: 1)
        ? const Duration(hours: 1)
        : const Duration(minutes: 1);
    _expiryTimer = Timer(interval, () {
      if (!mounted) return;
      setState(() {});
      _scheduleExpiryRefresh();
    });
  }

  Future<void> _refreshAccount() async {
    if (_refreshing) return;
    setState(() => _refreshing = true);
    try {
      await ref
          .read(agentQuotaControllerProvider(widget.hostId).notifier)
          .refreshAccount(widget.snapshot);
    } on Object catch (error) {
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: MobileText(
            'Quota refresh failed: {error}',
            values: {'error': error},
          ),
        ),
      );
    } finally {
      if (mounted) setState(() => _refreshing = false);
    }
  }

  Future<void> _useCodexReset() async {
    final credits = widget.snapshot.rateLimitResetCredits;
    if (_usingReset || credits == null || !credits.canConsume) return;
    final confirmed =
        await showDialog<bool>(
          context: context,
          builder: (context) => AlertDialog(
            title: const MobileText('Use Codex Reset'),
            content: const MobileText(
              'Use one Codex rate-limit reset credit? Alera will re-check the active account and offer before applying it.',
            ),
            actions: <Widget>[
              TextButton(
                onPressed: () => Navigator.of(context).pop(false),
                child: const MobileText('Cancel'),
              ),
              FilledButton(
                onPressed: () => Navigator.of(context).pop(true),
                child: const MobileText('Use Reset'),
              ),
            ],
          ),
        ) ??
        false;
    if (!confirmed || !mounted) return;
    setState(() => _usingReset = true);
    try {
      final result = await ref
          .read(agentQuotaControllerProvider(widget.hostId).notifier)
          .consumeCodexResetCredit(widget.snapshot);
      if (!mounted) return;
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: MobileText(_codexResetMessage(result))));
    } on Object catch (error) {
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: MobileText(
            'Codex reset failed: {error}',
            values: {'error': error},
          ),
        ),
      );
    } finally {
      if (mounted) setState(() => _usingReset = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final snapshot = widget.snapshot;
    final dense = widget.dense;
    final meters = sortedQuotaMeters(snapshot);
    final connection = ref.watch(
      hostConnectionControllerProvider(widget.hostId),
    );
    final supportsClaudeTui =
        connection.asData?.value.supportsAgentQuotaClaudeTui ?? false;
    final supportsCodexResets =
        connection.asData?.value.supportsCodexResetCredits ?? false;
    final showTryTui =
        supportsClaudeTui &&
        snapshot.provider == 'claude' &&
        snapshot.status != 'ok';
    final resetCredits = snapshot.provider == 'codex'
        ? snapshot.rateLimitResetCredits
        : null;
    final updatedAt = quotaUpdatedAtLabel(
      context,
      snapshot,
      DateTime.now().toUtc(),
    );
    return Card(
      child: Padding(
        // The refresh button brings its own space at the top and the right.
        padding: dense
            ? const EdgeInsets.fromLTRB(
                AleraTokens.space12,
                0,
                0,
                AleraTokens.space4,
              )
            : AleraTokens.contentPadding,
        child: Column(
          crossAxisAlignment: .stretch,
          children: <Widget>[
            Row(
              children: <Widget>[
                AgentQuotaProviderIcon(
                  provider: snapshot.provider,
                  size: dense ? AleraTokens.space20 : 22,
                ),
                SizedBox(
                  width: dense ? AleraTokens.space8 : AleraTokens.spaceMd,
                ),
                // The pill sits below the name so that it takes none of its
                // width.
                Expanded(
                  child: Column(
                    crossAxisAlignment: .start,
                    children: <Widget>[
                      Text(
                        quotaSnapshotTitle(
                          provider: snapshot.provider,
                          accountId: snapshot.accountId,
                          displayName: snapshot.displayName,
                        ),
                        style: dense
                            ? Theme.of(context).textTheme.titleSmall
                            : Theme.of(context).textTheme.titleMedium,
                        maxLines: 2,
                        overflow: .ellipsis,
                      ),
                      if (!dense || snapshot.status != 'ok') ...<Widget>[
                        const SizedBox(height: AleraTokens.space4),
                        QuotaStatusPill(status: snapshot.status),
                      ],
                    ],
                  ),
                ),
                IconButton(
                  tooltip: mobileText(context, 'Refresh {name} quota', {
                    'name': snapshot.displayName,
                  }),
                  onPressed: _refreshing ? null : _refreshAccount,
                  icon: _refreshing
                      ? const SizedBox(
                          width: AleraTokens.spaceLg,
                          height: AleraTokens.spaceLg,
                          child: CircularProgressIndicator(strokeWidth: 2),
                        )
                      : const Icon(Icons.refresh),
                ),
              ],
            ),
            if (updatedAt != null)
              Padding(
                padding: dense
                    ? const EdgeInsets.only(
                        right: AleraTokens.space12,
                        bottom: AleraTokens.space8,
                      )
                    : const EdgeInsets.only(top: AleraTokens.space4),
                child: Text(
                  updatedAt,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.bodySmall
                      ?.copyWith(color: AleraTokens.foregroundMuted),
                ),
              ),
            if (dense)
              for (final meter in meters)
                Padding(
                  padding: const EdgeInsets.only(
                    right: AleraTokens.space12,
                    bottom: AleraTokens.space8,
                  ),
                  child: _DenseQuotaMeterRow(
                    provider: snapshot.provider,
                    meter: meter,
                  ),
                )
            else if (meters.isNotEmpty) ...<Widget>[
              const SizedBox(height: AleraTokens.spaceLg),
              for (final meter in meters) ...<Widget>[
                _QuotaMeterRow(provider: snapshot.provider, meter: meter),
                const SizedBox(height: AleraTokens.spaceMd),
              ],
            ],
            Padding(
              padding: dense
                  ? const EdgeInsets.only(right: AleraTokens.space12)
                  : EdgeInsets.zero,
              child: QuotaForecastSection(
                key: ValueKey<String>(
                  'forecast:${snapshot.provider}:${snapshot.accountId}',
                ),
                snapshot: snapshot,
                translate: (source, [values = const <String, Object?>{}]) =>
                    mobileText(context, source, values),
                loadHistory: (forecast) async {
                  final client = await ref.read(
                    hostConnectionControllerProvider(widget.hostId).future,
                  );
                  return client.fetchAgentQuotaHistory(
                    provider: snapshot.provider,
                    accountId: snapshot.accountId,
                    periodLabel: forecast.periodLabel,
                  );
                },
              ),
            ),
            if (snapshot.error case final error?)
              Padding(
                padding: dense
                    ? const EdgeInsets.only(
                        right: AleraTokens.space12,
                        bottom: AleraTokens.space8,
                      )
                    : EdgeInsets.zero,
                child: Text(
                  normalizeQuotaText(error),
                  style: Theme.of(context).textTheme.bodySmall?.copyWith(
                    color: snapshot.status == 'stale'
                        ? AleraTokens.warning
                        : AleraTokens.error,
                  ),
                ),
              ),
            if (resetCredits case final credits?) ...<Widget>[
              if (!dense) const SizedBox(height: AleraTokens.spaceMd),
              Row(
                children: <Widget>[
                  Expanded(
                    child: Column(
                      crossAxisAlignment: .start,
                      children: <Widget>[
                        Text(
                          mobileText(
                            context,
                            credits.availableCount == 1
                                ? '{count} Rate-Limit Reset Available'
                                : '{count} Rate-Limit Resets Available',
                            {'count': credits.availableCount},
                          ),
                          style: Theme.of(context).textTheme.labelLarge,
                        ),
                        if (_codexResetExpiryText(
                              context,
                              credits.nextExpiresAt,
                            )
                            case final expiry?)
                          Text(
                            expiry,
                            style: Theme.of(context).textTheme.bodySmall
                                ?.copyWith(color: AleraTokens.foregroundMuted),
                          ),
                      ],
                    ),
                  ),
                  if (credits.availableCount > 0)
                    TextButton(
                      onPressed:
                          supportsCodexResets &&
                              credits.canConsume &&
                              !_usingReset
                          ? _useCodexReset
                          : null,
                      child: MobileText(
                        _usingReset ? 'Applying...' : 'Use Reset',
                      ),
                    ),
                ],
              ),
            ],
            if (showTryTui) ...<Widget>[
              if (!dense) const SizedBox(height: AleraTokens.spaceMd),
              Align(
                alignment: Alignment.centerLeft,
                child: TextButton(
                  onPressed: _tryingTui
                      ? null
                      : () async {
                          setState(() => _tryingTui = true);
                          try {
                            await ref
                                .read(
                                  agentQuotaControllerProvider(widget.hostId)
                                      .notifier,
                                )
                                .tryClaudeWithTui(snapshot);
                          } finally {
                            if (mounted) {
                              setState(() => _tryingTui = false);
                            }
                          }
                        },
                  child: Text(
                    _tryingTui ? 'Trying with TUI...' : 'Try With TUI',
                  ),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

String _codexResetMessage(CodexResetConsumeResult result) {
  if (result.status == 'rejected') {
    return result.reason == 'offerChanged'
        ? 'Codex reset offer changed. Review the updated credits.'
        : 'No Codex reset credit is available.';
  }
  return switch (result.outcome) {
    'reset' => 'Codex rate limit reset applied.',
    'nothingToReset' => 'Codex has no active rate limit to reset.',
    'noCredit' => 'No Codex reset credit is available.',
    'alreadyRedeemed' => 'This Codex reset was already applied.',
    _ => 'Codex reset result was unavailable.',
  };
}

String? _codexResetExpiryText(BuildContext context, DateTime? expiry) {
  if (expiry == null) return null;
  final remaining = expiry.difference(DateTime.now().toUtc());
  if (remaining <= Duration.zero) {
    return mobileText(context, 'Next reset expired');
  }
  if (remaining.inDays > 0) {
    return mobileText(context, 'Next reset expires in {days}d {hours}h', {
      'days': remaining.inDays,
      'hours': remaining.inHours % 24,
    });
  }
  if (remaining.inHours > 0) {
    return mobileText(context, 'Next reset expires in {hours}h {minutes}m', {
      'hours': remaining.inHours,
      'minutes': remaining.inMinutes % 60,
    });
  }
  return mobileText(context, 'Next reset expires in {minutes}m', {
    'minutes': remaining.inMinutes.clamp(1, 59),
  });
}

class const _QuotaMeterRow({
  required final String provider,
  required final QuotaMeter meter,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final remaining = meter.remainingPercent;
    final color = _meterColor(remaining);
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        Row(
          children: <Widget>[
            Expanded(
              child: Text(quotaMeterDisplayLabel(provider, meter.label)),
            ),
            Text(
              meter.displayValue ??
                  mobileText(context, '{percent}% Remaining', {
                    'percent': remaining.toStringAsFixed(0),
                  }),
            ),
          ],
        ),
        const SizedBox(height: AleraTokens.spaceSm),
        if (meter.displayValue == null)
          ClipRRect(
            borderRadius: BorderRadius.circular(AleraTokens.radiusSm),
            child: LinearProgressIndicator(
              value: remaining / 100,
              minHeight: AleraTokens.spaceSm,
              color: color,
              backgroundColor: AleraTokens.surfaceVariant,
            ),
          ),
        if (_resetLabel(context, meter) case final label?) ...<Widget>[
          const SizedBox(height: AleraTokens.spaceXs),
          Text(
            label,
            textAlign: .right,
            style: Theme.of(context).textTheme.bodySmall
                ?.copyWith(color: AleraTokens.foregroundMuted),
          ),
        ],
      ],
    );
  }
}

/// Name, reset time and what is left on one line, with a thin bar below.
class const _DenseQuotaMeterRow({
  required final String provider,
  required final QuotaMeter meter,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final remaining = meter.remainingPercent;
    final value = meter.displayValue;
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        Row(
          children: <Widget>[
            Expanded(
              // Large text or a long name moves the reset time below it.
              child: Wrap(
                spacing: AleraTokens.space8,
                crossAxisAlignment: .center,
                children: <Widget>[
                  Text(
                    quotaMeterDisplayLabel(provider, meter.label),
                    style: text.bodyMedium,
                  ),
                  if (_resetLabel(context, meter) case final label?)
                    Text(
                      label,
                      style: text.bodySmall?.copyWith(
                        color: AleraTokens.foregroundMuted,
                      ),
                    ),
                ],
              ),
            ),
            const SizedBox(width: AleraTokens.space8),
            Text(
              value ?? '${remaining.toStringAsFixed(0)}%',
              semanticsLabel:
                  value ??
                  mobileText(context, '{percent}% Remaining', {
                    'percent': remaining.toStringAsFixed(0),
                  }),
              style: text.labelLarge?.copyWith(
                color: value == null ? _meterColor(remaining) : null,
              ),
            ),
          ],
        ),
        if (value == null) ...<Widget>[
          const SizedBox(height: AleraTokens.space4),
          ClipRRect(
            borderRadius: BorderRadius.circular(AleraTokens.radiusSm),
            child: LinearProgressIndicator(
              value: remaining / 100,
              minHeight: AleraTokens.space4,
              color: _meterColor(remaining),
              backgroundColor: AleraTokens.border,
            ),
          ),
        ],
      ],
    );
  }
}

Color _meterColor(double remaining) => remaining <= 10
    ? AleraTokens.error
    : remaining <= 25
    ? AleraTokens.warning
    : AleraTokens.success;

class const _EmptyQuotas() extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return const Card(
      child: Padding(
        padding: AleraTokens.contentPadding,
        child: MobileText('No quota providers are enabled.'),
      ),
    );
  }
}

class const _QuotaError({
  required final Object error,
  required final String hostId,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    return Center(
      child: Padding(
        padding: AleraTokens.contentPadding,
        child: Column(
          mainAxisSize: .min,
          children: <Widget>[
            MobileText(error.toString(), textAlign: .center),
            const SizedBox(height: AleraTokens.spaceLg),
            FilledButton(
              onPressed: ref
                  .read(agentQuotaControllerProvider(hostId).notifier)
                  .refresh,
              child: const MobileText('Try Again'),
            ),
          ],
        ),
      ),
    );
  }
}

String? quotaUpdatedAtLabel(
  BuildContext context,
  QuotaSnapshot snapshot,
  DateTime now,
) {
  if (snapshot.status != 'ok' && snapshot.status != 'stale') return null;
  if (snapshot.updatedAt.millisecondsSinceEpoch <= 0) return null;
  return mobileText(context, 'Updated {time}', {
    'time': quotaRelativeTime(context, snapshot.updatedAt, now: now),
  });
}

String? _resetLabel(BuildContext context, QuotaMeter meter) {
  final reset = meter.resetsAt;
  if (reset == null) return meter.resetDescription;
  final remaining = reset.difference(DateTime.now().toUtc());
  if (remaining.isNegative) return mobileText(context, 'Reset due');
  final days = remaining.inDays;
  final hours = remaining.inHours.remainder(24);
  final minutes = remaining.inMinutes.remainder(60);
  return mobileText(
    context,
    days > 0
        ? 'Resets in {days}d {hours}h {minutes}m'
        : 'Resets in {hours}h {minutes}m',
    {'days': days, 'hours': hours, 'minutes': minutes},
  );
}

String quotaRelativeTime(
  BuildContext context,
  DateTime value, {
  DateTime? now,
}) {
  final difference = (now ?? DateTime.now().toUtc()).difference(value.toUtc());
  final seconds = difference.inSeconds < 1 ? 1 : difference.inSeconds;
  if (seconds < 60) {
    return mobileText(context, '{seconds}s Ago', {'seconds': seconds});
  }
  final minutes = seconds ~/ 60;
  if (minutes < 60) {
    return mobileText(context, '{minutes}m Ago', {'minutes': minutes});
  }
  return mobileText(context, '{hours}h Ago', {'hours': seconds ~/ 3600});
}
