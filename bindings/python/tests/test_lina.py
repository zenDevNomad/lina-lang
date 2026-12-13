import datetime
import decimal
import json
import pickle
import threading
import time
import zoneinfo
from concurrent.futures import ThreadPoolExecutor

import pytest

import lina


def src(body, output="application/json"):
    return f"%lina 0.1\noutput {output}\n---\n{body}"


# Compiling and running


def test_runs_on_json():
    script = lina.compile(src("{ n: sizeOf(payload), first: payload[0] }"))
    result = script.run({"payload": ("[1.50, 2, 3]", "application/json")})
    assert isinstance(result, lina.Result)
    assert result.mime == "application/json"
    assert not result.is_binary and not result.is_value
    assert json.loads(result.text) == {"n": 3, "first": 1.5}
    assert result.bytes == result.text.encode()
    assert bytes(result) == result.bytes
    assert str(result) == result.text
    assert len(result) == len(result.bytes)


def test_runs_lina():
    source = "%lina 0.1\noutput application/json\n---\n{ total: sum(payload.items map ((i) -> i.price)) }"
    script = lina.compile(source)
    result = script.run({"payload": ('{"items": [{"price": 1}, {"price": 2.5}]}', "application/json")})
    assert json.loads(result.text) == {"total": 3.5}


def test_compiles_with_a_name():
    lina_source = "output application/json\n---\n[1, 2] map ((x) -> x + 1)"
    assert lina.compile(lina_source).evaluate() == [2, 3]
    assert lina.compile(lina_source, name="add.lina").evaluate() == [2, 3]
    assert lina.compile("[1, 2] map $ + 1").evaluate() == [2, 3]


def test_engine_compiles_and_runs():
    engine = lina.Engine()
    assert engine.compile("%lina 0.1\n---\n1 + 2").evaluate() == 3


def test_script_properties():
    script = lina.compile(
        "%lina 0.1\ninput payload application/csv\noutput application/xml\n---\n{ root: { n: sizeOf(payload), v: vars.a } }"
    )
    assert script.output_media_type == "application/xml"
    assert not script.writes_value
    assert script.inputs["payload"] == "application/csv"
    assert "vars" in script.inputs and script.inputs["vars"] is None
    assert script.source.startswith("%lina 0.1")
    assert lina.compile("%lina 0.1\n---\n1").output_media_type == "application/json"


# Inputs in data formats


def test_inputs_in_several_formats():
    script = lina.compile(
        src("{ j: json.a, x: xml.root.b, c: csv[1].name, y: yaml.k, t: text }")
    )
    result = script.evaluate(
        {
            "json": (b'{"a": 1}', "application/json"),
            "xml": ("<root><b>two</b></root>", "application/xml"),
            "csv": (bytearray(b"name\nann\nbob\n"), "application/csv"),
            "yaml": ("k: [1, 2]\n", "application/yaml"),
            "text": (memoryview(b"plain"), "text/plain"),
        }
    )
    assert result == {"j": 1, "x": "two", "c": "bob", "y": [1, 2], "t": "plain"}


def test_input_media_type_from_directive():
    script = lina.compile("%lina 0.1\ninput payload application/csv\noutput application/json\n---\npayload[0].a")
    assert script.evaluate({"payload": (b"a\n1\n", None)}) == "1"


def test_output_formats_text_and_binary():
    xml = lina.compile(src("{ root: { a: 1 } }", "application/xml")).run()
    assert "<a>1</a>" in xml.text
    csv = lina.compile(src("[{ a: 1, b: 2 }]", "application/csv")).run()
    assert csv.text.splitlines() == ["a,b", "1,2"]
    binary = lina.compile(src('"abc" as Binary', "application/octet-stream")).run()
    assert binary.is_binary and binary.bytes == b"abc"
    with pytest.raises(ValueError):
        binary.text
    xlsx = lina.compile(src("{ Sheet1: [{ a: 1 }] }", "application/xlsx")).run()
    assert xlsx.is_binary and xlsx.bytes.startswith(b"PK")


def test_output_encoding():
    result = lina.compile(src('{ a: "é" }', 'application/json encoding="UTF-16"')).run()
    assert json.loads(result.text) == {"a": "é"}


# Native values


