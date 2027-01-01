# FerrisKit for Go

254 offline tools for PDFs, images, data, text and more. It is Rust compiled to WebAssembly and built into your program: no cgo, no other files, and nothing is uploaded.

```bash
go get github.com/santoshguru-11/FerrisKit/go@latest
```

```go
package main

import (
	"fmt"
	"log"
	"os"

	ferriskit "github.com/santoshguru-11/FerrisKit/go"
)

func main() {
	yaml, err := ferriskit.Run("json-to-yaml", ferriskit.Input{Text: `{"a": 1}`})
	if err != nil {
		log.Fatal(err)
	}
	fmt.Print(yaml.Text)

	files, err := ferriskit.ReadFiles("a.pdf", "b.pdf")
	if err != nil {
		log.Fatal(err)
	}
	merged, err := ferriskit.Run("pdf-merge", ferriskit.Input{Files: files})
	if err != nil {
		log.Fatal(err)
	}
	os.WriteFile("merged.pdf", merged.Files[0].Bytes, 0o644)
}
```

- Options go in `Input.Options`, such as `map[string]any{"target_kb": 200}`. `Tools()` lists every tool with its options.
- Results come back as bytes, and nothing is written to disk.
- The first run on a computer prepares the tools, which takes a few seconds. Later runs reuse that from the user's cache folder.

Use a released version, not `@main`: the built tools are only part of releases. To work on this package, run `go generate` first.

The web app, the Python, Rust and npm packages, the `fk` command and the MCP server for AI agents are at [github.com/santoshguru-11/FerrisKit](https://github.com/santoshguru-11/FerrisKit).
