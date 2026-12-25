import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:flutter/material.dart';

/// A mounted workspace panel page shares the outer route, but is not allowed
/// to treat a hidden panel as the current interactive route.
class WorkspacePanelScope extends InheritedWidget {
  const WorkspacePanelScope({
    super.key,
    required this.isActive,
    required this.onClose,
    this.onQuickKeys,
    required super.child,
  });

  final bool Function() isActive;
  final VoidCallback onClose;
  final VoidCallback? onQuickKeys;

  static WorkspacePanelScope? maybeOf(BuildContext context) =>
      context.getInheritedWidgetOfExactType<WorkspacePanelScope>();

  static bool routeIsCurrent(BuildContext context) =>
      (maybeOf(context)?.isActive() ?? true) &&
      ModalRoute.of(context)?.isCurrent == true;

  /// Build-time visibility dependency, including offstage side-panel pages.
  static bool watchIsCurrent(BuildContext context) =>
      (context
              .dependOnInheritedWidgetOfExactType<WorkspacePanelScope>()
              ?.isActive() ??
          true) &&
      ModalRoute.of(context)?.isCurrent == true;

  @override
  bool updateShouldNotify(WorkspacePanelScope oldWidget) =>
      isActive != oldWidget.isActive ||
      onClose != oldWidget.onClose ||
      onQuickKeys != oldWidget.onQuickKeys;
}

/// The panel's own buttons. The panel has no title row of its own, so every
/// page ends its bar with these. Shows nothing on a full-screen page.
class WorkspacePanelActions extends StatelessWidget {
  const WorkspacePanelActions({super.key});

  @override
  Widget build(BuildContext context) {
    final panel = context
        .dependOnInheritedWidgetOfExactType<WorkspacePanelScope>();
    if (panel == null) return const SizedBox.shrink();
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (panel.onQuickKeys case final onQuickKeys?)
          IconButton(
            tooltip: mobileText(context, 'Terminal Quick Keys'),
            onPressed: onQuickKeys,
            icon: const Icon(Icons.keyboard_outlined),
          ),
        IconButton(
          tooltip: mobileText(context, 'Close workspace panel'),
          onPressed: panel.onClose,
          icon: const Icon(Icons.close),
        ),
      ],
    );
  }
}

/// Title row of a panel page that has no [AppBar].
class WorkspacePanelBar extends StatelessWidget {
  const WorkspacePanelBar({
    super.key,
    required this.title,
    this.detail,
    this.actions = const [],
  });

  final String title;
  final String? detail;
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return SizedBox(
      height: AleraTokens.minTapTarget,
      child: Row(
        children: [
          const SizedBox(width: AleraTokens.space12),
          Expanded(
            child: Text.rich(
              TextSpan(
                text: title,
                style: text.titleSmall,
                children: [
                  if (detail case final detail?)
                    TextSpan(
                      text: '  $detail',
                      style: text.bodySmall?.copyWith(
                        color: AleraTokens.foregroundMuted,
                      ),
                    ),
                ],
              ),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
          ),
          // Same button colour as the pages that use an AppBar.
          IconButtonTheme(
            data: IconButtonThemeData(
              style: IconButton.styleFrom(
                foregroundColor: Theme.of(context).colorScheme.onSurface,
              ).merge(IconButtonTheme.of(context).style),
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [...actions, const WorkspacePanelActions()],
            ),
          ),
        ],
      ),
    );
  }
}

/// A page the paired Host cannot fill. Keeps the bar so it can be closed.
class WorkspacePanelNotice extends StatelessWidget {
  const WorkspacePanelNotice({
    super.key,
    required this.title,
    required this.child,
  });

  final String title;
  final Widget child;

  @override
  Widget build(BuildContext context) => Column(
    children: [
      WorkspacePanelBar(title: title),
      Expanded(child: Center(child: child)),
    ],
  );
}
