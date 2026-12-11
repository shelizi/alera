import 'package:flutter_test/flutter_test.dart';

import 'management_session_cache_cases.dart';

void main() {
  test(
    'management session paging, deduplication, isolation and local cache',
    runManagementSessionCacheCases,
  );
  test(
    'management RPC always addresses the exact session and generation',
    runManagementRpcCases,
  );
}
