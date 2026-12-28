/// The ID in a line of `agy models`, which is the ID, a tab and a name. Such a
/// line was also saved as the model in profiles and settings.
String listedModelId(String line) => line.split('\t').first.trim();

/// The name behind the ID, or null when the line has only an ID.
String? listedModelName(String line) {
  final tab = line.indexOf('\t');
  final name = tab < 0 ? '' : line.substring(tab).trim();
  return name.isEmpty ? null : name;
}
