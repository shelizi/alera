# Project-level configuration.
cmake_minimum_required(VERSION 3.14)
project(alera LANGUAGES CXX)

# The on-disk name of the executable. Driven by ALERA_FLAVOR so that a dev
# build coexists with an installed release build.
set(BINARY_NAME "alera-dev")
set(ALERA_APP_NAME "Alera Dev")
set(ALERA_APP_ID "dev.leynier.alera.dev")
if("$ENV{ALERA_FLAVOR}" STREQUAL "release")
  set(BINARY_NAME "Alera")
  set(ALERA_APP_NAME "Alera")
  set(ALERA_APP_ID "dev.leynier.alera")
endif()

# Explicit Windows UI smoke build: avoid forwarding to the user's Alera Dev.
# Production App ID remains unchanged unless the test env var is set.
if("$ENV{ALERA_E2E_DESKTOP}" STREQUAL "1")
  set(ALERA_APP_NAME "Alera Rope Save E2E")
  set(ALERA_APP_ID "dev.leynier.alera.rope-save-e2e")
endif()

# Explicitly opt in to modern CMake behaviors to avoid warnings with recent
# versions of CMake.
cmake_policy(VERSION 3.14...3.25)

# Define build configuration option.
get_property(IS_MULTICONFIG GLOBAL PROPERTY GENERATOR_IS_MULTI_CONFIG)
if(IS_MULTICONFIG)
  set(CMAKE_CONFIGURATION_TYPES "Debug;Profile;Release"
    CACHE STRING "" FORCE)
else()
  if(NOT CMAKE_BUILD_TYPE AND NOT CMAKE_CONFIGURATION_TYPES)
    set(CMAKE_BUILD_TYPE "Debug" CACHE
      STRING "Flutter build mode" FORCE)
    set_property(CACHE CMAKE_BUILD_TYPE PROPERTY STRINGS
      "Debug" "Profile" "Release")
  endif()
endif()
# Define settings for the Profile build mode.
set(CMAKE_EXE_LINKER_FLAGS_PROFILE "${CMAKE_EXE_LINKER_FLAGS_RELEASE}")
set(CMAKE_SHARED_LINKER_FLAGS_PROFILE "${CMAKE_SHARED_LINKER_FLAGS_RELEASE}")
set(CMAKE_C_FLAGS_PROFILE "${CMAKE_C_FLAGS_RELEASE}")
set(CMAKE_CXX_FLAGS_PROFILE "${CMAKE_CXX_FLAGS_RELEASE}")

# Use Unicode for all projects.
add_definitions(-DUNICODE -D_UNICODE)

# Compilation settings that should be applied to most targets.
#
# Be cautious about adding new options here, as plugins use this function by
# default. In most cases, you should add new options to specific targets instead
# of modifying this function.
function(APPLY_STANDARD_SETTINGS TARGET)
  target_compile_features(${TARGET} PUBLIC cxx_std_17)
  target_compile_options(${TARGET} PRIVATE /W4 /WX /wd4100)
  target_compile_options(${TARGET} PRIVATE /EHsc)
  target_compile_definitions(${TARGET} PRIVATE "_HAS_EXCEPTIONS=0")
  target_compile_definitions(${TARGET} PRIVATE "$<$<CONFIG:Debug>:_DEBUG>")
endfunction()

# Flutter library and tool build rules.
set(FLUTTER_MANAGED_DIR "${CMAKE_CURRENT_SOURCE_DIR}/flutter")
add_subdirectory(${FLUTTER_MANAGED_DIR})

# Application build; see runner/CMakeLists.txt.
add_subdirectory("runner")

find_program(CARGO_EXECUTABLE cargo)
if(NOT CARGO_EXECUTABLE)
  message(FATAL_ERROR "cargo executable is required to build the Alera CLI sidecar")
endif()

