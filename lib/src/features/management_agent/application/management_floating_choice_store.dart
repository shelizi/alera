import 'dart:convert';
import 'dart:io';
import 'dart:ui' show Rect;

import 'package:alera/src/shared/infra/storage/alera_support_directory.dart';
import 'package:path/path.dart' as p;
import 'package:uuid/uuid.dart';

/// What is remembered of the floating window: whether the small window was
/// last floating, its place in device pixels, and `Keep on Top`.
typedef ManagementFloatingChoice = ({bool floats, bool keepOnTop, Rect? place});

const ManagementFloatingChoice managementFloatingDefaults = (
  floats: false,
  keepOnTop: true,
  place: null,
);

abstract interface class ManagementFloatingChoiceRepository {
  Future<ManagementFloatingChoice> load();
  Future<void> save(ManagementFloatingChoice choice);
}

final class ManagementFloatingChoiceStore
    implements ManagementFloatingChoiceRepository {
  ManagementFloatingChoiceStore(this._directory);

  factory ManagementFloatingChoiceStore.localHost() =>
      ManagementFloatingChoiceStore(
        () async => Directory(
          p.join(
            (await aleraApplicationSupportDirectory()).path,
            'terminal_host',
          ),
        ),
      );

  final Future<Directory> Function() _directory;
  static const _maxBytes = 4096;

  Future<File> _file() async =>
      File(p.join((await _directory()).path, 'management-window-v1.json'));

  @override
  Future<ManagementFloatingChoice> load() async {
    final file = await _file();
    if (!await file.exists()) return managementFloatingDefaults;
    if (await file.length() > _maxBytes) {
      throw const FormatException('The choice is too large.');
    }
    final value = jsonDecode(await file.readAsString());
    if (value is! Map || value['version'] != 1) {
      throw const FormatException('Unsupported choice.');
    }
    return (
      floats: value['floats'] == true,
      keepOnTop: value['keepOnTop'] != false,
      place: _place(value['place']),
    );
  }

  static Rect? _place(Object? value) {
    if (value is! List || value.length != 4) return null;
    final sides = [
      for (final side in value)
        if (side is num && side.isFinite) side.toDouble(),
    ];
    if (sides.length != 4 || sides[2] <= 0 || sides[3] <= 0) return null;
    return Rect.fromLTWH(sides[0], sides[1], sides[2], sides[3]);
  }

  @override
  Future<void> save(ManagementFloatingChoice choice) async {
    final file = await _file();
    await file.parent.create(recursive: true);
    final temporary = File('${file.path}.${const Uuid().v4()}.tmp');
    final place = choice.place;
    try {
      await temporary.writeAsString(
        jsonEncode({
          'version': 1,
          'floats': choice.floats,
          'keepOnTop': choice.keepOnTop,
          'place': place == null
              ? null
              : [place.left, place.top, place.width, place.height],
        }),
        flush: true,
      );
      await temporary.rename(file.path);
    } finally {
      if (await temporary.exists()) await temporary.delete();
    }
  }
}
