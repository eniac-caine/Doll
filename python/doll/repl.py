"""Doll one entry at a time, from Python (Doll 0.12).

    from doll.repl import Repl

    with Repl() as doll:
        doll.run("rate is 5%;")
        print(doll.run("1_000 USD * rate").output)     # 50.00 USD

The entries so far make one program, so each can use the names the others made. An
entry that ends without `;` or `}` shows its last calculation. This is what the Jupyter
kernel (`doll.kernel`) runs each cell with.
"""

from __future__ import annotations

import json
import os
import subprocess
import threading
from dataclasses import dataclass, field
from typing import Any

from . import DollError, find_doll

__all__ = ["Chart", "Reply", "Repl"]


@dataclass
class Chart:
    """A chart an entry drew: the .svg file, and the picture in it."""

    path: str
    svg: str


@dataclass
class Reply:
    """What one entry did: what it showed, why it wasn't kept (if it wasn't), and the
    charts it drew."""

    output: str = ""
    problem: str | None = None
    charts: list[Chart] = field(default_factory=list)

    @property
    def ok(self) -> bool:
        return self.problem is None


class Repl:
    """A `doll repl --json` process. `path` starts it with a file's entries, and every
    file it uses is read from `cwd` (the current folder by default)."""

    def __init__(
        self,
        path: str | os.PathLike | None = None,
        doll: str | None = None,
        cwd: str | os.PathLike | None = None,
    ):
        command = doll or find_doll()
        args = [command, "repl", "--json"]
        if path is not None:
            args.append(os.fspath(path))
        try:
            self._proc = subprocess.Popen(
                args,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                encoding="utf-8",
                bufsize=1,
                cwd=cwd,
            )
        except OSError as e:
            raise DollError(f"Can't start {command}: {e}") from e
        self._lock = threading.Lock()
        self._next = 0
        first = self._proc.stdout.readline() if self._proc.stdout else ""
        if not first:
            err = self._proc.stderr.read() if self._proc.stderr else ""
            self.close()
            raise DollError(
                err.strip() or f"{command} stopped without saying why; is it Doll 0.12 or newer?"
            )
        ready = json.loads(first)
        if "error" in ready:
            self.close()
            raise DollError(ready["error"])
        #: The Doll version running the entries.
        self.version: str = ready.get("doll", "")

    def _request(self, message: dict) -> dict:
        with self._lock:
            if self._proc.poll() is not None or not self._proc.stdin or not self._proc.stdout:
                raise DollError("The Doll process has stopped.")
            self._next += 1
            self._proc.stdin.write(json.dumps({"id": self._next, **message}) + "\n")
            self._proc.stdin.flush()
            line = self._proc.stdout.readline()
        if not line:
            raise DollError("The Doll process stopped while answering.")
        reply = json.loads(line)
        if "error" in reply:
            raise DollError(reply["error"])
        return reply

    def run(self, code: str) -> Reply:
        """Checks and runs `code` after the entries so far, keeping it if it passes."""
        r = self._request({"code": code})
        return Reply(
            output=r.get("output", ""),
            problem=r.get("problem"),
            charts=[Chart(c["path"], c["svg"]) for c in r.get("charts", [])],
        )

    def undo(self) -> bool:
        """Forgets the last entry kept; False if there was none."""
        return bool(self._request({"command": "undo"}).get("done"))

    def clear(self) -> None:
        """Forgets every entry."""
        self._request({"command": "clear"})

    def source(self) -> str:
        """The entries kept so far, as one program."""
        return self._request({"command": "source"}).get("source", "")

    def close(self) -> None:
        """Stops the Doll process."""
        proc = self.__dict__.get("_proc")
        if not proc:
            return
        if proc.stdin and not proc.stdin.closed:
            proc.stdin.close()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
        for pipe in (proc.stdout, proc.stderr):
            if pipe and not pipe.closed:
                pipe.close()

    def __enter__(self) -> "Repl":
        return self

    def __exit__(self, *exc: Any) -> None:
        self.close()

    def __del__(self) -> None:
        try:
            self.close()
        except Exception:
            pass
