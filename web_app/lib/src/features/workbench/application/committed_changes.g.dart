// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'committed_changes.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// The changes of all files between two commits, one after the other.

@ProviderFor(committedPatches)
final committedPatchesProvider = CommittedPatchesFamily._();

/// The changes of all files between two commits, one after the other.

final class CommittedPatchesProvider
    extends
        $FunctionalProvider<AsyncValue<PatchList>, PatchList, Stream<PatchList>>
    with $FutureModifier<PatchList>, $StreamProvider<PatchList> {
  /// The changes of all files between two commits, one after the other.
  CommittedPatchesProvider._({
    required CommittedPatchesFamily super.from,
    required (
      String,
      String, {
      String commit,
      String? baseCommit,
      bool wholeFile,
    })
    super.argument,
  }) : super(
         retry: neverRetry,
         name: r'committedPatchesProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$committedPatchesHash();

  @override
  String toString() {
    return r'committedPatchesProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $StreamProviderElement<PatchList> $createElement($ProviderPointer pointer) =>
      $StreamProviderElement(pointer);

  @override
  Stream<PatchList> create(Ref ref) {
    final argument =
        this.argument
            as (
              String,
              String, {
              String commit,
              String? baseCommit,
              bool wholeFile,
            });
    return committedPatches(
      ref,
      argument.$1,
      argument.$2,
      commit: argument.commit,
      baseCommit: argument.baseCommit,
      wholeFile: argument.wholeFile,
    );
  }

  @override
  bool operator ==(Object other) {
    return other is CommittedPatchesProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$committedPatchesHash() => r'2f84a20e639f0feea036aff61ce283a4df6ebd12';

/// The changes of all files between two commits, one after the other.

final class CommittedPatchesFamily extends $Family
    with
        $FunctionalFamilyOverride<
          Stream<PatchList>,
          (String, String, {String commit, String? baseCommit, bool wholeFile})
        > {
  CommittedPatchesFamily._()
    : super(
        retry: neverRetry,
        name: r'committedPatchesProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// The changes of all files between two commits, one after the other.

  CommittedPatchesProvider call(
    String runtimeId,
    String workspaceId, {
    required String commit,
    required String? baseCommit,
    required bool wholeFile,
  }) => CommittedPatchesProvider._(
    argument: (
      runtimeId,
      workspaceId,
      commit: commit,
      baseCommit: baseCommit,
      wholeFile: wholeFile,
    ),
    from: this,
  );

  @override
  String toString() => r'committedPatchesProvider';
}
