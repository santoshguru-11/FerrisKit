#include "ferriskit.hpp"
#include <iostream>
#include <thread>

namespace fk = ferriskit;

#define CHECK(what) \
    if (!(what)) { std::cerr << "line " << __LINE__ << ": " #what "\n"; return 1; }

template <class Run> bool fails(Run run) {
    try { run(); } catch (const fk::error &e) { return *e.what() != 0; }
    return false;
}

int main() {
    CHECK(fk::run("json-to-yaml", {"{\"b\": 1, \"a\": \"\xE0\xB0\x85\"}", {}, {{"sort_keys", "true"}}}).text.rfind("a: \xE0\xB0\x85\nb: 1", 0) == 0);
    CHECK(fk::run("base64-encode", {std::string(300'000, 'x')}).text.size() == 400'000);
    CHECK(fk::run("uuid").text != fk::run("uuid").text);
    CHECK(fk::tools_json().find("\"pdf-merge\"") != std::string::npos);

    const auto path = std::filesystem::temp_directory_path() / "ferriskit first page.pdf";
    fk::write_file(path, fk::run("text-to-pdf", {"one"}).files.at(0));
    const auto merged = fk::run("pdf-merge", {"", {fk::read_file(path), fk::run("text-to-pdf", {"two"}).files.at(0)}});
    std::filesystem::remove(path);
    CHECK(merged.files.at(0).data.rfind("%PDF", 0) == 0);
    CHECK(merged.info.at("total_pages") == "2");

    const fk::file json{"data.json", "{\"a\": 1}"};
    CHECK(fk::run("json-to-yaml", {"", {json}}).text.rfind("a: 1", 0) == 0); // A text tool reads a file as text.
    const fk::file binary{"data.bin", std::string("\xFF\x00\xFE", 3)};
    CHECK(fk::run("sha256", {"", {binary}}).text != fk::run("sha256", {"", {json}}).text);

    CHECK(fails([] { fk::run("no-such-tool"); }));
    CHECK(fails([] { fk::run("uuid", {"", {}, {{"nope", "1"}}}); }));
    CHECK(fails([] { fk::run("json-to-yaml", {"\xFF"}); }));
    CHECK(fails([] { fk::run("pdf-info", {"", {{"a.pdf", "not a pdf"}}}); }));
    CHECK(fails([] { fk::read_file("missing.pdf"); }));

    std::vector<std::thread> threads;
    std::vector<std::string> made(8);
    for (size_t i = 0; i < made.size(); i++)
        threads.emplace_back([&made, i] { made[i] = fk::run("json-to-yaml", {"{\"n\": " + std::to_string(i) + "}"}).text; });
    for (auto &thread : threads) thread.join();
    for (size_t i = 0; i < made.size(); i++) CHECK(made[i].rfind("n: " + std::to_string(i), 0) == 0);

    std::cout << "ok\n";
}
