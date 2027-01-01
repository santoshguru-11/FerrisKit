# FerrisKit

254 offline tools for PDFs, images, data, text and more, for Node.js. It is Rust compiled to WebAssembly: one package for every system, with no dependencies, and nothing is uploaded.

```bash
npm install ferriskit
```

```js
import { writeFileSync } from "node:fs";
import { run, tools } from "ferriskit";

run("json-to-yaml", { text: '{"a": 1}' }).text; // "a: 1"

const merged = run("pdf-merge", { files: ["a.pdf", "b.pdf"] });
writeFileSync("merged.pdf", merged.files[0].bytes);

run("image-compress", { files: ["photo.jpg"], options: { target_kb: 200 } });
```

- `files` takes paths, or `{ name, bytes }` for contents in memory. Results come back as bytes, and nothing is written to disk.
- `tools()` lists every tool, with its options under `inputs`.
- A tool that can't do its job throws a `FerrisKitError`.
- `run` finishes before returning. In a server, use a [worker thread](https://nodejs.org/api/worker_threads.html) for big files.

It needs Node.js 20 or later. The web app, the Python and Rust packages, the `fk` command and the MCP server for AI agents are at [github.com/santoshguru-11/FerrisKit](https://github.com/santoshguru-11/FerrisKit).
