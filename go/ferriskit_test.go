package ferriskit_test

import (
	"bytes"
	"context"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	ferriskit "github.com/santoshguru-11/FerrisKit/go"
)

func run(t *testing.T, tool string, input ferriskit.Input) *ferriskit.Result {
	t.Helper()
	result, err := ferriskit.Run(tool, input)
	if err != nil {
		t.Fatalf("%s: %v", tool, err)
	}
	return result
}

func TestText(t *testing.T) {
	yaml := run(t, "json-to-yaml", ferriskit.Input{Text: `{"b": 1, "a": "అ"}`, Options: map[string]any{"sort_keys": true}})
	if strings.TrimSpace(yaml.Text) != "a: అ\nb: 1" {
		t.Error(yaml.Text)
	}
	if got := run(t, "base64-encode", ferriskit.Input{Text: strings.Repeat("x", 300_000)}); len(got.Text) != 400_000 {
		t.Error(len(got.Text))
	}
	if run(t, "uuid", ferriskit.Input{}).Text == run(t, "uuid", ferriskit.Input{}).Text {
		t.Error("random values repeat")
	}
	today := run(t, "date-info", ferriskit.Input{Text: "today"}).Text
	if !strings.Contains(today, time.Now().UTC().Format("2006")) {
		t.Error("wrong clock:", today)
	}
}

func TestFiles(t *testing.T) {
	page := func(text string) ferriskit.File { return run(t, "text-to-pdf", ferriskit.Input{Text: text}).Files[0] }
	path := filepath.Join(t.TempDir(), "first page.pdf")
	if err := os.WriteFile(path, page("one").Bytes, 0o600); err != nil {
		t.Fatal(err)
	}
	files, err := ferriskit.ReadFiles(path)
	if err != nil {
		t.Fatal(err)
	}
	merged := run(t, "pdf-merge", ferriskit.Input{Files: append(files, page("two"))})
	if !bytes.HasPrefix(merged.Files[0].Bytes, []byte("%PDF")) || merged.Info["total_pages"] != "2" {
		t.Error(merged.Info)
	}
	// A text tool reads a file as text.
	json := ferriskit.File{Name: "data.json", Bytes: []byte(`{"a": 1}`)}
	if got := run(t, "json-to-yaml", ferriskit.Input{Files: []ferriskit.File{json}}); strings.TrimSpace(got.Text) != "a: 1" {
		t.Error(got.Text)
	}
}

func TestErrors(t *testing.T) {
	for tool, input := range map[string]ferriskit.Input{
		"no-such-tool": {},
		"uuid":         {Options: map[string]any{"nope": 1}},
		"pdf-info":     {Files: []ferriskit.File{{Name: "a.pdf", Bytes: []byte("not a pdf")}}},
	} {
		_, err := ferriskit.Run(tool, input)
		if want := (*ferriskit.Error)(nil); !errors.As(err, &want) {
			t.Errorf("%s: %v", tool, err)
		}
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if _, err := ferriskit.RunContext(ctx, "uuid", ferriskit.Input{}); !errors.Is(err, context.Canceled) {
		t.Error(err)
	}
}

// Every tool runs with its example, several at a time. Tools that need a file return an error, but none may crash.
func TestEveryTool(t *testing.T) {
	tools, err := ferriskit.Tools()
	if err != nil || len(tools) < 250 {
		t.Fatal(len(tools), err)
	}
	var wait sync.WaitGroup
	slots := make(chan struct{}, 4)
	for _, tool := range tools {
		input := ferriskit.Input{Options: map[string]any{}}
		for _, in := range tool.Inputs {
			if in.Name == "text" {
				input.Text = in.Default
			} else if in.Name != "files" && in.Default != "" {
				input.Options[in.Name] = in.Default
			}
		}
		wait.Add(1)
		go func() {
			defer wait.Done()
			slots <- struct{}{}
			defer func() { <-slots }()
			if _, err := ferriskit.Run(tool.ID, input); err != nil && strings.Contains(err.Error(), "crashed") {
				t.Error(tool.ID, err)
			}
		}()
	}
	wait.Wait()
}
