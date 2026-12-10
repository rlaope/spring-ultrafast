//! Spring Security's Java password encoder, over the shared Java heap.

use base64::Engine;
use blowfish::Blowfish;
use subtle::ConstantTimeEq;
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

const ENCODER: &str = "org.springframework.security.crypto.password.PasswordEncoder";
const VALIDATING: &str =
    "org.springframework.security.crypto.password.AbstractValidatingPasswordEncoder";
const BCRYPT: &str = "org.springframework.security.crypto.bcrypt.BCryptPasswordEncoder";
const ENCODE: &str = "encode(java.lang.CharSequence)";
const MATCHES: &str = "matches(java.lang.CharSequence,java.lang.String)";

pub fn encoder_type(heap: &mut Heap) {
    heap.set_parents(ENCODER, &["java.lang.Object"]);
}

pub fn bcrypt_type(heap: &mut Heap) {
    encoder_type(heap);
    heap.set_parents(VALIDATING, &["java.lang.Object", ENCODER]);
    heap.set_parents(BCRYPT, &[VALIDATING]);
    heap.register_virtual(BCRYPT, ENCODE, encode);
    heap.register_virtual(BCRYPT, MATCHES, matches);
    heap.register_virtual(
        "java.lang.CharSequence",
        "isEmpty()",
        char_sequence_is_empty,
    );
}

pub fn initialize(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    if !args.is_empty() {
        return Err(heap.throw("java.lang.VerifyError"));
    }
    // The encoder is a unit marker; its work is not stored on the heap.
    heap.set_native_leaf(receiver, BcryptEncoder)?;
    Ok(Value::Void)
}

struct BcryptEncoder;

pub fn abstract_method(heap: &mut Heap, _: Value, _: &[Value]) -> JavaResult {
    Err(heap.throw("java.lang.AbstractMethodError"))
}

fn char_sequence_is_empty(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    if let Some(units) = heap.string_units(receiver) {
        return Ok(Value::Boolean(units.is_empty()));
    }
    match heap.invoke_virtual(receiver, "length()", &[])? {
        Value::Int(length) => Ok(Value::Boolean(length == 0)),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

fn password_utf8(heap: &mut Heap, raw: Value) -> JavaResult<String> {
    let string = if heap.string_units(raw).is_some() {
        raw
    } else {
        heap.invoke_virtual(raw, "toString()", &[])?
    };
    if string == Value::Null {
        return Err(heap.throw("java.lang.NullPointerException"));
    }
    let Some(units) = heap.string_units(string) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    // Java's UTF-8 encoder substitutes '?' for malformed UTF-16, not U+FFFD.
    Ok(char::decode_utf16(units.iter().copied())
        .map(|unit| unit.unwrap_or('?'))
        .collect())
}

fn encode(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [raw] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.native_mut::<BcryptEncoder>(receiver)?;
    if raw == Value::Null {
        return Ok(Value::Null);
    }
    let raw = password_utf8(heap, raw)?;
    if raw.len() > 72 {
        return Err(heap.throw_with_message(
            "java.lang.IllegalArgumentException",
            "password cannot be more than 72 bytes",
        ));
    }
    let hash = bcrypt::hash_with_result(raw, 10)
        .map_err(|_| heap.throw("java.lang.IllegalStateException"))?;
    Ok(heap.string(
        hash.format_for_version(bcrypt::Version::TwoA)
            .encode_utf16()
            .collect(),
    ))
}

fn matches(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [raw, encoded] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.native_mut::<BcryptEncoder>(receiver)?;
    let no_match = Ok(Value::Boolean(false));
    if raw == Value::Null {
        return no_match;
    }
    let raw_empty = if let Some(units) = heap.string_units(raw) {
        units.is_empty()
    } else {
        heap.invoke_virtual(raw, "isEmpty()", &[])? == Value::Boolean(true)
    };
    if raw_empty || encoded == Value::Null {
        return no_match;
    }
    let Some(units) = heap.string_units(encoded) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if units.is_empty() {
        return no_match;
    }
    // Spring calls CharSequence.toString before validating the stored hash.
    let encoded = String::from_utf16_lossy(units);
    let raw = password_utf8(heap, raw)?;
    let bytes = encoded.as_bytes();
    let (legacy, cost, body) = match bytes {
        [b'$', b'2', b'$', a, b, b'$', body @ ..] => (true, [*a, *b], body),
        [b'$', b'2', b'a' | b'b' | b'y', b'$', a, b, b'$', body @ ..] => (false, [*a, *b], body),
        _ => return no_match,
    };
    if !cost.iter().all(u8::is_ascii_digit)
        || body.len() != 53
        || !body
            .iter()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'.' | b'/'))
    {
        return no_match;
    }
    let cost = u32::from((cost[0] - b'0') * 10 + (cost[1] - b'0'));
    if cost != 0 && !(4..=31).contains(&cost) {
        return Err(
            heap.throw_with_message("java.lang.IllegalArgumentException", "Bad number of rounds")
        );
    }
    if !legacy && cost != 0 {
        return Ok(Value::Boolean(
            bcrypt::verify(raw, &encoded).unwrap_or(false),
        ));
    }
    Ok(Value::Boolean(matches_legacy(
        raw.into_bytes(),
        legacy,
        cost,
        body,
    )))
}

fn matches_legacy(mut key: Vec<u8>, legacy: bool, cost: u32, body: &[u8]) -> bool {
    // $2$ predates the terminating NUL; Spring also accepts zero rounds on
    // verification of historical hashes. Neither case is used for encoding.
    let (salt, digest) = body.split_at(22);
    let Ok(salt) = bcrypt::BASE_64.decode(salt) else {
        return false;
    };
    let Ok(salt) = <[u8; 16]>::try_from(salt) else {
        return false;
    };
    let Ok(digest) = bcrypt::BASE_64.decode(digest) else {
        return false;
    };
    if !legacy {
        key.push(0);
    }
    key.truncate(72);
    if key.is_empty() {
        return false;
    }
    let output = if cost == 0 {
        let mut output = [0; 24];
        let mut cipher = Blowfish::bc_init_state();
        cipher.salted_expand_key(&salt, &key);
        for (input, block) in b"OrpheanBeholderScryDoubt"
            .as_chunks::<8>()
            .0
            .iter()
            .zip(output.as_chunks_mut::<8>().0)
        {
            let mut halves = [0; 2];
            for (word, bytes) in halves.iter_mut().zip(input.as_chunks::<4>().0) {
                *word = u32::from_be_bytes(*bytes);
            }
            for _ in 0..64 {
                halves = cipher.bc_encrypt(halves);
            }
            block[..4].copy_from_slice(&halves[0].to_be_bytes());
            block[4..].copy_from_slice(&halves[1].to_be_bytes());
        }
        output
    } else {
        bcrypt::bcrypt(cost, salt, &key)
    };
    output[..23].ct_eq(&digest).into()
}
