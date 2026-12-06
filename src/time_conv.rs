//! Conversions between [`Timestamp`] and the `jiff` and `time` crates (features `jiff`,
//! `time`).

#[cfg(any(feature = "jiff", feature = "time"))]
use crate::{Refusal, Timestamp, builder::IntoTimestamp, builder::sealed::Sealed};

#[cfg(any(feature = "jiff", feature = "time"))]
fn from_nanos(n: i128) -> Result<Timestamp, Refusal> {
    let secs = i64::try_from(n.div_euclid(1_000_000_000))
        .map_err(|_| Refusal::invalid("time", "is outside the years 0000 to 9999 that RFC 3339 can write"))?;
    // `rem_euclid` of 10^9 is below 10^9, so it fits in `u32`.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let nanos = n.rem_euclid(1_000_000_000) as u32;
    Timestamp::from_unix(secs, nanos)
}

#[cfg(any(feature = "jiff", feature = "time"))]
fn to_nanos(t: &Timestamp) -> i128 {
    i128::from(t.unix_seconds()) * 1_000_000_000 + i128::from(t.subsec_nanos())
}

#[cfg(feature = "jiff")]
impl TryFrom<jiff::Timestamp> for Timestamp {
    type Error = Refusal;

    /// Written in UTC with only the fraction digits needed.
    fn try_from(t: jiff::Timestamp) -> Result<Self, Refusal> {
        from_nanos(t.as_nanosecond())
    }
}

#[cfg(feature = "jiff")]
impl TryFrom<&Timestamp> for jiff::Timestamp {
    type Error = Refusal;

    fn try_from(t: &Timestamp) -> Result<Self, Refusal> {
        jiff::Timestamp::from_nanosecond(to_nanos(t))
            .map_err(|_| Refusal::invalid("time", "is outside jiff's range"))
    }
}

#[cfg(feature = "jiff")]
impl Sealed for jiff::Timestamp {}
#[cfg(feature = "jiff")]
impl IntoTimestamp for jiff::Timestamp {
    fn into_timestamp(self) -> Result<Timestamp, Refusal> {
        Timestamp::try_from(self)
    }
}

#[cfg(feature = "time")]
impl TryFrom<time::OffsetDateTime> for Timestamp {
    type Error = Refusal;

    /// Written in UTC with only the fraction digits needed.
    fn try_from(t: time::OffsetDateTime) -> Result<Self, Refusal> {
        from_nanos(t.unix_timestamp_nanos())
    }
}

#[cfg(feature = "time")]
impl TryFrom<&Timestamp> for time::OffsetDateTime {
    type Error = Refusal;

    fn try_from(t: &Timestamp) -> Result<Self, Refusal> {
        time::OffsetDateTime::from_unix_timestamp_nanos(to_nanos(t))
            .map_err(|_| Refusal::invalid("time", "is outside time's range"))
    }
}

#[cfg(feature = "time")]
impl Sealed for time::OffsetDateTime {}
#[cfg(feature = "time")]
impl IntoTimestamp for time::OffsetDateTime {
    fn into_timestamp(self) -> Result<Timestamp, Refusal> {
        Timestamp::try_from(self)
    }
}

#[cfg(all(test, feature = "jiff"))]
mod jiff_tests {
    use super::*;

    #[test]
    fn round_trip() {
        let j: jiff::Timestamp = "2026-12-06T10:00:00.123+01:00".parse().unwrap();
        let t = Timestamp::try_from(j).unwrap();
        assert_eq!(t.as_str(), "2026-12-06T09:00:00.123Z");
        assert_eq!(jiff::Timestamp::try_from(&t).unwrap(), j);
        let before_epoch: jiff::Timestamp = "1969-12-31T23:59:59.5Z".parse().unwrap();
        assert_eq!(Timestamp::try_from(before_epoch).unwrap().as_str(), "1969-12-31T23:59:59.5Z");
    }
}

#[cfg(all(test, feature = "time"))]
mod time_tests {
    use super::*;

    #[test]
    fn round_trip() {
        let t = Timestamp::parse("2026-12-06T09:00:00.5Z").unwrap();
        let odt = time::OffsetDateTime::try_from(&t).unwrap();
        assert_eq!(Timestamp::try_from(odt).unwrap(), t);
    }
}
