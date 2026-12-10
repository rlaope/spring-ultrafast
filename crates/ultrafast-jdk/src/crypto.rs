//! Native providers for the statically admitted Java crypto algorithms.
use hmac::{Hmac, Mac as _};
use md5::Md5;
use sha2::{Digest as _, Sha256};
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

use crate::{read_bytes, string_units, write_bytes};

const MAC: &str = "javax.crypto.Mac";
const SECRET_KEY_SPEC: &str = "javax.crypto.spec.SecretKeySpec";
const MESSAGE_DIGEST: &str = "java.security.MessageDigest";
const INVALID_KEY: &str = "java.security.InvalidKeyException";
const SECURITY_EXCEPTION: &str = "java.security.GeneralSecurityException";

#[derive(Default)]
enum HmacState {
    #[default]
    Unselected,
    Selected,
    Ready(Hmac<Sha256>),
}

// Own a defensive copy rather than holding a reference to the caller's array.
struct SecretKeyBytes(Vec<u8>);

enum DigestState {
    Sha256(Sha256),
    Md5(Md5),
}

pub fn mac_type(heap: &mut Heap) {
    heap.set_parents(MAC, &["java.lang.Object", "java.lang.Cloneable"]);
    invalid_key_type(heap);
}

pub fn secret_key_spec_type(heap: &mut Heap) {
    heap.set_parents("java.security.Key", &["java.io.Serializable"]);
    heap.set_parents(
        "javax.crypto.SecretKey",
        &["java.security.Key", "javax.security.auth.Destroyable"],
    );
    heap.set_parents(
        SECRET_KEY_SPEC,
        &[
            "java.lang.Object",
            "java.security.spec.KeySpec",
            "javax.crypto.SecretKey",
        ],
    );
}

pub fn digest_type(heap: &mut Heap) {
    heap.set_parents("java.security.MessageDigestSpi", &["java.lang.Object"]);
    heap.set_parents(MESSAGE_DIGEST, &["java.security.MessageDigestSpi"]);
}

pub fn invalid_key_type(heap: &mut Heap) {
    heap.set_parents(SECURITY_EXCEPTION, &["java.lang.Exception"]);
    heap.set_parents("java.security.KeyException", &[SECURITY_EXCEPTION]);
    heap.set_parents(INVALID_KEY, &["java.security.KeyException"]);
}

pub fn mac_instance(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [algorithm] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if !string_units(heap, algorithm)?
        .iter()
        .copied()
        .eq("HmacSHA256".encode_utf16())
    {
        return Err(heap.throw("java.security.NoSuchAlgorithmException"));
    }
    let mac = heap.object(MAC, &[]);
    // HMAC state contains only the native digest state.
    heap.set_native_leaf(mac, HmacState::default())?;
    Ok(mac)
}

pub fn new_secret_key(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [key, algorithm] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if key == Value::Null || algorithm == Value::Null {
        return Err(
            heap.throw_with_message("java.lang.IllegalArgumentException", "Missing argument")
        );
    }
    let bytes = read_bytes(heap, key)?;
    if bytes.is_empty() {
        return Err(heap.throw_with_message("java.lang.IllegalArgumentException", "Empty key"));
    }
    // The key owns a byte copy, not a Java array reference.
    heap.set_native_leaf(receiver, SecretKeyBytes(bytes))?;
    Ok(Value::Void)
}

pub fn mac_init(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [key] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let unselected = matches!(
        heap.native_mut::<HmacState>(receiver)?,
        HmacState::Unselected
    );
    if !heap.is_instance(key, SECRET_KEY_SPEC) {
        let message = if unselected {
            let class = heap.class(key).unwrap_or("(null)");
            format!("No installed provider supports this key: {class}")
        } else {
            "Secret key expected".into()
        };
        return Err(heap.throw_with_message(INVALID_KEY, &message));
    }
    let provider = Hmac::<Sha256>::new_from_slice(&heap.native_mut::<SecretKeyBytes>(key)?.0)
        .map_err(|_| heap.throw_with_message(INVALID_KEY, "Missing key data"))?;
    *heap.native_mut::<HmacState>(receiver)? = HmacState::Ready(provider);
    Ok(Value::Void)
}

pub fn mac_do_final(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [input] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let state = heap.native_mut::<HmacState>(receiver)?;
    let HmacState::Ready(provider) = state else {
        *state = HmacState::Selected;
        return Err(
            heap.throw_with_message("java.lang.IllegalStateException", "MAC not initialized")
        );
    };
    // Java doFinal resets to the initialized key. Keep that state and finish a copy.
    let mut calculation = provider.clone();
    if input != Value::Null {
        calculation.update(&read_bytes(heap, input)?);
    }
    write_bytes(heap, &calculation.finalize().into_bytes())
}

pub fn digest_instance(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [algorithm] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let name = string_units(heap, algorithm)?;
    let state = if name.iter().copied().eq("SHA-256".encode_utf16()) {
        DigestState::Sha256(Sha256::new())
    } else if name.iter().copied().eq("MD5".encode_utf16()) {
        DigestState::Md5(Md5::new())
    } else {
        return Err(heap.throw("java.security.NoSuchAlgorithmException"));
    };
    let digest = heap.object(MESSAGE_DIGEST, &[]);
    // The digest contains only native algorithm state.
    heap.set_native_leaf(digest, state)?;
    Ok(digest)
}

fn update(heap: &mut Heap, receiver: Value, input: &[u8]) -> JavaResult {
    match heap.native_mut::<DigestState>(receiver)? {
        DigestState::Sha256(state) => state.update(input),
        DigestState::Md5(state) => state.update(input),
    }
    Ok(Value::Void)
}

pub fn digest_update_byte(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [Value::Byte(input)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    update(heap, receiver, &[input as u8])
}

pub fn digest_update_bytes(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [input] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if input == Value::Null {
        return Err(heap.throw_with_message(
            "java.lang.NullPointerException",
            "Cannot read the array length because \"input\" is null",
        ));
    }
    let bytes = read_bytes(heap, input)?;
    update(heap, receiver, &bytes)
}

pub fn digest_finalize(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    match heap.native_mut::<DigestState>(receiver)? {
        DigestState::Sha256(state) => {
            let bytes = state.finalize_reset();
            write_bytes(heap, &bytes)
        }
        DigestState::Md5(state) => {
            let bytes = state.finalize_reset();
            write_bytes(heap, &bytes)
        }
    }
}

pub fn digest_bytes(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    digest_update_bytes(heap, receiver, args)?;
    digest_finalize(heap, receiver, &[])
}

pub fn digest_reset(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    match heap.native_mut::<DigestState>(receiver)? {
        DigestState::Sha256(state) => state.reset(),
        DigestState::Md5(state) => state.reset(),
    }
    Ok(Value::Void)
}
