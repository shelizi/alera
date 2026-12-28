import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/fonts/basic_terminal_font.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

/// One font file and the family it belongs to.
typedef FontFile = ({String family, String asset});

/// The font of terminals on a phone. Its letters are half as wide as they are
/// high, so a Chinese character fills exactly two columns.
const phoneTerminalFont = 'Iosevka Term';

const _basicTerminalFont = 'Alera Terminal Basic';

/// What a terminal draws with until its own font has arrived.
const terminalFontFallback = [_basicTerminalFont];

const List<FontFile> _essentialFonts = [
  (
    family: 'packages/lucide_icons_flutter/Lucide',
    asset: 'assets/fonts/Lucide-Used.ttf',
  ),
  (family: AleraTokens.fontFamily, asset: 'assets/fonts/Inter-Latin.ttf'),
  (family: 'MaterialIcons', asset: 'fonts/MaterialIcons-Regular.otf'),
];

const _mathFonts = {
  'Main': ['Regular', 'Italic', 'Bold', 'BoldItalic'],
  'Math': ['Italic', 'BoldItalic'],
  'AMS': ['Regular'],
  'Caligraphic': ['Regular', 'Bold'],
  'Fraktur': ['Regular', 'Bold'],
  'SansSerif': ['Regular', 'Bold', 'Italic'],
  'Script': ['Regular'],
  'Typewriter': ['Regular'],
  'Size1': ['Regular'],
  'Size2': ['Regular'],
  'Size3': ['Regular'],
  'Size4': ['Regular'],
};

List<FontFile> _laterFonts() => [
  if (isTouchDevice)
    for (final face in ['Regular', 'Bold'])
      (family: phoneTerminalFont, asset: 'assets/fonts/IosevkaTerm-$face.ttf'),
  (
    family: AleraTokens.monoFontFamily,
    asset: 'assets/fonts/JetBrainsMono-Variable.ttf',
  ),
  (
    family: 'packages/cupertino_icons/CupertinoIcons',
    asset: 'packages/cupertino_icons/assets/CupertinoIcons.ttf',
  ),
  // Formulas in chats.
  for (final MapEntry(key: name, value: faces) in _mathFonts.entries)
    for (final face in faces)
      (
        family: 'packages/flutter_math_fork/KaTeX_$name',
        asset:
            'packages/flutter_math_fork/lib/katex_fonts/fonts/'
            'KaTeX_$name-$face.ttf',
      ),
];

/// Loads the fonts instead of Flutter, which asks for every file once before
/// the first frame and leaves boxes in place of the ones that did not arrive.
/// `web/assets/FontManifest.json` is empty for that reason.
class WebFonts({
  final Future<ByteData> Function(String asset) _read = _readAsset,
  final Future<void> Function(String family, ByteData font) _register =
      _registerFont,
  final List<Duration> _pauses = const [
    Duration(seconds: 1),
    Duration(seconds: 3),
    Duration(seconds: 10),
    Duration(seconds: 30),
  ],
}) {
  static const _atOnce = 4;
  static const _patience = Duration(seconds: 30);
  static const _startLimit = Duration(seconds: 6);

  /// Completes when icons and text can be drawn, or when waiting longer would
  /// only keep the page empty. Everything still missing follows on its own.
  Future<void> start() async {
    await _register(
      _basicTerminalFont,
      ByteData.sublistView(base64Decode(basicTerminalFont)),
    );
    await loadAll(_essentialFonts).timeout(_startLimit, onTimeout: () {});
    unawaited(loadAll(_laterFonts()));
  }

  /// Asks again for every file that did not arrive, until all of them have.
  @visibleForTesting
  Future<void> loadAll(List<FontFile> fonts) async {
    var missing = fonts;
    for (var round = 0; missing.isNotEmpty; round++) {
      if (round > 0) {
        await Future<void>.delayed(
          _pauses[(round - 1).clamp(0, _pauses.length - 1)],
        );
      }
      final failed = <FontFile>[];
      for (var first = 0; first < missing.length; first += _atOnce) {
        await Future.wait([
          for (final font in missing.skip(first).take(_atOnce))
            _load(font).then((loaded) {
              if (!loaded) failed.add(font);
            }),
        ]);
      }
      missing = failed;
    }
  }

  Future<bool> _load(FontFile font) async {
    try {
      final bytes = await _read(font.asset).timeout(_patience);
      await _register(font.family, bytes);
      return true;
    } on Object catch (error) {
      debugPrint('Could not load ${font.asset}: ${error.runtimeType}');
      return false;
    }
  }

  static Future<ByteData> _readAsset(String asset) => rootBundle.load(asset);

  static Future<void> _registerFont(String family, ByteData font) =>
      (FontLoader(family)..addFont(Future.value(font))).load();
}
