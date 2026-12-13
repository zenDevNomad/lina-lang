//! Large expected outputs, independent of the format readers and writers.

const XML_HEADER: &str = "<?xml version='1.0' encoding='UTF-8'?>\n";

pub fn output(name: &str) -> Option<Vec<u8>> {
    let text = match name {
        "csv/read_long_field" => format!(
            r#"[{{"a":"{}","b":"{}"}}]"#,
            "x".repeat(200_000),
            "y\\n".repeat(50_000)
        ),
        "csv/read_many_rows" => {
            let rows = (0..3_000)
                .map(|i| format!(r#"{{"i":"{i}","sq":"{}"}}"#, i * i))
                .collect::<Vec<_>>();
            format!("[{}]", rows.join(","))
        }
        "json/deep_objects_1000" => nested(999, "{", r#""a": {"#, r#""a": 1"#, "}"),
        "lina/read_deep_nesting" => nested(200, "[", "[", "1", "]"),
        "xml/json_long_string" => format!("{XML_HEADER}<a>{}</a>", "x".repeat(100_000)),
        "xml/read_big_text" => format!(r#"{{"a":"{}"}}"#, "lorem ipsum & dolor ".repeat(5_000)),
        "xml/read_deep_1000" => {
            let body = nested(999, "<a>", "<a>", "<a>x</a>", "</a>");
            format!("{XML_HEADER}{body}")
        }
        "yaml/depth_block_maps_1000" => yaml(999, "k:", "k: 1"),
        "yaml/depth_flow_map_in_map_999" => yaml(999, "k:", "a: 1"),
        "yaml/depth_flow_maps_1000" => yaml(999, "a:", "a: 1"),
        "yaml/depth_flow_seq_in_map_998" => yaml(998, "k:", "- 1"),
        _ => return None,
    };
    Some(text.into_bytes())
}

fn nested(depth: usize, first: &str, open: &str, leaf: &str, close: &str) -> String {
    let mut text = first.to_owned();
    for level in 1..depth {
        line(&mut text, level, open);
    }
    line(&mut text, depth, leaf);
    for level in (0..depth).rev() {
        line(&mut text, level, close);
    }
    text
}

fn yaml(depth: usize, key: &str, leaf: &str) -> String {
    let mut text = String::from("%YAML 1.2\n---");
    for level in 0..depth {
        line(&mut text, level, key);
    }
    line(&mut text, depth, leaf);
    text
}

fn line(text: &mut String, depth: usize, content: &str) {
    text.push('\n');
    text.push_str(&"  ".repeat(depth));
    text.push_str(content);
}
