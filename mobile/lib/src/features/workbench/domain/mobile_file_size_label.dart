/// A short file size for list rows, such as `13.4 KB`.
String mobileFileSizeLabel(int bytes) {
  if (bytes < 1024) return '$bytes B';
  var value = bytes / 1024;
  var unit = 0;
  const units = ['KB', 'MB', 'GB', 'TB'];
  // 1023.95 and above would print as 1024.0 of the smaller unit.
  while (value >= 1023.95 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  final text = value >= 99.95
      ? value.round().toString()
      : value.toStringAsFixed(1);
  return '$text ${units[unit]}';
}

/// The size of a file in a transfer or a preview, such as `13.4 KiB`. It stops
/// at MiB, which is what those screens have always shown.
String mobileBinarySizeLabel(int bytes) => bytes < 1024
    ? '$bytes B'
    : bytes < 1024 * 1024
    ? '${(bytes / 1024).toStringAsFixed(1)} KiB'
    : '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MiB';
