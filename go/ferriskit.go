// Package ferriskit has 254 offline tools for PDFs, images, data, text and more.
//
// It is Rust compiled to WebAssembly and built into your program. It needs no cgo and no other files, and nothing is uploaded.
package ferriskit

//go:generate sh build.sh

import (
	"bytes"
	"compress/gzip"
	"context"
	"crypto/rand"
	_ "embed"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
	"sync"

	"github.com/tetratelabs/wazero"
	"github.com/tetratelabs/wazero/imports/wasi_snapshot_preview1"
	"github.com/tetratelabs/wazero/sys"
)

//go:embed engine.wasm.gz
var engine []byte

// File is a file's name and contents.
type File struct {
	Name string `json:"name"`
	// Mime is only needed for unusual types.
	Mime  string `json:"mime"`
	Bytes []byte `json:"-"`
}

// ReadFiles reads files from disk, for [Input].
func ReadFiles(paths ...string) ([]File, error) {
	files := make([]File, len(paths))
	for i, path := range paths {
		data, err := os.ReadFile(path)
		if err != nil {
			return nil, err
		}
		files[i] = File{Name: filepath.Base(path), Bytes: data}
	}
	return files, nil
}

// Input is what a tool works on.
type Input struct {
	Text  string
	Files []File
	// Options are the tool's options, such as {"target_kb": 200}. [Tools] lists them under Inputs.
	Options map[string]any
}

// Result is what a tool made. Nothing is written to disk.
type Result struct {
	Text string `json:"text"`
	// HTML is a formatted version, for the tools that make one.
	HTML  string `json:"html"`
	Files []File `json:"files"`
	// Info has details, such as page counts and sizes.
	Info map[string]string `json:"metadata"`
}

// Tool describes one tool.
type Tool struct {
	ID          string `json:"id"`
	Name        string `json:"name"`
	Category    string `json:"category"`
	Description string `json:"description"`
	// Aliases are other names for the tool, with some options already set.
	Aliases []struct {
		ID          string `json:"id"`
		Description string `json:"description"`
	} `json:"aliases"`
	Inputs []Option `json:"inputs"`
}

// Option is one thing a tool takes. "text" and "files" are given in [Input] itself.
type Option struct {
	Name        string `json:"name"`
	Description string `json:"description"`
	Kind        struct {
		Type    string   `json:"type"`
		Options []string `json:"options"`
		Accept  []string `json:"accept"`
	} `json:"kind"`
	Required bool `json:"required"`
	// Default is what the web app's form starts with. For some options this is only an example.
	Default string `json:"default"`
}

// Error means a tool could not do its job. The message says why.
type Error struct{ Message string }

func (e *Error) Error() string { return "ferriskit: " + e.Message }

// Tools returns every tool with its options.
func Tools() ([]Tool, error) {
	out, err := call(context.Background(), nil)
	if err != nil {
		return nil, err
	}
	var tools []Tool
	return tools, json.Unmarshal(out, &tools)
}

var known = sync.OnceValues(func() (map[string]Tool, error) {
	tools, err := Tools()
	byName := map[string]Tool{}
	for _, tool := range tools {
		byName[tool.ID] = tool
		for _, alias := range tool.Aliases {
			byName[alias.ID] = tool
		}
	}
	return byName, err
})

// Run runs one tool. It is safe to call from several goroutines.
func Run(tool string, input Input) (*Result, error) {
	return RunContext(context.Background(), tool, input)
}

