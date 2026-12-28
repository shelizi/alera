// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'workspace_blame.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Who last changed each line of the saved file. The Host answers a few lines
/// at a time, so more of them follow.

@ProviderFor(workspaceBlame)
final workspaceBlameProvider = WorkspaceBlameFamily._();

/// Who last changed each line of the saved file. The Host answers a few lines
/// at a time, so more of them follow.

final class WorkspaceBlameProvider
    extends
        $FunctionalProvider<
          AsyncValue<MobileGitBlamePage>,
          MobileGitBlamePage,
          Stream<MobileGitBlamePage>
        >
    with
        $FutureModifier<MobileGitBlamePage>,
        $StreamProvider<MobileGitBlamePage> {
  /// Who last changed each line of the saved file. The Host answers a few lines
  /// at a time, so more of them follow.
  WorkspaceBlameProvider._({
    required WorkspaceBlameFamily super.from,
    required (String, String, String) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'workspaceBlameProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$workspaceBlameHash();

  @override
  String toString() {
    return r'workspaceBlameProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $StreamProviderElement<MobileGitBlamePage> $createElement(
    $ProviderPointer pointer,
  ) => $StreamProviderElement(pointer);

  @override
  Stream<MobileGitBlamePage> create(Ref ref) {
    final argument = this.argument as (String, String, String);
    return workspaceBlame(ref, argument.$1, argument.$2, argument.$3);
  }

  @override
  bool operator ==(Object other) {
    return other is WorkspaceBlameProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$workspaceBlameHash() => r'05c28df534f6917b415c3338f1294e98f01be8ba';

/// Who last changed each line of the saved file. The Host answers a few lines
/// at a time, so more of them follow.

final class WorkspaceBlameFamily extends $Family
    with
        $FunctionalFamilyOverride<
          Stream<MobileGitBlamePage>,
          (String, String, String)
        > {
  WorkspaceBlameFamily._()
    : super(
        retry: neverRetry,
        name: r'workspaceBlameProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Who last changed each line of the saved file. The Host answers a few lines
  /// at a time, so more of them follow.

  WorkspaceBlameProvider call(
    String runtimeId,
    String workspaceId,
    String path,
  ) => WorkspaceBlameProvider._(
    argument: (runtimeId, workspaceId, path),
    from: this,
  );

  @override
  String toString() => r'workspaceBlameProvider';
}