def test_native_values_round_trip():
    berlin = zoneinfo.ZoneInfo("Europe/Berlin")
    value = {
        "none": None,
        "flag": True,
        "int": 42,
        "big": 10**30,
        "float": 0.25,
        "decimal": decimal.Decimal("1.50"),
        "text": "grüß dich",
        "bytes": b"\x00\xff",
        "list": [1, [2, {"deep": "yes"}]],
        "tuple": (1, 2),
        "date": datetime.date(2026, 10, 20),
        "time": datetime.time(13, 5, 7, 123000),
        "offset_time": datetime.time(13, 5, tzinfo=datetime.timezone(datetime.timedelta(hours=2))),
        "local": datetime.datetime(2026, 10, 20, 13, 5),
        "offset": datetime.datetime(2026, 10, 20, 13, 5, tzinfo=datetime.timezone(datetime.timedelta(hours=-3))),
        "utc": datetime.datetime(2026, 1, 1, tzinfo=datetime.timezone.utc),
        "zoned": datetime.datetime(2026, 10, 25, 2, 30, fold=1, tzinfo=berlin),
        "zone": berlin,
        "duration": datetime.timedelta(hours=1, microseconds=5),
        "negative": datetime.timedelta(seconds=-1.5),
        "period": lina.Period(years=1, months=2, days=3),
    }
    back = lina.compile("%lina 0.1\n---\npayload").evaluate({"payload": value})
    expected = dict(value, tuple=[1, 2])
    assert back == expected
    assert type(back["int"]) is int and type(back["big"]) is int
    assert isinstance(back["decimal"], decimal.Decimal) and str(back["decimal"]) == "1.50"
    assert back["offset"].utcoffset() == datetime.timedelta(hours=-3)
    assert back["zoned"].tzinfo == berlin
    assert back["zoned"].utcoffset() == datetime.timedelta(hours=1)
    assert back["zone"] == berlin


def test_native_values_inside_script():
    script = lina.compile(
        src("{ next: payload.due + |P1D|, names: payload.people.name, later: payload.at + |PT1H| }")
    )
    out = script.evaluate(
        {
            "payload": {
                "due": datetime.date(2026, 10, 20),
                "people": [{"name": "Ada"}, {"name": "Grace"}],
                "at": datetime.datetime(2026, 10, 20, 10, tzinfo=datetime.timezone(datetime.timedelta(hours=2))),
            }
        }
    )
    assert out["next"] == datetime.date(2026, 10, 21)
    assert out["names"] == ["Ada", "Grace"]
    assert out["later"] == datetime.datetime(2026, 10, 20, 11, tzinfo=datetime.timezone(datetime.timedelta(hours=2)))


def test_native_input_written_in_a_format():
    script = lina.compile(src("payload"))
    result = script.run({"payload": {"price": decimal.Decimal("9.90"), "tags": ["a"]}})
    assert json.loads(result.text, parse_float=decimal.Decimal) == {"price": decimal.Decimal("9.9"), "tags": ["a"]}


def test_non_finite_numbers_become_strings():
    out = lina.compile("%lina 0.1\n---\npayload").evaluate(
        {"payload": [float("nan"), float("inf"), decimal.Decimal("-Infinity")]}
    )
    assert out == ["NaN", "Infinity", "-Infinity"]


def test_unsupported_values_are_refused():
    script = lina.compile("%lina 0.1\n---\npayload")
    with pytest.raises(TypeError):
        script.evaluate({"payload": object()})
    looped = []
    looped.append(looped)
    with pytest.raises(ValueError):
        script.evaluate({"payload": looped})
    with pytest.raises(TypeError):
        script.evaluate({"payload": ("a", "b", "c")})


def test_errors_carry_the_data_path():
    script = lina.compile(src("payload"))
    with pytest.raises(lina.LinaFormatError) as caught:
        script.run({"payload": ('[{"a": 1}, {"a": tru}]', "application/json")})
    assert caught.value.data_path == "payload[1].a"
    with pytest.raises(lina.LinaError) as located:
        lina.compile("%lina 0.1\n---\nnoSuchFunction(1)").run()
    assert located.value.data_path is None


def test_functions_have_no_python_form():
    with pytest.raises(lina.LinaFormatError) as caught:
        lina.compile("%lina 0.1\n---\n(x) -> x").evaluate()
    assert caught.value.code == "LR007"


