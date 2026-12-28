// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'room_status.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Who works in the group chat and what is new there, also while it is closed.
/// Asked again only when the Host says that something changed. Null without
/// access.

@ProviderFor(RoomStatus)
final roomStatusProvider = RoomStatusFamily._();

/// Who works in the group chat and what is new there, also while it is closed.
/// Asked again only when the Host says that something changed. Null without
/// access.
final class RoomStatusProvider
    extends $NotifierProvider<RoomStatus, ManagementRoomState?> {
  /// Who works in the group chat and what is new there, also while it is closed.
  /// Asked again only when the Host says that something changed. Null without
  /// access.
  RoomStatusProvider._({
    required RoomStatusFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'roomStatusProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$roomStatusHash();

  @override
  String toString() {
    return r'roomStatusProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  RoomStatus create() => RoomStatus();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(ManagementRoomState? value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<ManagementRoomState?>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is RoomStatusProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$roomStatusHash() => r'34c65b50c886ef7160970408b696785108442696';

/// Who works in the group chat and what is new there, also while it is closed.
/// Asked again only when the Host says that something changed. Null without
/// access.

final class RoomStatusFamily extends $Family
    with
        $ClassFamilyOverride<
          RoomStatus,
          ManagementRoomState?,
          ManagementRoomState?,
          ManagementRoomState?,
          String
        > {
  RoomStatusFamily._()
    : super(
        retry: null,
        name: r'roomStatusProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Who works in the group chat and what is new there, also while it is closed.
  /// Asked again only when the Host says that something changed. Null without
  /// access.

  RoomStatusProvider call(String runtimeId) =>
      RoomStatusProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'roomStatusProvider';
}

/// Who works in the group chat and what is new there, also while it is closed.
/// Asked again only when the Host says that something changed. Null without
/// access.

abstract class _$RoomStatus extends $Notifier<ManagementRoomState?> {
  late final _$args = ref.$arg as String;
  String get runtimeId => _$args;

  ManagementRoomState? build(String runtimeId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<ManagementRoomState?, ManagementRoomState?>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<ManagementRoomState?, ManagementRoomState?>,
              ManagementRoomState?,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args));
  }
}

/// What the pinned group chat counts: new messages, or the workers that wait
/// for the user when those are more.

@ProviderFor(roomBadge)
final roomBadgeProvider = RoomBadgeFamily._();

/// What the pinned group chat counts: new messages, or the workers that wait
/// for the user when those are more.

final class RoomBadgeProvider extends $FunctionalProvider<int, int, int>
    with $Provider<int> {
  /// What the pinned group chat counts: new messages, or the workers that wait
  /// for the user when those are more.
  RoomBadgeProvider._({
    required RoomBadgeFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'roomBadgeProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$roomBadgeHash();

  @override
  String toString() {
    return r'roomBadgeProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  $ProviderElement<int> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  int create(Ref ref) {
    final argument = this.argument as String;
    return roomBadge(ref, argument);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(int value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<int>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is RoomBadgeProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$roomBadgeHash() => r'26da8f9245e0f374e7ec5b050d4586b90f0fe7d5';

/// What the pinned group chat counts: new messages, or the workers that wait
/// for the user when those are more.

final class RoomBadgeFamily extends $Family
    with $FunctionalFamilyOverride<int, String> {
  RoomBadgeFamily._()
    : super(
        retry: null,
        name: r'roomBadgeProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// What the pinned group chat counts: new messages, or the workers that wait
  /// for the user when those are more.

  RoomBadgeProvider call(String runtimeId) =>
      RoomBadgeProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'roomBadgeProvider';
}

/// Tells the user about workers that ended without a report while they look
/// elsewhere. No Agent status says so.

@ProviderFor(roomAlerts)
final roomAlertsProvider = RoomAlertsFamily._();

/// Tells the user about workers that ended without a report while they look
/// elsewhere. No Agent status says so.

final class RoomAlertsProvider extends $FunctionalProvider<void, void, void>
    with $Provider<void> {
  /// Tells the user about workers that ended without a report while they look
  /// elsewhere. No Agent status says so.
  RoomAlertsProvider._({
    required RoomAlertsFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'roomAlertsProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$roomAlertsHash();

  @override
  String toString() {
    return r'roomAlertsProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  $ProviderElement<void> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  void create(Ref ref) {
    final argument = this.argument as String;
    return roomAlerts(ref, argument);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(void value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<void>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is RoomAlertsProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$roomAlertsHash() => r'1bf28c465a3fa6f7d895b953e7a19fcb263730f5';

/// Tells the user about workers that ended without a report while they look
/// elsewhere. No Agent status says so.

final class RoomAlertsFamily extends $Family
    with $FunctionalFamilyOverride<void, String> {
  RoomAlertsFamily._()
    : super(
        retry: null,
        name: r'roomAlertsProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Tells the user about workers that ended without a report while they look
  /// elsewhere. No Agent status says so.

  RoomAlertsProvider call(String runtimeId) =>
      RoomAlertsProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'roomAlertsProvider';
}
