/// Where [path] is after [from] became [to], or null when it is neither [from]
/// nor inside it.
String? movedPath(String path, String from, String to) => path == from
    ? to
    : path.startsWith('$from/')
    ? '$to${path.substring(from.length)}'
    : null;

bool isPathAtOrIn(String path, String folder) =>
    movedPath(path, folder, folder) != null;
