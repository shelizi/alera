import 'package:alera_shared/review_comment_task_list.dart';
import 'package:test/test.dart';

void main() {
  group('findReviewCommentTaskListItems', () {
    test(
      'keeps fences open across trailing info, shorter, and mismatched markers',
      () {
        const body = '''
````markdown
- [ ] inside-open
```closing-with-info
~~~
```
- [ ] still-inside
````
- [ ] outside
''';

        final items = findReviewCommentTaskListItems(body);

        expect(items, hasLength(1));
        expect(body.substring(items.single.markerOffset - 1), '[ ] outside\n');
      },
    );

    test(
      'ignores fences indented by four spaces and skips unclosed fences',
      () {
        const body = '''
    ```
- [ ] visible
```
- [ ] hidden-to-eof
''';

        final items = findReviewCommentTaskListItems(body);

        expect(items, hasLength(1));
        expect(
          toggleReviewCommentTaskListItem(body, 0),
          body.replaceFirst('[ ] visible', '[x] visible'),
        );
      },
    );

    test('handles nested quote markers and tab indentation', () {
      const body = '> > - [ ] quoted\n\t- [X] tabbed\n';

      final items = findReviewCommentTaskListItems(body);

      expect(items.map((item) => item.checked), <bool>[false, true]);
      expect(
        toggleReviewCommentTaskListItem(body, 0),
        '> > - [x] quoted\n\t- [X] tabbed\n',
      );
      expect(
        toggleReviewCommentTaskListItem(body, 1),
        '> > - [ ] quoted\n\t- [ ] tabbed\n',
      );
    });
  });

  group('toggleReviewCommentTaskListItem', () {
    test('returns null for negative indices', () {
      expect(toggleReviewCommentTaskListItem('- [ ] item\n', -1), isNull);
    });
  });
}