// RunContext is [Run], and stops when the context ends.
func RunContext(ctx context.Context, tool string, input Input) (*Result, error) {
	tools, err := known()
	if err != nil {
		return nil, err
	}
	info, ok := tools[tool]
	if !ok {
		return nil, &Error{fmt.Sprintf("unknown tool %q. Tools lists them", tool)}
	}

	options := map[string]bool{}
	takesFiles := false
	for _, in := range info.Inputs {
		takesFiles = takesFiles || strings.HasPrefix(in.Kind.Type, "file")
		options[in.Name] = in.Name != "text" && in.Name != "files"
	}
	params := map[string]string{}
	for name, value := range input.Options {
		if !options[name] {
			return nil, &Error{fmt.Sprintf("%q has no option %q", tool, name)}
		}
		params[name] = fmt.Sprint(value)
	}

	text := input.Text
	if text == "" && len(input.Files) > 0 && !takesFiles {
		text = string(input.Files[0].Bytes)
	}
	type file struct {
		File
		Empty [0]byte `json:"bytes"` // The contents follow the JSON.
	}
	files := []file{}
	sizes := []int{}
	for _, f := range input.Files {
		if f.Mime == "" {
			f.Mime = guessMime(f.Name)
		}
		files = append(files, file{File: f})
		sizes = append(sizes, len(f.Bytes))
	}
	request, err := json.Marshal(map[string]any{
		"input": map[string]any{"text": text, "files": files, "params": params},
		"sizes": sizes,
	})
	if err != nil {
		return nil, err
	}
	parts := []io.Reader{bytes.NewReader(append(request, '\n'))}
	for _, f := range input.Files {
		parts = append(parts, bytes.NewReader(f.Bytes))
	}

	out, err := call(ctx, io.MultiReader(parts...), tool)
	if err != nil {
		return nil, err
	}
	head, contents, _ := bytes.Cut(out, []byte{'\n'})
	var reply struct {
		Error  string
		Output Result
		Sizes  []int
	}
	if err := json.Unmarshal(head, &reply); err != nil {
		return nil, err
	}
	if reply.Error != "" {
		return nil, &Error{reply.Error}
	}
	for i, size := range reply.Sizes {
		if i >= len(reply.Output.Files) || size > len(contents) {
			return nil, errors.New("ferriskit: the engine's answer was cut short")
		}
		reply.Output.Files[i].Bytes, contents = contents[:size:size], contents[size:]
	}
	return &reply.Output, nil
}

// guessMime covers the image types that the tools don't recognise from the contents.
func guessMime(name string) string {
	switch ext := strings.ToLower(filepath.Ext(name)); ext {
	case ".svg":
		return "image/svg+xml"
	case ".gif", ".bmp", ".tiff":
		return "image/" + ext[1:]
	case ".tif":
		return "image/tiff"
	}
	return ""
}

type loaded struct {
	runtime wazero.Runtime
	module  wazero.CompiledModule
}

// Loading takes a moment, so it happens once, and the machine code is kept in the user's cache folder for the next start.
var load = sync.OnceValues(func() (*loaded, error) {
	unzip, err := gzip.NewReader(bytes.NewReader(engine))
	if err != nil {
		return nil, err
	}
	code, err := io.ReadAll(unzip)
	if err != nil {
		return nil, err
	}
	ctx := context.Background()
	config := wazero.NewRuntimeConfig().WithCloseOnContextDone(true)
	if dir, err := os.UserCacheDir(); err == nil {
		if cache, err := wazero.NewCompilationCacheWithDir(filepath.Join(dir, "ferriskit-go")); err == nil {
			config = config.WithCompilationCache(cache)
		}
	}
	runtime := wazero.NewRuntimeWithConfig(ctx, config)
	if _, err := wasi_snapshot_preview1.Instantiate(ctx, runtime); err != nil {
		return nil, err
	}
	module, err := runtime.CompileModule(ctx, code)
	return &loaded{runtime, module}, err
})

// call runs the engine once. Every call gets its own memory, so a crash cannot affect the next one.
func call(ctx context.Context, stdin io.Reader, args ...string) ([]byte, error) {
	kit, err := load()
	if err != nil {
		return nil, fmt.Errorf("ferriskit: %w", err)
	}
	var stdout bytes.Buffer
	config := wazero.NewModuleConfig().
		WithName("").
		WithArgs(append([]string{"ferriskit"}, args...)...).
		WithStdin(stdin).
		WithStdout(&stdout).
		WithRandSource(rand.Reader). // The default is not random, and tools make keys and passwords.
		WithSysWalltime().
		WithSysNanotime()
	module, err := kit.runtime.InstantiateModule(ctx, kit.module, config)
	if module != nil {
		defer module.Close(context.Background())
	}
	var exit *sys.ExitError
	switch {
	case ctx.Err() != nil:
		return nil, ctx.Err()
	case errors.As(err, &exit) && exit.ExitCode() == 0, err == nil:
		return stdout.Bytes(), nil
	default:
		return nil, &Error{"the tool crashed on that input"}
	}
}
