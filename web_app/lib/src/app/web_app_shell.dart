import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/account/presentation/sign_in_page.dart';
import 'package:alera_web/src/features/hosts/presentation/host_picker_page.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class const WebAppShell({super.key}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) =>
      ref.watch(webAccountControllerProvider) == null
      ? const SignInPage()
      : const HostPickerPage();
}
