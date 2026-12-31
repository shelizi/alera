import 'dart:convert';
import 'dart:js_interop';

import 'package:alera_web/src/features/version/domain/web_build.dart';
import 'package:web/web.dart' as web;

/// Asks the server which build it has now. Null when it does not say.
Future<DateTime?> readServedBuildTime() async {
  final response = await web.window
      .fetch('version.json'.toJS, web.RequestInit(cache: 'no-store'))
      .toDart;
  if (!response.ok) return null;
  return servedBuildTime(jsonDecode((await response.text().toDart).toDart));
}
