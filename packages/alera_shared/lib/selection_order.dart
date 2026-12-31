/// Returns a sorted copy ordered by case-insensitive name, exact name, then id.
List<T> sortByNameThenId<T>(
  Iterable<T> values, {
  required String Function(T value) nameOf,
  required String Function(T value) idOf,
}) {
  return <T>[...values]
    ..sort(
      (left, right) => compareByNameThenId(
        left,
        right,
        nameOf: nameOf,
        idOf: idOf,
      ),
    );
}

/// Compares values by case-insensitive name, exact name, then id.
int compareByNameThenId<T>(
  T left,
  T right, {
  required String Function(T value) nameOf,
  required String Function(T value) idOf,
}) {
  final leftName = nameOf(left);
  final rightName = nameOf(right);
  final normalizedOrder = leftName.toLowerCase().compareTo(
    rightName.toLowerCase(),
  );
  if (normalizedOrder != 0) return normalizedOrder;

  final nameOrder = leftName.compareTo(rightName);
  if (nameOrder != 0) return nameOrder;

  return idOf(left).compareTo(idOf(right));
}
