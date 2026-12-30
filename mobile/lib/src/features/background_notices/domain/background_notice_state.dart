import 'package:alera_mobile/src/features/background_notices/domain/background_notice_settings.dart';

/// Whether a paired Host can tell this phone something right now.
enum HostNoticeStatus {
  connected,
  waiting,

  /// The Host has no list of notices yet.
  needsUpdate,
}

/// A paired Host by the name the user sees.
typedef HostNotices = ({String name, HostNoticeStatus status});

class const BackgroundNoticeState({
  /// Only Android can stay connected in the background.
  final bool supported = false,
  final BackgroundNoticeSettings settings = const BackgroundNoticeSettings(),

  final List<HostNotices> hosts = const [],
}) {
  BackgroundNoticeState copyWith({
    BackgroundNoticeSettings? settings,
    List<HostNotices>? hosts,
  }) => BackgroundNoticeState(
    supported: supported,
    settings: settings ?? this.settings,
    hosts: hosts ?? this.hosts,
  );
}

enum BackgroundNoticeStart {
  started,

  /// The phone does not let Alera show notifications.
  notPermitted,

  /// Android did not start the service.
  failed,
}
