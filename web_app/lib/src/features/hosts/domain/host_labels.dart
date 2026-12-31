import 'dart:math' as math;

/// What each Host is called, by its id. Hosts that share a name also get the
/// end of their id, which stays the same and tells nothing about the computer.
Map<String, String> hostLabels(Iterable<({String id, String name})> hosts) {
  final byName = <String, Set<String>>{};
  for (final host in hosts) {
    byName.putIfAbsent(_same(host.name), () => {}).add(host.id);
  }
  return {
    for (final host in hosts)
      host.id: switch (byName[_same(host.name)]!) {
        final ids when ids.length > 1 =>
          '${host.name.trim()} (${_end(host.id, ids)})',
        _ => host.name,
      },
  };
}

String _same(String name) => name.trim().toLowerCase();

/// As short as possible, but at least four characters.
String _end(String id, Set<String> ids) {
  for (var length = 4; ; length++) {
    String end(String id) => id.substring(math.max(0, id.length - length));
    if (length >= id.length ||
        ids.where((other) => end(other) == end(id)).length == 1) {
      return end(id).toUpperCase();
    }
  }
}
