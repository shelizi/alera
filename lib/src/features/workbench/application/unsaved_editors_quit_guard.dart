enum UnsavedEditorsChoice { save, discard, cancel }

/// Keeps the app open while an editor still owns unsaved content, unless the
/// user saves it or gives it up.
final class const UnsavedEditorsQuitGuard() {
  /// Returns true if no editor is dirty, if the user chose to lose the edits,
  /// or if the user chose to save and every write has completed successfully.
  ///
  /// [tabIds] is snapshotted to tolerate a native close during the dialog.
  /// A second dirty check catches edits made while the save is pending.
  Future<bool> confirm({
    required Iterable<String> tabIds,
    required bool Function(String tabId) isDirty,
    required Future<UnsavedEditorsChoice> Function(List<String> dirtyTabIds)
    ask,
    required Future<void> Function(String tabId) save,
    void Function(Object error)? onSaveFailure,
  }) async {
    final ids = tabIds.toSet();
    final dirty = ids.where(isDirty).toList(growable: false);
    if (dirty.isEmpty) return true;
    switch (await ask(List<String>.unmodifiable(dirty))) {
      case UnsavedEditorsChoice.cancel:
        return false;
      case UnsavedEditorsChoice.discard:
        return true;
      case UnsavedEditorsChoice.save:
        break;
    }
    for (final id in dirty) {
      // A tab can be closed while the confirmation is visible.
      if (!isDirty(id)) continue;
      try {
        await save(id);
        if (isDirty(id)) {
          throw StateError('Editor $id still contains unsaved changes');
        }
      } catch (error) {
        onSaveFailure?.call(error);
        return false;
      }
    }
    if (ids.any(isDirty)) {
      onSaveFailure?.call(
        StateError('New unsaved changes appeared while quitting Alera'),
      );
      return false;
    }
    return true;
  }
}
