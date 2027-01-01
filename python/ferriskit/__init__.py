"""FerrisKit: 254 offline tools for PDFs, images, data, text and more.

    import ferriskit

    ferriskit.run("pdf-merge", files=["a.pdf", "b.pdf"], output="merged.pdf")
    ferriskit.run("json-to-yaml", '{"a": 1}').text
"""

import json
import os
import subprocess
import sysconfig
from dataclasses import dataclass
from importlib.metadata import PackageNotFoundError, files as installed_files
from pathlib import Path
from typing import Any, Dict, Iterable, List, Optional, Union

__all__ = ["FerrisKitError", "Result", "run", "tools"]

PathLike = Union[str, "os.PathLike[str]"]


class FerrisKitError(Exception):
    """A tool could not do its job. The message says why."""


@dataclass(frozen=True)
class Result:
    """What a tool made."""

    text: str
    """The text result, or a summary when the tool made files."""
    files: List[Path]
    """The files the tool wrote."""
    info: Dict[str, str]
    """Details, such as page counts and sizes."""

    def __str__(self) -> str:
        return self.text


def run(
    tool: str,
    text: Optional[str] = None,
    *,
    files: Union[PathLike, Iterable[PathLike]] = (),
    output: Optional[PathLike] = None,
    overwrite: bool = False,
    **options: Any,
) -> Result:
    """Run one tool. `tools()` lists them, and `fk TOOL --help` in a terminal shows a tool's options.

    Without `output`, files go to a new temporary folder. An existing file is only replaced with `overwrite=True`.
    For an option that is a Python word, add an underscore: `from_="json"`.
    """
    if isinstance(files, (str, os.PathLike)):
        files = [files]
    request: Dict[str, Any] = {
        "tool": tool,
        "files": [os.fspath(f) for f in files],
        "options": {k.rstrip("_"): v if isinstance(v, (bool, int, float)) else str(v) for k, v in options.items() if v is not None},
        "overwrite": overwrite,
    }
    if text is not None:
        request["text"] = text
    if output is not None:
        request["output_path"] = os.fspath(output)
    reply = json.loads(_fk("run-json", request))
    if "error" in reply:
        raise FerrisKitError(reply["error"])
    return Result(reply["text"] or "", [Path(f) for f in reply["files"]], reply["info"])


def tools() -> List[Dict[str, Any]]:
    """Every tool, with its id, name, category, description and aliases."""
    return json.loads(_fk("list", None, "--json"))


def _fk(command: str, request: Optional[Dict[str, Any]], *args: str) -> str:
    done = subprocess.run([_program(), command, *args], input=json.dumps(request).encode(), stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if done.returncode != 0:
        raise FerrisKitError(done.stderr.decode(errors="replace").strip() or f"fk stopped with code {done.returncode}")
    return done.stdout.decode()


def _program() -> str:
    """The `fk` that was installed together with this package."""
    name = "fk" + (sysconfig.get_config_var("EXE") or "")
    # The install record is right wherever the package lives, even when Python runs from another folder (`uv run --with`).
    try:
        recorded = [Path(str(f.locate())).parent for f in installed_files("ferriskit") or () if f.name == name]
    except PackageNotFoundError:
        recorded = []
    folders = [
        *recorded,
        Path(__file__).parent.parent / "bin",  # pip install --target
        sysconfig.get_path("scripts"),
    ]
    for folder in folders:
        program = Path(folder, name)
        if program.is_file():
            return str(program)
    raise FerrisKitError("the fk program is missing. Reinstall with: pip install --force-reinstall ferriskit")
