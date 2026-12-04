// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'mobile_existing_tabs_provider.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// The catalog is a deliberately on-demand snapshot, not a background
/// history index. Typing into the search field never makes new Host requests.

@ProviderFor(mobileExistingTabs)
final mobileExistingTabsProvider = MobileExistingTabsFamily._();

/// The catalog is a deliberately on-demand snapshot, not a background
/// history index. Typing into the search field never makes new Host requests.

final class MobileExistingTabsProvider
    extends
        $FunctionalProvider<
          AsyncValue<MobileExistingTabsCatalog>,
          MobileExistingTabsCatalog,
          FutureOr<MobileExistingTabsCatalog>
        >
    with
        $FutureModifier<MobileExistingTabsCatalog>,
        $FutureProvider<MobileExistingTabsCatalog> {
  /// The catalog is a deliberately on-demand snapshot, not a background
  /// history index. Typing into the search field never makes new Host requests.
  MobileExistingTabsProvider._({
    required MobileExistingTabsFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'mobileExistingTabsProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$mobileExistingTabsHash();

  @override
  String toString() {
    return r'mobileExistingTabsProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  $FutureProviderElement<MobileExistingTabsCatalog> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<MobileExistingTabsCatalog> create(Ref ref) {
    final argument = this.argument as String;
    return mobileExistingTabs(ref, argument);
  }

  @override
  bool operator ==(Object other) {
    return other is MobileExistingTabsProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$mobileExistingTabsHash() =>
    r'90e243ab5a92861c49475d3652b0874d04b4b326';

/// The catalog is a deliberately on-demand snapshot, not a background
/// history index. Typing into the search field never makes new Host requests.

final class MobileExistingTabsFamily extends $Family
    with
        $FunctionalFamilyOverride<FutureOr<MobileExistingTabsCatalog>, String> {
  MobileExistingTabsFamily._()
    : super(
        retry: null,
        name: r'mobileExistingTabsProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// The catalog is a deliberately on-demand snapshot, not a background
  /// history index. Typing into the search field never makes new Host requests.

  MobileExistingTabsProvider call(String hostId) =>
      MobileExistingTabsProvider._(argument: hostId, from: this);

  @override
  String toString() => r'mobileExistingTabsProvider';
}
