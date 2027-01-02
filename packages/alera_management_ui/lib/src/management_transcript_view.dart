import 'dart:ui' show FlutterView;

import 'package:flutter/material.dart';

import 'management_end_viewport.dart';
import 'management_follow_scroll.dart';
import 'management_held_list.dart';
import 'management_localizations.dart';
import 'management_message_rail.dart';
import 'management_scroll_handle.dart';
import 'management_scroll_time.dart';
import 'management_transcript_pivot.dart';
import 'management_transcript_scroll.dart';

/// The rows of a chat with the rail and the button to the latest one. Whoever
/// is at the end stays there, and whoever reads further up keeps the place.
class ManagementTranscriptView extends StatelessWidget {
  const ManagementTranscriptView({
    super.key,
    required this.scroll,
    required this.id,
    required this.older,
    required this.newer,
    this.leading = 0,
    this.hasOlder = true,
    this.hangsAtEnd = false,
    this.top = 16,
    this.bottom = 24,
    this.rail = const [],
    this.onRail,
    this.onUserScroll,
    this.nearStart = 64,
    this.onNearStart,
    this.dismissesKeyboard = false,
    this.fades = false,
    this.news,
    this.behind,
    this.stampOf,
    this.children = const [],
  });
  final ManagementTranscriptScroll scroll;

  /// Changes with the conversation.
  final String id;

  /// Rows above a fixed place, the lowest first. They grow upwards.
  final SliverChildBuilderDelegate older;

  /// Rows below it, which grow downwards.
  final SliverChildBuilderDelegate newer;

  /// Rows above the first one of [scroll], such as a button for older ones.
  final int leading;

  /// Whether there is any row in [older].
  final bool hasOlder;

  /// Whether a short chat stands at the lower edge.
  final bool hangsAtEnd;
  final double top;
  final double bottom;
  final List<ManagementRailItem> rail;
  final ValueChanged<String>? onRail;

  /// The reader moves by themselves.
  final VoidCallback? onUserScroll;

  /// How close to the start [onNearStart] is called.
  final double nearStart;
  final VoidCallback? onNearStart;
  final bool dismissesKeyboard;

  /// Lets lines run out under the composer instead of cutting them.
  final bool fades;

  /// Whether something new is below the view.
  final bool Function()? news;
  final Widget? behind;

  /// When a row was written, for the label beside the scrollbar.
  final ManagementRowStamp? Function(String row)? stampOf;

  /// On top of the rows.
  final List<Widget> children;

  bool _onScroll(ScrollNotification notification) {
    // Code blocks and review cards may contain their own scrollable
    // surfaces. Only the transcript controls its reading position.
    if (notification.depth != 0 || notification.metrics.axis != Axis.vertical) {
      return false;
    }
    if (scroll.scrolled(notification)) onUserScroll?.call();
    if (notification is ScrollUpdateNotification &&
        !scroll.dragging &&
        (scroll.userScrolling || notification.dragDetails != null) &&
        notification.metrics.extentBefore < nearStart &&
        (notification.scrollDelta ?? 0) < 0) {
      onNearStart?.call();
    }
    return false;
  }

  @override
  Widget build(BuildContext context) {
    final center = ValueKey('management-history-center-$id');
    final surface = Theme.of(context).colorScheme.surface;
    final view = View.of(context);
    return NotificationListener<ScrollMetricsNotification>(
      onNotification: (notification) {
        if (notification.depth == 0 &&
            notification.metrics.axis == Axis.vertical) {
          scroll.metricsChanged();
        }
        return false;
      },
      child: LayoutBuilder(
        builder: (context, constraints) {
          final railShown =
              rail.length >= ManagementMessageRail.minItems &&
              constraints.maxWidth >= ManagementMessageRail.minWidth;
          final side =
              railShown &&
                  constraints.maxWidth < ManagementMessageRail.roomyWidth
              ? 36.0
              : 12.0;
          // The scrollbar of the framework counts in estimated pixels, so the
          // chat has its own handle.
          final touch = switch (Theme.of(context).platform) {
            TargetPlatform.android || TargetPlatform.iOS => true,
            _ => false,
          };
          return Stack(
            children: [
              if (behind case final behind?) Positioned.fill(child: behind),
              ManagementScrollTime(
                scroll: scroll,
                stampOf: stampOf,
                right: railShown ? 44 : 14,
                child: NotificationListener<ScrollNotification>(
                  onNotification: _onScroll,
                  child: ValueListenableBuilder(
                    valueListenable: scroll.pivot,
                    builder: (context, pivot, _) =>
                        _list(context, view, center, side, touch, pivot),
                  ),
                ),
              ),
              if (fades)
                Positioned(
                  left: 0,
                  right: 0,
                  bottom: 0,
                  height: 24,
                  child: IgnorePointer(
                    child: DecoratedBox(
                      decoration: BoxDecoration(
                        gradient: LinearGradient(
                          begin: Alignment.bottomCenter,
                          end: Alignment.topCenter,
                          colors: [surface, surface.withValues(alpha: 0)],
                        ),
                      ),
                    ),
                  ),
                ),
              Positioned(
                left: 0,
                right: 0,
                bottom: 12,
                child: Center(
                  child: ValueListenableBuilder(
                    valueListenable: scroll.showsJump,
                    builder: (context, shown, _) =>
                        shown ? _button(context) : const SizedBox.shrink(),
                  ),
                ),
              ),
              if (railShown)
                Positioned(
                  right: 10,
                  top: 56,
                  bottom: 56,
                  child: Center(
                    child: ManagementMessageRail(
                      items: rail,
                      current: scroll.railCurrent,
                      onJump: onRail!,
                    ),
                  ),
                ),
              ...children,
            ],
          );
        },
      ),
    );
  }

