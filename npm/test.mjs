// Run `npm run build` first. Checks the package the way a project uses it.
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { FerrisKitError, run, tools } from "ferriskit";

assert.equal(run("json-to-yaml", { text: '{"b": 1, "a": "అ"}', options: { sort_keys: true } }).text.trim(), "a: అ\nb: 1");
assert.ok(tools().length > 250);
assert.ok(tools().find((t) => t.id === "pdf-merge").inputs.length);
assert.equal(run("base64-encode", { text: "x".repeat(300_000) }).text.length, 400_000);
assert.notEqual(run("uuid").text, run("uuid").text);

const folder = mkdtempSync(join(tmpdir(), "ferriskit-"));
try {
  const page = (text) => run("text-to-pdf", { text }).files[0];
  const first = join(folder, "first page.pdf");
  writeFileSync(first, page("one").bytes);
  const merged = run("pdf-merge", { files: [first, page("two")] });
  assert.equal(Buffer.from(merged.files[0].bytes).subarray(0, 4).toString(), "%PDF");
  assert.equal(merged.info.total_pages, "2");

  const json = join(folder, "data.json");
  writeFileSync(json, '{"a": 1}');
  assert.equal(run("json-to-yaml", { files: [json] }).text.trim(), "a: 1"); // a text tool reads a file as text
  assert.equal(run("sha256", { files: [json] }).text, run("sha256", { text: '{"a": 1}' }).text);
} finally {
  rmSync(folder, { recursive: true });
}

assert.throws(() => run("no-such-tool"), FerrisKitError);
assert.throws(() => run("uuid", { options: { nope: 1 } }), /no option `nope`/);
assert.throws(() => run("pdf-info", { files: [{ name: "a.pdf", bytes: Buffer.from("not a pdf") }] }), FerrisKitError);

// In the repository, the version must move together with the Rust one.
const cargo = new URL("../Cargo.toml", import.meta.url);
if (existsSync(cargo)) {
  const { version } = JSON.parse(readFileSync(new URL("./package.json", import.meta.url), "utf8"));
  assert.ok(readFileSync(cargo, "utf8").includes(`\nversion = "${version}"`), "npm/package.json and Cargo.toml versions differ");
}
console.log("ok");
