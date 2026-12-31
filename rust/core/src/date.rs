//! Calendar dates as a day count, and wall-clock times as a second count. Both are proleptic
//! Gregorian and limited to the years 1-9999, like the data files.

/// Days since 1970-01-01.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Day(pub i32);

impl Day {
    pub const MIN: Day = Day(-719_162); // 0001-01-01
    pub const MAX: Day = Day(2_932_896); // 9999-12-31

    pub fn new(year: i32, month: u32, day: u32) -> Option<Day> {
        if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
            return None;
        }
        let y = if month <= 2 { year - 1 } else { year };
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400);
        let m = month as i32;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day as i32 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        Some(Day(era * 146_097 + doe - 719_468))
    }

    /// Parses exactly `yyyy-MM-dd`, years 1000-9999.
    pub fn parse(key: &str) -> Option<Day> {
        let b = key.as_bytes();
        if b.len() != 10 || b[4] != b'-' || b[7] != b'-' || b[0] == b'0' {
            return None;
        }
        Day::new(digits(&b[0..4])? as i32, digits(&b[5..7])?, digits(&b[8..10])?)
    }

    pub fn ymd(self) -> (i32, u32, u32) {
        let z = self.0 + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
        (yoe + era * 400 + i32::from(month <= 2), month, day)
    }

    pub fn year(self) -> i32 {
        self.ymd().0
    }
    pub fn month(self) -> u32 {
        self.ymd().1
    }
    pub fn day(self) -> u32 {
        self.ymd().2
    }

    /// 0 = Sunday.
    pub fn weekday(self) -> u32 {
        (self.0 + 4).rem_euclid(7) as u32
    }
    pub fn is_weekend(self) -> bool {
        matches!(self.weekday(), 0 | 6)
    }

    /// Stops at the first and last supported dates.
    #[allow(clippy::should_implement_trait)]
    pub fn add(self, days: i32) -> Day {
        Day(self.0.saturating_add(days).clamp(Day::MIN.0, Day::MAX.0))
    }

    /// The same day in another month, or that month's last day.
    pub fn add_months(self, months: i32) -> Day {
        let (y, m, d) = self.ymd();
        let index = y * 12 + m as i32 - 1 + months;
        let (year, month) = (index.div_euclid(12), index.rem_euclid(12) as u32 + 1);
        if year < 1 {
            return Day::MIN;
        }
        if year > 9999 {
            return Day::MAX;
        }
        Day::new(year, month, d.min(days_in_month(year, month))).unwrap()
    }

    pub fn first_of_month(self) -> Day {
        Day(self.0 - self.day() as i32 + 1)
    }

    pub fn key(self) -> String {
        let (y, m, d) = self.ymd();
        format!("{y:04}-{m:02}-{d:02}")
    }

    pub fn at(self, hour: i64, minute: i64) -> Moment {
        Moment(i64::from(self.0) * 86_400 + hour * 3600 + minute * 60)
    }
}

/// A wall-clock time without a zone: seconds since 1970-01-01 00:00 on the same clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Moment(pub i64);

impl Moment {
    pub const MIN: Moment = Moment(Day::MIN.0 as i64 * 86_400);
    pub const MAX: Moment = Moment(Day::MAX.0 as i64 * 86_400 + 86_399);

    pub fn date(self) -> Day {
        Day(self.0.div_euclid(86_400) as i32)
    }
    pub fn seconds(self) -> i64 {
        self.0.rem_euclid(86_400)
    }
    pub fn hour(self) -> i64 {
        self.seconds() / 3600
    }
    pub fn minute(self) -> i64 {
        self.seconds() / 60 % 60
    }
    pub fn hhmm(self) -> String {
        format!("{:02}:{:02}", self.hour(), self.minute())
    }
    /// None when the result is outside the supported years.
    pub fn checked_add(self, seconds: i64) -> Option<Moment> {
        let sum = Moment(self.0.checked_add(seconds)?);
        (sum >= Moment::MIN && sum <= Moment::MAX).then_some(sum)
    }
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `HH:mm` as minutes after midnight.
pub fn parse_time(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    if b.len() != 5 || b[2] != b':' {
        return None;
    }
    let (hour, minute) = (digits(&b[0..2])?, digits(&b[3..5])?);
    (hour < 24 && minute < 60).then_some(i64::from(hour * 60 + minute))
}

/// An unsigned number made only of ASCII digits.
pub fn digits(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() || bytes.len() > 9 || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(bytes.iter().fold(0, |n, b| n * 10 + u32::from(b - b'0')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_supported_day_round_trips() {
        assert_eq!(Day::new(1, 1, 1), Some(Day::MIN));
        assert_eq!(Day::new(9999, 12, 31), Some(Day::MAX));
        assert_eq!(Day::new(1970, 1, 1), Some(Day(0)));
        for n in Day::MIN.0..=Day::MAX.0 {
            let (y, m, d) = Day(n).ymd();
            assert_eq!(Day::new(y, m, d), Some(Day(n)));
        }
    }

    #[test]
    fn parses_only_real_dates() {
        for bad in ["2026-02-30", "0999-01-01", "2026-1-01", "2026-13-01", "2026/01/01", "2026-01-01 ", ""] {
            assert_eq!(Day::parse(bad), None, "{bad}");
        }
        assert_eq!(Day::parse("2024-02-29").unwrap().key(), "2024-02-29");
        assert_eq!(Day::parse("2026-12-30").unwrap().weekday(), 3);
        assert_eq!(Day::parse("2026-01-31").unwrap().add_months(1).key(), "2026-02-28");
    }
}
