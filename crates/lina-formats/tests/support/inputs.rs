//! The format tests and xtask's fuzz seeder use the same inputs.
//! Generate long, repetitive inputs here and keep the scripts in fixtures/.

use std::fmt::Write;
use std::path::Path;
use std::{fs, io};

pub fn cases(root: &Path) -> io::Result<Vec<String>> {
    let mut cases = Vec::new();
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if !path.is_dir() {
                continue;
            }
            if path.join("script.lina").is_file() {
                let name = path.strip_prefix(root).unwrap().to_string_lossy();
                cases.push(name.replace('\\', "/"));
            } else {
                stack.push(path);
            }
        }
    }
    cases.sort();
    Ok(cases)
}

/// Return the file extension and raw bytes, including any final newline.
pub fn read(root: &Path, name: &str) -> io::Result<(String, Vec<u8>)> {
    let (extension, text) = match name {
        "csv/read_long_field" => (
            "csv",
            format!(
                "a,b\n{},\"{}\"\n",
                "x".repeat(200_000),
                "y\n".repeat(50_000)
            ),
        ),
        "xml/json_long_string" => ("json", format!(r#"{{"a": "{}"}}"#, "x".repeat(100_000))),
        "xml/prop_max_attribute_size_default_error" => {
            ("xml", format!(r#"<a x="{}"/>"#, "y".repeat(512 * 1024 + 1)))
        }
        "xml/read_big_text" => (
            "xml",
            format!("<a>{}</a>", "lorem ipsum &amp; dolor ".repeat(5_000)),
        ),
        "xml/read_many_children" => {
            let mut xml = String::from("<r>");
            for i in 0..3_000 {
                write!(xml, "<i n='{i}'>{i}</i>").unwrap();
            }
            xml.push_str("</r>");
            ("xml", xml)
        }
        "yaml/depth_block_maps_1000" => ("yaml", block(1_000, "k:", "1")),
        "yaml/depth_block_maps_1001_error" => ("yaml", block(1_001, "k:", "1")),
        "yaml/depth_block_seqs_1000" => ("yaml", block(1_000, "-", "1")),
        "yaml/depth_block_seqs_1001_error" => ("yaml", block(1_001, "-", "1")),
        "yaml/depth_flow_map_in_map_999" => ("yaml", block(999, "k:", "{a: 1}")),
        "yaml/depth_flow_map_in_map_1000_error" => ("yaml", block(1_000, "k:", "{a: 1}")),
        "yaml/depth_flow_map_in_seq_998" => ("yaml", block(998, "-", "{a: 1}")),
        "yaml/depth_flow_map_in_seq_999_error" => ("yaml", block(999, "-", "{a: 1}")),
        "yaml/depth_flow_seq_in_map_998" => ("yaml", block(998, "k:", "[1]")),
        "yaml/depth_flow_seq_in_map_999_error" => ("yaml", block(999, "k:", "[1]")),
        "yaml/depth_flow_seqs_huge_error" => (
            "yaml",
            format!("{}{}\n", "[".repeat(100_000), "]".repeat(100_000)),
        ),
        _ => {
            for entry in fs::read_dir(root.join(name))? {
                let path = entry?.path();
                if let Some("in") = path.file_stem().and_then(|s| s.to_str())
                    && let Some(ext) = path.extension().and_then(|s| s.to_str())
                {
                    return Ok((ext.to_owned(), fs::read(path)?));
                }
            }
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("{name} has no input"),
            ));
        }
    };
    Ok((extension.to_owned(), text.into_bytes()))
}

/// Indent each YAML block by two spaces. The leaf shares the last line.
fn block(depth: usize, marker: &str, leaf: &str) -> String {
    let mut text = String::new();
    for level in 0..depth {
        if level > 0 {
            text.push('\n');
        }
        text.push_str(&"  ".repeat(level));
        text.push_str(marker);
    }
    writeln!(text, " {leaf}").unwrap();
    text
}
