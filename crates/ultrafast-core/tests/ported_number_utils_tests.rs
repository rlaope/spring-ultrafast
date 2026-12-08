//! Ported from `org.springframework.util.NumberUtilsTests`.
//!
//! `NumberUtils.parseNumber(text, Class)` is the default `String -> number` converter and
//! `NumberUtils.convertNumberToTargetClass` the `number -> number` converter of
//! `DefaultConversionService`. `BigInteger` maps to `i128`; Java's `Byte/Short/Integer/Long` to
//! `i8/i16/i32/i64`. An overflow is an error whose message ends with `overflow`.
#![allow(non_snake_case)]

use ultrafast_core::DefaultConversionService;
use ultrafast_core::convert::ConversionError;

fn cs() -> &'static DefaultConversionService {
    DefaultConversionService::shared_instance()
}

fn parse<T: std::any::Any>(s: &str) -> Result<Option<T>, ConversionError> {
    cs().convert_str::<T>(s)
}

fn assert_overflow<S: std::any::Any, T: std::any::Any + std::fmt::Debug>(n: S) {
    let err = cs().convert::<S, T>(&n).unwrap_err();
    assert!(err.to_string().ends_with("overflow"), "{err}");
}

#[test]
fn number_utils_tests__parse_number() {
    assert_eq!(parse::<i8>(&i8::MAX.to_string()).unwrap(), Some(i8::MAX));
    assert_eq!(parse::<i16>(&i16::MAX.to_string()).unwrap(), Some(i16::MAX));
    assert_eq!(parse::<i32>(&i32::MAX.to_string()).unwrap(), Some(i32::MAX));
    assert_eq!(parse::<i64>(&i64::MAX.to_string()).unwrap(), Some(i64::MAX));
    // Java's Float.toString / Double.toString of the max values.
    assert_eq!(parse::<f32>("3.4028235E38").unwrap(), Some(f32::MAX));
    assert_eq!(
        parse::<f64>("1.7976931348623157E308").unwrap(),
        Some(f64::MAX)
    );
}

#[test]
fn number_utils_tests__parse_number_requiring_trim() {
    assert_eq!(
        parse::<i8>(&format!(" {} ", i8::MAX)).unwrap(),
        Some(i8::MAX)
    );
    assert_eq!(
        parse::<i16>(&format!(" {} ", i16::MAX)).unwrap(),
        Some(i16::MAX)
    );
    assert_eq!(
        parse::<i32>(&format!(" {} ", i32::MAX)).unwrap(),
        Some(i32::MAX)
    );
    assert_eq!(
        parse::<i64>(&format!(" {} ", i64::MAX)).unwrap(),
        Some(i64::MAX)
    );
    assert_eq!(parse::<f32>(" 3.4028235E38 ").unwrap(), Some(f32::MAX));
    assert_eq!(
        parse::<f64>(" 1.7976931348623157E308 ").unwrap(),
        Some(f64::MAX)
    );
}

#[test]
fn number_utils_tests__parse_number_as_hex() {
    assert_eq!(
        parse::<i8>(&format!("0x{:x}", i8::MAX)).unwrap(),
        Some(i8::MAX)
    );
    assert_eq!(
        parse::<i16>(&format!("0x{:x}", i16::MAX)).unwrap(),
        Some(i16::MAX)
    );
    assert_eq!(
        parse::<i32>(&format!("0x{:x}", i32::MAX)).unwrap(),
        Some(i32::MAX)
    );
    assert_eq!(
        parse::<i64>(&format!("0x{:x}", i64::MAX)).unwrap(),
        Some(i64::MAX)
    );
    let big = "FEBD4E677898DFEBFFEE44";
    assert_eq!(
        parse::<i128>(&format!("0x{big}")).unwrap(),
        Some(i128::from_str_radix(big, 16).unwrap())
    );
}

#[test]
fn number_utils_tests__parse_number_as_negative_hex() {
    assert_eq!(parse::<i8>("-0x80").unwrap(), Some(i8::MIN));
    assert_eq!(parse::<i16>("-0x8000").unwrap(), Some(i16::MIN));
    assert_eq!(parse::<i32>("-0x80000000").unwrap(), Some(i32::MIN));
    assert_eq!(parse::<i64>("-0x8000000000000000").unwrap(), Some(i64::MIN));
    let big = "FEBD4E677898DFEBFFEE44";
    assert_eq!(
        parse::<i128>(&format!("-0x{big}")).unwrap(),
        Some(-i128::from_str_radix(big, 16).unwrap())
    );
}

