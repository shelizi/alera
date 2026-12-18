import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_list_visit_cache.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Owns a scroll controller for the authoritative list. The read-only preview
/// never attaches to this controller or overwrites a saved reading position.
class const MobileListViewport({
  super.key,
  required final MobileListScope scope,
  required final Object? source,
  required final String viewKey,
  required final bool verified,
  required final List<MobileListLabel>? labels,
  required final Widget Function(ScrollController) builder,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<MobileListViewport> createState() => _MobileListViewportState();
}

class _MobileListViewportState extends ConsumerState<MobileListViewport> {
  late final MobileListVisitCache _cache;
  late final ScrollController _scroll;

  @override
  void initState() {
    super.initState();
    _cache = ref.read(mobileListVisitCacheProvider);
    _scroll = ScrollController(
      keepScrollOffset: false,
      initialScrollOffset: _cache.offsetFor(
        widget.scope,
        widget.source,
        widget.viewKey,
      ),
      onDetach: (position) => _save(position.pixels),
    )..addListener(_onScroll);
  }

  void _save(double offset) {
    _cache.saveOffset(widget.scope, widget.source, widget.viewKey, offset);
  }

  void _onScroll() {
    if (_scroll.hasClients) _save(_scroll.position.pixels);
  }

  @override
  void dispose() {
    _scroll.removeListener(_onScroll);
    _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final source = widget.source;
    if (widget.verified && source != null) {
      _cache.record(widget.scope, source, widget.viewKey, widget.labels);
      if (_scroll.hasClients) _save(_scroll.position.pixels);
    }
    return widget.builder(_scroll);
  }
}

/// Cold return on a still-authenticated connection. The labels are
/// deliberately not actionable and are never used to authorize an RPC.
class const MobileCachedListPreview({
  super.key,
  required final MobileListScope scope,
  required final Object? source,
  required final Widget fallback,
  final String? viewKey,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final visit = ref.read(mobileListVisitCacheProvider).visit(scope, source);
    final labels = viewKey == null || visit?.viewKey == viewKey
        ? visit?.labels
        : null;
    if (labels == null || labels.isEmpty) return fallback;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const LinearProgressIndicator(minHeight: AleraTokens.strokeSm),
        Padding(
          padding: AleraTokens.contentPadding,
          child: Text(
            mobileText(context, switch (scope.$2) {
              MobileListKind.workspaces =>
                'Checking workspaces… · Cached read-only list',
              MobileListKind.projects =>
                'Checking projects… · Cached read-only list',
              MobileListKind.agents =>
                'Checking agents… · Cached read-only list',
              MobileListKind.terminals =>
                'Checking terminals… · Cached read-only list',
            }),
            key: const ValueKey('mobile-list-cache-verifying'),
            style: Theme.of(context).textTheme.labelSmall,
          ),
        ),
        Expanded(
          child: ListView.builder(
            primary: false,
            itemCount: labels.length,
            itemBuilder: (context, index) {
              final label = labels[index];
              return ListTile(
                dense: true,
                contentPadding: EdgeInsets.only(
                  left: AleraTokens.spaceMd + label.depth * AleraTokens.space12,
                  right: AleraTokens.spaceMd,
                ),
                leading: Icon(
                  label.header ? Icons.folder_outlined : Icons.chevron_right,
                  size: AleraTokens.space20,
                ),
                title: Text(
                  label.title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: label.header
                      ? Theme.of(context).textTheme.labelLarge
                      : null,
                ),
              );
            },
          ),
        ),
      ],
    );
  }
}
