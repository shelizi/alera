import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

/// What a surrounding app may do with the draft, without owning the composer.
abstract interface class ManagementComposerEditor {
  bool get editable;

  /// Changes the draft and moves the keyboard there. Nothing is ever sent.
  void edit(TextEditingValue Function(TextEditingValue draft) change);

  bool get attachable;

  /// Adds files to the draft. Nothing is ever sent.
  void attach(List<ManagementAttachment> files);
}

/// A project, a worktree or the Terminal of an Agent.
typedef ManagementRoomPlace = ({
  String projectId,
  String? workspaceId,
  String? tabId,
});

/// The composer of the group chat, which also takes places. Nothing is ever
/// sent.
abstract interface class ManagementRoomComposerEditor
    implements ManagementComposerEditor {
  /// What [choosePlace] would do, or null when it does nothing.
  String? placeHint(ManagementRoomPlace place);
  void choosePlace(ManagementRoomPlace place);
}

typedef ManagementComposerBuilder = Widget Function(
  BuildContext context,
  ManagementComposerEditor editor,
  Widget composer,
);

/// Pastes files when there are any, and text as usual otherwise.
class ManagementPasteFilesAction extends Action<PasteTextIntent> {
  ManagementPasteFilesAction(this.files, this.attach, {this.failed});
  final Future<List<ManagementAttachment>> Function() files;
  final ValueChanged<List<ManagementAttachment>> attach;

  /// Told why the files could not be pasted.
  final ValueChanged<Object>? failed;

  @override
  Object? invoke(PasteTextIntent intent) {
    final text = callingAction;
    unawaited(() async {
      var found = const <ManagementAttachment>[];
      try {
        found = await files();
      } catch (error) {
        // An unreadable picture must not take text pasting away.
        failed?.call(error);
      }
      if (found.isEmpty) {
        text?.invoke(intent);
      } else {
        attach(found);
      }
    }());
    return null;
  }
}

/// [kept] with [files] added, and what to say about those left out.
({List<ManagementAttachment> files, String? problem}) managementAttached(
  List<ManagementAttachment> kept,
  List<ManagementAttachment> files,
) {
  bool fits(ManagementAttachment file) =>
      (file.bytes?.length ?? 0) <= ManagementAgentClient.maxUpload;
  final next = [
    ...kept,
    for (final file in files)
      if (fits(file) &&
          (file.path == null || !kept.any((k) => k.path == file.path)))
        file,
  ];
  return (
    files: next.take(10).toList(),
    problem: !files.every(fits)
        ? 'A file is larger than 10 MB and was not attached.'
        : next.length > 10
        ? 'A message can hold 10 attachments.'
        : null,
  );
}

/// Why files could not be chosen.
String managementPickProblem(Object error) =>
    error is ManagementAttachmentTooLarge
    ? 'A file is larger than 10 MB and was not attached.'
    : 'The file could not be read.';
