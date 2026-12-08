#![allow(non_snake_case)]
//! Ports of Spring's `StompDecoderTests`, `StompEncoderTests` and `BufferingStompDecoderTests`
//! (`org.springframework.messaging.simp.stomp`).

use bytes::Bytes;
use ultrafast_messaging::stomp::ByteBuffer;
use ultrafast_messaging::{
    BufferingStompDecoder, Message, MessageBuilder, MessagingException, SimpMessageType,
    StompCommand, StompDecoder, StompEncoder, StompHeaderAccessor,
};

fn decode(frame: &str) -> Option<Message<Bytes>> {
    StompDecoder::new()
        .decode(&mut ByteBuffer::wrap(frame.as_bytes()))
        .expect("decodes")
        .into_iter()
        .next()
}

fn decode_err(frame: &str) -> MessagingException {
    StompDecoder::new()
        .decode(&mut ByteBuffer::wrap(frame.as_bytes()))
        .expect_err("decode fails")
}

fn assert_incomplete_decode(partial: &str) {
    let mut buf = ByteBuffer::wrap(partial.as_bytes());
    let messages = StompDecoder::new().decode(&mut buf).expect("decodes");
    assert!(messages.is_empty(), "{partial:?} must be incomplete");
    assert_eq!(buf.position(), 0);
}

fn wrap(m: &Message<Bytes>) -> StompHeaderAccessor {
    StompHeaderAccessor::wrap(m)
}

// ------------------------------------------------------------------- StompDecoderTests

#[test]
fn stomp_decoder_tests__decode_frame_with_cr_lf_eols() {
    let frame = decode("DISCONNECT\r\n\r\n\0").unwrap();
    let h = wrap(&frame);
    assert_eq!(h.get_command(), Some(StompCommand::DISCONNECT));
    assert!(h.to_native_header_map().is_empty());
    assert!(frame.get_payload().is_empty());
}

#[test]
fn stomp_decoder_tests__decode_frame_with_no_headers_and_no_body() {
    let frame = decode("DISCONNECT\n\n\0").unwrap();
    let h = wrap(&frame);
    assert_eq!(h.get_command(), Some(StompCommand::DISCONNECT));
    assert!(h.to_native_header_map().is_empty());
    assert!(frame.get_payload().is_empty());
}

#[test]
fn stomp_decoder_tests__decode_frame_with_no_body() {
    let frame = decode("CONNECT\naccept-version:1.1\nhost:github.org\n\n\0").unwrap();
    let h = wrap(&frame);
    assert_eq!(h.get_command(), Some(StompCommand::CONNECT));
    assert_eq!(h.to_native_header_map().len(), 2);
    assert_eq!(
        h.get_first_native_header("accept-version").as_deref(),
        Some("1.1")
    );
    assert_eq!(h.get_host().as_deref(), Some("github.org"));
    assert!(frame.get_payload().is_empty());
}

#[test]
fn stomp_decoder_tests__decode_frame() {
    let frame = decode("SEND\ndestination:test\n\nThe body of the message\0").unwrap();
    let h = wrap(&frame);
    assert_eq!(h.get_command(), Some(StompCommand::SEND));
    assert_eq!(h.to_native_header_map().len(), 1);
    assert_eq!(h.get_destination().as_deref(), Some("test"));
    assert_eq!(frame.payload_str(), "The body of the message");
}

#[test]
fn stomp_decoder_tests__decode_frame_with_content_length() {
    let m = decode("SEND\ncontent-length:23\n\nThe body of the message\0").unwrap();
    let h = wrap(&m);
    assert_eq!(h.get_command(), Some(StompCommand::SEND));
    assert_eq!(h.to_native_header_map().len(), 1);
    assert_eq!(h.get_content_length().unwrap(), Some(23));
    assert_eq!(m.payload_str(), "The body of the message");
}

#[test]
fn stomp_decoder_tests__decode_frame_with_invalid_content_length() {
    let m = decode("SEND\ncontent-length:-1\n\nThe body of the message\0").unwrap();
    let h = wrap(&m);
    assert_eq!(h.get_command(), Some(StompCommand::SEND));
    assert_eq!(h.to_native_header_map().len(), 1);
    assert_eq!(h.get_content_length().unwrap(), Some(-1));
    assert_eq!(m.payload_str(), "The body of the message");
}

#[test]
fn stomp_decoder_tests__decode_frame_with_content_length_zero() {
    let m = decode("SEND\ncontent-length:0\n\n\0").unwrap();
    let h = wrap(&m);
    assert_eq!(h.get_command(), Some(StompCommand::SEND));
    assert_eq!(h.to_native_header_map().len(), 1);
    assert_eq!(h.get_content_length().unwrap(), Some(0));
    assert_eq!(m.payload_str(), "");
}

