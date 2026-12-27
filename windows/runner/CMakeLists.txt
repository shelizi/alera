cmake_minimum_required(VERSION 3.14)
project(runner LANGUAGES CXX)

# Define the application target. To change its name, change BINARY_NAME in the
# top-level CMakeLists.txt, not the value here, or `flutter run` will no longer
# work.
#
# Any new source files that you add to the application should be added here.
add_executable(${BINARY_NAME} WIN32
  "floating_window_channel.cpp"
  "flutter_window.cpp"
  "main.cpp"
  "utils.cpp"
  "win32_app_menu.cpp"
  "win32_dark_mode.cpp"
  "win32_desktop_presence.cpp"
  "win32_document_preview.cpp"
  "win32_file_drag.cpp"
  "win32_floating_window.cpp"
  "win32_rich_clipboard.cpp"
  "win32_single_instance.cpp"
  "win32_tab_drag_preview.cpp"
  "win32_window.cpp"
  "${FLUTTER_MANAGED_DIR}/generated_plugin_registrant.cc"
  "Runner.rc"
  "runner.exe.manifest"
)

# Apply the standard set of build settings. This can be removed for applications
# that need different build settings.
apply_standard_settings(${BINARY_NAME})

# Add preprocessor definitions for the build version.
target_compile_definitions(${BINARY_NAME} PRIVATE "FLUTTER_VERSION=\"${FLUTTER_VERSION}\"")
target_compile_definitions(${BINARY_NAME} PRIVATE "FLUTTER_VERSION_MAJOR=${FLUTTER_VERSION_MAJOR}")
target_compile_definitions(${BINARY_NAME} PRIVATE "FLUTTER_VERSION_MINOR=${FLUTTER_VERSION_MINOR}")
target_compile_definitions(${BINARY_NAME} PRIVATE "FLUTTER_VERSION_PATCH=${FLUTTER_VERSION_PATCH}")
target_compile_definitions(${BINARY_NAME} PRIVATE "FLUTTER_VERSION_BUILD=${FLUTTER_VERSION_BUILD}")

# Disable Windows macros that collide with C++ standard library functions.
target_compile_definitions(${BINARY_NAME} PRIVATE "NOMINMAX")

# Flavor-aware display name (wide literal) for the window title and app menu.
target_compile_definitions(${BINARY_NAME} PRIVATE ALERA_APP_NAME=L"${ALERA_APP_NAME}")
target_compile_definitions(${BINARY_NAME} PRIVATE ALERA_APP_ID=L"${ALERA_APP_ID}")

# The disposable Windows MCP fixture may start a second real Flutter Shell.
# Production releases never accept the alternate instance identity.
if("$ENV{ALERA_E2E_DESKTOP}" STREQUAL "1")
  target_compile_definitions(${BINARY_NAME} PRIVATE ALERA_MCP_E2E_SECOND_SHELL=1)
endif()

# Add dependency libraries and include directories. Add any application-specific
# dependencies here.
target_link_libraries(${BINARY_NAME} PRIVATE flutter flutter_wrapper_app flutter_wrapper_plugin)
target_link_libraries(${BINARY_NAME} PRIVATE "comctl32.lib" "dwmapi.lib" "shell32.lib" "gdi32.lib" "ole32.lib" "windowscodecs.lib")
target_include_directories(${BINARY_NAME} PRIVATE "${CMAKE_SOURCE_DIR}")

# Run the Flutter tool portions of the build. This must not be removed.
add_dependencies(${BINARY_NAME} flutter_assemble)
