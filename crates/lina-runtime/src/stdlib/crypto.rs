//! `lina::Crypto`: message digests and HMACs.
//!
//! Algorithm names are matched ignoring case: `MD5`, `SHA-1` (or `SHA1`,
//! `SHA`), `SHA-256` (or `SHA256`), `SHA3-256`, `HmacSHA256`, …
//!
//! The content and the secret are a Binary, or a String, which is hashed as
//! its UTF-8 bytes. Other values, numbers included, are rejected: hash the
//! bytes you mean (`"42" as Binary`, `toBinary(...)`).

use digest::{Digest, DynDigest};
use hmac::{Mac, SimpleHmac};
use lina_tree::Span;
use lina_value::Value;

use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::registry::RegistryBuilder;
use crate::stdlib::binaries::encode_hex_lower;
use crate::stdlib::util::{bytes_arg, expecting, text_arg};

pub(crate) const MODULE: &str = "lina::Crypto";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "MD5",
        1,
        1,
        "MD5(content: Binary): String",
        "The MD5 digest as lower-case hexadecimal text.",
        md5,
    )
    .example(
        r#"Crypto::MD5("order-1042" as Binary)"#,
        r#""6c59b9f593912b12a43c39bbaadbb2ed""#,
    );
    r.func(
        MODULE,
        "SHA1",
        1,
        1,
        "SHA1(content: Binary): String",
        "The SHA-1 digest as lower-case hexadecimal text.",
        sha1,
    )
    .example(
        r#"Crypto::SHA1("order-1042" as Binary)"#,
        r#""b183f8908ff16b3fbfd5d3c367d43d280071d6b8""#,
    );
    r.func(
        MODULE,
        "hashWith",
        1,
        2,
        "hashWith(content: Binary, algorithm: String = \"SHA-1\"): Binary",
        "The digest of the bytes with a named algorithm (`MD5`, `SHA-256`, `SHA3-512`, …).",
        hash_with,
    )
    .example(
        r#"Crypto::hashWith("invoice-7" as Binary, "SHA-256")"#,
        r#""Yb8DbtjGpqon873rhQrRbP3lesee5pQzVmAeu1zS6ok=" as Binary {base: "64"}"#,
    );
    r.func(
        MODULE,
        "HMACWith",
        2,
        3,
        "HMACWith(secret: Binary, content: Binary, algorithm: String = \"HmacSHA1\"): String",
        "The HMAC of the content as lower-case hexadecimal text.",
        hmac_with,
    )
    .example(
        r#"Crypto::HMACWith("s3cret" as Binary, "order-42" as Binary)"#,
        r#""679f1f81a4ded67d1f643efdb42eccfcbb8645e3""#,
    );
    r.func(
        MODULE,
        "HMACBinary",
        2,
        3,
        "HMACBinary(secret: Binary, content: Binary, algorithm: String = \"HmacSHA1\"): Binary",
        "The HMAC of the content.",
        hmac_binary,
    )
    .example(
        r#"Crypto::HMACBinary("s3cret" as Binary, "order-42" as Binary, "HmacSHA256")"#,
        r#""fYfhew/bbuq0gR32htCcTus6ebYIwaJx3k1HmLKLEG8=" as Binary {base: "64"}"#,
    );
}

/// A Binary or String argument as bytes; a String gives its UTF-8 bytes.
fn content_arg(args: &[Value], index: usize) -> Result<std::sync::Arc<[u8]>> {
    let value = args.get(index).unwrap_or(&lina_value::NULL);
    match value.plain() {
        Value::Binary(_) | Value::String(_) | Value::Key(_) => bytes_arg(args, index),
        other => Err(expecting("Binary", other).for_argument()),
    }
}

fn md5(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let bytes = content_arg(args, 0)?;
    interp.tick(bytes.len() as u64 / 1024)?;
    let mut hasher = md5::Md5::new();
    hash_pieces(interp, &bytes, |piece| Digest::update(&mut hasher, piece))?;
    Ok(Value::string(encode_hex_lower(&hasher.finalize())))
}

fn sha1(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let bytes = content_arg(args, 0)?;
    interp.tick(bytes.len() as u64 / 1024)?;
    let mut hasher = sha1::Sha1::new();
    hash_pieces(interp, &bytes, |piece| Digest::update(&mut hasher, piece))?;
    Ok(Value::string(encode_hex_lower(&hasher.finalize())))
}

