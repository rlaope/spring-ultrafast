#![allow(non_snake_case)]
//! Port of Spring's `CronExpressionTests` / `CronTriggerTests` (spring-context
//! `scheduling.support`), on `chrono` UTC times. Spring's `LocalDateTime.now()`-relative
//! cases use fixed dates here so the tests do not depend on the wall clock.

use chrono::{DateTime, Datelike, TimeZone, Timelike, Utc, Weekday};
use ultrafast_context_support::{CronExpression, CronTrigger};

fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, mo, d, h, mi, s).unwrap()
}

fn next(e: &str, last: DateTime<Utc>) -> DateTime<Utc> {
    CronExpression::parse(e).unwrap().next(&last).unwrap()
}

#[test]
fn cron_expression_tests__match_all() {
    let last = at(2024, 3, 10, 10, 20, 30);
    assert_eq!(next("* * * * * *", last), at(2024, 3, 10, 10, 20, 31));
}

#[test]
fn cron_expression_tests__match_last_second() {
    let e = CronExpression::parse("* * * * * *").unwrap();
    let mut last = at(2024, 3, 10, 10, 20, 58);
    last = e.next(&last).unwrap();
    assert_eq!(last.second(), 59);
    last = e.next(&last).unwrap();
    assert_eq!((last.minute(), last.second()), (21, 0));
}

#[test]
fn cron_expression_tests__match_specific_second() {
    let e = CronExpression::parse("10 * * * * *").unwrap();
    let mut last = at(2024, 3, 10, 10, 20, 30);
    last = e.next(&last).unwrap();
    assert_eq!((last.minute(), last.second()), (21, 10));
    last = e.next(&last).unwrap();
    assert_eq!((last.minute(), last.second()), (22, 10));
}

#[test]
fn cron_expression_tests__increment_second_by_one() {
    let e = CronExpression::parse("11 * * * * *").unwrap();
    let last = at(2024, 3, 10, 10, 20, 10);
    assert_eq!(e.next(&last).unwrap(), at(2024, 3, 10, 10, 20, 11));
}

#[test]
fn cron_expression_tests__increment_second_and_rollover() {
    let e = CronExpression::parse("10 * * * * *").unwrap();
    let last = at(2024, 3, 10, 10, 20, 10);
    assert_eq!(e.next(&last).unwrap(), at(2024, 3, 10, 10, 21, 10));
}

#[test]
fn cron_expression_tests__second_range() {
    let e = CronExpression::parse("10-15 * * * * *").unwrap();
    let mut last = at(2024, 3, 10, 10, 20, 0);
    for s in 10..=15 {
        last = e.next(&last).unwrap();
        assert_eq!(last.second(), s);
    }
    last = e.next(&last).unwrap();
    assert_eq!((last.minute(), last.second()), (21, 10));
}

#[test]
fn cron_expression_tests__increment_minute() {
    let e = CronExpression::parse("0 * * * * *").unwrap();
    let last = at(2024, 3, 10, 10, 20, 0);
    assert_eq!(e.next(&last).unwrap(), at(2024, 3, 10, 10, 21, 0));
}

#[test]
fn cron_expression_tests__increment_hour_and_rollover() {
    let e = CronExpression::parse("0 0 * * * *").unwrap();
    let last = at(2024, 3, 10, 23, 0, 0);
    assert_eq!(e.next(&last).unwrap(), at(2024, 3, 11, 0, 0, 0));
}

#[test]
fn cron_expression_tests__increment_day_of_month_and_rollover() {
    let e = CronExpression::parse("0 0 0 * * *").unwrap();
    let last = at(2024, 12, 31, 0, 0, 0);
    assert_eq!(e.next(&last).unwrap(), at(2025, 1, 1, 0, 0, 0));
}

#[test]
fn cron_expression_tests__daily_trigger_in_short_month() {
    let e = CronExpression::parse("0 0 0 * * *").unwrap();
    let last = at(2023, 2, 28, 0, 0, 0);
    assert_eq!(e.next(&last).unwrap(), at(2023, 3, 1, 0, 0, 0));
}

#[test]
fn cron_expression_tests__daily_trigger_in_long_month() {
    let e = CronExpression::parse("0 0 0 * * *").unwrap();
    let last = at(2023, 10, 30, 0, 0, 0);
    assert_eq!(e.next(&last).unwrap(), at(2023, 10, 31, 0, 0, 0));
}

#[test]
fn cron_expression_tests__monthly_trigger_in_long_month() {
    assert_eq!(
        next("0 0 0 31 * *", at(2023, 10, 30, 12, 0, 0)),
        at(2023, 10, 31, 0, 0, 0)
    );
}

