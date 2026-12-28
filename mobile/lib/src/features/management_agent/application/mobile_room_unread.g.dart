// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'mobile_room_unread.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// New messages in the group chat, as the Host counts them for every device.
/// Asked again only when the Host says that something changed, and not while
/// nobody sees the number, such as above a terminal.

@ProviderFor(MobileRoomUnread)
final mobileRoomUnreadProvider = MobileRoomUnreadFamily._();

/// New messages in the group chat, as the Host counts them for every device.
/// Asked again only when the Host says that something changed, and not while
/// nobody sees the number, such as above a terminal.
final class MobileRoomUnreadProvider
    extends $NotifierProvider<MobileRoomUnread, int> {
  /// New messages in the group chat, as the Host counts them for every device.
  /// Asked again only when the Host says that something changed, and not while
  /// nobody sees the number, such as above a terminal.
  MobileRoomUnreadProvider._({
    required MobileRoomUnreadFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'mobileRoomUnreadProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$mobileRoomUnreadHash();

  @override
  String toString() {
    return r'mobileRoomUnreadProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  MobileRoomUnread create() => MobileRoomUnread();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(int value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<int>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is MobileRoomUnreadProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$mobileRoomUnreadHash() => r'4d464680cb60375befe5e9948eff4a9736008984';

/// New messages in the group chat, as the Host counts them for every device.
/// Asked again only when the Host says that something changed, and not while
/// nobody sees the number, such as above a terminal.

final class MobileRoomUnreadFamily extends $Family
    with $ClassFamilyOverride<MobileRoomUnread, int, int, int, String> {
  MobileRoomUnreadFamily._()
    : super(
        retry: null,
        name: r'mobileRoomUnreadProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// New messages in the group chat, as the Host counts them for every device.
  /// Asked again only when the Host says that something changed, and not while
  /// nobody sees the number, such as above a terminal.

  MobileRoomUnreadProvider call(String hostId) =>
      MobileRoomUnreadProvider._(argument: hostId, from: this);

  @override
  String toString() => r'mobileRoomUnreadProvider';
}

/// New messages in the group chat, as the Host counts them for every device.
/// Asked again only when the Host says that something changed, and not while
/// nobody sees the number, such as above a terminal.

abstract class _$MobileRoomUnread extends $Notifier<int> {
  late final _$args = ref.$arg as String;
  String get hostId => _$args;

  int build(String hostId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<int, int>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<int, int>,
              int,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args));
  }
}
