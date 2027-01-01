#!/bin/sh
# Usage: package.sh LIBS OUT.tar.gz. Packs the libraries in LIBS, one folder per system, with the headers and CMake files.
set -e
libs=$(cd "$1" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
stage=$(mktemp -d)
mkdir "$stage/ferriskit-cpp"
cp -R "$libs" "$stage/ferriskit-cpp/lib"
cp -R "$here/include" "$here/CMakeLists.txt" "$here/ferriskitConfig.cmake" "$here/README.md" \
  "$here/../LICENSE" "$here/../THIRD_PARTY_NOTICES.md" "$stage/ferriskit-cpp/"
# COPYFILE_DISABLE keeps macOS from adding hidden files, which break unpacking on other systems.
COPYFILE_DISABLE=1 tar -czf "$2" -C "$stage" ferriskit-cpp
rm -r "$stage"
