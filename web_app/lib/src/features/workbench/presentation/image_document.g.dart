// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'image_document.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// A picture of the workspace, made smaller by the Host.

@ProviderFor(workspaceImage)
final workspaceImageProvider = WorkspaceImageFamily._();

/// A picture of the workspace, made smaller by the Host.

final class WorkspaceImageProvider
    extends
        $FunctionalProvider<
          AsyncValue<MobileWorkspaceImageReceipt>,
          MobileWorkspaceImageReceipt,
          FutureOr<MobileWorkspaceImageReceipt>
        >
    with
        $FutureModifier<MobileWorkspaceImageReceipt>,
        $FutureProvider<MobileWorkspaceImageReceipt> {
  /// A picture of the workspace, made smaller by the Host.
  WorkspaceImageProvider._({
    required WorkspaceImageFamily super.from,
    required (String, String, String) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'workspaceImageProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$workspaceImageHash();

  @override
  String toString() {
    return r'workspaceImageProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<MobileWorkspaceImageReceipt> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<MobileWorkspaceImageReceipt> create(Ref ref) {
    final argument = this.argument as (String, String, String);
    return workspaceImage(ref, argument.$1, argument.$2, argument.$3);
  }

  @override
  bool operator ==(Object other) {
    return other is WorkspaceImageProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$workspaceImageHash() => r'45f0774b4a5b50222d703a931c3b8c5ed64fa172';

/// A picture of the workspace, made smaller by the Host.

final class WorkspaceImageFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<MobileWorkspaceImageReceipt>,
          (String, String, String)
        > {
  WorkspaceImageFamily._()
    : super(
        retry: neverRetry,
        name: r'workspaceImageProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// A picture of the workspace, made smaller by the Host.

  WorkspaceImageProvider call(
    String runtimeId,
    String workspaceId,
    String path,
  ) => WorkspaceImageProvider._(
    argument: (runtimeId, workspaceId, path),
    from: this,
  );

  @override
  String toString() => r'workspaceImageProvider';
}