def test_evaluate_ignores_the_output_directive():
    script = lina.compile(src("{ a: 1.5, b: [true, null] }", "application/xml"))
    assert script.evaluate() == {"a": decimal.Decimal("1.5"), "b": [True, None]}


def test_java_output_returns_a_value():
    script = lina.compile(src("{ ids: payload.orders.id }", "application/java"))
    assert script.writes_value
    result = script.run({"payload": {"orders": [{"id": "A"}, {"id": "B"}]}})
    assert result.is_value and result.mime == "application/java"
    assert result.value == {"ids": ["A", "B"]}
    with pytest.raises(ValueError):
        result.bytes


# Errors


def test_syntax_error_has_code_and_location():
    with pytest.raises(lina.LinaSyntaxError) as caught:
        lina.compile("%lina 0.1\n---\n{ a: }")
    error = caught.value
    assert isinstance(error, lina.LinaError)
    assert (error.code, error.kind, error.line, error.column) == ("LP001", "syntax", 3, 6)
    assert error.module == "main"
    assert "error[LP001]" in error.rendered and "--> main:3:6" in error.rendered
    assert str(error).startswith("LP001: ")


def test_compile_error():
    # A checker finding about declared types stops compilation.
    with pytest.raises(lina.LinaCompileError) as caught:
        lina.compile("%lina 0.1\ninput payload: Number\n---\n\n  payload + true")
    assert caught.value.code == "LC017" and caught.value.kind == "compile"
    assert (caught.value.line, caught.value.column) == (5, 3)
    with pytest.raises(lina.LinaCompileError) as caught:
        lina.compile("%lina 0.1\nimport x from nope::Mod\n---\n1")
    assert caught.value.code == "LC013"
    assert (caught.value.line, caught.value.column) == (2, 1)


def test_untyped_doubtful_operation_fails_when_it_runs():
    # In untyped code the same finding is a warning: the script compiles.
    script = lina.compile("%lina 0.1\n---\n\n  1 + true")
    with pytest.raises(lina.LinaRuntimeError) as caught:
        script.evaluate()
    assert caught.value.code == "LR001"
    assert (caught.value.line, caught.value.column) == (4, 3)


def test_runtime_error_has_location():
    script = lina.compile("%lina 0.1\n---\n[1, 2] map ($ / payload)")
    with pytest.raises(lina.LinaRuntimeError) as caught:
        script.evaluate({"payload": 0})
    error = caught.value
    assert error.kind == "runtime" and error.code.startswith("LR")
    assert error.line == 3


def test_user_error():
    with pytest.raises(lina.LinaRuntimeError) as caught:
        lina.compile('%lina 0.1\nimport fail from lina::Runtime\n---\nfail("rejected")').evaluate()
    assert caught.value.code == "LR006"
    assert "rejected" in caught.value.message


def test_format_error_on_bad_input():
    script = lina.compile(src("payload"))
    with pytest.raises(lina.LinaFormatError) as caught:
        script.run({"payload": (b"{", "application/json")})
    assert caught.value.code == "LR007" and caught.value.kind == "format"
    assert caught.value.line is None


def test_unknown_time_zone():
    with pytest.raises(lina.LinaError) as caught:
        lina.compile("%lina 0.1\n---\nnow()").evaluate(time_zone="Nowhere/Land")
    assert caught.value.code == "LI091"


def test_errors_pickle():
    with pytest.raises(lina.LinaSyntaxError) as caught:
        lina.compile("%lina 0.1\n---\n{")
    copy = pickle.loads(pickle.dumps(caught.value))
    assert type(copy) is lina.LinaSyntaxError
    assert (copy.code, copy.line, copy.column) == (caught.value.code, caught.value.line, caught.value.column)


# Limits, timeout and cancellation

RECURSION = "%lina 0.1\nvar f = (n) -> if (n == 0) 0 else 1 + f(n - 1)\n---\nf(payload)"
SLOW = "%lina 0.1\n---\nto(1, 100000) reduce ((i, acc = 0) -> acc + sizeOf(to(1, 10000) filter (($ % 7) == 0)))"


