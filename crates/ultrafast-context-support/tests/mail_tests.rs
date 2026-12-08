#![allow(non_snake_case)]
//! Mail tests: Spring's `SimpleMailMessageTests`, `InternetAddressEditorTests` and the send
//! path of `JavaMailSenderTests`, against an in-process fake SMTP server (random port).

use std::sync::{Arc, Mutex};

use chrono::{TimeZone, Utc};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use ultrafast_context_support::{
    InternetAddressEditor, MailError, MailSender, RecordingMailSender, SimpleMailMessage,
    SmtpMailSender,
};

// ---- SimpleMailMessageTests

#[test]
fn simple_mail_message_tests__test_simple_message_copy_ctor() {
    let mut m = SimpleMailMessage::new();
    m.from = Some("me@mail.org".into());
    m.reply_to = Some("reply@mail.org".into());
    m.to = vec!["you@mail.org".into()];
    m.cc = vec!["he@mail.org".into(), "she@mail.org".into()];
    m.bcc = vec!["us@mail.org".into(), "them@mail.org".into()];
    m.sent_date = Some(Utc.with_ymd_and_hms(2004, 5, 1, 0, 0, 0).unwrap());
    m.subject = Some("my subject".into());
    m.text = Some("my text".into());
    let copy = SimpleMailMessage::from_original(Some(&m)).unwrap();
    assert_eq!(copy, m);
    assert_eq!(copy.bcc, ["us@mail.org", "them@mail.org"]);
}

#[test]
fn simple_mail_message_tests__test_deep_copy_of_string_arrays() {
    let mut original = SimpleMailMessage::new();
    original.to = vec!["a@x.org".into()];
    original.cc = vec!["b@x.org".into()];
    original.bcc = vec!["c@x.org".into()];
    let mut copy = SimpleMailMessage::from_original(Some(&original)).unwrap();
    original.to[0] = "changed@x.org".into();
    original.cc[0] = "changed@x.org".into();
    original.bcc[0] = "changed@x.org".into();
    assert_eq!(copy.to, ["a@x.org"]);
    assert_eq!(copy.cc, ["b@x.org"]);
    assert_eq!(copy.bcc, ["c@x.org"]);
    copy.to.push("more@x.org".into());
    assert_eq!(original.to, ["changed@x.org"]);
}

#[test]
fn simple_mail_message_tests__test_hash_code_equal_for_equal_messages() {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut a = SimpleMailMessage::new();
    a.to = vec!["me@mail.org".into()];
    a.subject = Some("s".into());
    let b = a.clone();
    let h = |m: &SimpleMailMessage| {
        let mut s = DefaultHasher::new();
        m.hash(&mut s);
        s.finish()
    };
    assert_eq!(a, b);
    assert_eq!(h(&a), h(&b));
    assert_eq!(h(&SimpleMailMessage::new()), h(&SimpleMailMessage::new()));
}

#[test]
fn simple_mail_message_tests__test_equals_object() {
    let a = SimpleMailMessage::new();
    let mut b = SimpleMailMessage::new();
    assert_eq!(a, b);
    b.to = vec!["x@y.org".into()];
    assert_ne!(a, b);
}

#[test]
fn simple_mail_message_tests__copy_of_null_is_rejected() {
    assert!(matches!(
        SimpleMailMessage::from_original(None),
        Err(MailError::IllegalArgument(_))
    ));
    assert!(matches!(
        SimpleMailMessage::new().copy_to(None),
        Err(MailError::IllegalArgument(_))
    ));
}

#[test]
fn simple_mail_message_tests__copy_to_overwrites_only_set_fields() {
    let mut src = SimpleMailMessage::new();
    src.subject = Some("new".into());
    let mut target = SimpleMailMessage::new();
    target.subject = Some("old".into());
    target.text = Some("keep".into());
    src.copy_to(Some(&mut target)).unwrap();
    assert_eq!(target.subject.as_deref(), Some("new"));
    assert_eq!(target.text.as_deref(), Some("keep"));
}

// ---- InternetAddressEditorTests

#[test]
fn internet_address_editor_tests__uninitialized() {
    assert_eq!(InternetAddressEditor::new().get_as_text(), "");
}