#[test]
fn stomp_decoder_tests__decode_frame_with_null_octects_in_the_body() {
    let m = decode("SEND\ncontent-length:23\n\nThe b\0dy \0f the message\0").unwrap();
    let h = wrap(&m);
    assert_eq!(h.get_command(), Some(StompCommand::SEND));
    assert_eq!(h.to_native_header_map().len(), 1);
    assert_eq!(h.get_content_length().unwrap(), Some(23));
    assert_eq!(m.payload_str(), "The b\0dy \0f the message");
}

#[test]
fn stomp_decoder_tests__decode_frame_with_escaped_headers() {
    let m = decode("DISCONNECT\na\\c\\r\\n\\\\b:alpha\\cbravo\\r\\n\\\\\n\n\0").unwrap();
    let h = wrap(&m);
    assert_eq!(h.get_command(), Some(StompCommand::DISCONNECT));
    assert_eq!(h.to_native_header_map().len(), 1);
    assert_eq!(
        h.get_first_native_header("a:\r\n\\b").as_deref(),
        Some("alpha:bravo\r\n\\")
    );
}

#[test]
fn stomp_decoder_tests__decode_frame_with_header_with_backslash_value() {
    let m = decode("CONNECT\naccept-version:1.1\nkey:\\value\n\n\0").unwrap();
    let h = wrap(&m);
    assert_eq!(h.get_command(), Some(StompCommand::CONNECT));
    assert_eq!(h.to_native_header_map().len(), 2);
    assert_eq!(
        h.get_first_native_header("accept-version").as_deref(),
        Some("1.1")
    );
    assert_eq!(h.get_first_native_header("key").as_deref(), Some("\\value"));
    assert!(m.get_payload().is_empty());
}

#[test]
fn stomp_decoder_tests__decode_frame_body_not_allowed() {
    let e = decode_err("CONNECT\naccept-version:1.2\n\nThe body of the message\0");
    assert!(matches!(e, MessagingException::StompConversion(_)), "{e}");
}

#[test]
fn stomp_decoder_tests__decode_frames_with_extra_new_lines() {
    let messages = StompDecoder::new()
        .decode_bytes(b"SEND\ndestination:test\n\nbody\0\n\n\n")
        .unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(wrap(&messages[0]).get_command(), Some(StompCommand::SEND));
}

#[test]
fn stomp_decoder_tests__decode_multiple_frames_from_same_buffer() {
    let messages = StompDecoder::new()
        .decode_bytes(b"SEND\ndestination:test\n\nThe body of the message\0DISCONNECT\n\n\0")
        .unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(wrap(&messages[0]).get_command(), Some(StompCommand::SEND));
    assert_eq!(
        wrap(&messages[1]).get_command(),
        Some(StompCommand::DISCONNECT)
    );
}

#[test]
fn stomp_decoder_tests__decode_frame_with_header_with_empty_value() {
    let m = decode("CONNECT\naccept-version:1.1\nkey:\n\n\0").unwrap();
    let h = wrap(&m);
    assert_eq!(h.get_command(), Some(StompCommand::CONNECT));
    assert_eq!(h.to_native_header_map().len(), 2);
    assert_eq!(
        h.get_first_native_header("accept-version").as_deref(),
        Some("1.1")
    );
    assert_eq!(h.get_first_native_header("key").as_deref(), Some(""));
    assert!(m.get_payload().is_empty());
}

#[test]
fn stomp_decoder_tests__decode_frame_with_incomplete_command() {
    assert_incomplete_decode("MESSAG");
}

#[test]
fn stomp_decoder_tests__decode_frame_with_incomplete_header() {
    assert_incomplete_decode("SEND\ndestination");
    assert_incomplete_decode("SEND\ndestination:");
    assert_incomplete_decode("SEND\ndestination:test");
}

#[test]
fn stomp_decoder_tests__decode_frame_without_null_octet_terminator() {
    assert_incomplete_decode("SEND\ndestination:test\n");
    assert_incomplete_decode("SEND\ndestination:test\n\n");
    assert_incomplete_decode("SEND\ndestination:test\n\nThe body");
}

#[test]
fn stomp_decoder_tests__decode_frame_with_insufficient_content() {
    assert_incomplete_decode("SEND\ncontent-length:23\n\nThe body of the mess");
}

#[test]
fn stomp_decoder_tests__decode_frame_with_incomplete_content_type() {
    assert_incomplete_decode("SEND\ncontent-type:text/plain;charset=U");
}

