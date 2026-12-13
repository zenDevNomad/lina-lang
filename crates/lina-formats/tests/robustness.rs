//! Readers and writers must never panic or overflow the stack, whatever the
//! input, and must stay linear on large inputs.

#[path = "support/inputs.rs"]
mod inputs;

use std::path::Path;
use std::time::{Duration, Instant};

use lina_formats::{Properties, formats, read, write};
use lina_value::Value;

/// A small deterministic PRNG (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound.max(1) as u64) as usize
    }
}

const INTERESTING: &[&[u8]] = &[
    b"[",
    b"]",
    b"{",
    b"}",
    b"<",
    b">",
    b"</",
    b"/>",
    b"\"",
    b"'",
    b",",
    b":",
    b"=",
    b"&",
    b"&amp;",
    b"&#",
    b"<!DOCTYPE a [<!ENTITY e \"x\">]>",
    b"<![CDATA[",
    b"]]>",
    b"\\",
    b"\\u",
    b"\n",
    b"\r\n",
    b"\t",
    b"- ",
    b"? ",
    b"*a",
    b"&a ",
    b"!!",
    b"|",
    b">-",
    b"---",
    b"...",
    b"%",
    b"\xEF\xBB\xBF",
    b"\xFF\xFE",
    b"\x00",
    b"\xC3",
    b"\xF0\x9F\x98\x80",
    b"1e999",
    b"-0",
    b"#",
    b"!",
    b"@(",
    b"ns ",
    b"|2020-01-01|",
    b"as Binary",
    b"--",
    b"boundary",
    b"xmlns:a=\"u\"",
    b"a:b",
];

fn mutate(rng: &mut Rng, input: &[u8]) -> Vec<u8> {
    let mut bytes = input.to_vec();
    for _ in 0..1 + rng.below(4) {
        match rng.below(5) {
            0 if !bytes.is_empty() => {
                let at = rng.below(bytes.len());
                bytes[at] = rng.next() as u8;
            }
            1 => {
                let at = rng.below(bytes.len() + 1);
                let piece = INTERESTING[rng.below(INTERESTING.len())];
                bytes.splice(at..at, piece.iter().copied());
            }
            2 if !bytes.is_empty() => {
                let at = rng.below(bytes.len());
                bytes.truncate(at);
            }
            3 if bytes.len() > 1 => {
                let start = rng.below(bytes.len());
                let end = (start + 1 + rng.below(8)).min(bytes.len());
                bytes.drain(start..end);
            }
            _ => {
                let at = rng.below(bytes.len() + 1);
                let length = rng.below(4);
                let copy: Vec<u8> = bytes.iter().skip(at).take(length).copied().collect();
                bytes.splice(at..at, copy);
            }
        }
    }
    bytes
}

fn fixture_inputs() -> Vec<Vec<u8>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut inputs = Vec::new();
    for name in inputs::cases(&root).expect("list format fixtures") {
        let (_, bytes) = inputs::read(&root, &name).expect("read format fixture");
        if bytes.len() < 20_000 {
            inputs.push(bytes);
        }
    }
    inputs.sort();
    inputs
}

fn mimes() -> Vec<&'static str> {
    formats().iter().map(|info| info.mime).collect()
}

/// Reads with every format and writes every successfully read value with
/// every format; nothing may panic.
fn exercise(input: &[u8]) {
    for mime in mimes() {
        let outcome = std::panic::catch_unwind(|| read(mime, input, &Properties::new()));
        let value = match outcome {
            Ok(Ok(value)) => value,
            Ok(Err(_)) => continue,
            Err(_) => panic!(
                "{mime} reader panicked on {:?}",
                String::from_utf8_lossy(input)
            ),
        };
        write_everywhere(&value, mime, input);
    }
}

fn write_everywhere(value: &Value, read_mime: &str, input: &[u8]) {
    for mime in mimes() {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            write(value, mime, &Properties::new())
        }));
        assert!(
            outcome.is_ok(),
            "{mime} writer panicked on a value read as {read_mime} from {:?}",
            String::from_utf8_lossy(input)
        );
    }
}

#[test]
fn mutated_fixture_inputs_never_panic() {
    // Deep fixture inputs reach MAX_DEPTH; unoptimised writer frames need a
    // larger stack there than the default test thread has.
    on_stack(writer_stack(), mutated_fixture_inputs);
}

fn writer_stack() -> usize {
    if cfg!(debug_assertions) {
        16 << 20
    } else {
        1 << 20
    }
}