def test_call_depth_limit():
    script = lina.compile(RECURSION)
    assert script.evaluate({"payload": 50}, max_call_depth=100) == 50
    with pytest.raises(lina.LinaLimitError) as caught:
        script.evaluate({"payload": 500}, max_call_depth=100)
    assert caught.value.code == "LR010"
    assert isinstance(caught.value, lina.LinaRuntimeError)


def test_collection_and_step_limits():
    script = lina.compile("%lina 0.1\n---\nto(1, 1000) map $")
    with pytest.raises(lina.LinaLimitError):
        script.evaluate(max_collection_len=10)
    with pytest.raises(lina.LinaLimitError):
        script.evaluate(max_steps=10)
    with pytest.raises(lina.LinaLimitError):
        lina.compile('%lina 0.1\n---\n"ab" ++ "cd"').evaluate(max_string_bytes=2)


def test_output_and_json_depth_limits():
    script = lina.compile("%lina 0.1\noutput application/json\n---\npayload")
    nested = ("[[[1, 2, 3]]]", "application/json")
    assert json.loads(script.run({"payload": nested}, max_output_bytes=100).text) == [[[1, 2, 3]]]
    with pytest.raises(lina.LinaLimitError):
        script.run({"payload": nested}, max_output_bytes=5)
    with pytest.raises(lina.LinaFormatError):
        script.run({"payload": nested}, max_json_depth=2)


def test_zero_limits_mean_the_defaults():
    script = lina.compile(RECURSION)
    zeros = dict(
        max_call_depth=0,
        max_steps=0,
        max_string_bytes=0,
        max_collection_len=0,
        max_output_bytes=0,
        max_json_depth=0,
        max_memory_bytes=0,
        timeout=0,
    )
    assert script.evaluate({"payload": 50}, **zeros) == 50
    assert script.run({"payload": 50}, **zeros).text == "50"


def test_bounded_compilation_and_untrusted_runs():
    source = "import * from lina::Runtime\n---\nsizeOf(props())"
    for compile_script in (lina.compile, lina.Engine().compile):
        with pytest.raises(lina.LinaLimitError) as caught:
            compile_script(source, max_memory_bytes=1)
        assert caught.value.code == "LR010"
        with pytest.raises(ValueError):
            compile_script(source, timeout=-1)
        script = compile_script(source, max_memory_bytes=0, timeout=0)
        with pytest.raises(lina.LinaError, match="Properties"):
            script.run(untrusted=True)
        with pytest.raises(lina.LinaError, match="Properties"):
            script.evaluate(untrusted=True)
        assert script.evaluate() == 0


def test_memory_limit():
    script = lina.compile(
        '%lina 0.1\noutput application/json\n---\nsizeOf((1 to 300000) map ((i) -> { i: i, text: "item $(i)" }))'
    )
    with pytest.raises(lina.LinaLimitError) as caught:
        script.run(max_memory_bytes=16 << 20)
    assert caught.value.code == "LR010"
    assert "memory limit" in str(caught.value)
    assert script.run(max_memory_bytes=4 << 30).text == script.run().text == "300000"


def test_deep_values_convert_on_a_small_stack():
    def nested(levels):
        value = None
        for level in range(levels):
            value = [True, value] if level % 2 == 0 else {"k": value}
        return value

    script = lina.compile("%lina 0.1\noutput application/java\n---\npayload")
    deep = lina.compile("%lina 0.1\noutput application/java\n---\n(1 to 5000) reduce (i, acc = [1]) -> [acc]")
    outcome = {}

    def convert():
        try:
            back = script.evaluate({"payload": nested(1000)})
            depth = 0
            while back is not None:
                back = back[1] if isinstance(back, list) else back["k"]
                depth += 1
            outcome["depth"] = depth
            for value in (nested(1001), nested(100_000)):
                with pytest.raises(ValueError):
                    script.evaluate({"payload": value})
            with pytest.raises(ValueError):
                deep.evaluate()
        except BaseException as error:  # noqa: BLE001 - reported below
            outcome["error"] = error

    previous = threading.stack_size(256 * 1024)
    try:
        thread = threading.Thread(target=convert)
        thread.start()
        thread.join()
    finally:
        threading.stack_size(previous)
    assert "error" not in outcome, outcome.get("error")
    assert outcome["depth"] == 1000