/// Feeds `bytes` to a hash 64 KiB at a time, counted as work, so that a
/// large content stops at the deadline.
fn hash_pieces(interp: &mut Interp<'_>, bytes: &[u8], mut update: impl FnMut(&[u8])) -> Result<()> {
    for piece in bytes.chunks(1 << 16) {
        update(piece);
        interp.work(piece.len())?;
    }
    Ok(())
}

fn hash_with(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let bytes = content_arg(args, 0)?;
    let name = if args.len() > 1 {
        text_arg(args, 1)?
    } else {
        "SHA-1".to_owned()
    };
    let Some(mut hasher) = digest_for(&name) else {
        return Err(unavailable(
            "hash",
            &name,
            "\"MD5\", \"SHA-1\", \"SHA-256\", \"SHA-512\" or \"SHA3-256\"",
        ));
    };
    interp.tick(bytes.len() as u64 / 1024)?;
    hash_pieces(interp, &bytes, |piece| hasher.update(piece))?;
    Ok(Value::binary(hasher.finalize().into_vec()))
}

fn hmac_with(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let mac = compute_hmac(interp, args)?;
    Ok(Value::string(encode_hex_lower(&mac)))
}

fn hmac_binary(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    compute_hmac(interp, args).map(Value::binary)
}

fn compute_hmac(interp: &mut Interp<'_>, args: &[Value]) -> Result<Vec<u8>> {
    let secret = content_arg(args, 0)?;
    let content = content_arg(args, 1)?;
    let name = if args.len() > 2 {
        text_arg(args, 2)?
    } else {
        "HmacSHA1".to_owned()
    };
    if secret.is_empty() {
        return Err(crate::message::invalid_argument("the HMAC secret is empty")
            .with_help("pass a non-empty secret"));
    }
    interp.tick(content.len() as u64 / 1024)?;
    let algorithm = name.to_ascii_uppercase();
    let digest = algorithm
        .strip_prefix("HMAC")
        .and_then(canonical_digest)
        .filter(|digest| *digest != "MD2");
    let mac = match digest {
        Some("MD5") => mac::<md5::Md5>(interp, &secret, &content)?,
        Some("SHA-1") => mac::<sha1::Sha1>(interp, &secret, &content)?,
        Some("SHA-224") => mac::<sha2::Sha224>(interp, &secret, &content)?,
        Some("SHA-256") => mac::<sha2::Sha256>(interp, &secret, &content)?,
        Some("SHA-384") => mac::<sha2::Sha384>(interp, &secret, &content)?,
        Some("SHA-512") => mac::<sha2::Sha512>(interp, &secret, &content)?,
        Some("SHA-512/224") => mac::<sha2::Sha512_224>(interp, &secret, &content)?,
        Some("SHA-512/256") => mac::<sha2::Sha512_256>(interp, &secret, &content)?,
        Some("SHA3-224") => mac::<sha3::Sha3_224>(interp, &secret, &content)?,
        Some("SHA3-256") => mac::<sha3::Sha3_256>(interp, &secret, &content)?,
        Some("SHA3-384") => mac::<sha3::Sha3_384>(interp, &secret, &content)?,
        Some("SHA3-512") => mac::<sha3::Sha3_512>(interp, &secret, &content)?,
        _ => None,
    };
    mac.ok_or_else(|| {
        unavailable(
            "HMAC",
            &name,
            "\"HmacSHA1\", \"HmacSHA256\" or \"HmacSHA512\"",
        )
    })
}

