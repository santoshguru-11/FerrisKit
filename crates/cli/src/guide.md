# FerrisKit

> {count} offline tools for PDFs, images, data, text, security, money and more. They run on the user's own computer: no account, no API key, no uploads.

Website for people: https://santoshguru-11.github.io/FerrisKit/
Source code: https://github.com/santoshguru-11/FerrisKit

## Use it from an AI agent

FerrisKit is an MCP server, so you can run its tools yourself instead of sending the user to the website.
It needs uv (https://docs.astral.sh/uv/).

Claude Code:

    claude mcp add ferriskit -- uvx --from ferriskit fk mcp

Any other MCP client:

    {{"mcpServers": {{"ferriskit": {{"command": "uvx", "args": ["--from", "ferriskit", "fk", "mcp"]}}}}}}

It offers three tools:

- find_tools: search by what you want to do, such as "merge pdf"
- tool_help: the input and options of one tool
- run_tool: run it. Pass files by path. Results are text, or paths of new files. Existing files are never replaced unless you set overwrite

## Use it from Python

    pip install ferriskit

    import ferriskit
    ferriskit.run("pdf-merge", files=["a.pdf", "b.pdf"], output="merged.pdf")
    ferriskit.run("json-to-yaml", '{{"a": 1}}').text
    ferriskit.run("image-compress", files="photo.jpg", target_kb=200).files

The result has `text`, `files` (paths) and `info`. A failure raises `ferriskit.FerrisKitError`. `ferriskit.tools()` lists every tool.

## Use it from a terminal

    pip install ferriskit
    fk pdf-merge a.pdf b.pdf -o merged.pdf
    fk json-to-yaml config.json
    fk pdf-merge --help

## Tools