#[test]
fn number_utils_tests__convert_double_to_big_integer() {
    // Spring converts 3.14d; 3.15 avoids clippy::approx_constant, same truncation.
    assert_eq!(cs().convert::<f64, i128>(&3.15).unwrap(), Some(3));
}

#[test]
fn number_utils_tests__parse_overflow() {
    let a_long = i64::MAX.to_string();
    assert!(parse::<i8>(&a_long).is_err());
    assert!(parse::<i16>(&a_long).is_err());
    assert!(parse::<i32>(&a_long).is_err());
    assert_eq!(parse::<i64>(&a_long).unwrap(), Some(i64::MAX));
    assert_eq!(
        parse::<f64>("1.7976931348623157E308").unwrap(),
        Some(f64::MAX)
    );
}

#[test]
fn number_utils_tests__parse_negative_overflow() {
    let a_long = i64::MIN.to_string();
    assert!(parse::<i8>(&a_long).is_err());
    assert!(parse::<i16>(&a_long).is_err());
    assert!(parse::<i32>(&a_long).is_err());
    assert_eq!(parse::<i64>(&a_long).unwrap(), Some(i64::MIN));
    // Java's Double.MIN_VALUE (smallest positive subnormal).
    assert_eq!(parse::<f64>("4.9E-324").unwrap(), Some(f64::from_bits(1)));
}

#[test]
fn number_utils_tests__convert_to_integer() {
    let to_i32 = |v: i128| cs().convert::<i128, i32>(&v).unwrap().unwrap();
    for v in [-1, 0, 1, i32::MAX as i128, i32::MIN as i128] {
        assert_eq!(to_i32(v) as i128, v);
    }
    let from_i64 = |v: i64| cs().convert::<i64, i32>(&v).unwrap().unwrap();
    for v in [-1i64, 0, 1, i32::MAX as i64, i32::MIN as i64] {
        assert_eq!(from_i64(v) as i64, v);
    }
    for v in [-1i32, 0, 1, i32::MAX, i32::MIN] {
        assert_eq!(cs().convert::<i32, i32>(&v).unwrap(), Some(v));
    }
    for v in [-1i16, 0, 1, i16::MAX, i16::MIN] {
        assert_eq!(cs().convert::<i16, i32>(&v).unwrap(), Some(v as i32));
    }
    for v in [-1i8, 0, 1, i8::MAX, i8::MIN] {
        assert_eq!(cs().convert::<i8, i32>(&v).unwrap(), Some(v as i32));
    }
    // Long.MAX_VALUE + 1 / Long.MIN_VALUE - 1 wrap in Java before the call.
    assert_overflow::<i64, i32>(i64::MIN);
    assert_overflow::<i64, i32>(i64::MAX);
    assert_overflow::<i128, i32>(i32::MAX as i128 + 1);
    assert_overflow::<i128, i32>(i32::MIN as i128 - 1);
    assert_overflow::<u64, i32>(18446744073709551611);
}

#[test]
fn number_utils_tests__convert_to_long() {
    let to_i64 = |v: i128| cs().convert::<i128, i64>(&v).unwrap().unwrap();
    for v in [-1, 0, 1, i64::MAX as i128, i64::MIN as i128] {
        assert_eq!(to_i64(v) as i128, v);
    }
    for v in [-1i64, 0, 1, i64::MAX, i64::MIN] {
        assert_eq!(cs().convert::<i64, i64>(&v).unwrap(), Some(v));
    }
    for v in [-1i32, 0, 1, i32::MAX, i32::MIN] {
        assert_eq!(cs().convert::<i32, i64>(&v).unwrap(), Some(v as i64));
    }
    for v in [-1i16, 0, 1, i16::MAX, i16::MIN] {
        assert_eq!(cs().convert::<i16, i64>(&v).unwrap(), Some(v as i64));
    }
    for v in [-1i8, 0, 1, i8::MAX, i8::MIN] {
        assert_eq!(cs().convert::<i8, i64>(&v).unwrap(), Some(v as i64));
    }
    assert_overflow::<i128, i64>(i64::MAX as i128 + 1);
    assert_overflow::<i128, i64>(i64::MIN as i128 - 1);
    assert_overflow::<u64, i64>(18446744073709551611);
}
