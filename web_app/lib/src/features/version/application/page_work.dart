import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'page_work.g.dart';

/// What on this page a reload would disturb. Every owner of such a thing says
/// so here, and the update waits for all of them.
class PageWork {
  final _sources = <({bool Function() busy, bool lost})>[];

  /// Returns a function that takes [busy] away again. [lost] is whether a
  /// reload would lose it: what the page brings back is only a reason to wait.
  void Function() watch(bool Function() busy, {bool lost = true}) {
    final source = (busy: busy, lost: lost);
    _sources.add(source);
    return () => _sources.remove(source);
  }

  final _keepers = <void Function()>[];

  /// Returns a function that takes [keep] away again. It writes down what a
  /// reload is to bring back.
  void Function() keeper(void Function() keep) {
    _keepers.add(keep);
    return () => _keepers.remove(keep);
  }

  /// Called when the page is put aside, reloaded or closed.
  void keepForReload() {
    for (final keep in _keepers) {
      keep();
    }
  }

  /// Counts [work] as busy until it ends.
  Future<T> during<T>(Future<T> work) async {
    final done = watch(() => true);
    try {
      return await work;
    } finally {
      done();
    }
  }

  bool get busy => _sources.any((source) => source.busy());

  bool get wouldLose => _sources.any((source) => source.lost && source.busy());
}

@Riverpod(keepAlive: true)
PageWork pageWork(Ref ref) => PageWork();
