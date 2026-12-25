/// Keeps one signed-in session across a page reload.
abstract interface class WebSessionStore {
  /// The saved session, or null when there is none this tab may use.
  Future<String?> load();

  void save(String session);

  void clear();
}