fn mutated_fixture_inputs() {
    let inputs = fixture_inputs();
    let mut rng = Rng(0x5EED_1234_ABCD_0001);
    let rounds: usize = std::env::var("LINA_FUZZ_ROUNDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3);
    for input in &inputs {
        exercise(input);
        for _ in 0..rounds {
            exercise(&mutate(&mut rng, input));
        }
    }
}

#[test]
fn random_bytes_never_panic() {
    on_stack(writer_stack(), random_bytes);
}

fn random_bytes() {
    let mut rng = Rng(0xDEAD_BEEF_0000_0042);
    for _ in 0..300 {
        let length = rng.below(64);
        let bytes: Vec<u8> = (0..length)
            .map(|_| {
                if rng.below(3) == 0 {
                    rng.next() as u8
                } else {
                    let piece = INTERESTING[rng.below(INTERESTING.len())];
                    piece[rng.below(piece.len())]
                }
            })
            .collect();
        exercise(&bytes);
    }
}

/// Runs `check` on a thread with a deliberately small stack (512 KiB in
/// optimised builds, 2 MiB unoptimised), so recursion proportional to the
/// input depth would overflow.
fn on_small_stack(check: impl FnOnce() + Send + 'static) {
    on_stack(
        if cfg!(debug_assertions) {
            2 << 20
        } else {
            512 << 10
        },
        check,
    );
}

fn on_stack(size: usize, check: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .stack_size(size)
        .spawn(check)
        .unwrap();
    handle.join().unwrap();
}

fn deep_inputs() -> Vec<(&'static str, Vec<u8>)> {
    let depth = 200_000;
    vec![
        ("application/json", "[".repeat(depth).into_bytes()),
        ("application/json", "{\"a\":".repeat(depth).into_bytes()),
        ("application/x-ndjson", "[".repeat(depth).into_bytes()),
        ("application/xml", "<a>".repeat(depth).into_bytes()),
        (
            "application/xml",
            format!("{}{}", "<a>".repeat(depth), "</a>".repeat(depth)).into_bytes(),
        ),
        ("application/yaml", "[".repeat(depth).into_bytes()),
        ("application/yaml", "{a: ".repeat(depth).into_bytes()),
        (
            "application/yaml",
            (0..5_000)
                .map(|level| format!("{}- \n", " ".repeat(level * 2)))
                .collect::<String>()
                .into_bytes(),
        ),
        ("application/lina", "[".repeat(depth).into_bytes()),
        ("application/lina", "{a: ".repeat(depth).into_bytes()),
        ("application/lina", "(".repeat(depth).into_bytes()),
        ("application/csv", "\"".repeat(depth).into_bytes()),
        (
            "application/x-www-form-urlencoded",
            "a[".repeat(depth).into_bytes(),
        ),
        ("text/x-java-properties", "\\\n".repeat(depth).into_bytes()),
    ]
}

#[test]
fn deep_nesting_is_bounded_on_a_small_stack() {
    for (mime, input) in deep_inputs() {
        on_small_stack(move || {
            if let Ok(value) = read(mime, &input, &Properties::new()) {
                // Whatever was accepted must also be writable and droppable.
                for writer in mimes() {
                    let _ = write(&value, writer, &Properties::new());
                }
                drop(value);
            }
        });
    }
}

#[test]
fn deep_values_at_the_limit_write_on_a_small_stack() {
    let depth = lina_formats::MAX_DEPTH - 1;
    // Writers recurse once per nesting level, bounded by MAX_DEPTH. Optimised
    // builds need well under 512 KiB at the limit; unoptimised frames are
    // several times larger.
    let stack = if cfg!(debug_assertions) {
        16 << 20
    } else {
        512 << 10
    };
    on_stack(stack, move || {
        let mut value = Value::from("leaf");
        for _ in 0..depth {
            value = Value::Object(lina_value::Object::from_entries(vec![(
                lina_value::Key::new("a"),
                value,
            )]));
        }
        for writer in mimes() {
            let _ = write(&value, writer, &Properties::new());
        }
        let mut array = Value::Null;
        for _ in 0..depth {
            array = Value::array(vec![array]);
        }
        for writer in mimes() {
            let _ = write(&array, writer, &Properties::new());
        }
    });
}

fn assert_fast(label: &str, limit: Duration, run: impl FnOnce()) {
    let start = Instant::now();
    run();
    let elapsed = start.elapsed();
    assert!(
        elapsed < limit,
        "{label} took {elapsed:?}, more than {limit:?}: not linear?"
    );
}

#[test]
fn large_inputs_stay_linear() {
    let limit = Duration::from_secs(20);
    let wide_object = format!(
        "{{{}}}",
        (0..100_000)
            .map(|index| format!("\"k{index}\": {index}"))
            .collect::<Vec<_>>()
            .join(",")
    );
    assert_fast("wide JSON object", limit, || {
        let value = read("json", wide_object.as_bytes(), &Properties::new()).unwrap();
        write(&value, "json", &Properties::new()).unwrap();
    });
    let long_string = format!("\"{}\"", "ab\\n".repeat(1_000_000));
    assert_fast("long JSON string", limit, || {
        read("json", long_string.as_bytes(), &Properties::new()).unwrap();
    });
    let many_elements = format!(
        "<r>{}</r>",
        (0..50_000)
            .map(|index| format!("<e a=\"{index}\">{index}</e>"))
            .collect::<String>()
    );
    let many_attributes = format!(
        "<r {}/>",
        (0..20_000)
            .map(|index| format!("a{index}=\"{index}\""))
            .collect::<Vec<_>>()
            .join(" ")
    );
    let csv = format!(
        "{}\n{}",
        (0..2_000)
            .map(|index| format!("c{index}"))
            .collect::<Vec<_>>()
            .join(","),
        (0..200)
            .map(|_| vec!["x"; 2_000].join(","))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let yaml = (0..50_000)
        .map(|index| format!("k{index}: {index}\n"))
        .collect::<String>();
    let others = [
        ("application/xml", many_elements),
        ("application/xml", many_attributes),
        ("application/csv", csv),
        ("application/yaml", yaml),
    ];
    for (mime, input) in others {
        assert_fast(mime, limit, || {
            if let Ok(value) = read(mime, input.as_bytes(), &Properties::new()) {
                let _ = write(&value, mime, &Properties::new());
            }
        });
    }
}

#[test]
fn json_writes_objects_at_the_limit_on_a_test_thread_stack() {
    on_stack(2 << 20, || {
        let mut value = Value::from(1i64);
        for _ in 0..lina_formats::MAX_DEPTH - 1 {
            value = Value::Object(lina_value::Object::from_entries(vec![(
                lina_value::Key::new("a"),
                value,
            )]));
        }
        assert!(write(&value, "json", &Properties::new()).is_ok());
    });
}
