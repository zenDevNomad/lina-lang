"""Lina: run Lina transformation scripts in-process.

>>> import lina
>>> script = lina.compile('%lina 0.1\\noutput application/json\\n---\\n{ n: sizeOf(payload) }')
>>> script.run({"payload": ("[1, 2, 3]", "application/json")}).text
'{\\n  "n": 3\\n}'
"""

from ._errors import (
    LinaCompileError,
    LinaError,
    LinaFormatError,
    LinaLimitError,
    LinaRuntimeError,
    LinaSyntaxError,
    LinaTimeoutError,
)
from ._lina import (
    Cancellation,
    Engine,
    Period,
    Result,
    Script,
    __version__,
    compile,
    load,
)

__all__ = [
    "Cancellation",
    "Engine",
    "LinaCompileError",
    "LinaError",
    "LinaFormatError",
    "LinaLimitError",
    "LinaRuntimeError",
    "LinaSyntaxError",
    "LinaTimeoutError",
    "Period",
    "Result",
    "Script",
    "__version__",
    "compile",
    "load",
]
