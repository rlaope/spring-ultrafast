//! URL-safe `java.util.Base64` encoding and decoding.
use base64::{
    Engine, alphabet,
    engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig, general_purpose},
};
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

use crate::{read_bytes, string_units, write_bytes};

const ENCODER: &str = "java.util.Base64.Encoder";
const DECODER: &str = "java.util.Base64.Decoder";
const ENCODER_SINGLETON: &str = "java.util.Base64$Encoder#RFC4648_URLSAFE";
const DECODER_SINGLETON: &str = "java.util.Base64$Decoder#RFC4648_URLSAFE";
const URL_DECODER: GeneralPurpose = GeneralPurpose::new(
    &alphabet::URL_SAFE,
    GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

struct Encoder {
    padding: bool,
}

pub fn base64_type(heap: &mut Heap) {
    heap.set_parents("java.util.Base64", &["java.lang.Object"]);
}

pub fn encoder_type(heap: &mut Heap) {
    heap.set_parents(ENCODER, &["java.lang.Object"]);
}

pub fn decoder_type(heap: &mut Heap) {
    heap.set_parents(DECODER, &["java.lang.Object"]);
}

fn encoder(heap: &mut Heap, padding: bool) -> JavaResult {
    let value = heap.object(ENCODER, &[]);
    // The encoder stores only the padding flag.
    heap.set_native_leaf(value, Encoder { padding })?;
    Ok(value)
}

pub fn url_encoder(heap: &mut Heap, _: &[Value]) -> JavaResult {
    if let Ok(value) = heap.get_static(ENCODER_SINGLETON) {
        return Ok(value);
    }
    let value = encoder(heap, true)?;
    heap.set_static(ENCODER_SINGLETON, value);
    Ok(value)
}

pub fn url_decoder(heap: &mut Heap, _: &[Value]) -> JavaResult {
    if let Ok(value) = heap.get_static(DECODER_SINGLETON) {
        return Ok(value);
    }
    let value = heap.object(DECODER, &[]);
    heap.set_static(DECODER_SINGLETON, value);
    Ok(value)
}

pub fn without_padding(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    if heap.native_mut::<Encoder>(receiver)?.padding {
        encoder(heap, false)
    } else {
        Ok(receiver)
    }
}

pub fn encode_string(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [array] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let bytes = read_bytes(heap, array)?;
    let engine = if heap.native_mut::<Encoder>(receiver)?.padding {
        &general_purpose::URL_SAFE
    } else {
        &general_purpose::URL_SAFE_NO_PAD
    };
    Ok(heap.string(engine.encode(bytes).encode_utf16().collect()))
}

pub fn decode_string(heap: &mut Heap, _: Value, args: &[Value]) -> JavaResult {
    let [input] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let units = string_units(heap, input)?;
    // Java accepts absent padding and ignores nonzero unused bits. It rejects
    // non-URL alphabet characters and requires complete padding if present.
    let alphabet_count = units
        .iter()
        .position(|&u| u == b'=' as u16)
        .unwrap_or(units.len());
    let padding = units.len() - alphabet_count;
    if padding != 0
        && (!matches!((alphabet_count % 4, padding), (2, 2) | (3, 1))
            || units[alphabet_count..].iter().any(|&u| u != b'=' as u16))
    {
        return Err(heap.throw("java.lang.IllegalArgumentException"));
    }
    let bytes = units
        .iter()
        .map(|&u| u8::try_from(u))
        .collect::<Result<Vec<_>, _>>();
    let decoded = bytes
        .ok()
        .and_then(|bytes| URL_DECODER.decode(bytes).ok())
        .ok_or_else(|| heap.throw("java.lang.IllegalArgumentException"))?;
    write_bytes(heap, &decoded)
}