def test_timeout():
    with pytest.raises(lina.LinaTimeoutError) as caught:
        lina.compile(SLOW).run(timeout=0.1)
    assert caught.value.code == "LR011"
    with pytest.raises(ValueError):
        lina.compile("%lina 0.1\n---\n1").run(timeout=-1)


def test_cancellation_from_another_thread():
    cancel = lina.Cancellation()
    timer = threading.Timer(0.1, cancel.cancel)
    timer.start()
    try:
        with pytest.raises(lina.LinaTimeoutError):
            lina.compile(SLOW).evaluate(cancel=cancel)
    finally:
        timer.cancel()
    assert cancel.cancelled
    cancel.reset()
    assert lina.compile("%lina 0.1\n---\n1").evaluate(cancel=cancel) == 1


# Clock, time zone, randomness, properties, logging


def test_fixed_clock_and_time_zone():
    script = lina.compile("%lina 0.1\n---\nnow()")
    at = datetime.datetime(2026, 1, 2, 3, 4, 5, tzinfo=datetime.timezone.utc)
    berlin = script.evaluate(now=at, time_zone="Europe/Berlin")
    assert berlin == at and berlin.tzinfo == zoneinfo.ZoneInfo("Europe/Berlin")
    fixed = script.evaluate(now=at, time_zone=datetime.timezone(datetime.timedelta(hours=5)))
    assert fixed == at and fixed.utcoffset() == datetime.timedelta(hours=5)
    naive = script.evaluate(now=datetime.datetime(2026, 1, 2, 3), time_zone="+02:00")
    assert naive.utcoffset() == datetime.timedelta(hours=2) and naive.hour == 3
    assert script.evaluate(now=at).utcoffset() == datetime.timedelta(0)
    assert script.evaluate(time_zone="system") is not None


def test_random_seed():
    script = lina.compile("%lina 0.1\n---\n[random(), uuid()]")
    assert script.evaluate(random_seed=7) == script.evaluate(random_seed=7)
    assert script.evaluate(random_seed=7) != script.evaluate(random_seed=8)


def test_properties():
    script = lina.compile(
        "%lina 0.1\nimport prop from lina::Runtime\n---\n{ host: prop('api.host'), port: prop('api.port'), missing: prop('nope') }",
    )
    out = script.evaluate(properties={"api.host": "example.org", "api.port": 8080})
    assert out == {"host": "example.org", "port": "8080", "missing": None}


def test_log_callback():
    entries = []
    script = lina.compile("%lina 0.1\n---\nlog('total', { n: 1 }).n")
    assert script.evaluate(log=lambda level, prefix, text: entries.append((level, prefix, text))) == 1
    assert len(entries) == 1
    level, prefix, text = entries[0]
    assert (level, prefix) == ("info", "total") and "n: 1" in text


def test_log_goes_to_python_logging(caplog):
    with caplog.at_level("INFO", logger="lina.script"):
        lina.compile("%lina 0.1\n---\nlog('hello', 1)").evaluate()
    assert any("hello - 1" in record.getMessage() for record in caplog.records)


def test_log_from_deep_recursion():
    entries = []
    script = lina.compile("%lina 0.1\nvar f = (n) -> if (n == 0) log('bottom', 0) else f(n - 1)\n---\nf(5000)")
    assert script.evaluate(log=lambda *entry: entries.append(entry)) == 0
    assert entries == [("info", "bottom", "0")]


def test_logged_values_stay_within_the_limits():
    script = lina.compile('%lina 0.1\n---\nsizeOf(log((1 to 40) reduce (i, acc = "ab") -> [acc, acc]))')
    with pytest.raises(lina.LinaLimitError) as caught:
        script.evaluate(log=lambda *entry: None, max_string_bytes=1024)
    assert "1024 bytes" in str(caught.value)


@pytest.mark.filterwarnings("ignore::pytest.PytestUnraisableExceptionWarning")
def test_failing_log_callback_does_not_end_the_run():
    def broken(level, prefix, text):
        raise RuntimeError("boom")

    assert lina.compile("%lina 0.1\n---\nlog('x', 1)").evaluate(log=broken) == 1


# Modules and compiled scripts


