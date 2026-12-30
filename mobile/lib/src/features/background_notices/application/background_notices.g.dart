// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'background_notices.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Tells the user what happened in the group chats while the app is not in
/// front. It owns one [HostNoticeLink] per paired Host, only while the user
/// turned it on.
///
/// Something has to listen to it for as long as the app runs, also without a
/// screen. See `main.dart`.

@ProviderFor(BackgroundNotices)
final backgroundNoticesProvider = BackgroundNoticesProvider._();

/// Tells the user what happened in the group chats while the app is not in
/// front. It owns one [HostNoticeLink] per paired Host, only while the user
/// turned it on.
///
/// Something has to listen to it for as long as the app runs, also without a
/// screen. See `main.dart`.
final class BackgroundNoticesProvider
    extends $AsyncNotifierProvider<BackgroundNotices, BackgroundNoticeState> {
  /// Tells the user what happened in the group chats while the app is not in
  /// front. It owns one [HostNoticeLink] per paired Host, only while the user
  /// turned it on.
  ///
  /// Something has to listen to it for as long as the app runs, also without a
  /// screen. See `main.dart`.
  BackgroundNoticesProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'backgroundNoticesProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$backgroundNoticesHash();

  @$internal
  @override
  BackgroundNotices create() => BackgroundNotices();
}

String _$backgroundNoticesHash() => r'0ea711ec25135c8b8f2f3c76f0fe3afb2634242f';

/// Tells the user what happened in the group chats while the app is not in
/// front. It owns one [HostNoticeLink] per paired Host, only while the user
/// turned it on.
///
/// Something has to listen to it for as long as the app runs, also without a
/// screen. See `main.dart`.

abstract class _$BackgroundNotices
    extends $AsyncNotifier<BackgroundNoticeState> {
  FutureOr<BackgroundNoticeState> build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref
            as $Ref<AsyncValue<BackgroundNoticeState>, BackgroundNoticeState>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<
                AsyncValue<BackgroundNoticeState>,
                BackgroundNoticeState
              >,
              AsyncValue<BackgroundNoticeState>,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