#[test]
fn internet_address_editor_tests__set_null() {
    let mut e = InternetAddressEditor::new();
    e.set_as_text(None).unwrap();
    assert_eq!(e.get_as_text(), "");
}

#[test]
fn internet_address_editor_tests__set_empty() {
    let mut e = InternetAddressEditor::new();
    e.set_as_text(Some("")).unwrap();
    assert_eq!(e.get_as_text(), "");
}

#[test]
fn internet_address_editor_tests__all_whitespace() {
    let mut e = InternetAddressEditor::new();
    e.set_as_text(Some(" ")).unwrap();
    assert_eq!(e.get_as_text(), "");
}

#[test]
fn internet_address_editor_tests__simple_good_address() {
    let mut e = InternetAddressEditor::new();
    e.set_as_text(Some("john.smith@mail.org")).unwrap();
    assert_eq!(e.get_as_text(), "john.smith@mail.org");
}

#[test]
fn internet_address_editor_tests__excess_whitespace() {
    let mut e = InternetAddressEditor::new();
    e.set_as_text(Some(" john.smith@mail.org ")).unwrap();
    assert_eq!(e.get_as_text(), "john.smith@mail.org");
}

#[test]
fn internet_address_editor_tests__simple_bad_address() {
    let mut e = InternetAddressEditor::new();
    assert!(e.set_as_text(Some("john.smith")).is_err());
}

// ---- fake SMTP server

#[derive(Debug, Clone, Default)]
struct Received {
    mail_from: Vec<String>,
    rcpt_to: Vec<String>,
    data: Vec<String>,
    auth: Vec<String>,
}

async fn fake_smtp(require_auth: bool) -> (u16, Arc<Mutex<Received>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let rec = Arc::new(Mutex::new(Received::default()));
    let r2 = rec.clone();
    tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = listener.accept().await else {
                return;
            };
            let rec = r2.clone();
            tokio::spawn(async move {
                let (rd, mut wr) = sock.into_split();
                let mut rd = BufReader::new(rd);
                wr.write_all(b"220 fake ESMTP\r\n").await.unwrap();
                let mut line = String::new();
                let mut authed = !require_auth;
                loop {
                    line.clear();
                    if rd.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let cmd = line.trim_end().to_string();
                    let up = cmd.to_ascii_uppercase();
                    if up.starts_with("EHLO") {
                        let a = if require_auth {
                            "250-AUTH PLAIN\r\n"
                        } else {
                            ""
                        };
                        wr.write_all(format!("250-fake\r\n{a}250 8BITMIME\r\n").as_bytes())
                            .await
                            .unwrap();
                    } else if up.starts_with("AUTH PLAIN") {
                        rec.lock().unwrap().auth.push(cmd.clone());
                        authed = true;
                        wr.write_all(b"235 ok\r\n").await.unwrap();
                    } else if up.starts_with("MAIL FROM") {
                        if !authed {
                            wr.write_all(b"530 authentication required\r\n")
                                .await
                                .unwrap();
                            continue;
                        }
                        rec.lock().unwrap().mail_from.push(cmd);
                        wr.write_all(b"250 ok\r\n").await.unwrap();
                    } else if up.starts_with("RCPT TO") {
                        rec.lock().unwrap().rcpt_to.push(cmd);
                        wr.write_all(b"250 ok\r\n").await.unwrap();
                    } else if up == "DATA" {
                        wr.write_all(b"354 go\r\n").await.unwrap();
                        let mut body = String::new();
                        loop {
                            line.clear();
                            rd.read_line(&mut line).await.unwrap();
                            if line == ".\r\n" {
                                break;
                            }
                            body.push_str(&line);
                        }
                        rec.lock().unwrap().data.push(body);
                        wr.write_all(b"250 queued\r\n").await.unwrap();
                    } else if up == "QUIT" {
                        wr.write_all(b"221 bye\r\n").await.unwrap();
                        return;
                    } else {
                        wr.write_all(b"250 ok\r\n").await.unwrap();
                    }
                }
            });
        }
    });
    (port, rec)
}