fn mac<D>(interp: &mut Interp<'_>, secret: &[u8], content: &[u8]) -> Result<Option<Vec<u8>>>
where
    D: Digest + digest::core_api::BlockSizeUser,
{
    let Ok(mut mac) = <SimpleHmac<D> as Mac>::new_from_slice(secret) else {
        return Ok(None);
    };
    hash_pieces(interp, content, |piece| mac.update(piece))?;
    Ok(Some(mac.finalize().into_bytes().to_vec()))
}

fn unavailable(what: &str, name: &str, examples: &str) -> RuntimeError {
    crate::message::invalid_argument(format!("`{name}` is not a known {what} algorithm"))
        .with_help(format!("use an algorithm such as {examples}"))
}

/// The canonical digest name for a digest name or alias.
fn canonical_digest(name: &str) -> Option<&'static str> {
    Some(match name.to_ascii_uppercase().as_str() {
        "MD2" => "MD2",
        "MD5" => "MD5",
        "SHA" | "SHA1" | "SHA-1" => "SHA-1",
        "SHA224" | "SHA-224" => "SHA-224",
        "SHA256" | "SHA-256" => "SHA-256",
        "SHA384" | "SHA-384" => "SHA-384",
        "SHA512" | "SHA-512" => "SHA-512",
        "SHA512/224" | "SHA-512/224" => "SHA-512/224",
        "SHA512/256" | "SHA-512/256" => "SHA-512/256",
        "SHA3-224" => "SHA3-224",
        "SHA3-256" => "SHA3-256",
        "SHA3-384" => "SHA3-384",
        "SHA3-512" => "SHA3-512",
        _ => return None,
    })
}

fn digest_for(name: &str) -> Option<Box<dyn DynDigest>> {
    Some(match canonical_digest(name)? {
        "MD2" => Box::new(md2::Md2::new()),
        "MD5" => Box::new(md5::Md5::new()),
        "SHA-1" => Box::new(sha1::Sha1::new()),
        "SHA-224" => Box::new(sha2::Sha224::new()),
        "SHA-256" => Box::new(sha2::Sha256::new()),
        "SHA-384" => Box::new(sha2::Sha384::new()),
        "SHA-512" => Box::new(sha2::Sha512::new()),
        "SHA-512/224" => Box::new(sha2::Sha512_224::new()),
        "SHA-512/256" => Box::new(sha2::Sha512_256::new()),
        "SHA3-224" => Box::new(sha3::Sha3_224::new()),
        "SHA3-256" => Box::new(sha3::Sha3_256::new()),
        "SHA3-384" => Box::new(sha3::Sha3_384::new()),
        "SHA3-512" => Box::new(sha3::Sha3_512::new()),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RunOptions;
    use crate::stdlib::binaries::encode_hex;
    use crate::stdlib::util::call_builtin;

    fn call(name: &str, args: &[Value]) -> Result<Value> {
        call_builtin(MODULE, name, args, &RunOptions::default())
    }

    fn text(value: Value) -> String {
        value.as_str().unwrap_or_default().to_owned()
    }

    #[test]
    fn digests_are_lower_case_hex() {
        assert_eq!(
            text(call("MD5", &[Value::string("")]).unwrap()),
            "d41d8cd98f00b204e9800998ecf8427e"
        );
        assert_eq!(
            text(call("SHA1", &[Value::binary(b"a".to_vec())]).unwrap()),
            "86f7e437faa5a7fce15d1ddcb9eaeaea377667b8"
        );
        let boolean = call("SHA1", &[Value::Bool(true)]).unwrap_err();
        assert!(
            boolean.message.starts_with("`SHA1` cannot take"),
            "{boolean:?}"
        );
    }

    #[test]
    fn hash_with_accepts_java_names() {
        for name in ["SHA-256", "sha256", "Sha-256"] {
            let Value::Binary(bytes) =
                &call("hashWith", &[Value::string("abc"), Value::string(name)]).unwrap()
            else {
                panic!("expected a binary");
            };
            assert_eq!(
                encode_hex(bytes),
                "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
            );
        }
        let error = call("hashWith", &[Value::string("x"), Value::string("MD-5")]).unwrap_err();
        assert_eq!(error.message, "`MD-5` is not a known hash algorithm");
    }

    #[test]
    fn hmac_matches_known_values() {
        let mac = call(
            "HMACWith",
            &[
                Value::string("key"),
                Value::string("The quick brown fox jumps over the lazy dog"),
                Value::string("HmacSHA256"),
            ],
        )
        .unwrap();
        assert_eq!(
            text(mac),
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
        let empty = call("HMACWith", &[Value::string(""), Value::string("m")]).unwrap_err();
        assert_eq!(empty.message, "the HMAC secret is empty");
        let unknown = call(
            "HMACBinary",
            &[
                Value::string("k"),
                Value::string("m"),
                Value::string("HmacMD2"),
            ],
        )
        .unwrap_err();
        assert_eq!(unknown.message, "`HmacMD2` is not a known HMAC algorithm");
    }
}
