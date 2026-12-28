// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'language_navigation.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// The languages the Host can look up definitions in for this workspace.

@ProviderFor(navigableLanguages)
final navigableLanguagesProvider = NavigableLanguagesFamily._();

/// The languages the Host can look up definitions in for this workspace.

final class NavigableLanguagesProvider
    extends
        $FunctionalProvider<
          AsyncValue<Set<String>>,
          Set<String>,
          FutureOr<Set<String>>
        >
    with $FutureModifier<Set<String>>, $FutureProvider<Set<String>> {
  /// The languages the Host can look up definitions in for this workspace.
  NavigableLanguagesProvider._({
    required NavigableLanguagesFamily super.from,
    required (String, String) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'navigableLanguagesProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$navigableLanguagesHash();

  @override
  String toString() {
    return r'navigableLanguagesProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<Set<String>> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<Set<String>> create(Ref ref) {
    final argument = this.argument as (String, String);
    return navigableLanguages(ref, argument.$1, argument.$2);
  }

  @override
  bool operator ==(Object other) {
    return other is NavigableLanguagesProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$navigableLanguagesHash() =>
    r'dbf78853bb6752c5664fe41318eadf0524268eb4';

/// The languages the Host can look up definitions in for this workspace.

final class NavigableLanguagesFamily extends $Family
    with $FunctionalFamilyOverride<FutureOr<Set<String>>, (String, String)> {
  NavigableLanguagesFamily._()
    : super(
        retry: neverRetry,
        name: r'navigableLanguagesProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// The languages the Host can look up definitions in for this workspace.

  NavigableLanguagesProvider call(String runtimeId, String workspaceId) =>
      NavigableLanguagesProvider._(
        argument: (runtimeId, workspaceId),
        from: this,
      );

  @override
  String toString() => r'navigableLanguagesProvider';
}