#[test]
fn cron_expression_tests__monthly_trigger_in_short_month() {
    assert_eq!(
        next("0 0 0 1 * *", at(2023, 10, 30, 12, 0, 0)),
        at(2023, 11, 1, 0, 0, 0)
    );
}

#[test]
fn cron_expression_tests__increment_day_of_week_by_one() {
    // Monday 2024-03-11, "* * * * * 2" is Tuesday.
    let last = at(2024, 3, 11, 10, 0, 0);
    let actual = next("* * * * * 2", last);
    assert_eq!(actual, at(2024, 3, 12, 0, 0, 0));
    assert_eq!(actual.weekday(), Weekday::Tue);
}

#[test]
fn cron_expression_tests__increment_day_of_week_and_rollover() {
    let e = CronExpression::parse("* * * * * 1").unwrap();
    let last = at(2024, 3, 12, 10, 0, 0); // Tuesday
    let actual = e.next(&last).unwrap();
    assert_eq!(actual, at(2024, 3, 18, 0, 0, 0));
    assert_eq!(actual.weekday(), Weekday::Mon);
}

#[test]
fn cron_expression_tests__specific_date() {
    let e = CronExpression::parse("0 0 0 29 2 *").unwrap();
    let actual = e.next(&at(2023, 1, 1, 0, 0, 0)).unwrap();
    assert_eq!((actual.year(), actual.month(), actual.day()), (2024, 2, 29));
}

#[test]
fn cron_expression_tests__leap_year_specific_date() {
    let e = CronExpression::parse("0 0 0 29 2 *").unwrap();
    let a = e.next(&at(2024, 2, 29, 0, 0, 0)).unwrap();
    assert_eq!(a.year(), 2028);
}

#[test]
fn cron_expression_tests__week_day_sequence() {
    let e = CronExpression::parse("0 0 0 * * MON-FRI").unwrap();
    let mut last = at(2024, 3, 14, 12, 0, 0); // Thursday
    let mut days = Vec::new();
    for _ in 0..4 {
        last = e.next(&last).unwrap();
        days.push(last.weekday());
    }
    assert_eq!(
        days,
        [Weekday::Fri, Weekday::Mon, Weekday::Tue, Weekday::Wed]
    );
}

#[test]
fn cron_expression_tests__month_sequence() {
    let e = CronExpression::parse("0 30 23 30 1/3 ?").unwrap();
    let mut last = at(2010, 12, 30, 0, 0, 0);
    let months: Vec<u32> = (0..5)
        .map(|_| {
            last = e.next(&last).unwrap();
            last.month()
        })
        .collect();
    assert_eq!(months, [1, 4, 7, 10, 1]);
}

#[test]
fn cron_expression_tests__fixed_days() {
    let e = CronExpression::parse("0 0 0 29 2 WED").unwrap();
    let a = e.next(&at(2012, 2, 29, 1, 0, 0)).unwrap();
    assert_eq!((a.day(), a.weekday()), (29, Weekday::Wed));
}

#[test]
fn cron_expression_tests__friday13th() {
    let e = CronExpression::parse("0 0 0 13 * FRI").unwrap();
    let a = e.next(&at(2018, 7, 31, 11, 47, 14)).unwrap();
    assert_eq!((a.weekday(), a.day()), (Weekday::Fri, 13));
    let b = e.next(&a).unwrap();
    assert_eq!((b.weekday(), b.day()), (Weekday::Fri, 13));
}

#[test]
fn cron_expression_tests__every_ten_days() {
    let e = CronExpression::parse("0 15 12 */10 1-8 5").unwrap();
    let a = e.next(&at(2021, 4, 30, 12, 14, 59)).unwrap();
    assert_eq!(a, at(2021, 5, 21, 12, 15, 0));
    let b = e.next(&a).unwrap();
    assert_eq!(b, at(2021, 6, 11, 12, 15, 0));
    let c = e.next(&b).unwrap();
    assert_eq!(c, at(2022, 1, 21, 12, 15, 0));
}

#[test]
fn cron_expression_tests__yearly() {
    assert_eq!(
        next("@yearly", at(2023, 10, 10, 5, 5, 5)),
        at(2024, 1, 1, 0, 0, 0)
    );
    assert_eq!(
        next("@annually", at(2023, 10, 10, 5, 5, 5)),
        at(2024, 1, 1, 0, 0, 0)
    );
}

