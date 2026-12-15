"""A Jupyter kernel for Doll (Doll 0.12): notebooks in JupyterLab, Jupyter Notebook and
VS Code.

    pip install "doll-lang[jupyter]"
    python -m doll.kernel install          # once; add --sys-prefix inside a virtual env

Then choose "Doll" as a notebook's kernel. The cells of a notebook build one program:
each cell can use the names earlier cells made, a cell whose last line has no `;` shows
that calculation, and charts appear under the cell that drew them.
"""

from __future__ import annotations

import json
import os
import shutil
import sys
import tempfile
from typing import Any

from . import DollError, __version__
from .repl import Repl

try:
    from ipykernel.kernelbase import Kernel
except ImportError:  # pragma: no cover - only without the jupyter extra
    Kernel = object  # type: ignore[assignment,misc]

LANGUAGE_INFO = {
    "name": "doll",
    "mimetype": "text/x-doll",
    "file_extension": ".doll",
    "pygments_lexer": "text",
    "codemirror_mode": "text/plain",
}


class DollKernel(Kernel):  # type: ignore[misc,valid-type]
    implementation = "doll"
    implementation_version = __version__
    language = "doll"
    language_version = __version__
    language_info = LANGUAGE_INFO
    banner = f"Doll {__version__}: exact money, percentages and dates"

    def __init__(self, **kwargs: Any):
        super().__init__(**kwargs)
        self._repl: Repl | None = None

    @property
    def repl(self) -> Repl:
        if self._repl is None:
            self._repl = Repl()
        return self._repl

    def do_execute(
        self,
        code: str,
        silent: bool,
        store_history: bool = True,
        user_expressions: Any = None,
        allow_stdin: bool = False,
        *,
        cell_id: Any = None,
    ) -> dict:
        command = code.strip()
        try:
            if command in ("%undo", ":undo"):
                text = "Forgot the last cell's entry." if self.repl.undo() else "There's nothing to forget."
                reply = None
                self._stream("stdout", text + "\n", silent)
            elif command in ("%clear", ":clear"):
                self.repl.clear()
                reply = None
                self._stream("stdout", "Forgot every entry.\n", silent)
            elif command in ("%source", ":source"):
                reply = None
                self._stream("stdout", self.repl.source() + "\n", silent)
            else:
                reply = self.repl.run(code)
        except DollError as e:
            return self._error(str(e), silent)
        if reply is None:
            return self._ok()
        if reply.output:
            self._stream("stdout", reply.output, silent)
        if not silent:
            for chart in reply.charts:
                self.send_response(
                    self.iopub_socket,
                    "display_data",
                    {
                        "data": {"image/svg+xml": chart.svg, "text/plain": f"chart: {chart.path}"},
                        "metadata": {},
                    },
                )
        if reply.problem:
            return self._error(reply.problem, silent)
        return self._ok()

    def _stream(self, name: str, text: str, silent: bool) -> None:
        if not silent and text:
            self.send_response(self.iopub_socket, "stream", {"name": name, "text": text})

    def _ok(self) -> dict:
        return {
            "status": "ok",
            "execution_count": self.execution_count,
            "payload": [],
            "user_expressions": {},
        }

    def _error(self, problem: str, silent: bool) -> dict:
        self._stream("stderr", problem if problem.endswith("\n") else problem + "\n", silent)
        return {
            "status": "error",
            "execution_count": self.execution_count,
            "ename": "DollProblem",
            "evalue": problem.splitlines()[0] if problem else "",
            "traceback": [],
        }

    def do_shutdown(self, restart: bool) -> dict:
        if self._repl is not None:
            self._repl.close()
            self._repl = None
        return {"status": "ok", "restart": restart}


def kernel_spec() -> dict:
    """What Jupyter needs to start this kernel."""
    return {
        "argv": [sys.executable, "-m", "doll.kernel", "-f", "{connection_file}"],
        "display_name": "Doll",
        "language": "doll",
    }


def install(user: bool = True, prefix: str | None = None) -> str:
    """Tells Jupyter about the Doll kernel. Gives the folder it went to."""
    from jupyter_client.kernelspec import KernelSpecManager

    with tempfile.TemporaryDirectory() as tmp:
        with open(os.path.join(tmp, "kernel.json"), "w", encoding="utf-8") as f:
            json.dump(kernel_spec(), f, indent=2)
        return KernelSpecManager().install_kernel_spec(
            tmp, "doll", user=user and prefix is None, prefix=prefix, replace=True
        )


def main(argv: list[str] | None = None) -> None:
    args = list(sys.argv[1:] if argv is None else argv)
    if args[:1] == ["install"]:
        prefix = sys.prefix if "--sys-prefix" in args else None
        where = install(user="--system" not in args, prefix=prefix)
        print(f"Installed the Doll kernel in {where}.")
        if not shutil.which("doll") and not os.environ.get("DOLL_PATH"):
            print("The `doll` command isn't on PATH yet; install Doll before opening a notebook.")
        return
    if Kernel is object:
        sys.exit('The Doll kernel needs Jupyter: pip install "doll-lang[jupyter]"')
    from ipykernel.kernelapp import IPKernelApp

    IPKernelApp.launch_instance(kernel_class=DollKernel, argv=args)


if __name__ == "__main__":
    main()
