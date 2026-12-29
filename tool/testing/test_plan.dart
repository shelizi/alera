/// One command to run, and why.
final class const TestRun({
  required final String name,
  required final String directory,
  required final List<String> reasons,

  /// Test files, each with the changes it belongs to, or empty for all tests of
  /// [directory]. Only for Dart.
  final Map<String, List<String>> files = const <String, List<String>>{},

  /// Arguments after `cargo`. Only for Rust.
  final List<String>? cargo,

  /// The same without filters, for when the filters match no test.
  final List<String>? cargoWithoutFilters,
});

final class const TestPlan({
  required final List<TestRun> runs,
  required final List<String> notes,
  required final List<String> withoutTests,
});
