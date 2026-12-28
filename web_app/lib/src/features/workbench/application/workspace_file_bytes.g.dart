// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'workspace_file_bytes.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// A whole file that is not text. The Host sends it in parts.

@ProviderFor(workspaceFileBytes)
final workspaceFileBytesProvider = WorkspaceFileBytesFamily._();

/// A whole file that is not text. The Host sends it in parts.

final class WorkspaceFileBytesProvider
    extends
        $FunctionalProvider<
          AsyncValue<Uint8List>,
          Uint8List,
          FutureOr<Uint8List>
        >
    with $FutureModifier<Uint8List>, $FutureProvider<Uint8List> {
  /// A whole file that is not text. The Host sends it in parts.
  WorkspaceFileBytesProvider._({
    required WorkspaceFileBytesFamily super.from,
    required (String, String, String) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'workspaceFileBytesProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$workspaceFileBytesHash();

  @override
  String toString() {
    return r'workspaceFileBytesProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<Uint8List> $createElement($ProviderPointer pointer) =>
      $FutureProviderElement(pointer);

  @override
  FutureOr<Uint8List> create(Ref ref) {
    final argument = this.argument as (String, String, String);
    return workspaceFileBytes(ref, argument.$1, argument.$2, argument.$3);
  }

  @override
  bool operator ==(Object other) {
    return other is WorkspaceFileBytesProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$workspaceFileBytesHash() =>
    r'e51d3ad5646c3c9016c4ec99f4400abc07fc42b4';

/// A whole file that is not text. The Host sends it in parts.

final class WorkspaceFileBytesFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<Uint8List>,
          (String, String, String)
        > {
  WorkspaceFileBytesFamily._()
    : super(
        retry: neverRetry,
        name: r'workspaceFileBytesProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// A whole file that is not text. The Host sends it in parts.

  WorkspaceFileBytesProvider call(
    String runtimeId,
    String workspaceId,
    String path,
  ) => WorkspaceFileBytesProvider._(
    argument: (runtimeId, workspaceId, path),
    from: this,
  );

  @override
  String toString() => r'workspaceFileBytesProvider';
}
