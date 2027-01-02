// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'background_notice_providers.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(noticeConnectionService)
final noticeConnectionServiceProvider = NoticeConnectionServiceProvider._();

final class NoticeConnectionServiceProvider
    extends
        $FunctionalProvider<
          NoticeConnectionService,
          NoticeConnectionService,
          NoticeConnectionService
        >
    with $Provider<NoticeConnectionService> {
  NoticeConnectionServiceProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'noticeConnectionServiceProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$noticeConnectionServiceHash();

  @$internal
  @override
  $ProviderElement<NoticeConnectionService> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  NoticeConnectionService create(Ref ref) {
    return noticeConnectionService(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(NoticeConnectionService value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<NoticeConnectionService>(value),
    );
  }
}

String _$noticeConnectionServiceHash() =>
    r'20b8ed31de5a35313541a73ead23e486ff7a6d0d';

@ProviderFor(backgroundNoticeStore)
final backgroundNoticeStoreProvider = BackgroundNoticeStoreProvider._();

final class BackgroundNoticeStoreProvider
    extends
        $FunctionalProvider<
          BackgroundNoticeStore,
          BackgroundNoticeStore,
          BackgroundNoticeStore
        >
    with $Provider<BackgroundNoticeStore> {
  BackgroundNoticeStoreProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'backgroundNoticeStoreProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$backgroundNoticeStoreHash();

  @$internal
  @override
  $ProviderElement<BackgroundNoticeStore> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  BackgroundNoticeStore create(Ref ref) {
    return backgroundNoticeStore(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(BackgroundNoticeStore value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<BackgroundNoticeStore>(value),
    );
  }
}

String _$backgroundNoticeStoreHash() =>
    r'a0e64a5271e6b379279a61f06f444e2576a4cdcc';

@ProviderFor(roomNoticeBoard)
final roomNoticeBoardProvider = RoomNoticeBoardProvider._();

final class RoomNoticeBoardProvider
    extends
        $FunctionalProvider<RoomNoticeBoard, RoomNoticeBoard, RoomNoticeBoard>
    with $Provider<RoomNoticeBoard> {
  RoomNoticeBoardProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'roomNoticeBoardProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$roomNoticeBoardHash();

  @$internal
  @override
  $ProviderElement<RoomNoticeBoard> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  RoomNoticeBoard create(Ref ref) {
    return roomNoticeBoard(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(RoomNoticeBoard value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<RoomNoticeBoard>(value),
    );
  }
}

String _$roomNoticeBoardHash() => r'65e5d5789c074592d190c21159a564f4c2944bda';

@ProviderFor(roomsInView)
final roomsInViewProvider = RoomsInViewProvider._();

final class RoomsInViewProvider
    extends $FunctionalProvider<RoomsInView, RoomsInView, RoomsInView>
    with $Provider<RoomsInView> {
  RoomsInViewProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'roomsInViewProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$roomsInViewHash();

  @$internal
  @override
  $ProviderElement<RoomsInView> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  RoomsInView create(Ref ref) {
    return roomsInView(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(RoomsInView value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<RoomsInView>(value),
    );
  }
}

String _$roomsInViewHash() => r'a601c722dbd2f082849a08ae82eeffa5c040f777';

@ProviderFor(backgroundConnections)
final backgroundConnectionsProvider = BackgroundConnectionsProvider._();

final class BackgroundConnectionsProvider
    extends
        $FunctionalProvider<
          BackgroundConnections,
          BackgroundConnections,
          BackgroundConnections
        >
    with $Provider<BackgroundConnections> {
  BackgroundConnectionsProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'backgroundConnectionsProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$backgroundConnectionsHash();

  @$internal
  @override
  $ProviderElement<BackgroundConnections> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  BackgroundConnections create(Ref ref) {
    return backgroundConnections(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(BackgroundConnections value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<BackgroundConnections>(value),
    );
  }
}

String _$backgroundConnectionsHash() =>
    r'15337568bff98e7f566e34d7482e8fb07921af4c';

/// How long the pages keep their connection after the app was left. Most
/// people who switch to another app come back at once.

@ProviderFor(backgroundNoticeDelay)
final backgroundNoticeDelayProvider = BackgroundNoticeDelayProvider._();

/// How long the pages keep their connection after the app was left. Most
/// people who switch to another app come back at once.

final class BackgroundNoticeDelayProvider
    extends $FunctionalProvider<Duration, Duration, Duration>
    with $Provider<Duration> {
  /// How long the pages keep their connection after the app was left. Most
  /// people who switch to another app come back at once.
  BackgroundNoticeDelayProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'backgroundNoticeDelayProvider',
        isAutoDispose: true,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$backgroundNoticeDelayHash();

  @$internal
  @override
  $ProviderElement<Duration> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  Duration create(Ref ref) {
    return backgroundNoticeDelay(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(Duration value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<Duration>(value),
    );
  }
}

String _$backgroundNoticeDelayHash() =>
    r'fa19dce1f931f33e6266fac52e149392d15d0a0f';
