/// How long the pages of the commit graph took, split into the Git query and
/// the work of laying the rows out. Only counts and milliseconds.
class GitHistoryPageTimes {
  static const slowQuery = Duration(milliseconds: 500);
  static const slowProjection = Duration(milliseconds: 16);
  static const summaryPages = 20;

  int _pages = 0;
  Duration _query = Duration.zero;
  Duration _slowestQuery = Duration.zero;
  Duration _projection = Duration.zero;
  Duration _slowestProjection = Duration.zero;

  /// Counts one page. Returns the line to write for a slow page, or for every
  /// [summaryPages] ordinary ones. [skipped] is how many rows came before it.
  String? note({
    required int skipped,
    required int rows,
    required Duration query,
    required Duration projection,
  }) {
    if (query >= slowQuery || projection >= slowProjection) {
      return 'slow git history page skipped=$skipped rows=$rows '
          'queryMs=${query.inMilliseconds} '
          'projectionMs=${projection.inMilliseconds}';
    }
    _pages++;
    _query += query;
    _projection += projection;
    if (query > _slowestQuery) _slowestQuery = query;
    if (projection > _slowestProjection) _slowestProjection = projection;
    if (_pages < summaryPages) return null;
    final line =
        'git history pages=$_pages queryMs=${_query.inMilliseconds} '
        'slowestQueryMs=${_slowestQuery.inMilliseconds} '
        'projectionMs=${_projection.inMilliseconds} '
        'slowestProjectionMs=${_slowestProjection.inMilliseconds}';
    _pages = 0;
    _query = _slowestQuery = _projection = _slowestProjection = Duration.zero;
    return line;
  }
}

final GitHistoryPageTimes gitHistoryPageTimes = GitHistoryPageTimes();
