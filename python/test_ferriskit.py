"""Checks the installed package: `pip install` a wheel, then run this file."""
import tempfile
from pathlib import Path

import ferriskit

assert ferriskit.run("json-to-yaml", '{"b": 1, "a": "\u0c05"}', sort_keys=True).text.strip() == "a: \u0c05\nb: 1"
assert "a = 1" in ferriskit.run("data-convert", '{"a": 1}', from_="json", to="toml").text
assert len(ferriskit.tools()) > 250
assert len(ferriskit.run("base64-encode", "x" * 300_000).text) == 400_000

with tempfile.TemporaryDirectory() as folder:
    pages = []
    for name in ("one", "two"):
        made = ferriskit.run("text-to-pdf", name, output=Path(folder, name + ".pdf"))
        pages += made.files
    merged = Path(folder, "merged file.pdf")
    result = ferriskit.run("pdf-merge", files=pages, output=merged)
    assert [f.resolve() for f in result.files] == [merged.resolve()] and merged.read_bytes().startswith(b"%PDF")
    assert result.info["total_pages"] == "2", result
    before = merged.read_bytes()
    for bad in (
        lambda: ferriskit.run("pdf-merge", files=pages, output=merged),
        lambda: ferriskit.run("no-such-tool"),
        lambda: ferriskit.run("uuid", nope=1),
        lambda: ferriskit.run("pdf-info", files=Path(folder, "missing.pdf")),
    ):
        try:
            bad()
        except ferriskit.FerrisKitError:
            pass
        else:
            raise AssertionError("should have failed")
    assert merged.read_bytes() == before

print("ok")
