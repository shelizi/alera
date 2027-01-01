import 'package:flutter/material.dart';

import 'management_end_viewport.dart';
import 'management_follow_scroll.dart';
import 'management_held_list.dart';
import 'management_localizations.dart';
import 'management_message_rail.dart';
import 'management_scroll_time.dart';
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
  final SliverChildDelegate older;

  /// Rows below it, which grow downwards.
  final SliverChildDelegate newer;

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
          // The desktop brings its own scrollbar. A finger gets one to hold.
          final held = switch (Theme.of(context).platform) {
            TargetPlatform.android || TargetPlatform.iOS => true,
            _ => false,
          };
          Widget grabbable(Widget child) => held
              ? Scrollbar(
                  controller: scroll.controller,
                  interactive: true,
                  child: child,
                )
              : child;
          return Stack(
            children: [
              if (behind case final behind?) Positioned.fill(child: behind),
              ManagementScrollTime(
                scroll: scroll,
                stampOf: stampOf,
                right: railShown ? 44 : 14,
                child: NotificationListener<ScrollNotification>(
                  onNotification: _onScroll,
                  child: grabbable(
                    ManagementChatScrollView(
                      key: ValueKey('management-history-$id'),
                      controller: scroll.controller,
                      physics: ManagementFollowPhysics(() => scroll.following),
                      keyboardDismissBehavior: dismissesKeyboard
                          ? ScrollViewKeyboardDismissBehavior.onDrag
                          : ScrollViewKeyboardDismissBehavior.manual,
                      anchor: hangsAtEnd ? 1 : 0,
                      center: center,
                      holding: () => !scroll.restoring && !scroll.following,
                      covered: () =>
                          view.viewInsets.bottom / view.devicePixelRatio,
                      slivers: [
                        SliverPadding(
                          padding: EdgeInsets.fromLTRB(
                            12,
                            hasOlder ? top : 0,
                            side,
                            0,
                          ),
                          sliver: ManagementHeldList(
                            holding: () =>
                                !scroll.restoring && !scroll.following,
                            delegate: older,
                          ),
                        ),
                        SliverPadding(
                          key: center,
                          padding: EdgeInsets.fromLTRB(
                            12,
                            hasOlder ? 0 : top,
                            side,
                            bottom,
                          ),
                          sliver: ManagementHeldList(
                            holding: () =>
                                !scroll.restoring && !scroll.following,
                            delegate: newer,
                          ),
                        ),
                      ],
                    ),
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