#[test]
fn stomp_decoder_tests__decode_frame_with_invalid_content_type() {
    let e = decode_err("SEND\ncontent-type:text/plain;charset=U\n\nThe body\0");
    assert!(matches!(e, MessagingException::InvalidMimeType(_)), "{e}");
}

#[test]
fn stomp_decoder_tests__decode_frame_with_incorrect_terminator() {
    let e = decode_err("SEND\ncontent-length:23\n\nThe body of the message*");
    assert!(matches!(e, MessagingException::StompConversion(_)), "{e}");
}

#[test]
fn stomp_decoder_tests__decode_heartbeat() {
    let messages = StompDecoder::new().decode_bytes(b"\n").unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(
        wrap(&messages[0]).get_message_type(),
        Some(SimpMessageType::HEARTBEAT)
    );
}

// ------------------------------------------------------------------- StompEncoderTests

fn encode(h: &StompHeaderAccessor, payload: &[u8]) -> String {
    let frame =
        MessageBuilder::create_message(Bytes::copy_from_slice(payload), h.get_message_headers());
    String::from_utf8(StompEncoder::new().encode(&frame).unwrap()).unwrap()
}

#[test]
fn stomp_encoder_tests__encode_frame_with_no_headers_and_no_body() {
    let h = StompHeaderAccessor::create(StompCommand::DISCONNECT);
    assert_eq!(encode(&h, b""), "DISCONNECT\n\n\0");
}

#[test]
fn stomp_encoder_tests__encode_frame_with_headers() {
    let h = StompHeaderAccessor::create(StompCommand::CONNECT);
    h.set_accept_version("1.2");
    h.set_host(Some("github.org"));
    let s = encode(&h, b"");
    assert!(
        s == "CONNECT\naccept-version:1.2\nhost:github.org\n\n\0"
            || s == "CONNECT\nhost:github.org\naccept-version:1.2\n\n\0",
        "{s:?}"
    );
}

#[test]
fn stomp_encoder_tests__encode_frame_with_headers_that_should_be_escaped() {
    let h = StompHeaderAccessor::create(StompCommand::DISCONNECT);
    h.add_native_header("a:\r\n\\b", Some("alpha:bravo\r\n\\"));
    assert_eq!(
        encode(&h, b""),
        "DISCONNECT\na\\c\\r\\n\\\\b:alpha\\cbravo\\r\\n\\\\\n\n\0"
    );
}

#[test]
fn stomp_encoder_tests__encode_frame_with_headers_body() {
    let h = StompHeaderAccessor::create(StompCommand::SEND);
    h.add_native_header("a", Some("alpha"));
    assert_eq!(
        encode(&h, b"Message body"),
        "SEND\na:alpha\ncontent-length:12\n\nMessage body\0"
    );
}

#[test]
fn stomp_encoder_tests__encode_frame_with_content_length_present() {
    let h = StompHeaderAccessor::create(StompCommand::SEND);
    h.set_content_length(12);
    assert_eq!(
        encode(&h, b"Message body"),
        "SEND\ncontent-length:12\n\nMessage body\0"
    );
}

#[test]
fn stomp_encoder_tests__encode_frame_with_content_length_present_where_not_required() {
    let h = StompHeaderAccessor::create(StompCommand::SUBSCRIBE);
    h.set_content_length(12);
    assert_eq!(encode(&h, b""), "SUBSCRIBE\n\n\0");
}

// --------------------------------------------------------- BufferingStompDecoderTests

fn buffering(limit: usize) -> BufferingStompDecoder {
    BufferingStompDecoder::new(StompDecoder::new(), limit)
}

#[test]
fn buffering_stomp_decoder_tests__basic() {
    let mut d = buffering(128);
    let messages = d.decode(b"SEND\na:alpha\n\nMessage body\0").unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].payload_str(), "Message body");
    assert_eq!(d.get_buffer_size(), 0);
    assert_eq!(d.get_expected_content_length(), None);
}

#[test]
fn buffering_stomp_decoder_tests__one_message_in_two_chunks() {
    let mut d = buffering(128);
    assert!(d.decode(b"SEND\na:alpha\n\nMessage").unwrap().is_empty());
    let messages = d.decode(b" body\0").unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].payload_str(), "Message body");
    assert_eq!(d.get_buffer_size(), 0);
    assert_eq!(d.get_expected_content_length(), None);
}

