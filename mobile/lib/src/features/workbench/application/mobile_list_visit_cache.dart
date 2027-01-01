import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'mobile_list_visit_cache.g.dart';

enum MobileListKind { workspaces, projects, agents }

typedef MobileListScope = (String, MobileListKind);

/// Display-only metadata: no paths, agent prompts or mutation records.
class const MobileListLabel({
  required final String title,
  final bool header = false,
  final int depth = 0,
});

class MobileListVisit {
  MobileListVisit(this.source, this.viewKey, this.labels, this.offset);
  final WeakReference<Object> source;
  final String viewKey;
  final List<MobileListLabel>? labels;
  double offset;
}

@Riverpod(keepAlive: true)
MobileListVisitCache mobileListVisitCache(Ref ref) => MobileListVisitCache();

class MobileListVisitCache {
  static const maxEntries = 16;
  static const maxLabels = 512;
  static const maxTitleCodeUnits = 256;
  static const maxViewKeyCodeUnits = 4096;
  final _visits = <MobileListScope, MobileListVisit>{};

  int get length => _visits.length;

  void forgetHost(String hostId) =>
      _visits.removeWhere((scope, _) => scope.$1 == hostId);

  MobileListVisit? visit(MobileListScope scope, Object? source) {
    final value = _visits[scope];
    if (source == null || !identical(value?.source.target, source)) return null;
    _visits.remove(scope);
    _visits[scope] = value!;
    return value;
  }

  void record(
    MobileListScope scope,
    Object source,
    String viewKey,
    List<MobileListLabel>? labels,
  ) {
    if (scope.$1.isEmpty ||
        scope.$1.length > 512 ||
        viewKey.length > maxViewKeyCodeUnits) {
      _visits.remove(scope);
      return;
    }
    final previous = visit(scope, source);
    final offset = previous?.viewKey == viewKey ? previous!.offset : 0.0;
    _visits.remove(scope);
    _visits[scope] = MobileListVisit(
      WeakReference(source),
      viewKey,
      labels == null || labels.length > maxLabels
          ? null
          : List.unmodifiable([
              for (final label in labels)
                MobileListLabel(
                  title: label.title.length <= maxTitleCodeUnits
                      ? label.title
                      : String.fromCharCodes(
                          label.title.runes.take(maxTitleCodeUnits ~/ 2),
                        ),
                  header: label.header,
                  depth: label.depth.clamp(0, 4),
                ),
            ]),
      offset,
    );
    while (_visits.length > maxEntries) {
      _visits.remove(_visits.keys.first);
    }
  }

  double offsetFor(MobileListScope scope, Object? source, String viewKey) {
    final current = visit(scope, source);
    return current?.viewKey == viewKey ? current!.offset : 0;
  }

  void saveOffset(
    MobileListScope scope,
    Object? source,
    String viewKey,
    double offset,
  ) {
    final current = visit(scope, source);
    if (current?.viewKey == viewKey && offset.isFinite && offset >= 0) {
      current!.offset = offset;
    }
  }
}
