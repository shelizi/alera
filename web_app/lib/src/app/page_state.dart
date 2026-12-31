import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'page_state.g.dart';

/// What a reload of the page brings back, as JSON values. Signing out clears
/// it, because it may hold unsaved text.
abstract interface class PageStateStore {
  /// Null when nothing was kept, or when it cannot be read.
  Object? read(String key);

  /// Null removes what was kept.
  void write(String key, Object? value);

  /// [write] for what must not be lost: when [value] does not fit, what was
  /// kept before stays. False then.
  bool keep(String key, Object value);

  void clear();
}

class MemoryPageState implements PageStateStore {
  final _values = <String, Object?>{};

  @override
  Object? read(String key) => _values[key];

  @override
  void write(String key, Object? value) =>
      value == null ? _values.remove(key) : _values[key] = value;

  @override
  bool keep(String key, Object value) {
    _values[key] = value;
    return true;
  }

  @override
  void clear() => _values.clear();
}

/// `main` supplies the browser store, which only compiles for the web.
@Riverpod(keepAlive: true)
PageStateStore pageStateStore(Ref ref) => MemoryPageState();

extension ReadPageState on PageStateStore {
  /// Reads [key] with [parse]. A damaged record counts as nothing.
  T? restore<T extends Object>(String key, T Function(Object value) parse) {
    final value = read(key);
    if (value == null) return null;
    try {
      return parse(value);
    } on Object {
      return null;
    }
  }

  Set<String> strings(String key) =>
      restore(key, (value) => {...(value as List).cast<String>()}) ?? {};
}