#[test]
fn buffering_stomp_decoder_tests__two_messages_in_one_chunk() {
    let mut d = buffering(128);
    let messages = d
        .decode(b"SEND\na:alpha\n\nPayload1\0SEND\na:alpha\n\nPayload2\0")
        .unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].payload_str(), "Payload1");
    assert_eq!(messages[1].payload_str(), "Payload2");
    assert_eq!(d.get_buffer_size(), 0);
    assert_eq!(d.get_expected_content_length(), None);
}

#[test]
fn buffering_stomp_decoder_tests__one_full_and_one_split_message_content_length() {
    let mut d = buffering(128);
    let len = "Payload2a-Payload2b".len();
    let chunk1 = format!("SEND\na:alpha\n\nPayload1\0SEND\ncontent-length:{len}\n");
    let messages = d.decode(chunk1.as_bytes()).unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].payload_str(), "Payload1");
    assert_eq!(d.get_buffer_size(), 23);
    assert_eq!(d.get_expected_content_length(), Some(len as i32));

    assert!(d.decode(b"\nPayload2a").unwrap().is_empty());
    assert_eq!(d.get_buffer_size(), 33);
    assert_eq!(d.get_expected_content_length(), Some(len as i32));

    let messages = d.decode(b"-Payload2b\0").unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].payload_str(), "Payload2a-Payload2b");
    assert_eq!(d.get_buffer_size(), 0);
    assert_eq!(d.get_expected_content_length(), None);
}

#[test]
fn buffering_stomp_decoder_tests__one_full_and_one_split_message_no_content_length() {
    let mut d = buffering(128);
    let messages = d
        .decode(b"SEND\na:alpha\n\nPayload1\0SEND\na:alpha\n")
        .unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].payload_str(), "Payload1");
    assert_eq!(d.get_buffer_size(), 13);
    assert_eq!(d.get_expected_content_length(), None);

    assert!(d.decode(b"\nPayload2a").unwrap().is_empty());
    assert_eq!(d.get_buffer_size(), 23);
    assert_eq!(d.get_expected_content_length(), None);

    let messages = d.decode(b"-Payload2b\0").unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].payload_str(), "Payload2a-Payload2b");
    assert_eq!(d.get_buffer_size(), 0);
    assert_eq!(d.get_expected_content_length(), None);
}

#[test]
fn buffering_stomp_decoder_tests__one_full_and_one_split_with_content_length_exceeding_buffer_size()
{
    let mut d = buffering(128);
    let messages = d
        .decode(b"SEND\na:alpha\n\nPayload1\0SEND\ncontent-length:129\n")
        .unwrap();
    assert_eq!(messages.len(), 1, "We should have gotten the 1st message");
    assert_eq!(messages[0].payload_str(), "Payload1");
    assert_eq!(d.get_buffer_size(), 24);
    assert_eq!(d.get_expected_content_length(), Some(129));
    let e = d.decode(b"\nPayload2a").unwrap_err();
    assert!(matches!(e, MessagingException::StompConversion(_)), "{e}");
}

#[test]
fn buffering_stomp_decoder_tests__buffer_size_limit() {
    let mut d = buffering(10);
    let e = d.decode(b"SEND\na:alpha\n\nMessage body").unwrap_err();
    assert!(matches!(e, MessagingException::StompConversion(_)), "{e}");
}

#[test]
fn buffering_stomp_decoder_tests__incomplete_command() {
    let mut d = buffering(128);
    assert!(d.decode(b"MESSAG").unwrap().is_empty());
}

#[test]
fn buffering_stomp_decoder_tests__incomplete_header_with_partial_escape_sequence() {
    let mut d = buffering(128);
    assert!(d.decode(b"SEND\na:long\\").unwrap().is_empty());
}

#[test]
fn buffering_stomp_decoder_tests__invalid_escape_sequence() {
    let mut d = buffering(128);
    let e = d
        .decode(b"SEND\na:alpha\\x\\n\n\nMessage body\0")
        .unwrap_err();
    assert!(matches!(e, MessagingException::StompConversion(_)), "{e}");
}

#[test]
fn buffering_stomp_decoder_tests__invalid_escape_sequence_with_single_slash_at_end_of_header_value()
{
    let mut d = buffering(128);
    let e = d.decode(b"SEND\na:alpha\\\n\nMessage body\0").unwrap_err();
    assert!(matches!(e, MessagingException::StompConversion(_)), "{e}");
}

#[test]
fn buffering_stomp_decoder_tests__empty_chunks_are_ignored() {
    let mut d = buffering(128);
    assert!(
        d.decode(b"SEND\ncontent-length:40\n\naaaaa")
            .unwrap()
            .is_empty()
    );
    for _ in 0..100 {
        assert!(d.decode(b"").unwrap().is_empty());
    }
    assert_eq!(d.chunk_count(), 1);
}
