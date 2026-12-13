"""The exceptions Lina raises. The extension module creates them by name."""

from __future__ import annotations

from typing import Optional


class LinaError(Exception):
    """An error from Lina, with its stable code and, when known, its location.

    ``kind`` is the stage: ``"io"``, ``"syntax"``, ``"compile"``,
    ``"runtime"`` or ``"format"``. ``line`` and ``column`` are 1-based and
    ``None`` when the error has no location in the script (an error in an
    imported module, or in reading an input). ``data_path`` says where in
    the data the error happened, such as ``payload.items[2].price``, and is
    ``None`` when Lina does not know. ``rendered`` is the diagnostic as the
    ``lina`` command line prints it.
    """

    def __init__(
        self,
        message: str,
        *,
        code: str = "",
        kind: str = "",
        line: Optional[int] = None,
        column: Optional[int] = None,
        module: str = "",
        help: Optional[str] = None,
        rendered: str = "",
        data_path: Optional[str] = None,
    ) -> None:
        super().__init__(message)
        self.message = message
        self.code = code
        self.kind = kind
        self.line = line
        self.column = column
        self.module = module
        self.help = help
        self.data_path = data_path
        self.rendered = rendered or f"error[{code}]: {message}\n"

    def __str__(self) -> str:
        if self.code:
            return f"{self.code}: {self.message}"
        return self.message

    def __reduce__(self):  # keep the details when pickled
        return (_rebuild, (type(self), self.message, self.__dict__))


def _rebuild(cls, message, state):
    error = cls.__new__(cls)
    Exception.__init__(error, message)
    error.__dict__.update(state)
    return error


class LinaSyntaxError(LinaError):
    """The source does not parse (``LP001``)."""


class LinaCompileError(LinaError):
    """The source parses but does not compile (``LC…``): an unknown name,
    a missing module, a type error in strict code."""


class LinaRuntimeError(LinaError):
    """The script failed while it ran (``LR…``)."""


class LinaLimitError(LinaRuntimeError):
    """The run exceeded a limit: call depth, steps, string or collection
    size (``LR010``)."""


class LinaTimeoutError(LinaRuntimeError):
    """The run exceeded its time limit or was cancelled (``LR011``)."""


class LinaFormatError(LinaError):
    """An input could not be read or the output written in its data format,
    or an input failed its declared type (``LR007``, ``LI006``)."""