fn msg() -> SimpleMailMessage {
    let mut m = SimpleMailMessage::new();
    m.from = Some("me@mail.org".into());
    m.to = vec!["you@mail.org".into(), "other@mail.org".into()];
    m.cc = vec!["cc@mail.org".into()];
    m.subject = Some("hello".into());
    m.text = Some("body text".into());
    m
}

#[tokio::test]
async fn java_mail_sender_tests__send_simple_message_over_smtp() {
    let (port, rec) = fake_smtp(false).await;
    let sender = SmtpMailSender::new("127.0.0.1", port);
    sender.send(&[msg()]).await.unwrap();
    let r = rec.lock().unwrap().clone();
    assert!(r.mail_from[0].contains("me@mail.org"));
    assert_eq!(r.rcpt_to.len(), 3);
    assert!(r.rcpt_to.iter().any(|l| l.contains("cc@mail.org")));
    assert!(r.data[0].contains("Subject: hello"));
    assert!(r.data[0].contains("body text"));
}

#[tokio::test]
async fn java_mail_sender_tests__send_multiple_messages() {
    let (port, rec) = fake_smtp(false).await;
    let sender = SmtpMailSender::new("127.0.0.1", port);
    let mut second = msg();
    second.subject = Some("second".into());
    sender.send(&[msg(), second]).await.unwrap();
    assert_eq!(rec.lock().unwrap().data.len(), 2);
}

#[tokio::test]
async fn java_mail_sender_tests__default_from_is_used_when_the_message_has_none() {
    let (port, rec) = fake_smtp(false).await;
    let sender = SmtpMailSender::new("127.0.0.1", port).default_from("noreply@mail.org");
    let mut m = msg();
    m.from = None;
    sender.send(&[m]).await.unwrap();
    assert!(rec.lock().unwrap().mail_from[0].contains("noreply@mail.org"));
}

#[tokio::test]
async fn java_mail_sender_tests__credentials_are_sent_with_auth_plain() {
    let (port, rec) = fake_smtp(true).await;
    let sender = SmtpMailSender::new("127.0.0.1", port).credentials("user", "secret");
    sender.send(&[msg()]).await.unwrap();
    assert_eq!(rec.lock().unwrap().auth.len(), 1);
    assert_eq!(rec.lock().unwrap().data.len(), 1);
}

#[tokio::test]
async fn java_mail_sender_tests__missing_credentials_fail_the_send() {
    let (port, rec) = fake_smtp(true).await;
    let sender = SmtpMailSender::new("127.0.0.1", port);
    let err = sender.send(&[msg()]).await.unwrap_err();
    assert!(
        matches!(err, MailError::Send(_) | MailError::Authentication(_)),
        "{err:?}"
    );
    assert!(rec.lock().unwrap().data.is_empty());
}

#[tokio::test]
async fn java_mail_sender_tests__connection_refused_is_a_mail_send_exception() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l);
    let err = SmtpMailSender::new("127.0.0.1", port)
        .send(&[msg()])
        .await
        .unwrap_err();
    assert!(matches!(err, MailError::Send(_)), "{err:?}");
}

#[tokio::test]
async fn java_mail_sender_tests__invalid_address_is_a_parse_error_before_connecting() {
    let (port, rec) = fake_smtp(false).await;
    let mut m = msg();
    m.to = vec!["not an address".into()];
    let err = SmtpMailSender::new("127.0.0.1", port)
        .send(&[m])
        .await
        .unwrap_err();
    assert!(matches!(err, MailError::Parse(_)), "{err:?}");
    assert!(rec.lock().unwrap().mail_from.is_empty());
}

#[tokio::test]
async fn java_mail_sender_tests__message_without_from_is_a_parse_error() {
    let mut m = msg();
    m.from = None;
    let err = SmtpMailSender::new("127.0.0.1", 1)
        .send(&[m])
        .await
        .unwrap_err();
    assert!(matches!(err, MailError::Parse(_)), "{err:?}");
}

#[tokio::test]
async fn mail_sender_tests__recording_sender_keeps_what_was_sent() {
    let s = RecordingMailSender::new();
    s.send(&[msg()]).await.unwrap();
    assert_eq!(s.sent(), vec![msg()]);
}
