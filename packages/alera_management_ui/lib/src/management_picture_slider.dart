import 'dart:async';

import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// Several pictures of one message, one at a time. The frame keeps its size, so
/// nothing in the chat moves when another one is shown.
class ManagementPictureSlider extends StatefulWidget {
  const ManagementPictureSlider({
    super.key,
    required this.id,
    required this.pictures,
    required this.height,
  });

  /// Which pictures these are. The one that was shown last comes back when the
  /// message was scrolled away in between.
  final String id;
  final List<Widget> pictures;
  final double height;

  @override
  State<ManagementPictureSlider> createState() =>
      _ManagementPictureSliderState();
}

class _ManagementPictureSliderState extends State<ManagementPictureSlider> {
  PageController? _pages;
  int _shown = 0;

  int get _last => widget.pictures.length - 1;
  Object get _place => ('management-pictures', widget.id);

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_pages == null) _open();
  }

  @override
  void didUpdateWidget(ManagementPictureSlider old) {
    super.didUpdateWidget(old);
    if (old.id != widget.id || _shown > _last) {
      _pages?.dispose();
      _open();
    }
  }

  void _open() {
    final before = PageStorage.maybeOf(context)
        ?.readState(context, identifier: _place);
    _shown = (before is int ? before : 0).clamp(0, _last);
    _pages = PageController(initialPage: _shown, keepPage: false);
  }

  void _changed(int index) {
    setState(() => _shown = index);
    PageStorage.maybeOf(context)
        ?.writeState(context, index, identifier: _place);
  }

  void _go(int index) {
    if (MediaQuery.disableAnimationsOf(context)) {
      _pages!.jumpToPage(index);
    } else {
      unawaited(
        _pages!.animateToPage(
          index,
          duration: const Duration(milliseconds: 200),
          curve: Curves.easeOut,
        ),
      );
    }
  }

  @override
  void dispose() {
    _pages?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final touch = switch (theme.platform) {
      TargetPlatform.android || TargetPlatform.iOS => true,
      _ => false,
    };
    // The pictures below are mostly light, so these bring their own ground.
    final ground = colors.surface.withValues(alpha: 0.8);
    Widget arrow(String label, IconData icon, int index) => Align(
      alignment: index < _shown ? Alignment.centerLeft : Alignment.centerRight,
      child: SizedBox.square(
        dimension: touch ? 44 : 36,
        child: IconButton(
          tooltip: managementText(context, label),
          onPressed: () => _go(index),
          padding: const EdgeInsets.all(4),
          icon: DecoratedBox(
            decoration: BoxDecoration(color: ground, shape: BoxShape.circle),
            child: Padding(
              padding: const EdgeInsets.all(3),
              child: Icon(icon, size: 20, color: colors.onSurface),
            ),
          ),
        ),
      ),
    );
    return SelectionContainer.disabled(
      child: SizedBox(
        width: widget.height * 16 / 9,
        height: widget.height,
        child: ClipRRect(
          borderRadius: BorderRadius.circular(8),
          child: ColoredBox(
            color: colors.onSurface.withValues(alpha: 0.05),
            child: Stack(
              fit: StackFit.expand,
              children: [
                PageView(
                  controller: _pages,
                  onPageChanged: _changed,
                  children: [
                    for (final picture in widget.pictures)
                      Center(child: picture),
                  ],
                ),
                if (_shown > 0)
                  arrow('Previous Picture', Icons.chevron_left, _shown - 1),
                if (_shown < _last)
                  arrow('Next Picture', Icons.chevron_right, _shown + 1),
                Positioned(
                  right: 6,
                  bottom: 6,
                  child: IgnorePointer(
                    child: DecoratedBox(
                      decoration: BoxDecoration(
                        color: ground,
                        borderRadius: BorderRadius.circular(8),
                      ),
                      child: Padding(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 8,
                          vertical: 2,
                        ),
                        child: Text(
                          '${_shown + 1} / ${_last + 1}',
                          style: theme.textTheme.labelSmall?.copyWith(
                            color: colors.onSurface,
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
