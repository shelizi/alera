import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'management_dock_visibility.g.dart';

/// Whether the small window at the lower right is open, and whether it was
/// opened with the keyboard and so takes the keyboard.
typedef ManagementDockState = ({bool open, bool typing});

@Riverpod(keepAlive: true)
class ManagementDockVisibility extends _$ManagementDockVisibility {
  @override
  ManagementDockState build() => (open: false, typing: false);

  void toggle({bool typing = false}) =>
      state = (open: !state.open, typing: !state.open && typing);

  void hide() => state = (open: false, typing: false);
}
