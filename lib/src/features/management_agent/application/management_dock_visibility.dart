import 'package:alera/src/features/management_agent/application/management_floating_panel.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'management_dock_visibility.g.dart';

/// Whether the small window at the lower right is open, and whether it was
/// opened with the keyboard and so takes the keyboard.
typedef ManagementDockState = ({bool open, bool typing});

@Riverpod(keepAlive: true)
class ManagementDockVisibility extends _$ManagementDockVisibility
    implements ManagementDockPort {
  @override
  ManagementDockState build() => (open: false, typing: false);

  @override
  bool get isOpen => state.open;

  @override
  void open({bool typing = false}) => state = (open: true, typing: typing);

  void toggle({bool typing = false}) =>
      state.open ? hide() : open(typing: typing);

  @override
  void hide() => state = (open: false, typing: false);
}
