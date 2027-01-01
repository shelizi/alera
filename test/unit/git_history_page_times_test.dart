import 'package:alera/src/features/workbench/application/git_history_page_times.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const quick = Duration(milliseconds: 2);

  test('writes a slow page at once and ordinary ones together', () {
    final times = GitHistoryPageTimes();
    expect(
      times.note(
        skipped: 50,
        rows: 50,
        query: GitHistoryPageTimes.slowQuery,
        projection: quick,
      ),
      'slow git history page skipped=50 rows=50 queryMs=500 projectionMs=2',
    );
    for (var page = 1; page < GitHistoryPageTimes.summaryPages; page++) {
      expect(
        times.note(skipped: 0, rows: 50, query: quick, projection: quick),
        isNull,
      );
    }
    expect(
      times.note(skipped: 0, rows: 50, query: quick, projection: quick),
      'git history pages=20 queryMs=40 slowestQueryMs=2 projectionMs=40 '
      'slowestProjectionMs=2',
    );
  });
}
