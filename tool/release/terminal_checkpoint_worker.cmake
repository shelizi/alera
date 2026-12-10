# Build the portable checkpoint helper from the same pinned xterm package
# resolution used by the Flutter app. Install it beside the Rust CLI.
function(alera_add_terminal_checkpoint_worker REPO_ROOT FLUTTER_CONFIG OUTPUT_DIR)
  include("${FLUTTER_CONFIG}")
  if(WIN32)
    set(DART_EXE "${FLUTTER_ROOT}/bin/cache/dart-sdk/bin/dart.exe")
    set(WORKER_NAME "alera-terminal-checkpoint.exe")
  else()
    set(DART_EXE "${FLUTTER_ROOT}/bin/cache/dart-sdk/bin/dart")
    set(WORKER_NAME "alera-terminal-checkpoint")
  endif()
  if(NOT EXISTS "${DART_EXE}")
    message(FATAL_ERROR "Pinned Flutter Dart SDK required to build terminal checkpoint helper: ${DART_EXE}")
  endif()
  set(PACKAGES "${REPO_ROOT}/.dart_tool/package_config.json")
  set(SOURCE "${REPO_ROOT}/tool/terminal_checkpoint_worker.dart")
  set(OUTPUT "${OUTPUT_DIR}/${WORKER_NAME}")
  file(GLOB_RECURSE XTERM_SOURCES CONFIGURE_DEPENDS
    "${REPO_ROOT}/third_party/xterm/core/lib/*.dart")
  add_custom_command(OUTPUT "${OUTPUT}"
    COMMAND "${CMAKE_COMMAND}" -E make_directory "${OUTPUT_DIR}"
    COMMAND "${DART_EXE}" compile exe "--packages=${PACKAGES}"
      "${SOURCE}" -o "${OUTPUT}"
    DEPENDS "${SOURCE}" "${PACKAGES}" "${DART_EXE}" ${XTERM_SOURCES}
    WORKING_DIRECTORY "${REPO_ROOT}"
    COMMENT "Building shared xterm terminal checkpoint helper"
    VERBATIM)
  add_custom_target(alera_terminal_checkpoint_worker ALL DEPENDS "${OUTPUT}")
  set(ALERA_TERMINAL_CHECKPOINT_OUTPUT "${OUTPUT}" PARENT_SCOPE)
endfunction()
