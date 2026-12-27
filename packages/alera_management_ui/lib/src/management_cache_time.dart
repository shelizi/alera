import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_turn_status.dart';

/// How long a conversation stays in the prompt cache, and its size. It counts
/// on by itself, so nothing around it is drawn again.
class ManagementCacheTime extends StatefulWidget {
  const ManagementCacheTime({
    super.key,
    required this.cache,
    this.sized = true,
    this.onTap,
  });
  final ManagementCache cache;

  /// Whether the size of the conversation shows as well.
  final bool sized;

  /// Opens the settings.
  final VoidCallback? onTap;

  @override
  State<ManagementCacheTime> createState() => _ManagementCacheTimeState();
}

class _ManagementCacheTimeState extends State<ManagementCacheTime> {
  Timer? _next;

  Duration? get _left => widget.cache.expiresAt?.difference(DateTime.now());

  @override
  void initState() {
    super.initState();
    _wait();
  }

  @override
  void didUpdateWidget(ManagementCacheTime old) {
    super.didUpdateWidget(old);
    if (old.cache.expiresAt != widget.cache.expiresAt) _wait();
  }

  @override
  void dispose() {
    _next?.cancel();
    super.dispose();
  }

  /// Until the shown time changes: once a minute, near the end more often.
  void _wait() {
    _next?.cancel();
    _next = null;
    final left = _left;
    if (left == null || left.isNegative) return;
    final step = Duration(seconds: left.inMinutes < 5 ? 10 : 60);
    final rest = left.inMilliseconds % step.inMilliseconds;
    _next = Timer(Duration(milliseconds: rest + 20), () {
      if (!mounted) return;
      setState(() {});
      _wait();
    });
  }

  @override
  Widget build(BuildContext context) {
    final cache = widget.cache;
    final left = _left;
    final tokens = widget.sized ? cache.tokens : null;
    if (left == null && tokens == null) return const SizedBox.shrink();
    final theme = Theme.of(context);
    final muted = theme.colorScheme.onSurfaceVariant;
    final over = left != null && left <= Duration.zero;
    final configured = cache.basis == ManagementCacheBasis.configured;
    final time = left == null
        ? null
        : over
        ? managementText(context, 'Cache Expired')
        : '${cache.basis == ManagementCacheBasis.estimated ? '~' : ''}'
              '${left.inMinutes < 1 ? managementText(context, '<1 min') : managementText(context, '{count} min', {'count': left.inMinutes})}';
    final color = left != null && !over && left < const Duration(minutes: 10)
        ? ManagementColors.waiting
        : muted;
    final about = [
      if (left != null)
        managementText(
          context,
          over
              ? 'The provider has probably dropped this conversation from its cache.'
              : 'Time until the provider drops this conversation from its cache.',
        ),
      if (left != null)
        managementText(context, switch (cache.basis) {
          ManagementCacheBasis.configured => 'By your setting, not found out.',
          ManagementCacheBasis.reported => 'Reported by the Agent.',
          _ => 'Estimated.',
        }),
      if (cache.keeping)
        managementText(context, 'Alera asks before it ends.')
      else
        ?switch (cache.stopped) {
          'missed' => managementText(
            context,
            'Not kept alive: the last request did not come from the cache.',
          ),
          'idleUser' => managementText(
            context,
            'Not kept alive: you wrote nothing for a while.',
          ),
          'noOpenWork' => managementText(
            context,
            'Not kept alive: no work is open.',
          ),
          'off' => managementText(
            context,
            'Not kept alive: switched off in the settings.',
          ),
          _ => null,
        },
      if (cache.tokens case final tokens?)
        managementText(context, 'Size of the conversation: {count} tokens', {
          'count': managementShortCount(tokens),
        }),
    ].join('\n');
    final signs = Padding(
      padding: const EdgeInsets.symmetric(horizontal: 4),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: 3,
        children: [
          if (time != null && !over)
            Icon(
              configured
                  ? Icons.tune
                  : cache.keeping
                  ? Icons.autorenew
                  : Icons.hourglass_bottom,
              size: 12,
              color: color,
            ),
          Flexible(
            child: Text(
              [
                ?time,
                if (tokens != null) managementShortCount(tokens),
              ].join(' · '),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall?.copyWith(
                color: color,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ),
        ],
      ),
    );
    return Tooltip(
      message: about,
      // A finger cannot rest on it.
      triggerMode: widget.onTap == null
          ? TooltipTriggerMode.tap
          : TooltipTriggerMode.longPress,
      child: widget.onTap == null
          ? signs
          : InkWell(
              key: const Key('management-cache-time'),
              borderRadius: BorderRadius.circular(4),
              onTap: widget.onTap,
              child: Padding(
                padding: const EdgeInsets.symmetric(vertical: 4),
                child: signs,
              ),
            ),
    );
  }
}