  Widget _list(
    BuildContext context,
    FlutterView view,
    ValueKey<String> center,
    double side,
    bool touch,
    ManagementTranscriptPivot? pivot,
  ) {
    final count = older.childCount! + newer.childCount!;
    final known = pivot == null ? -1 : scroll.rowKeys.indexOf(pivot.key);
    final at = known < 0
        ? null
        : (known + leading + pivot!.offset).clamp(0, count);
    final rows = at == null
        ? (older: older, newer: newer)
        : managementSplitRows(older, newer, at);
    // Always the same once split, so older rows that arrive move nothing.
    final above = at != null || hasOlder;
    // Rows split anew are laid out anew, or old places would move them.
    final split = at == null ? null : '${pivot!.key}:${pivot.offset}';
    return ManagementScrollHandle(
      scroll: scroll,
      count: count,
      leading: leading,
      touch: touch,
      top: top,
      onRelease: () => WidgetsBinding.instance.addPostFrameCallback((_) {
        final position = scroll.position;
        if (position != null && position.extentBefore < nearStart) {
          onNearStart?.call();
        }
      }),
      child: NotificationListener<ScrollNotification>(
        onNotification: _onScroll,
        child: ManagementChatScrollView(
          key: ValueKey('management-history-$id'),
          controller: scroll.controller,
          physics: ManagementFollowPhysics(() => scroll.following),
          scrollBehavior: ScrollConfiguration.of(context)
              .copyWith(scrollbars: false),
          keyboardDismissBehavior: dismissesKeyboard
              ? ScrollViewKeyboardDismissBehavior.onDrag
              : ScrollViewKeyboardDismissBehavior.manual,
          anchor: at == null && hangsAtEnd ? 1 : 0,
          placement: at == null
              ? null
              : (
                  within: pivot!.within,
                  lead: at == 0 ? top : 0,
                  serial: pivot.serial,
                ),
          center: center,
          holding: () => !scroll.restoring && !scroll.following,
          covered: () => view.viewInsets.bottom / view.devicePixelRatio,
          slivers: [
            SliverPadding(
              padding: EdgeInsets.fromLTRB(12, above ? top : 0, side, 0),
              sliver: ManagementHeldList(
                key: ValueKey(('older', split)),
                holding: () => !scroll.restoring && !scroll.following,
                delegate: rows.older,
              ),
            ),
            SliverPadding(
              key: center,
              padding: EdgeInsets.fromLTRB(12, above ? 0 : top, side, bottom),
              sliver: ManagementHeldList(
                key: ValueKey(('newer', split)),
                holding: () => !scroll.restoring && !scroll.following,
                delegate: rows.newer,
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _button(BuildContext context) {
    final side = BorderSide(color: Theme.of(context).colorScheme.outline);
    if (news?.call() ?? false) {
      return Tooltip(
        message: managementText(context, 'Jump to latest message'),
        child: FilledButton.tonalIcon(
          onPressed: scroll.jumpToLatest,
          style: FilledButton.styleFrom(
            minimumSize: const Size(0, 32),
            padding: const EdgeInsets.symmetric(horizontal: 12),
            side: side,
            textStyle: Theme.of(context).textTheme.labelMedium,
          ),
          icon: const Icon(Icons.arrow_downward, size: 16),
          label: const ManagementText('New Messages'),
        ),
      );
    }
    return IconButton.filledTonal(
      tooltip: managementText(context, 'Jump to latest message'),
      onPressed: scroll.jumpToLatest,
      iconSize: 16,
      style: IconButton.styleFrom(
        fixedSize: const Size.square(32),
        minimumSize: const Size.square(32),
        padding: EdgeInsets.zero,
        side: side,
      ),
      icon: const Icon(Icons.arrow_downward),
    );
  }
}
