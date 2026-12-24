import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';
import 'dart:math' as math;

import 'package:alera_mobile/src/app/horizontal_navigation_edges.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/layout/workspace_panel_scope.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

enum WorkspacePanelPage {
  files('Files', Icons.folder_outlined),
  git('Git', Icons.account_tree_outlined),
  search('Search', Icons.search),
  tabs('Tabs', Icons.layers_outlined),
  quotas('Quotas', Icons.data_usage_outlined);

  WorkspacePanelPage(this.label, this.icon);
  final String label;
  final IconData icon;
}

/// An overlay, not a new workspace route or a resized terminal. Visited pages
/// remain mounted while the panel is closed. Only the selected page is active.
class WorkspaceSidePanel extends StatefulWidget {
  const WorkspaceSidePanel({
    super.key,
    required this.open,
    required this.enabled,
    required this.page,
    required this.onOpen,
    required this.onClose,
    required this.onPageChanged,
    required this.pageBuilder,
    this.onQuickKeys,
  });

  final bool open;
  final bool enabled;
  final WorkspacePanelPage page;
  final VoidCallback onOpen;
  final VoidCallback onClose;
  final ValueChanged<WorkspacePanelPage> onPageChanged;
  final Widget Function(WorkspacePanelPage) pageBuilder;
  final VoidCallback? onQuickKeys;

  @override
  State<WorkspaceSidePanel> createState() => _WorkspaceSidePanelState();
}

