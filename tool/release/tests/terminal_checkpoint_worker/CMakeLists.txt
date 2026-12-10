# Minimal packaging smoke test. Configure with -DALERA_FLUTTER_ROOT=<SDK>
# after flutter pub get at repository root; build then install to a test prefix.
cmake_minimum_required(VERSION 3.14)
project(alera_checkpoint_worker_smoke NONE)
get_filename_component(REPO_ROOT "${CMAKE_CURRENT_LIST_DIR}/../../../.." ABSOLUTE)
if(NOT DEFINED ALERA_FLUTTER_ROOT)
  message(FATAL_ERROR "Set ALERA_FLUTTER_ROOT to the pinned Flutter SDK")
endif()
file(WRITE "${CMAKE_CURRENT_BINARY_DIR}/flutter_config.cmake"
  "set(FLUTTER_ROOT \"${ALERA_FLUTTER_ROOT}\")\n")
include("${REPO_ROOT}/tool/release/terminal_checkpoint_worker.cmake")
alera_add_terminal_checkpoint_worker("${REPO_ROOT}"
  "${CMAKE_CURRENT_BINARY_DIR}/flutter_config.cmake"
  "${CMAKE_CURRENT_BINARY_DIR}/worker")
install(PROGRAMS "${ALERA_TERMINAL_CHECKPOINT_OUTPUT}" DESTINATION resources/alera)
