part of 'agent_quota_status_bar_content.dart';

/// The providers that were never set up on this host share one entry, so that
/// they take no room of their own. A quota that fails or is used up is not one
/// of them.
String _unsetProvidersTitle(
  BuildContext context,
  List<AgentQuotaSnapshot> unset,
) {
  final count = unset.map((snapshot) => snapshot.provider).toSet().length;
  return context.trTemplate('Other providers: {count}', <String, String>{
    'count': '$count',
  });
}

class const _UnsetProviderList({required final List<AgentQuotaSnapshot> unset})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final style = Theme.of(context).textTheme.bodySmall
        ?.copyWith(color: AleraTokens.foregroundMuted);
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        for (final snapshot in unset)
          Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space8,
              vertical: AleraTokens.space4,
            ),
            child: Row(
              crossAxisAlignment: .start,
              children: <Widget>[
                AgentQuotaProviderIcon(
                  provider: snapshot.provider,
                  size: 14,
                  showTooltip: false,
                ),
                const SizedBox(width: AleraTokens.space6),
                Expanded(
                  child: Text(
                    <String>[
                      snapshot.provider == AgentQuotaProviderId.opencode
                          ? '${snapshot.provider.label} ${snapshot.displayName}'
                          : snapshot.provider.label,
                      _normalizeQuotaText(
                        snapshot.error ?? context.tr('Not set up'),
                      ),
                    ].join(' - '),
                    style: style,
                  ),
                ),
              ],
            ),
          ),
      ],
    );
  }
}

class const _UnsetProvidersChip({required final List<AgentQuotaSnapshot> unset})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final title = _unsetProvidersTitle(context, unset);
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      child: AleraHoverCard(
        semanticsLabel: title,
        card: Container(
          width: _quotaOverviewPanelWidth,
          constraints: const BoxConstraints(
            maxHeight: _quotaOverviewPanelMaxHeight,
          ),
          padding: const EdgeInsets.symmetric(vertical: AleraTokens.space4),
          decoration: BoxDecoration(
            color: AleraTokens.surfaceElevated,
            borderRadius: BorderRadius.circular(AleraTokens.radiusLg),
            border: Border.all(color: AleraTokens.border),
          ),
          child: SingleChildScrollView(child: _UnsetProviderList(unset: unset)),
        ),
        child: Container(
          height: AleraTokens.statusBarHeight,
          alignment: Alignment.center,
          padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
          child: Text(
            title,
            style: AleraTokens.monoStyle.copyWith(
              fontSize: 10,
              color: AleraTokens.foregroundFaint,
            ),
          ),
        ),
      ),
    );
  }
}
