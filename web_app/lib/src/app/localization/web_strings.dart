import 'package:alera_web/src/app/localization/web_strings_app.dart';
import 'package:alera_web/src/app/localization/web_strings_git.dart';
import 'package:alera_web/src/app/localization/web_strings_graph.dart';
import 'package:alera_web/src/app/localization/web_strings_quota_forecast.dart';
import 'package:alera_web/src/app/localization/web_strings_workbench.dart';

/// What only this app says, with zh-TW, zh-CN and ja. Words shared with the
/// Bots pages come from the catalog of `alera_management_ui`.
const webStrings = <String, List<String>>{
  ...appStrings,
  ...gitStrings,
  ...quotaForecastStrings,
  ...graphStrings,
  ...workbenchStrings,
};
