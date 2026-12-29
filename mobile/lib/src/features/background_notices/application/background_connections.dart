/// Lets the connection of the pages take over from the one of the background.
/// The relay keeps one connection per phone and closes the older one.
class BackgroundConnections {
  final _yields = <String, Future<void> Function()>{};

  void add(String hostId, Future<void> Function() yieldToPages) =>
      _yields[hostId] = yieldToPages;

  void remove(String hostId) => _yields.remove(hostId);

  /// Done once no other connection to this Host is left.
  Future<void> yieldToPages(String hostId) async {
    final yieldToPages = _yields[hostId];
    if (yieldToPages == null) return;
    // The page may still set its connection up, which nobody can watch yet.
    await null;
    await yieldToPages();
  }
}
