import 'package:alera_web/src/features/account/domain/web_device_name.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('formats common desktop and mobile browsers', () {
    expect(
      formatBrowserDeviceName(
        'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36',
      ),
      'Chrome・Windows',
    );
    expect(
      formatBrowserDeviceName(
        'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0',
      ),
      'Edge・Windows',
    );
    expect(
      formatBrowserDeviceName(
        'Mozilla/5.0 (Macintosh; Intel Mac OS X 14_5) AppleWebKit/605.1.15 Version/17.5 Safari/605.1.15',
      ),
      'Safari・macOS',
    );
    expect(
      formatBrowserDeviceName(
        'Mozilla/5.0 (X11; Linux x86_64; rv:132.0) Gecko/20100101 Firefox/132.0',
      ),
      'Firefox・Linux',
    );
    expect(
      formatBrowserDeviceName(
        'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 Chrome/131.0.0.0 Mobile Safari/537.36',
      ),
      'Chrome・Android',
    );
    expect(
      formatBrowserDeviceName(
        'Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 Version/18.1 Mobile/15E148 Safari/604.1',
      ),
      'Safari・iOS',
    );
    expect(
      formatBrowserDeviceName(
        'Mozilla/5.0 (iPad; CPU OS 18_1 like Mac OS X) AppleWebKit/605.1.15 Version/18.1 Mobile/15E148 Safari/604.1',
      ),
      'Safari・iPadOS',
    );
    expect(
      formatBrowserDeviceName(
        'Mozilla/5.0 (Macintosh; Intel Mac OS X 14_5) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36 OPR/114.0.0.0',
      ),
      'Opera・macOS',
    );
    expect(formatBrowserDeviceName('', platform: 'MacIntel'), 'macOS');
    expect(formatBrowserDeviceName(null), defaultWebDeviceName);
  });
}
