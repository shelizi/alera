import 'package:alera/src/core/build_flavor.dart';
import 'package:alera/src/features/projects/presentation/widgets/sidebar_brand_row.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('the header shows the name before add project', (tester) async {
    var addProjectTaps = 0;
    await tester.pumpWidget(
      ProviderScope(
        child: MaterialApp(
          home: Scaffold(
            body: Center(
              child: SizedBox(
                width: 300,
                child: SidebarBrandRow(onAddProject: () => addProjectTaps++),
              ),
            ),
          ),
        ),
      ),
    );

    final name = tester.getRect(find.text(kAleraAppName));
    final add = find.byTooltip('Add Project');
    expect(
      tester.getRect(find.byType(Image)).right,
      lessThanOrEqualTo(name.left),
    );
    expect(name.right, lessThanOrEqualTo(tester.getRect(add).left));
    await tester.tap(add);
    expect(addProjectTaps, 1);
  });
}