# The sidecar is the Rust crate rust/alera-cli (binary `alera.exe`); see
# linux/CMakeLists.txt for rationale. Windows uses a multi-config generator, so
# the build profile is selected with generator expressions at build time.
set(ALERA_CLI_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../rust")
set(ALERA_CLI_PROFILE_DIR "$<IF:$<CONFIG:Release>,release,debug>")
# Sibling of the native cargokit target (R:\c\n). Keep this short enough
# that ggml-vulkan's nested TryCompile object stays under MAX_PATH.
if(DEFINED ENV{ALERA_CARGOKIT_TEMP_DIR} AND NOT "$ENV{ALERA_CARGOKIT_TEMP_DIR}" STREQUAL "")
  set(ALERA_CLI_CARGO_TARGET_DIR "$ENV{ALERA_CARGOKIT_TEMP_DIR}/cli")
else()
  set(ALERA_CLI_CARGO_TARGET_DIR "$ENV{SystemDrive}/c/cli")
endif()
file(MAKE_DIRECTORY "${ALERA_CLI_CARGO_TARGET_DIR}")
# Cargo without --target writes host-layout <target-dir>/<profile>/alera.exe.
# A rustc target triple nested under that prefix is the other layout.
set(ALERA_CLI_HOST_OUTPUT "${ALERA_CLI_CARGO_TARGET_DIR}/${ALERA_CLI_PROFILE_DIR}/alera.exe")
set(ALERA_CLI_TRIPLE_OUTPUT "${ALERA_CLI_CARGO_TARGET_DIR}/x86_64-pc-windows-msvc/${ALERA_CLI_PROFILE_DIR}/alera.exe")
set(ALERA_CLI_STAGED "${CMAKE_CURRENT_BINARY_DIR}/sidecar/$<CONFIG>/alera.exe")
find_program(ALERA_NINJA_EXECUTABLE ninja)
if(NOT ALERA_NINJA_EXECUTABLE)
  message(FATAL_ERROR "Ninja is required to build the Windows Whisper backend")
endif()
if("$ENV{ALERA_E2E_DESKTOP}" STREQUAL "1" AND "$ENV{ALERA_E2E_REUSE_CLI}" STREQUAL "1")
  # Isolated GUI tests may explicitly select their prebuilt conformance CLI.
  # Never select it for a normal application build.
  set(ALERA_E2E_CLI_SOURCE "${ALERA_CLI_HOST_OUTPUT}")
  if(DEFINED ENV{ALERA_E2E_CLI_EXECUTABLE} AND NOT "$ENV{ALERA_E2E_CLI_EXECUTABLE}" STREQUAL "")
    file(TO_CMAKE_PATH "$ENV{ALERA_E2E_CLI_EXECUTABLE}" ALERA_E2E_CLI_SOURCE)
    if(NOT IS_ABSOLUTE "${ALERA_E2E_CLI_SOURCE}" OR
       NOT EXISTS "${ALERA_E2E_CLI_SOURCE}" OR IS_DIRECTORY "${ALERA_E2E_CLI_SOURCE}")
      message(FATAL_ERROR "ALERA_E2E_CLI_EXECUTABLE must name an existing absolute file")
    endif()
  endif()
  # With no explicit override, the selected configuration's copy command
  # fails if its prebuilt CLI is missing. Do not require Release for Debug.
  add_custom_target(alera_cli_sidecar ALL
    COMMAND "${CMAKE_COMMAND}" -E make_directory "${CMAKE_CURRENT_BINARY_DIR}/sidecar/$<CONFIG>"
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${ALERA_E2E_CLI_SOURCE}" "${ALERA_CLI_STAGED}"
    BYPRODUCTS "${ALERA_CLI_STAGED}"
    COMMENT "Reuse prebuilt CLI only for isolated Alera GUI benchmark"
    VERBATIM
  )
else()
add_custom_target(alera_cli_sidecar ALL
  # The sidecar shares whisper-rs-sys with the Flutter plugin. Use Ninja for
  # that nested CMake build to avoid MSBuild FileTracker's legacy path limit.
  # CMAKE_GENERATOR (not only the rustc target-specific form) is required so
  # vulkan-shaders-gen's nested cmake configure inherits Ninja.
  COMMAND "${CMAKE_COMMAND}" -E env
    "CARGO_TARGET_DIR=${ALERA_CLI_CARGO_TARGET_DIR}"
    "CMAKE_GENERATOR=Ninja"
    "CMAKE_GENERATOR_x86_64_pc_windows_msvc=Ninja"
    "CMAKE_MAKE_PROGRAM=${ALERA_NINJA_EXECUTABLE}"
    "CMAKE_MAKE_PROGRAM_x86_64_pc_windows_msvc=${ALERA_NINJA_EXECUTABLE}"
    "CFLAGS=/FS"
    "CXXFLAGS=/FS"
    "CL=/FS"
    "_CL_=/Z7 /FS"
    "GGML_CCACHE=OFF"
    "${CARGO_EXECUTABLE}" build --locked -p alera-cli --features local-whisper
    --profile $<IF:$<CONFIG:Release>,release,dev>
  COMMAND "${CMAKE_COMMAND}"
    "-DALERA_SIDECAR_HOST=${ALERA_CLI_HOST_OUTPUT}"
    "-DALERA_SIDECAR_TRIPLE=${ALERA_CLI_TRIPLE_OUTPUT}"
    "-DALERA_SIDECAR_STAGED=${ALERA_CLI_STAGED}"
    -P "${CMAKE_CURRENT_SOURCE_DIR}/stage_alera_sidecar.cmake"
  BYPRODUCTS "${ALERA_CLI_STAGED}"
  WORKING_DIRECTORY "${ALERA_CLI_DIR}"
  COMMENT "Building Alera CLI sidecar (Rust)"
  VERBATIM
)
endif()
add_dependencies(${BINARY_NAME} alera_cli_sidecar)

include("${CMAKE_CURRENT_SOURCE_DIR}/../tool/release/terminal_checkpoint_worker.cmake")
alera_add_terminal_checkpoint_worker("${CMAKE_CURRENT_SOURCE_DIR}/.."
  "${FLUTTER_MANAGED_DIR}/ephemeral/generated_config.cmake"
  "${CMAKE_CURRENT_BINARY_DIR}/terminal-checkpoint")
add_dependencies(${BINARY_NAME} alera_terminal_checkpoint_worker)

# Classic and GPUI share the Rust preview handler/worker. This tiny separate
# crate keeps Office COM dependencies out of Flutter's mobile and CLI crates.
set(ALERA_PREVIEW_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../native_preview")
set(ALERA_PREVIEW_TARGET_DIR "${ALERA_CLI_CARGO_TARGET_DIR}/../native-preview")
set(ALERA_PREVIEW_TARGET "x86_64-pc-windows-msvc")
if(CMAKE_GENERATOR_PLATFORM MATCHES "^[Aa][Rr][Mm]64$")
  set(ALERA_PREVIEW_TARGET "aarch64-pc-windows-msvc")
endif()
set(ALERA_PREVIEW_OUTPUT "${ALERA_PREVIEW_TARGET_DIR}/${ALERA_PREVIEW_TARGET}/${ALERA_CLI_PROFILE_DIR}")
set(ALERA_PREVIEW_STAGED "${CMAKE_CURRENT_BINARY_DIR}/native-preview/$<CONFIG>")
add_custom_target(alera_native_preview_sidecar ALL
  COMMAND "${CARGO_EXECUTABLE}" build --locked
    --manifest-path "${ALERA_PREVIEW_DIR}/Cargo.toml"
    --target "${ALERA_PREVIEW_TARGET}"
    --target-dir "${ALERA_PREVIEW_TARGET_DIR}"
    --profile $<IF:$<CONFIG:Release>,release,dev>
    --lib --bin alera-native-preview-worker
  COMMAND "${CMAKE_COMMAND}" -E make_directory "${ALERA_PREVIEW_STAGED}"
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different
    "${ALERA_PREVIEW_OUTPUT}/alera_native_preview.dll"
    "${ALERA_PREVIEW_OUTPUT}/alera-native-preview-worker.exe"
    "${ALERA_PREVIEW_STAGED}"
  BYPRODUCTS "${ALERA_PREVIEW_STAGED}/alera_native_preview.dll"
    "${ALERA_PREVIEW_STAGED}/alera-native-preview-worker.exe"
  WORKING_DIRECTORY "${ALERA_PREVIEW_DIR}"
  COMMENT "Building shared native document preview for Classic"
  VERBATIM
)
add_dependencies(${BINARY_NAME} alera_native_preview_sidecar)

# Generated plugin build rules, which manage building the plugins and adding
# them to the application.
include(flutter/generated_plugins.cmake)

if(TARGET flutter_local_notifications_windows)
  # MSVC 14.51 treats this plugin's current experimental coroutine header usage
  # as a hard error unless the compatibility warning is explicitly silenced.
  target_compile_definitions(flutter_local_notifications_windows PRIVATE
    "_SILENCE_EXPERIMENTAL_COROUTINE_DEPRECATION_WARNINGS")
endif()

if(TARGET webview_all_windows_plugin)
  # The web preview plugin includes the same deprecated coroutine header.
  target_compile_definitions(webview_all_windows_plugin PRIVATE
    "_SILENCE_EXPERIMENTAL_COROUTINE_DEPRECATION_WARNINGS")
endif()

# === Installation ===
# Support files are copied into place next to the executable, so that it can
# run in place. This is done instead of making a separate bundle (as on Linux)
# so that building and running from within Visual Studio will work.
set(BUILD_BUNDLE_DIR "$<TARGET_FILE_DIR:${BINARY_NAME}>")
# Make the "install" step default, as it's required to run.
set(CMAKE_VS_INCLUDE_INSTALL_TO_DEFAULT_BUILD 1)
# Always force the prefix so a stale CMake cache cannot leave
# CMAKE_INSTALL_PREFIX at a system path (e.g. Program Files).
set(CMAKE_INSTALL_PREFIX "${BUILD_BUNDLE_DIR}" CACHE PATH "..." FORCE)

set(INSTALL_BUNDLE_DATA_DIR "${CMAKE_INSTALL_PREFIX}/data")
set(INSTALL_BUNDLE_LIB_DIR "${CMAKE_INSTALL_PREFIX}")

install(TARGETS ${BINARY_NAME} RUNTIME DESTINATION "${CMAKE_INSTALL_PREFIX}"
  COMPONENT Runtime)

install(PROGRAMS "${ALERA_CLI_STAGED}"
  DESTINATION "${CMAKE_INSTALL_PREFIX}/resources/alera"
  COMPONENT Runtime)

install(PROGRAMS "${ALERA_TERMINAL_CHECKPOINT_OUTPUT}"
  DESTINATION "${CMAKE_INSTALL_PREFIX}/resources/alera"
  COMPONENT Runtime)

install(FILES "${ALERA_PREVIEW_STAGED}/alera_native_preview.dll"
              "${ALERA_PREVIEW_STAGED}/alera-native-preview-worker.exe"
  DESTINATION "${CMAKE_INSTALL_PREFIX}/resources/alera-preview"
  COMPONENT Runtime)

install(FILES "${FLUTTER_ICU_DATA_FILE}" DESTINATION "${INSTALL_BUNDLE_DATA_DIR}"
  COMPONENT Runtime)

install(FILES "${FLUTTER_LIBRARY}" DESTINATION "${INSTALL_BUNDLE_LIB_DIR}"
  COMPONENT Runtime)

if(PLUGIN_BUNDLED_LIBRARIES)
  install(FILES "${PLUGIN_BUNDLED_LIBRARIES}"
    DESTINATION "${INSTALL_BUNDLE_LIB_DIR}"
    COMPONENT Runtime)
  foreach(ALERA_PLUGIN_LIBRARY ${PLUGIN_BUNDLED_LIBRARIES})
    get_filename_component(ALERA_PLUGIN_LIBRARY_NAME
      "${ALERA_PLUGIN_LIBRARY}" NAME)
    if(ALERA_PLUGIN_LIBRARY_NAME STREQUAL "vulkan-1.dll")
      install(FILES "${ALERA_PLUGIN_LIBRARY}"
        DESTINATION "${CMAKE_INSTALL_PREFIX}/resources/alera"
        COMPONENT Runtime)
    endif()
  endforeach()
endif()

# Copy the native assets provided by the build.dart from all packages.
set(NATIVE_ASSETS_DIR "${PROJECT_BUILD_DIR}native_assets/windows/")
install(DIRECTORY "${NATIVE_ASSETS_DIR}"
   DESTINATION "${INSTALL_BUNDLE_LIB_DIR}"
   COMPONENT Runtime)

# Fully re-copy the assets directory on each build to avoid having stale files
# from a previous install.
set(FLUTTER_ASSET_DIR_NAME "flutter_assets")
install(CODE "
  file(REMOVE_RECURSE \"${INSTALL_BUNDLE_DATA_DIR}/${FLUTTER_ASSET_DIR_NAME}\")
  " COMPONENT Runtime)
install(DIRECTORY "${PROJECT_BUILD_DIR}/${FLUTTER_ASSET_DIR_NAME}"
  DESTINATION "${INSTALL_BUNDLE_DATA_DIR}" COMPONENT Runtime)

# Install the AOT library on non-Debug builds only.
install(FILES "${AOT_LIBRARY}" DESTINATION "${INSTALL_BUNDLE_DATA_DIR}"
  CONFIGURATIONS Profile;Release
  COMPONENT Runtime)
