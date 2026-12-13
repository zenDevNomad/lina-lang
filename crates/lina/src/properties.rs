//! Configuration properties for `prop()` and `props()`, read from
//! Java `.properties` or YAML files.

use std::collections::HashMap;
use std::path::Path;

use lina_formats::Properties;
use lina_value::Value;

use crate::Error;

/// Reads configuration properties from `bytes`: a Java `.properties`
/// file, or with `yaml`, YAML flattened to dotted keys (`http.port`,
/// `api.hosts[1]`). YAML scalars become their text and `null` the empty
/// string.
pub fn parse_properties(bytes: &[u8], yaml: bool) -> Result<HashMap<String, String>, Error> {
    let mime = if yaml {
        "application/yaml"
    } else {
        "text/x-java-properties"
    };
    if yaml && bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(HashMap::new());
    }
    let value = lina_formats::read(mime, bytes, &Properties::new())
        .map_err(|error| Error::format(error.to_string()))?;
    let mut out = HashMap::new();
    flatten(&value, String::new(), &mut out);
    Ok(out)
}

/// Reads a properties file: YAML when its extension is `.yaml` or `.yml`,
/// Java properties otherwise (see [`parse_properties`]).
pub fn read_properties_file(path: &Path) -> Result<HashMap<String, String>, Error> {
    let bytes = std::fs::read(path).map_err(|error| Error {
        kind: crate::ErrorClass::Io,
        code: "LI001",
        message: format!("cannot read {}: {error}", path.display()),
        span: None,
        location: None,
        module: path.display().to_string(),
        help: None,
        data_path: None,
        module_text: None,
    })?;
    let yaml = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| matches!(extension, "yaml" | "yml"));
    parse_properties(&bytes, yaml)
}

fn flatten(value: &Value, prefix: String, out: &mut HashMap<String, String>) {
    match value.plain() {
        Value::Object(object) => {
            for (key, item) in object.iter() {
                let name = if prefix.is_empty() {
                    key.name.to_string()
                } else {
                    format!("{prefix}.{}", key.name)
                };
                flatten(item, name, out);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                flatten(item, format!("{prefix}[{index}]"), out);
            }
        }
        Value::Null => {
            out.insert(prefix, String::new());
        }
        other => {
            let text = lina_formats::scalar::scalar_text(other)
                .map(|text| text.into_owned())
                .unwrap_or_else(|| {
                    // Values read from a file, which bounds their text.
                    lina_formats::write(other, "application/lina", &Properties::new())
                        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                        .unwrap_or_default()
                });
            out.insert(prefix, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_java_properties() {
        let props = parse_properties(
            concat!(
                "# comment\n",
                "! other\n",
                "http.port=8081\n",
                "api.host : example.test\n",
                "name value with spaces\n",
                "long = a\\\n",
                "   b\n",
                "escaped\\ key=\\u0041\\t\n",
            )
            .as_bytes(),
            false,
        )
        .unwrap();
        assert_eq!(props["http.port"], "8081");
        assert_eq!(props["api.host"], "example.test");
        assert_eq!(props["name"], "value with spaces");
        assert_eq!(props["long"], "ab");
        assert_eq!(props["escaped key"], "A\t");
    }

    #[test]
    fn flattens_yaml_properties() {
        let props = parse_properties(
            concat!(
                "http:\n",
                "  port: \"8081\"\n",
                "  timeout: 30\n",
                "api:\n",
                "  hosts:\n",
                "    - a.test\n",
                "    - b.test\n",
                "  secure: true\n",
                "  proxy: null\n",
            )
            .as_bytes(),
            true,
        )
        .unwrap();
        assert_eq!(props["http.port"], "8081");
        assert_eq!(props["http.timeout"], "30");
        assert_eq!(props["api.hosts[1]"], "b.test");
        assert_eq!(props["api.secure"], "true");
        assert_eq!(props["api.proxy"], "");
        assert!(parse_properties(b"  \n", true).unwrap().is_empty());
    }
}
