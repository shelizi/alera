/// Keeps one signed-in session across a page reload, or for the next visit.
abstract interface class WebSessionStore {
  /// The saved session, or null when there is none this tab may use.
  Future<String?> load();

  /// [remember] says whether it outlives the tab. Null leaves that as it is.
  void save(String session, {bool? remember});

  void clear();

  /// Whether the session outlives this tab.
  bool get remembered;

  /// Whether [load] found a remembered session that another tab is using.
  bool get openElsewhere;
}
