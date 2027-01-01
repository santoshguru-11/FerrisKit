// FerrisKit for C++17: 254 offline tools for PDFs, images, data, text and more.
//
//     auto yaml = ferriskit::run("json-to-yaml", {R"({"a": 1})"}).text;
//     auto merged = ferriskit::run("pdf-merge", {"", {ferriskit::read_file("a.pdf"), ferriskit::read_file("b.pdf")}});
#pragma once

#include "ferriskit.h"

#include <filesystem>
#include <fstream>
#include <iterator>
#include <map>
#include <memory>
#include <stdexcept>
#include <string>
#include <vector>

namespace ferriskit {

// A tool could not do its job. what() says why.
struct error : std::runtime_error {
    using std::runtime_error::runtime_error;
};

struct file {
    std::string name;
    std::string data; // The contents, which may be binary.
};

namespace detail {
inline std::string copy(ferriskit_view view) { return view.data ? std::string(view.data, view.size) : std::string(); }
inline std::string utf8(const std::filesystem::path &path) {
    const auto text = path.u8string(); // Another type since C++20.
    return {text.begin(), text.end()};
}
} // namespace detail

// Reads a file from disk, for `input::files`.
inline file read_file(const std::filesystem::path &path) {
    std::ifstream in(path, std::ios::binary);
    if (!in) throw error("could not read " + detail::utf8(path));
    return {detail::utf8(path.filename()), {std::istreambuf_iterator<char>(in), {}}};
}

// Writes a file that a tool made.
inline void write_file(const std::filesystem::path &path, const file &made) {
    std::ofstream out(path, std::ios::binary);
    out.write(made.data.data(), static_cast<std::streamsize>(made.data.size()));
    out.close();
    if (!out) throw error("could not write " + detail::utf8(path));
}

struct input {
    std::string text = {};
    std::vector<file> files = {};
    // The tool's options, such as {"target_kb", "200"}. tools_json() lists them.
    std::map<std::string, std::string> options = {};
};

struct result {
    std::string text = {};
    std::string html = {}; // A formatted version, for the tools that make one.
    std::vector<file> files = {}; // Nothing is written to disk.
    std::map<std::string, std::string> info = {}; // Details, such as page counts and sizes.
};

// Runs one tool. Different threads may run tools at the same time.
inline result run(const std::string &tool, const input &in = {}) {
    std::unique_ptr<ferriskit_input, decltype(&ferriskit_input_free)> given(ferriskit_input_new(), ferriskit_input_free);
    if (!in.text.empty() || in.files.empty()) ferriskit_input_text(given.get(), in.text.data(), in.text.size());
    for (const auto &f : in.files) ferriskit_input_file(given.get(), f.name.c_str(), f.data.data(), f.data.size());
    for (const auto &[name, value] : in.options) ferriskit_input_option(given.get(), name.c_str(), value.c_str());

    std::unique_ptr<ferriskit_output, decltype(&ferriskit_output_free)> made(ferriskit_run(tool.c_str(), given.get()), ferriskit_output_free);
    const auto *out = made.get();
    if (auto why = ferriskit_output_error(out); why.data) throw error(detail::copy(why));

    result done{detail::copy(ferriskit_output_text(out)), detail::copy(ferriskit_output_html(out)), {}, {}};
    for (size_t i = 0; i < ferriskit_output_file_count(out); i++)
        done.files.push_back({detail::copy(ferriskit_output_file_name(out, i)), detail::copy(ferriskit_output_file_data(out, i))});
    for (size_t i = 0; i < ferriskit_output_info_count(out); i++)
        done.info[detail::copy(ferriskit_output_info_name(out, i))] = detail::copy(ferriskit_output_info_value(out, i));
    return done;
}

// Every tool with its options under "inputs", as JSON.
inline std::string tools_json() { return detail::copy(ferriskit_tools_json()); }

} // namespace ferriskit
