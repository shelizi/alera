// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'lead_settings_sync_controller.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Null when the Host is too old. The account was checked by the other half of
/// the page.

@ProviderFor(leadSettingsRequest)
final leadSettingsRequestProvider = LeadSettingsRequestFamily._();

/// Null when the Host is too old. The account was checked by the other half of
/// the page.

final class LeadSettingsRequestProvider
    extends
        $FunctionalProvider<
          AsyncValue<LeadSettingsRequest?>,
          LeadSettingsRequest?,
          FutureOr<LeadSettingsRequest?>
        >
    with
        $FutureModifier<LeadSettingsRequest?>,
        $FutureProvider<LeadSettingsRequest?> {
  /// Null when the Host is too old. The account was checked by the other half of
  /// the page.
  LeadSettingsRequestProvider._({
    required LeadSettingsRequestFamily super.from,
    required ({String accountId, String origin}) super.argument,
  }) : super(
         retry: null,
         name: r'leadSettingsRequestProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$leadSettingsRequestHash();

  @override
  String toString() {
    return r'leadSettingsRequestProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<LeadSettingsRequest?> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<LeadSettingsRequest?> create(Ref ref) {
    final argument = this.argument as ({String accountId, String origin});
    return leadSettingsRequest(
      ref,
      accountId: argument.accountId,
      origin: argument.origin,
    );
  }

  @override
  bool operator ==(Object other) {
    return other is LeadSettingsRequestProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$leadSettingsRequestHash() =>
    r'27633b8f89d8c279c6e7596d72e63ff39037a5d7';

/// Null when the Host is too old. The account was checked by the other half of
/// the page.

final class LeadSettingsRequestFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<LeadSettingsRequest?>,
          ({String accountId, String origin})
        > {
  LeadSettingsRequestFamily._()
    : super(
        retry: null,
        name: r'leadSettingsRequestProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Null when the Host is too old. The account was checked by the other half of
  /// the page.

  LeadSettingsRequestProvider call({
    required String accountId,
    required String origin,
  }) => LeadSettingsRequestProvider._(
    argument: (accountId: accountId, origin: origin),
    from: this,
  );

  @override
  String toString() => r'leadSettingsRequestProvider';
}

@ProviderFor(LeadSettingsSyncController)
final leadSettingsSyncControllerProvider = LeadSettingsSyncControllerFamily._();

final class LeadSettingsSyncControllerProvider
    extends
        $AsyncNotifierProvider<
          LeadSettingsSyncController,
          LeadSettingsSyncState
        > {
  LeadSettingsSyncControllerProvider._({
    required LeadSettingsSyncControllerFamily super.from,
    required LeadSettingsRequest super.argument,
  }) : super(
         retry: null,
         name: r'leadSettingsSyncControllerProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$leadSettingsSyncControllerHash();

  @override
  String toString() {
    return r'leadSettingsSyncControllerProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  LeadSettingsSyncController create() => LeadSettingsSyncController();

  @override
  bool operator ==(Object other) {
    return other is LeadSettingsSyncControllerProvider &&
        other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$leadSettingsSyncControllerHash() =>
    r'd5162aa38ff756a70b835bcc308a9bf06063966a';

final class LeadSettingsSyncControllerFamily extends $Family
    with
        $ClassFamilyOverride<
          LeadSettingsSyncController,
          AsyncValue<LeadSettingsSyncState>,
          LeadSettingsSyncState,
          FutureOr<LeadSettingsSyncState>,
          LeadSettingsRequest
        > {
  LeadSettingsSyncControllerFamily._()
    : super(
        retry: null,
        name: r'leadSettingsSyncControllerProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  LeadSettingsSyncControllerProvider call(LeadSettingsRequest request) =>
      LeadSettingsSyncControllerProvider._(argument: request, from: this);

  @override
  String toString() => r'leadSettingsSyncControllerProvider';
}

abstract class _$LeadSettingsSyncController
    extends $AsyncNotifier<LeadSettingsSyncState> {
  late final _$args = ref.$arg as LeadSettingsRequest;
  LeadSettingsRequest get request => _$args;

  FutureOr<LeadSettingsSyncState> build(LeadSettingsRequest request);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref
            as $Ref<AsyncValue<LeadSettingsSyncState>, LeadSettingsSyncState>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<
                AsyncValue<LeadSettingsSyncState>,
                LeadSettingsSyncState
              >,
              AsyncValue<LeadSettingsSyncState>,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args));
  }
}
