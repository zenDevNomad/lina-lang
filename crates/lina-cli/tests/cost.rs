//! `lina check --cost`: the static cost estimate of scripts.

use std::{fs, path::Path, process::Command};

fn check_cost(name: &str, source: &str) -> String {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cost");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join(name);
    fs::write(&file, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_lina"))
        .args(["check", "-q", "--cost"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn reports_growth_and_the_worst_site() {
    let linear = check_cost(
        "linear.lina",
        "%lina 0.1\n---\npayload map (item) -> item.price",
    );
    assert!(linear.contains(": O(n), worst at "), "{linear}");
    assert!(linear.contains("linear.lina:3:"), "{linear}");
    let quadratic = check_cost(
        "join.lina",
        "%lina 0.1\n---\npayload.orders map (order) ->\n  payload.items filter (item) -> item.order == order.id",
    );
    assert!(quadratic.contains(": O(n^2), worst at "), "{quadratic}");
    let constant = check_cost("constant.lina", "%lina 0.1\n---\n{ total: payload.a + 1 }");
    assert!(constant.trim_end().ends_with(": O(1)"), "{constant}");
    let recursive = check_cost(
        "recursive.lina",
        "%lina 0.1\nvar depth = (x) -> if (x is Array) 1 + depth(x[0]) else 0\n---\ndepth(payload)",
    );
    assert!(
        recursive.contains(": unbounded (`depth` calls itself)"),
        "{recursive}"
    );
}