class _WorkspaceSidePanelState extends State<WorkspaceSidePanel>
    with SingleTickerProviderStateMixin {
  late final AnimationController _slide;
  late final _pages = PageController(initialPage: widget.page.index);
  late bool _visited = widget.open;
  double _distance = 0;
  bool _dragging = false;

  @override
  void initState() {
    super.initState();
    _slide = AnimationController(
      vsync: this,
      duration: AleraTokens.durationMid,
      value: widget.open ? 1 : 0,
    );
  }

  @override
  void didUpdateWidget(WorkspaceSidePanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.open != widget.open) {
      if (widget.open) {
        _visited = true;
        _slide.forward();
        // An external shortcut may open a different page than the last visit.
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (!mounted || !widget.open || !_pages.hasClients) return;
          if ((_pages.page ?? widget.page.index).round() != widget.page.index) {
            _pages.jumpToPage(widget.page.index);
          }
        });
      } else {
        _slide.reverse();
      }
    }
  }

  bool _rightEdge(Offset position) =>
      !widget.open &&
      widget.enabled &&
      ModalRoute.of(context)?.isCurrent != false &&
      mobileBackEdgeDirection(MediaQuery.of(context), position) == -1;

  void _cancel() {
    _dragging = false;
    _distance = 0;
  }

  void _end(DragEndDetails details) {
    final distance = _distance;
    final commit =
        _dragging &&
        widget.enabled &&
        !widget.open &&
        ModalRoute.of(context)?.isCurrent != false &&
        (distance >= 72 ||
            (distance >= 32 && (details.primaryVelocity ?? 0) <= -650));
    _cancel();
    if (commit) widget.onOpen();
  }

  void _goTo(int index) {
    FocusManager.instance.primaryFocus?.unfocus();
    if (!_pages.hasClients) return;
    unawaited(
      _pages.animateToPage(
        index,
        duration: AleraTokens.durationMid,
        curve: Curves.easeOutCubic,
      ),
    );
  }

  @override
  void dispose() {
    _slide.dispose();
    _pages.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final media = MediaQuery.of(context);
    final width = math.min(
      media.size.width,
      math.max(320.0, math.min(560.0, media.size.width - AleraTokens.space32)),
    );
    final colors = Theme.of(context).colorScheme;
    return Stack(
      fit: StackFit.expand,
      children: [
        if (!widget.open && widget.enabled)
          Positioned.fill(
            child: RawGestureDetector(
              key: const ValueKey('workspace-panel-right-edge'),
              behavior: HitTestBehavior.translucent,
              excludeFromSemantics: true,
              gestures: {
                MobileNavigationDragRecognizer:
                    GestureRecognizerFactoryWithHandlers<
                      MobileNavigationDragRecognizer
                    >(() => MobileNavigationDragRecognizer(debugOwner: this), (
                      recognizer,
                    ) {
                      recognizer.allowed = _rightEdge;
                      recognizer.onPointerCancelled = _cancel;
                      recognizer
                        ..dragStartBehavior = DragStartBehavior.down
                        ..onDown = (_) {
                          _dragging = true;
                          _distance = 0;
                        }
                        ..onUpdate = (details) {
                          if (_dragging) _distance -= details.delta.dx;
                        }
                        ..onEnd = _end
                        ..onCancel = _cancel;
                    }),
              },
              child: const SizedBox.expand(),
            ),
          ),
        if (_visited)
          AnimatedBuilder(
            animation: _slide,
            builder: (context, child) => Offstage(
              offstage: !widget.open && _slide.isDismissed,
              child: IgnorePointer(
                ignoring: !widget.open,
                child: ExcludeFocus(
                  excluding: !widget.open,
                  child: ExcludeSemantics(
                    excluding: !widget.open,
                    child: Stack(
                      fit: StackFit.expand,
                      children: [
                        GestureDetector(
                          key: const ValueKey('workspace-panel-scrim'),
                          onTap: widget.onClose,
                          child: ColoredBox(
                            color: Colors.black.withValues(
                              alpha: AleraTokens.scrimAlpha * _slide.value,
                            ),
                          ),
                        ),
                        Padding(
                          // The overlay owns its own keyboard viewport. Keep
                          // the destinations reachable without resizing the
                          // PTY underneath or applying the inset twice.
                          padding: EdgeInsets.only(
                            bottom: widget.open ? media.viewInsets.bottom : 0,
                          ),
                          child: Align(
                            alignment: Alignment.centerRight,
                            child: Transform.translate(
                              offset: Offset(
                                width *
                                    (1 -
                                        Curves.easeOutCubic.transform(
                                          _slide.value,
                                        )),
                                0,
                              ),
                              child: MediaQuery.removeViewInsets(
                                context: context,
                                removeBottom: true,
                                child: child!,
                              ),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
            child: SizedBox(
              key: const ValueKey('workspace-side-panel'),
              width: width,
              child: Material(
                color: colors.surface,
                elevation: AleraTokens.space8,
                child: SafeArea(
                  child: Column(
                    children: [
                      SizedBox(
                        height: AleraTokens.minTapTarget,
                        child: Row(
                          children: [
                            const SizedBox(width: AleraTokens.space12),
                            Expanded(
                              child: MobileText(
                                'Workspace',
                                style: Theme.of(context).textTheme.titleMedium,
                                overflow: TextOverflow.ellipsis,
                              ),
                            ),
                            if (widget.onQuickKeys != null)
                              IconButton(
                                tooltip: mobileText(
                                  context,
                                  'Terminal Quick Keys',
                                ),
                                onPressed: widget.onQuickKeys,
                                icon: const Icon(Icons.keyboard_outlined),
                              ),
                            IconButton(
                              tooltip: mobileText(
                                context,
                                'Close workspace panel',
                              ),
                              onPressed: widget.onClose,
                              icon: const Icon(Icons.close),
                            ),
                          ],
                        ),
                      ),
                      const Divider(height: 1),
                      Expanded(
                        child: PageView.builder(
                          key: const ValueKey('workspace-panel-pages'),
                          controller: _pages,
                          itemCount: WorkspacePanelPage.values.length,
                          onPageChanged: (index) {
                            if (!widget.open) return;
                            FocusManager.instance.primaryFocus?.unfocus();
                            widget.onPageChanged(
                              WorkspacePanelPage.values[index],
                            );
                          },
                          itemBuilder: (context, index) {
                            final page = WorkspacePanelPage.values[index];
                            return _RetainedPanelPage(
                              key: ValueKey(page),
                              child: ExcludeFocus(
                                excluding: !widget.open || page != widget.page,
                                child: WorkspacePanelScope(
                                  isActive: () =>
                                      mounted &&
                                      widget.open &&
                                      widget.page == page,
                                  onClose: widget.onClose,
                                  child: widget.pageBuilder(page),
                                ),
                              ),
                            );
                          },
                        ),
                      ),
                      const Divider(height: 1),
                      NavigationBar(
                        key: const ValueKey('workspace-panel-navigation'),
                        height: AleraTokens.space48 + AleraTokens.space16,
                        selectedIndex: widget.page.index,
                        onDestinationSelected: _goTo,
                        destinations: [
                          for (final page in WorkspacePanelPage.values)
                            NavigationDestination(
                              key: ValueKey('workspace-panel-${page.name}'),
                              icon: Icon(page.icon),
                              label: mobileText(context, page.label),
                            ),
                        ],
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
      ],
    );
  }
}

class _RetainedPanelPage extends StatefulWidget {
  const _RetainedPanelPage({super.key, required this.child});
  final Widget child;
  @override
  State<_RetainedPanelPage> createState() => _RetainedPanelPageState();
}

class _RetainedPanelPageState extends State<_RetainedPanelPage>
    with AutomaticKeepAliveClientMixin {
  @override
  bool get wantKeepAlive => true;

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return widget.child;
  }
}
