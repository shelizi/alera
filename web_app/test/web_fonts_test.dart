import 'dart:io';
import 'dart:typed_data';

import 'package:alera_web/src/app/fonts/web_fonts.dart';
import 'package:flutter_test/flutter_test.dart';

/// The characters a font file has, from the table in format 4 or 12.
Set<int> _charactersOf(Uint8List file) {
  final font = ByteData.sublistView(file);
  final characters = <int>{};
  for (var table = 0; table < font.getUint16(4); table++) {
    final entry = 12 + table * 16;
    if (String.fromCharCodes(file, entry, entry + 4) != 'cmap') continue;
    final cmap = font.getUint32(entry + 8);
    for (var index = 0; index < font.getUint16(cmap + 2); index++) {
      final at = cmap + font.getUint32(cmap + 8 + index * 8);
      if (font.getUint16(at) == 4) {
        final size = font.getUint16(at + 6);
        for (var segment = 0; segment < size; segment += 2) {
          final last = font.getUint16(at + 14 + segment);
          final first = font.getUint16(at + 16 + size + segment);
          for (var code = first; code <= last && code != 0xffff; code++) {
            characters.add(code);
          }
        }
      }
    }
  }
  return characters;
}

void main() {
  test('asks again for a font until it has arrived', () async {
    final asked = <String, int>{};
    final registered = <String>[];
    final fonts = WebFonts(
      read: (asset) async {
        final times = asked[asset] = (asked[asset] ?? 0) + 1;
        if (asset == 'broken' && times < 3) throw StateError('cut off');
        return ByteData(1);
      },
      register: (family, _) async => registered.add(family),
      pauses: const [Duration.zero],
    );
    await fonts.loadAll(const [
      (family: 'Broken', asset: 'broken'),
      (family: 'Good', asset: 'good'),
    ]);
    expect(registered, ['Good', 'Broken']);
    expect(asked, {'broken': 3, 'good': 1});
  });

  test('every icon in the sources is in the font', () {
    final used = <String>{};
    for (final folder in ['lib', '../packages', '../mobile/lib']) {
      for (final file in Directory(folder).listSync(recursive: true)) {
        if (file is! File || !file.path.endsWith('.dart')) continue;
        used.addAll(
          RegExp(r'LucideIcons\.(\w+)')
              .allMatches(file.readAsStringSync())
              .map((match) => match[1]!),
        );
      }
    }
    final config = File('.dart_tool/package_config.json').readAsStringSync();
    final root = RegExp(
      r'"name": "lucide_icons_flutter",\s*"rootUri": "([^"]+)"',
    ).firstMatch(config)![1]!;
    final icons = {
      for (final match
          in RegExp(r'IconData (\w+) = const IconData\((\d+)').allMatches(
            File.fromUri(Uri.parse('$root/lib/lucide_icons.dart'))
                .readAsStringSync(),
          ))
        match[1]!: int.parse(match[2]!),
    };
    final inFont = _charactersOf(
      File('assets/fonts/Lucide-Used.ttf').readAsBytesSync(),
    );
    expect(used, isNotEmpty);
    expect(
      used.where(
        (name) => icons.containsKey(name) && !inFont.contains(icons[name]),
      ),
      isEmpty,
      reason: 'Run tool/subset_fonts.py',
    );
  });
}
