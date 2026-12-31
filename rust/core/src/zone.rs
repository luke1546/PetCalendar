//! Time zones and the clock, from Windows' own zone data.
use crate::date::{Day, Moment};
use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{EnumDynamicTimeZoneInformation, SystemTimeToTzSpecificLocalTimeEx, DYNAMIC_TIME_ZONE_INFORMATION};

/// A time zone; `Zone::local()` is the one this PC uses.
#[derive(Clone)]
pub struct Zone(Option<DYNAMIC_TIME_ZONE_INFORMATION>);

impl Zone {
    pub fn local() -> Zone {
        Zone(None)
    }

    /// Finds a zone by its Windows id ("Korea Standard Time").
    pub fn find(id: &str) -> Option<Zone> {
        // Listing the zones reads hundreds of registry keys, so it is done once.
        static ZONES: OnceLock<Vec<(String, DYNAMIC_TIME_ZONE_INFORMATION)>> = OnceLock::new();
        let zones = ZONES.get_or_init(|| {
            let mut zones = Vec::new();
            let mut info = DYNAMIC_TIME_ZONE_INFORMATION::default();
            while unsafe { EnumDynamicTimeZoneInformation(zones.len() as u32, &mut info) } == 0 {
                let name = &info.TimeZoneKeyName;
                let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
                zones.push((String::from_utf16_lossy(&name[..end]), info));
            }
            zones
        });
        zones.iter().find(|(name, _)| name.eq_ignore_ascii_case(id)).map(|(_, info)| Zone(Some(*info)))
    }
    pub fn from_utc(&self, utc: Moment) -> Moment {
        // Windows zone data starts in 1601. The calendar repeats every 400 years, weekdays included.
        const CYCLE: i64 = 146_097 * 86_400;
        if utc.date().0 < -98_615 {
            return Moment(self.from_utc(Moment(utc.0 + CYCLE)).0 - CYCLE);
        }
        let source = system_time(utc);
        let mut local = SYSTEMTIME::default();
        let zone = self.0.as_ref().map(|z| z as *const _);
        match unsafe { SystemTimeToTzSpecificLocalTimeEx(zone, &source, &mut local) } {
            Ok(()) => moment(&local),
            Err(_) => utc,
        }
    }

    fn offset_at_utc(&self, utc: Moment) -> i64 {
        self.from_utc(utc).0 - utc.0
    }

    /// The UTC moments that show `local` on this zone's clock, earliest first: none when the clock
    /// skips it, two when the clock repeats it.
    fn candidates(&self, local: Moment) -> (Vec<Moment>, i64) {
        let before = self.offset_at_utc(Moment(local.0 - 86_400));
        let after = self.offset_at_utc(Moment(local.0 + 86_400));
        let mut found: Vec<Moment> =
            [before, after].iter().map(|offset| Moment(local.0 - offset)).filter(|utc| self.from_utc(*utc) == local).collect();
        found.sort();
        found.dedup();
        (found, before)
    }

    /// None when the clock skips local.
    pub fn to_utc_exact(&self, local: Moment) -> Option<Moment> {
        self.candidates(local).0.last().copied()
    }

    /// For alarms: a repeated time is its first pass, a skipped time moves forward by the gap.
    pub fn to_utc_first(&self, local: Moment) -> Moment {
        let (found, before) = self.candidates(local);
        found.first().copied().unwrap_or(Moment(local.0 - before))
    }

    /// For files: a repeated time is its second pass (standard time).
    pub fn to_utc(&self, local: Moment) -> Moment {
        let (found, before) = self.candidates(local);
        found.last().copied().unwrap_or(Moment(local.0 - before))
    }
}

fn system_time(m: Moment) -> SYSTEMTIME {
    let (y, mo, d) = m.date().ymd();
    SYSTEMTIME {
        wYear: y as u16,
        wMonth: mo as u16,
        wDayOfWeek: m.date().weekday() as u16,
        wDay: d as u16,
        wHour: m.hour() as u16,
        wMinute: m.minute() as u16,
        wSecond: (m.seconds() % 60) as u16,
        wMilliseconds: 0,
    }
}

fn moment(s: &SYSTEMTIME) -> Moment {
    let day = Day::new(i32::from(s.wYear), u32::from(s.wMonth), u32::from(s.wDay)).unwrap_or(Day(0));
    Moment(day.at(i64::from(s.wHour), i64::from(s.wMinute)).0 + i64::from(s.wSecond))
}

/// Milliseconds since 1970 (UTC).
pub fn epoch_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub fn now_utc() -> Moment {
    Moment(epoch_ms().div_euclid(1000))
}

pub fn now_local() -> Moment {
    Zone::local().from_utc(now_utc())
}

pub fn today() -> Day {
    now_local().date()
}

/// `2026-01-31T10:20:30.123Z`
pub fn iso_utc(ms: i64) -> String {
    let m = Moment(ms.div_euclid(1000));
    format!("{}T{}:{:02}.{:03}Z", m.date().key(), m.hhmm(), m.seconds() % 60, ms.rem_euclid(1000))
}

/// Korean dictionary order, the same as Windows and earlier versions of the app use.
pub fn compare_korean(a: &str, b: &str) -> std::cmp::Ordering {
    use windows::Win32::Globalization::{CompareStringEx, COMPARE_STRING_FLAGS, CSTR_GREATER_THAN, CSTR_LESS_THAN};
    let locale: Vec<u16> = "ko-KR\0".encode_utf16().collect();
    let (left, right): (Vec<u16>, Vec<u16>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
    let order = unsafe { CompareStringEx(PCWSTR(locale.as_ptr()), COMPARE_STRING_FLAGS(0), &left, &right, None, None, None) };
    if order == CSTR_LESS_THAN {
        std::cmp::Ordering::Less
    } else if order == CSTR_GREATER_THAN {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    }
}

/// Local wall-clock time of a file timestamp.
pub fn local_file_time(time: FILETIME) -> Moment {
    let ticks = (i64::from(time.dwHighDateTime) << 32) | i64::from(time.dwLowDateTime);
    Zone::local().from_utc(Moment(ticks / 10_000_000 - 11_644_473_600))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daylight_saving_edges() {
        let ny = Zone::find("Eastern Standard Time").unwrap();
        let at = |key: &str, h, m| Day::parse(key).unwrap().at(h, m);
        // 02:30 does not exist on 2026-03-08; the alarm moves to 03:30 EDT.
        assert_eq!(ny.to_utc_first(at("2026-03-08", 2, 30)), at("2026-03-08", 7, 30));
        // 01:30 happens twice on 2026-11-01.
        assert_eq!(ny.to_utc_first(at("2026-11-01", 1, 30)), at("2026-11-01", 5, 30));
        assert_eq!(ny.to_utc(at("2026-11-01", 1, 30)), at("2026-11-01", 6, 30));
        let seoul = Zone::find("Korea Standard Time").unwrap();
        assert_eq!(seoul.from_utc(at("2026-01-31", 20, 0)), at("2026-02-01", 5, 0));
        assert!(Zone::find("Nowhere").is_none());
    }
}
