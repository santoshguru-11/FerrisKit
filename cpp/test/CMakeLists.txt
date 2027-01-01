# Uses the packed archive the way a project does: cmake -B build -DARCHIVE=/path/to/ferriskit-cpp.tar.gz
cmake_minimum_required(VERSION 3.24)
project(ferriskit_test LANGUAGES C CXX)
if(NOT CMAKE_CXX_STANDARD)
  set(CMAKE_CXX_STANDARD 17)
endif()

include(FetchContent)
FetchContent_Declare(ferriskit URL "${ARCHIVE}")
FetchContent_MakeAvailable(ferriskit)

enable_testing()
foreach(name test_cpp test_c)
  file(GLOB source "${name}.c*")
  add_executable(${name} ${source})
  target_link_libraries(${name} PRIVATE ferriskit::ferriskit)
  if(WIN32)
    add_custom_command(TARGET ${name} POST_BUILD
      COMMAND ${CMAKE_COMMAND} -E copy_if_different $<TARGET_RUNTIME_DLLS:${name}> $<TARGET_FILE_DIR:${name}>)
  endif()
  add_test(NAME ${name} COMMAND ${name})
endforeach()
