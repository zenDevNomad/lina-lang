"""Type stubs of the extension module ``lina._lina``, re-exported by ``lina``."""

import datetime
import decimal
import os
from typing import Any, Callable, Mapping, Optional, Sequence, Tuple, Union, final

__version__: str

#: The data of an input given in a data format: bytes, or text as UTF-8.
InputData = Union[bytes, bytearray, memoryview, str]

#: An input: ``(data, mime)`` in a data format (``mime`` may be ``None``
#: when the script declares the input's format), or any other object as a
#: native value.
Input = Union[Tuple[InputData, Optional[str]], Any]

#: The values Lina returns to Python.
Value = Union[
    None,
    bool,
    int,
    float,
    decimal.Decimal,
    str,
    bytes,
    list[Any],
    dict[str, Any],
    datetime.date,
    datetime.time,
    datetime.datetime,
    datetime.timedelta,
    datetime.tzinfo,
    "Period",
]

#: ``log`` callables receive the level (``"debug"``, ``"info"``,
#: ``"warn"``, ``"error"``), the prefix and the value as Lina literal text.
LogCallback = Callable[[str, str, str], Any]


@final
class Period:
    """A period of years, months and days (``|P1Y2M3D|``)."""

    def __init__(self, years: int = 0, months: int = 0, days: int = 0) -> None: ...
    @property
    def years(self) -> int: ...
    @property
    def months(self) -> int: ...
    @property
    def days(self) -> int: ...
    def __eq__(self, other: object) -> bool: ...
    def __hash__(self) -> int: ...

@final
class Cancellation:
    """Stops runs from another thread; a cancelled run raises ``LinaTimeoutError``."""

    def __init__(self) -> None: ...
    def cancel(self) -> None: ...
    def reset(self) -> None: ...
    @property
    def cancelled(self) -> bool: ...

@final
class Result:
    """The output of ``Script.run``."""

    @property
    def mime(self) -> str: ...
    @property
    def bytes(self) -> bytes:
        """The output bytes. Raises ``ValueError`` for a value result."""
    @property
    def text(self) -> str:
        """The output decoded with its ``encoding``/``charset``, else UTF-8.
        Raises ``ValueError`` for binary formats and value results."""
    @property
    def value(self) -> Value:
        """The Python value of an ``application/java`` output, else ``None``."""
    @property
    def is_value(self) -> bool: ...
    @property
    def is_binary(self) -> bool: ...
    def __bytes__(self) -> bytes: ...
    def __len__(self) -> int: ...

@final
class Script:
    """A compiled script: immutable, and safe to run from many threads at once."""

    def run(
        self,
        inputs: Optional[Mapping[str, Input]] = None,
        *,
        untrusted: bool = False,
        max_call_depth: Optional[int] = None,
        max_steps: Optional[int] = None,
        max_string_bytes: Optional[int] = None,
        max_collection_len: Optional[int] = None,
        max_output_bytes: Optional[int] = None,
        max_json_depth: Optional[int] = None,
        max_memory_bytes: Optional[int] = None,
        timeout: Optional[float] = None,
        time_zone: Union[str, datetime.tzinfo, None] = None,
        now: Optional[datetime.datetime] = None,
        random_seed: Optional[int] = None,
        properties: Optional[Mapping[str, Any]] = None,
        log: Optional[LogCallback] = None,
        cancel: Optional[Cancellation] = None,
    ) -> Result: ...
    def evaluate(
        self,
        inputs: Optional[Mapping[str, Input]] = None,
        *,
        untrusted: bool = False,
        max_call_depth: Optional[int] = None,
        max_steps: Optional[int] = None,
        max_string_bytes: Optional[int] = None,
        max_collection_len: Optional[int] = None,
        max_output_bytes: Optional[int] = None,
        max_json_depth: Optional[int] = None,
        max_memory_bytes: Optional[int] = None,
        timeout: Optional[float] = None,
        time_zone: Union[str, datetime.tzinfo, None] = None,
        now: Optional[datetime.datetime] = None,
        random_seed: Optional[int] = None,
        properties: Optional[Mapping[str, Any]] = None,
        log: Optional[LogCallback] = None,
        cancel: Optional[Cancellation] = None,
    ) -> Value: ...
    def to_bytes(self) -> bytes: ...
    @property
    def output_media_type(self) -> str: ...
    @property
    def writes_value(self) -> bool: ...
    @property
    def inputs(self) -> dict[str, Optional[str]]: ...
    @property
    def source(self) -> str: ...

@final
class Engine:
    """Compiles scripts; holds the module roots."""

    def __init__(
        self,
        module_roots: Optional[Sequence[Union[str, os.PathLike[str]]]] = None,
    ) -> None: ...
    def compile(
        self,
        source: str,
        *,
        name: Optional[str] = None,
        timeout: Optional[float] = None,
        max_memory_bytes: Optional[int] = None,
    ) -> Script: ...
    def load(self, data: bytes) -> Script: ...

def compile(
    source: str,
    *,
    name: Optional[str] = None,
    module_roots: Optional[Sequence[Union[str, os.PathLike[str]]]] = None,
    timeout: Optional[float] = None,
    max_memory_bytes: Optional[int] = None,
) -> Script: ...
def load(data: bytes) -> Script: ...