#[test]
fn cron_expression_tests__monthly_weekly_daily_midnight_hourly() {
    let last = at(2024, 3, 13, 10, 30, 0); // Wednesday
    assert_eq!(next("@monthly", last), at(2024, 4, 1, 0, 0, 0));
    let w = next("@weekly", last);
    assert_eq!((w.weekday(), w.hour()), (Weekday::Sun, 0));
    assert_eq!(next("@daily", last), at(2024, 3, 14, 0, 0, 0));
    assert_eq!(next("@midnight", last), at(2024, 3, 14, 0, 0, 0));
    assert_eq!(next("@hourly", last), at(2024, 3, 13, 11, 0, 0));
}

#[test]
fn cron_expression_tests__sunday_is_zero_and_seven() {
    let last = at(2024, 3, 13, 0, 0, 0);
    for e in ["0 0 0 * * 0", "0 0 0 * * 7", "0 0 0 * * SUN"] {
        assert_eq!(next(e, last).weekday(), Weekday::Sun, "{e}");
    }
}

#[test]
fn cron_expression_tests__sunday_to_friday() {
    let e = CronExpression::parse("0 0 0 * * 0-5").unwrap();
    let mut last = at(2024, 3, 8, 12, 0, 0); // Friday
    last = e.next(&last).unwrap();
    assert_eq!(last.weekday(), Weekday::Sun); // Saturday skipped
}

#[test]
fn cron_expression_tests__is_valid_expression() {
    assert!(CronExpression::parse("0 0 0 * * *").is_ok());
    assert!(CronExpression::parse("").is_err());
    assert!(CronExpression::parse("*").is_err());
    assert!(CronExpression::parse("60 * * * * *").is_err());
    assert!(CronExpression::parse("* 60 * * * *").is_err());
    assert!(CronExpression::parse("* * 24 * * *").is_err());
    assert!(CronExpression::parse("* * * 32 * *").is_err());
    assert!(CronExpression::parse("* * * * 13 *").is_err());
    assert!(CronExpression::parse("* * * * * 8").is_err());
    assert!(CronExpression::parse("0 0 0 * * *  ").is_ok());
}

#[test]
fn cron_trigger_tests__next_execution_after_last_completion() {
    let t = CronTrigger::new("*/5 * * * * *").unwrap();
    assert_eq!(
        t.next_execution(at(2024, 3, 10, 10, 20, 31)).unwrap(),
        at(2024, 3, 10, 10, 20, 35)
    );
    // An execution that finished exactly on a fire time does not fire again for it.
    assert_eq!(
        t.next_execution(at(2024, 3, 10, 10, 20, 35)).unwrap(),
        at(2024, 3, 10, 10, 20, 40)
    );
}

#[test]
fn cron_trigger_tests__increment_second_with_previous_execution_too_early() {
    let t = CronTrigger::new("11 * * * * *").unwrap();
    assert_eq!(
        t.next_execution(at(2024, 3, 10, 10, 20, 5)).unwrap(),
        at(2024, 3, 10, 10, 20, 11)
    );
}

#[test]
fn cron_trigger_tests__zone_changes_the_fire_time() {
    use chrono::FixedOffset;
    let east9 = FixedOffset::east_opt(9 * 3600).unwrap();
    let t = CronTrigger::with_zone("0 0 9 * * *", east9).unwrap();
    // 09:00 at +09:00 is 00:00 UTC.
    assert_eq!(
        t.next_execution(at(2024, 3, 10, 12, 0, 0)).unwrap(),
        at(2024, 3, 11, 0, 0, 0)
    );
}

#[test]
fn cron_trigger_tests__equals_and_hash_code_consider_zone_id() {
    use chrono::FixedOffset;
    let a = CronTrigger::new("0 0 0 * * *").unwrap();
    let b = CronTrigger::new("0 0 0 * * *").unwrap();
    let c = CronTrigger::with_zone("0 0 0 * * *", FixedOffset::east_opt(3600).unwrap()).unwrap();
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert_eq!(a.get_expression(), "0 0 0 * * *");
}

#[test]
fn cron_trigger_tests__whitespace() {
    let t = CronTrigger::new("  0   0 \t 0 * * *  ").unwrap();
    assert_eq!(
        t.next_execution(at(2024, 3, 10, 10, 0, 0)).unwrap(),
        at(2024, 3, 11, 0, 0, 0)
    );
}

#[test]
fn cron_trigger_tests__day_names_and_month_names_mixed_case() {
    let t = CronTrigger::new("0 0 0 1 jan,Mar,APR *").unwrap();
    assert_eq!(
        t.next_execution(at(2024, 1, 1, 0, 0, 0)).unwrap(),
        at(2024, 3, 1, 0, 0, 0)
    );
}
