import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/hosts/presentation/host_picker_page.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

class _Places implements WorkbenchPlaceStore {
  @override
  String? read() => null;

  @override
  void write(String? place) {}
}

void main() {
  testWidgets('a Host list that failed with the network is asked again', (
    tester,
  ) async {
    var asked = 0;
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          workbenchPlaceStoreProvider.overrideWithValue(_Places()),
          onlineHostsProvider.overrideWith((_) async {
            asked++;
            throw const AleraCloudException('Unavailable.', statusCode: 503);
          }),
        ],
        child: const MaterialApp(home: HostPickerPage()),
      ),
    );
    await tester.pump();
    await tester.pump(const Duration(seconds: 6));
    await tester.pump();
    expect(asked, greaterThan(1));
    await tester.pumpWidget(const SizedBox());
  });
}
