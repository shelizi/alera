import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/badges/alera_badge.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/mobile_devices/domain/mobile_device.dart';
import 'package:flutter/material.dart';

class const MobileDeviceListRow({
  super.key,
  required final MobileDevice device,
  required final VoidCallback? onRename,
  required final VoidCallback? onRevoke,
  required final VoidCallback? onDelete,
  final bool remote = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final lastSeen = device.lastSeenAt;
    final unknown = context.tr('Unknown');
    final ip = device.lastIp ?? unknown;
    final added = formatMobileTimestamp(device.pairedAt);
    final lastConnected = lastSeen == null
        ? unknown
        : formatMobileTimestamp(lastSeen);
    final detail = remote
        ? context.tr('Connected through relay')
        : [
            if (device.isRevoked)
              context.tr('Revoked ${formatMobileTimestamp(device.revokedAt!)}'),
            '${context.tr('IP')}: $ip',
            '${context.tr('Added')}: $added',
            '${context.tr('Last connected')}: $lastConnected',
          ].join(' · ');
    return Padding(
      padding: const EdgeInsets.all(AleraTokens.space12),
      child: Row(
        children: <Widget>[
          Icon(
            AleraIcons.mobileDevice,
            size: 16,
            color: device.isRevoked
                ? AleraTokens.foregroundFaint
                : AleraTokens.foregroundMuted,
          ),
          const SizedBox(width: AleraTokens.space8),
          Expanded(
            child: Column(
              crossAxisAlignment: .start,
              children: <Widget>[
                Row(
                  children: <Widget>[
                    Flexible(
                      child: Text(
                        device.displayName,
                        maxLines: 1,
                        overflow: .ellipsis,
                        style: theme.textTheme.bodyMedium?.copyWith(
                          color: device.isRevoked
                              ? AleraTokens.foregroundMuted
                              : AleraTokens.foreground,
                          fontWeight: .w600,
                        ),
                      ),
                    ),
                    if (device.isRevoked) ...<Widget>[
                      const SizedBox(width: AleraTokens.space8),
                      AleraBadge(
                        label: context.tr('Revoked'),
                        color: AleraTokens.error,
                        foregroundColor: AleraTokens.onError,
                      ),
                    ],
                  ],
                ),
                const SizedBox(height: AleraTokens.space4),
                Text(
                  detail,
                  maxLines: 2,
                  overflow: .ellipsis,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: AleraTokens.foregroundMuted,
                  ),
                ),
              ],
            ),
          ),
          if (!remote && device.isRevoked)
            AleraIconButton(
              tooltip: 'Delete Device',
              icon: AleraIcons.delete,
              iconColor: AleraTokens.error,
              onPressed: onDelete,
            )
          else if (!remote) ...<Widget>[
            AleraIconButton(
              tooltip: 'Rename Device',
              icon: AleraIcons.edit,
              onPressed: onRename,
            ),
            const SizedBox(width: AleraTokens.space4),
            AleraIconButton(
              tooltip: 'Revoke Device',
              icon: AleraIcons.delete,
              iconColor: AleraTokens.error,
              onPressed: onRevoke,
            ),
          ],
        ],
      ),
    );
  }
}

String formatMobileTimestamp(DateTime value) {
  final local = value.toLocal();
  final date =
      '${local.year}-${local.month.toString().padLeft(2, '0')}-'
      '${local.day.toString().padLeft(2, '0')}';
  final time =
      '${local.hour.toString().padLeft(2, '0')}:'
      '${local.minute.toString().padLeft(2, '0')}';
  return '$date $time';
}
