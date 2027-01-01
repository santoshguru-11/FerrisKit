# FerrisKit for C and C++

254 offline tools for PDFs, images, data, text and more, as a ready-built library. Nothing is uploaded. It works on Linux (x86-64 and ARM64), macOS, and Windows (x86-64, MSVC), with CMake 3.24 or later and C++17.

In `CMakeLists.txt`:

```cmake
include(FetchContent)
FetchContent_Declare(ferriskit
  URL https://github.com/santoshguru-11/FerrisKit/releases/latest/download/ferriskit-cpp.tar.gz)
FetchContent_MakeAvailable(ferriskit)

target_link_libraries(my_app PRIVATE ferriskit::ferriskit)
```

For builds that never change, replace `latest/download` with `download/v1.2.3`, a real release.

```cpp
#include <ferriskit.hpp>
#include <iostream>

int main() {
    std::cout << ferriskit::run("json-to-yaml", {R"({"a": 1})"}).text;

    auto merged = ferriskit::run("pdf-merge", {"", {ferriskit::read_file("a.pdf"), ferriskit::read_file("b.pdf")}});
    ferriskit::write_file("merged.pdf", merged.files.at(0));
}
```

- An input is `{text, files, options}`. Options are text, such as `{{"target_kb", "200"}}`, and `tools_json()` lists every tool with its options.
- A tool that can't do its job throws `ferriskit::error`.
- From plain C, use `ferriskit.h`, which explains each function.
- Your program needs the library next to it when it runs. On Windows, copy it after building:

```cmake
add_custom_command(TARGET my_app POST_BUILD
  COMMAND ${CMAKE_COMMAND} -E copy_if_different $<TARGET_RUNTIME_DLLS:my_app> $<TARGET_FILE_DIR:my_app>)
```

The web app, the packages for other languages, the `fk` command and the MCP server for AI agents are at [github.com/santoshguru-11/FerrisKit](https://github.com/santoshguru-11/FerrisKit).
