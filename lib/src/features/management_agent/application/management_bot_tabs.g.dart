// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'management_bot_tabs.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(managementBotTabsRepository)
final managementBotTabsRepositoryProvider =
    ManagementBotTabsRepositoryProvider._();

final class ManagementBotTabsRepositoryProvider
    extends
        $FunctionalProvider<
          ManagementBotTabsRepository,
          ManagementBotTabsRepository,
          ManagementBotTabsRepository
        >
    with $Provider<ManagementBotTabsRepository> {
  ManagementBotTabsRepositoryProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'managementBotTabsRepositoryProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$managementBotTabsRepositoryHash();

  @$internal
  @override
  $ProviderElement<ManagementBotTabsRepository> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  ManagementBotTabsRepository create(Ref ref) {
    return managementBotTabsRepository(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(ManagementBotTabsRepository value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<ManagementBotTabsRepository>(value),
    );
  }
}

String _$managementBotTabsRepositoryHash() =>
    r'815c7808ae2d67d334239448079adad2c022f7a6';

@ProviderFor(managementDockChoiceRepository)
final managementDockChoiceRepositoryProvider =
    ManagementDockChoiceRepositoryProvider._();

final class ManagementDockChoiceRepositoryProvider
    extends
        $FunctionalProvider<
          ManagementDockChoiceRepository,
          ManagementDockChoiceRepository,
          ManagementDockChoiceRepository
        >
    with $Provider<ManagementDockChoiceRepository> {
  ManagementDockChoiceRepositoryProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'managementDockChoiceRepositoryProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$managementDockChoiceRepositoryHash();

  @$internal
  @override
  $ProviderElement<ManagementDockChoiceRepository> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  ManagementDockChoiceRepository create(Ref ref) {
    return managementDockChoiceRepository(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(ManagementDockChoiceRepository value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<ManagementDockChoiceRepository>(
        value,
      ),
    );
  }
}

String _$managementDockChoiceRepositoryHash() =>
    r'e2bc23076a02b81c6e8165bfe5b4af4c577a87be';

/// The chat in the main work area of this window. Closing its tab only closes
/// the view: the conversation, its Agent and the draft are untouched.

@ProviderFor(ManagementBotTabs)
final managementBotTabsProvider = ManagementBotTabsProvider._();

/// The chat in the main work area of this window. Closing its tab only closes
/// the view: the conversation, its Agent and the draft are untouched.
final class ManagementBotTabsProvider
    extends $NotifierProvider<ManagementBotTabs, ManagementBotTabsState> {
  /// The chat in the main work area of this window. Closing its tab only closes
  /// the view: the conversation, its Agent and the draft are untouched.
  ManagementBotTabsProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'managementBotTabsProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$managementBotTabsHash();

  @$internal
  @override
  ManagementBotTabs create() => ManagementBotTabs();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(ManagementBotTabsState value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<ManagementBotTabsState>(value),
    );
  }
}

String _$managementBotTabsHash() => r'636dbcce16161351c6ee8a755767a04e06e98481';

/// The chat in the main work area of this window. Closing its tab only closes
/// the view: the conversation, its Agent and the draft are untouched.

abstract class _$ManagementBotTabs extends $Notifier<ManagementBotTabsState> {
  ManagementBotTabsState build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref as $Ref<ManagementBotTabsState, ManagementBotTabsState>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<ManagementBotTabsState, ManagementBotTabsState>,
              ManagementBotTabsState,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