def test_module_roots(tmp_path):
    (tmp_path / "acme").mkdir()
    (tmp_path / "acme" / "Strings.lina").write_text("%lina 0.1\nexport var shout = (s) -> upper(s) ++ '!'\n")
    source = "%lina 0.1\nimport shout from acme::Strings\n---\nshout(payload)"
    script = lina.compile(source, module_roots=[tmp_path])
    assert script.evaluate({"payload": "hi"}) == "HI!"
    engine = lina.Engine([str(tmp_path)])
    assert engine.compile(source).evaluate({"payload": "yo"}) == "YO!"
    with pytest.raises(lina.LinaCompileError):
        lina.compile(source)


def test_to_bytes_and_load(tmp_path):
    (tmp_path / "acme").mkdir()
    (tmp_path / "acme" / "Math.lina").write_text("%lina 0.1\nexport var twice = (n) -> n * 2\n")
    script = lina.compile("%lina 0.1\nimport twice from acme::Math\n---\ntwice(payload)", module_roots=[tmp_path])
    data = script.to_bytes()
    assert isinstance(data, bytes)
    loaded = lina.load(data)
    assert loaded.evaluate({"payload": 21}) == 42
    assert lina.Engine().load(data).source == script.source
    with pytest.raises(lina.LinaError) as caught:
        lina.load(b"not a program")
    assert caught.value.code == "LI093"


# Threads


def test_one_script_from_many_threads():
    script = lina.compile(src("{ n: payload.n * 2 }"))

    def work(n):
        return [json.loads(script.run({"payload": {"n": n}}).text)["n"] for _ in range(50)]

    with ThreadPoolExecutor(max_workers=8) as pool:
        results = list(pool.map(work, range(32)))
    assert results == [[n * 2] * 50 for n in range(32)]


def test_threads_run_cancel_and_time_out_one_script_at_once():
    script = lina.compile(src("{ n: payload.n, spin: to(1, payload.spin) reduce ((i, acc = 0) -> acc + (i % 7)) }"))
    expected = {n: script.run({"payload": {"n": n, "spin": 1000}}).text for n in range(8)}

    def work(n):
        outcomes = []
        for round in range(6):
            if round % 3 == 0:
                # Runs to its end, as alone.
                outcomes.append(script.run({"payload": {"n": n, "spin": 1000}}).text == expected[n])
            elif round % 3 == 1:
                # Cancelled from another thread.
                cancel = lina.Cancellation()
                timer = threading.Timer(0.02 + n * 0.005, cancel.cancel)
                timer.start()
                started = time.monotonic()
                try:
                    script.run({"payload": {"n": n, "spin": 10**9}}, cancel=cancel)
                    outcomes.append(False)
                except lina.LinaTimeoutError as error:
                    outcomes.append(error.code == "LR011" and time.monotonic() - started < 5)
                finally:
                    timer.cancel()
            else:
                # Stopped by its own time limit.
                started = time.monotonic()
                try:
                    script.run({"payload": {"n": n, "spin": 10**9}}, timeout=0.05)
                    outcomes.append(False)
                except lina.LinaTimeoutError as error:
                    outcomes.append(error.code == "LR011" and time.monotonic() - started < 5)
        return outcomes

    with ThreadPoolExecutor(max_workers=8) as pool:
        results = list(pool.map(work, range(8)))
    assert results == [[True] * 6] * 8
    assert script.run({"payload": {"n": 3, "spin": 1000}}).text == expected[3]


def test_runs_release_the_gil():
    script = lina.compile(SLOW)
    ticks = []
    stop = threading.Event()

    def tick():
        while not stop.is_set():
            ticks.append(1)
            stop.wait(0.01)

    ticker = threading.Thread(target=tick)
    ticker.start()
    try:
        with pytest.raises(lina.LinaTimeoutError):
            script.evaluate(timeout=0.3)
    finally:
        stop.set()
        ticker.join()
    assert len(ticks) >= 5


def test_deep_values_on_a_small_thread_stack():
    deep = 0
    for _ in range(900):
        deep = [deep]
    out = []
    threading.stack_size(1024 * 1024)
    try:
        thread = threading.Thread(
            target=lambda: out.append(lina.compile("%lina 0.1\n---\npayload").evaluate({"payload": deep}))
        )
        thread.start()
        thread.join()
    finally:
        threading.stack_size(0)
    assert out == [deep]
