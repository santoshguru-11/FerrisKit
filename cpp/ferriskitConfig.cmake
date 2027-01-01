# Defines ferriskit::ferriskit from the library built for this system.
if(NOT TARGET ferriskit::ferriskit)
  if(APPLE)
    set(_ferriskit_lib "macos/libferriskit_c.dylib") # Both kinds of Mac in one file.
  elseif(WIN32 AND MSVC AND CMAKE_SIZEOF_VOID_P EQUAL 8 AND NOT CMAKE_CXX_COMPILER_ARCHITECTURE_ID MATCHES "ARM")
    set(_ferriskit_lib "windows-x86_64/ferriskit_c.dll")
  elseif(CMAKE_SYSTEM_NAME STREQUAL "Linux" AND CMAKE_SYSTEM_PROCESSOR MATCHES "^(x86_64|amd64|AMD64)$")
    set(_ferriskit_lib "linux-x86_64/libferriskit_c.so")
  elseif(CMAKE_SYSTEM_NAME STREQUAL "Linux" AND CMAKE_SYSTEM_PROCESSOR MATCHES "^(aarch64|arm64)$")
    set(_ferriskit_lib "linux-arm64/libferriskit_c.so")
  else()
    message(FATAL_ERROR "FerrisKit has no library for ${CMAKE_SYSTEM_NAME} ${CMAKE_SYSTEM_PROCESSOR} with this compiler. "
                        "It has Linux (x86-64, ARM64), macOS, and Windows (x86-64, MSVC).")
  endif()

  add_library(ferriskit::ferriskit SHARED IMPORTED GLOBAL)
  set_target_properties(ferriskit::ferriskit PROPERTIES
    IMPORTED_LOCATION "${CMAKE_CURRENT_LIST_DIR}/lib/${_ferriskit_lib}"
    INTERFACE_INCLUDE_DIRECTORIES "${CMAKE_CURRENT_LIST_DIR}/include"
    INTERFACE_COMPILE_FEATURES cxx_std_17)
  if(WIN32)
    set_target_properties(ferriskit::ferriskit PROPERTIES IMPORTED_IMPLIB "${CMAKE_CURRENT_LIST_DIR}/lib/${_ferriskit_lib}.lib")
  endif()
  unset(_ferriskit_lib)
endif()
