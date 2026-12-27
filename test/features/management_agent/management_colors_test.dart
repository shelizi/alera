import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera_management_ui/src/management_colors.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('the chat marks states with the colors of the app', () {
    expect(ManagementColors.working, AleraTokens.info);
    expect(ManagementColors.waiting, AleraTokens.warning);
    expect(ManagementColors.onWaiting, AleraTokens.onAccent);
    expect(ManagementColors.done, AleraTokens.success);
  });
}
