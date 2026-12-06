//! RFC 3339 §5.6 `date-time`, the CloudEvents Timestamp encoding.

use alloc::string::String;
use core::fmt::Write;

/// Seconds of 0000-01-01T00:00:00Z and of 9999-12-31T23:59:59Z since the Unix epoch.
pub(crate) const MIN_SECS: i64 = -62_167_219_200;
pub(crate) const MAX_SECS: i64 = 253_402_300_799;

fn digits(b: &[u8]) -> Option<u32> {
    if b.is_empty() || !b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(b.iter().fold(0, |n, &d| n * 10 + u32::from(d - b'0')))
}

fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        2 if is_leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date of a day count since 1970-01-01.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    // `d` is 1..=31 and `m` 1..=12 by construction.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (y, m as u32, d as u32)
}

/// Parses an RFC 3339 `date-time` into seconds since the epoch and nanoseconds. `T` and
/// `Z` may be lower case [RFC 3339 §5.6]; `:60` is accepted and counts as the next
/// second; fraction digits beyond nine are ignored for the instant.
pub(crate) fn parse(s: &str) -> Result<(i64, u32), &'static str> {
    const BAD: &str = "is not an RFC 3339 timestamp [CE §Type System]";
    let b = s.as_bytes();
    let (date, rest) = (b.get(..10).ok_or(BAD)?, b.get(10..).ok_or(BAD)?);
    let [y0, y1, y2, y3, b'-', m0, m1, b'-', d0, d1] = <[u8; 10]>::try_from(date).map_err(|_| BAD)? else {
        return Err(BAD);
    };
    let year = i64::from(digits(&[y0, y1, y2, y3]).ok_or(BAD)?);
    let month = digits(&[m0, m1]).ok_or(BAD)?;
    let day = digits(&[d0, d1]).ok_or(BAD)?;
    if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return Err("names a date that does not exist [RFC 3339 §5.7]");
    }
    let (time, rest) = (rest.get(..9).ok_or(BAD)?, rest.get(9..).ok_or(BAD)?);
    let [b'T' | b't', h0, h1, b':', i0, i1, b':', s0, s1] = <[u8; 9]>::try_from(time).map_err(|_| BAD)?
    else {
        return Err(BAD);
    };
    let hour = digits(&[h0, h1]).ok_or(BAD)?;
    let minute = digits(&[i0, i1]).ok_or(BAD)?;
    let second = digits(&[s0, s1]).ok_or(BAD)?;
    if hour > 23 || minute > 59 || second > 60 {
        return Err("names a time that does not exist [RFC 3339 §5.7]");
    }
    let (nanos, rest) = match rest {
        [b'.', frac @ ..] => {
            let n = frac.iter().take_while(|c| c.is_ascii_digit()).count();
            if n == 0 {
                return Err(BAD);
            }
            let (digits_part, rest) = frac.split_at_checked(n).ok_or(BAD)?;
            let mut nanos = 0u32;
            for i in 0..9 {
                nanos = nanos * 10 + digits_part.get(i).map_or(0, |d| u32::from(d - b'0'));
            }
            (nanos, rest)
        }
        other => (0, other),
    };
    let offset = match rest {
        [b'Z' | b'z'] => 0,
        [sign @ (b'+' | b'-'), oh0, oh1, b':', om0, om1] => {
            let oh = digits(&[*oh0, *oh1]).ok_or(BAD)?;
            let om = digits(&[*om0, *om1]).ok_or(BAD)?;
            if oh > 23 || om > 59 {
                return Err(BAD);
            }
            let o = i64::from(oh * 3600 + om * 60);
            if *sign == b'-' { -o } else { o }
        }
        _ => return Err(BAD),
    };
    let secs =
        days_from_civil(year, month, day) * 86_400 + i64::from(hour * 3600 + minute * 60 + second) - offset;
    Ok((secs, nanos))
}

/// Writes `secs` and `nanos` as `YYYY-MM-DDTHH:MM:SS[.f]Z`, the fraction with only the
/// digits needed. `None` outside years 0000–9999 or for nanoseconds of a second or more.
pub(crate) fn format(secs: i64, nanos: u32) -> Option<String> {
    if !(MIN_SECS..=MAX_SECS).contains(&secs) || nanos >= 1_000_000_000 {
        return None;
    }
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let sod = secs.rem_euclid(86_400);
    let mut out = String::with_capacity(30);
    let _ = write!(out, "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", sod / 3600, sod % 3600 / 60, sod % 60);
    if nanos > 0 {
        let mut frac = nanos;
        let mut width = 9;
        while frac % 10 == 0 {
            frac /= 10;
            width -= 1;
        }
        let _ = write!(out, ".{frac:0width$}");
    }
    out.push('Z');
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses() {
        assert_eq!(parse("1970-01-01T00:00:00Z"), Ok((0, 0)));
        assert_eq!(parse("2018-04-05T17:31:00Z"), Ok((1_522_949_460, 0)));
        assert_eq!(parse("2018-04-05t17:31:00z"), Ok((1_522_949_460, 0)));
        assert_eq!(parse("2018-04-05T19:31:00+02:00"), Ok((1_522_949_460, 0)));
        assert_eq!(parse("2020-03-21T12:34:56.78Z").map(|t| t.1), Ok(780_000_000));
        assert_eq!(parse("2020-03-21T12:34:56.1234567891Z").map(|t| t.1), Ok(123_456_789));
        assert_eq!(parse("2016-12-31T23:59:60Z"), Ok((1_483_228_800, 0)));
        assert_eq!(parse("0000-01-01T00:00:00Z"), Ok((MIN_SECS, 0)));
        assert_eq!(parse("9999-12-31T23:59:59Z"), Ok((MAX_SECS, 0)));
        assert!(parse("2024-02-29T00:00:00Z").is_ok());
    }

    #[test]
    fn refuses() {
        for bad in [
            "",
            "2018-04-05",
            "2018-04-05T17:31:00",
            "2018-04-05 17:31:00Z",
            "2018-13-05T17:31:00Z",
            "2023-02-29T00:00:00Z",
            "2018-04-05T24:00:00Z",
            "2018-04-05T17:31:00.Z",
            "2018-04-05T17:31:00+0200",
            "2018-04-05T17:31:00Zx",
            "+2018-04-05T17:31:00Z",
            "２018-04-05T17:31:00Z",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn formats() {
        assert_eq!(format(0, 0).as_deref(), Some("1970-01-01T00:00:00Z"));
        assert_eq!(format(1_522_949_460, 780_000_000).as_deref(), Some("2018-04-05T17:31:00.78Z"));
        assert_eq!(format(MIN_SECS, 1).as_deref(), Some("0000-01-01T00:00:00.000000001Z"));
        assert_eq!(format(MAX_SECS + 1, 0), None);
        for secs in [-1, 86_399, 951_782_400, 4_107_542_400] {
            let text = format(secs, 5).unwrap_or_default();
            assert_eq!(parse(&text), Ok((secs, 5)), "{text}");
        }
    }
}
