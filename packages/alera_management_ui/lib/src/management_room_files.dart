import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart';

import 'management_composer_editor.dart';

/// The files of the message being written in the group chat. They stay with
/// its text while the chat is closed.
class ManagementRoomFiles extends ChangeNotifier {
  ManagementRoomFiles(this._memory);
  final ManagementSessionMemory Function() _memory;
  bool _disposed = false;
  String? _problem;

  List<ManagementAttachment> get items => _memory().roomAttachments;
  String? get problem => _problem;

  void add(List<ManagementAttachment> files) {
    if (files.isEmpty) return;
    final next = managementAttached(items, files);
    _set(next.files, next.problem);
  }

  void remove(ManagementAttachment item) => _set([
    for (final kept in items)
      if (!identical(kept, item)) kept,
  ]);

  void clear() => _set(const []);

  Future<void> pick(
    Future<List<ManagementAttachment>> Function() choose,
  ) async {
    try {
      add(await choose());
    } catch (error) {
      _set(items, managementPickProblem(error));
    }
  }

  void _set(List<ManagementAttachment> files, [String? problem]) {
    _memory().roomAttachments = files;
    _problem = problem;
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}
