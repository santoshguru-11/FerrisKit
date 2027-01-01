"use strict";
const fs = require("node:fs");
const path = require("node:path");

const ENGINE = require.resolve("./engine/engine.js");
let list;

class FerrisKitError extends Error {
  name = "FerrisKitError";
}

function tools() {
  return structuredClone((list ??= JSON.parse(require(ENGINE).tools())));
}

function find(name) {
  tools();
  const tool = list.find((t) => t.id === name || t.aliases.some((a) => a.id === name));
  if (!tool) throw new FerrisKitError(`unknown tool \`${name}\`. tools() lists them`);
  return tool;
}

function read(file) {
  if (typeof file !== "string" && !(file instanceof URL)) return file;
  const name = path.basename(file instanceof URL ? file.pathname : file);
  return { name, bytes: fs.readFileSync(file) };
}

/** Only for the image types that the tools don't recognise from the contents. */
function guessMime(name) {
  const type = { ".svg": "svg+xml", ".gif": "gif", ".bmp": "bmp", ".tif": "tiff", ".tiff": "tiff" }[path.extname(name).toLowerCase()];
  return type ? `image/${type}` : "";
}

function run(name, { text, files = [], options = {} } = {}) {
  const tool = find(name);
  const takesFiles = tool.inputs.some((i) => i.kind.type.startsWith("file"));
  const params = {};
  for (const [key, value] of Object.entries(options)) {
    if (value === undefined || value === null) continue;
    if (key === "text" || key === "files" || !tool.inputs.some((i) => i.name === key)) {
      const known = tool.inputs.map((i) => i.name).filter((n) => n !== "text" && n !== "files");
      throw new FerrisKitError(`\`${name}\` has no option \`${key}\`. Options: ${known.join(", ") || "none"}`);
    }
    params[key] = String(value);
  }
  const given = files.map(read);
  if (text === undefined && given.length && !takesFiles) text = Buffer.from(given[0].bytes).toString();

  const input = {
    text: text ?? null,
    secondary_text: null,
    files: given.map((f) => ({ name: f.name, mime: f.mime ?? guessMime(f.name), bytes: [] })),
    params,
  };
  let output, contents;
  try {
    [output, contents] = require(ENGINE).run(name, JSON.stringify(input), given.map((f) => f.bytes));
  } catch (e) {
    if (typeof e === "string") throw new FerrisKitError(e);
    delete require.cache[ENGINE]; // A crash can leave the engine broken, so the next call starts a fresh one.
    throw new FerrisKitError("the tool crashed on that input", { cause: e });
  }
  const { text: made, html, files: saved, metadata } = JSON.parse(output);
  return { text: made ?? "", html: html ?? undefined, files: saved.map((f, i) => ({ name: f.name, mime: f.mime, bytes: contents[i] })), info: metadata };
}

exports.run = run;
exports.tools = tools;
exports.FerrisKitError = FerrisKitError;
