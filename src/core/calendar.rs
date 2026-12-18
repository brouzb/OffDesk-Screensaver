/// Day of week ordered matching Win32 `SYSTEMTIME::wDayOfWeek` (Sunday = 0 .. Saturday = 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Weekday {
    Sunday = 0,
    Monday = 1,
    Tuesday = 2,
    Wednesday = 3,
    Thursday = 4,
    Friday = 5,
    Saturday = 6,
}

impl Weekday {
    pub fn from_win32(day: u16) -> Self {
        match day % 7 {
            0 => Self::Sunday,
            1 => Self::Monday,
            2 => Self::Tuesday,
            3 => Self::Wednesday,
            4 => Self::Thursday,
            5 => Self::Friday,
            _ => Self::Saturday,
        }
    }

    pub fn persian_name(self) -> &'static str {
        match self {
            Self::Saturday => "شنبه",
            Self::Sunday => "یکشنبه",
            Self::Monday => "دوشنبه",
            Self::Tuesday => "سه‌شنبه",
            Self::Wednesday => "چهارشنبه",
            Self::Thursday => "پنج‌شنبه",
            Self::Friday => "جمعه",
        }
    }

    pub fn english_name(self) -> &'static str {
        match self {
            Self::Sunday => "Sunday",
            Self::Monday => "Monday",
            Self::Tuesday => "Tuesday",
            Self::Wednesday => "Wednesday",
            Self::Thursday => "Thursday",
            Self::Friday => "Friday",
            Self::Saturday => "Saturday",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GregorianDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub weekday: Weekday,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JalaliDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

const FINGLISH_MONTHS: [&str; 12] = [
    "FARVARDIN",
    "ORDIBEHESHT",
    "KHORDAD",
    "TIR",
    "MORDAD",
    "SHAHRIVAR",
    "MEHR",
    "ABAN",
    "AZAR",
    "DEY",
    "BAHMAN",
    "ESFAND",
];

const PERSIAN_MONTHS: [&str; 12] = [
    "فروردین",
    "اردیبهشت",
    "خرداد",
    "تیر",
    "مرداد",
    "شهریور",
    "مهر",
    "آبان",
    "آذر",
    "دی",
    "بهمن",
    "اسفند",
];

const ENGLISH_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Breakpoints from Kazimierz Borkowski's Iranian calendar algorithm (valid years 1..3177 SH).
const JALALI_BREAKS: [i32; 20] = [
    -61, 9, 38, 199, 426, 686, 756, 818, 1111, 1181, 1210, 1635, 2060, 2097, 2192, 2262, 2324,
    2394, 2456, 3178,
];

/// Converts a Gregorian date to Julian Day Number.
pub fn gregorian_to_jdn(gy: i32, gm: u8, gd: u8) -> i64 {
    let gy = gy as i64;
    let gm = gm as i64;
    let gd = gd as i64;

    let a = (gm - 14) / 12;
    (1461 * (gy + 4800 + a)) / 4 + (367 * (gm - 2 - 12 * a)) / 12
        - (3 * ((gy + 4900 + a) / 100)) / 4
        + gd
        - 32075
}

/// Converts a Julian Day Number to Gregorian `(year, month, day)`.
pub fn jdn_to_gregorian(jdn: i64) -> (i32, u8, u8) {
    let mut j = 4 * jdn + 139361631;
    j += (((4 * jdn + 183187720) / 146097) * 3) / 4 * 4 - 3908;
    let i = ((j % 1461) / 4) * 5 + 308;
    let gd = ((i % 153) / 5) + 1;
    let gm = ((i / 153) % 12) + 1;
    let gy = (j / 1461) - 100100 + (8 - gm) / 6;
    (gy as i32, gm as u8, gd as u8)
}

struct JalaliYearInfo {
    leap: i32,
    gy: i32,
    march: i32,
}

fn jalali_year_info(jy: i32) -> JalaliYearInfo {
    let gy = jy + 621;
    let mut leap_j = -14;
    let mut jp = JALALI_BREAKS[0];
    let mut jump = 0;

    for &jm in &JALALI_BREAKS[1..] {
        jump = jm - jp;
        if jy < jm {
            break;
        }
        leap_j += (jump / 33) * 8 + (jump % 33) / 4;
        jp = jm;
    }

    let mut n = jy - jp;
    leap_j += (n / 33) * 8 + ((n % 33) + 3) / 4;

    if (jump % 33) == 4 && (jump - n) == 4 {
        leap_j += 1;
    }

    let leap_g = (gy / 4) - (((gy / 100) + 1) * 3) / 4 - 150;
    let march = 20 + leap_j - leap_g;

    if (jump - n) < 6 {
        n = n - jump + ((jump + 4) / 33) * 33;
    }

    let mut leap = ((n + 1).rem_euclid(33) - 1).rem_euclid(4);
    if leap == -1 || (n + 1).rem_euclid(33) == 0 {
        leap = 4;
    }

    JalaliYearInfo { leap, gy, march }
}

/// Converts a Jalali `(year, month, day)` to Julian Day Number.
pub fn jalali_to_jdn(jy: i32, jm: u8, jd: u8) -> i64 {
    let info = jalali_year_info(jy);
    let jm = jm as i64;
    let jd = jd as i64;
    gregorian_to_jdn(info.gy, 3, info.march as u8) + (jm - 1) * 31 - (jm / 7) * (jm - 7) + jd - 1
}

/// Converts a Julian Day Number to `JalaliDate`.
pub fn jdn_to_jalali(jdn: i64) -> JalaliDate {
    let (gy, _, _) = jdn_to_gregorian(jdn);
    let mut jy = gy - 621;
    let info = jalali_year_info(jy);
    let jdn_1f = gregorian_to_jdn(gy, 3, info.march as u8);
    let mut k = jdn - jdn_1f;

    if k >= 0 {
        if k <= 185 {
            let jm = 1 + (k / 31);
            let jd = (k % 31) + 1;
            return JalaliDate {
                year: jy,
                month: jm as u8,
                day: jd as u8,
            };
        } else {
            k -= 186;
        }
    } else {
        jy -= 1;
        k += 179;
        if info.leap == 1 {
            k += 1;
        }
    }

    let jm = 7 + (k / 30);
    let jd = (k % 30) + 1;
    JalaliDate {
        year: jy,
        month: jm as u8,
        day: jd as u8,
    }
}

/// Converts a Gregorian date to `JalaliDate`.
pub fn gregorian_to_jalali(gy: i32, gm: u8, gd: u8) -> JalaliDate {
    jdn_to_jalali(gregorian_to_jdn(gy, gm, gd))
}

/// Computes `Weekday` directly from a Gregorian date using JDN (0 = Sunday .. 6 = Saturday).
pub fn weekday_from_gregorian(gy: i32, gm: u8, gd: u8) -> Weekday {
    let jdn = gregorian_to_jdn(gy, gm, gd);
    // JDN 0 was Monday; (jdn + 1) % 7 yields 0=Sunday .. 6=Saturday
    let w = (jdn + 1).rem_euclid(7) as u16;
    Weekday::from_win32(w)
}

/// Converts ASCII digits `0..9` in a string to Persian digits `۰..۹`.
pub fn to_persian_digits(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            '0'..='9' => char::from_u32(0x06F0 + (c as u32 - '0' as u32)).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// Formats Jalali date in English digits and Finglish uppercase month without year or weekday: e.g. `"6 AZAR"`.
pub fn format_jalali_finglish(date: GregorianDate) -> String {
    let jalali = gregorian_to_jalali(date.year, date.month, date.day);
    let month_idx = (jalali.month.saturating_sub(1) as usize).min(11);
    format!("{} {}", jalali.day, FINGLISH_MONTHS[month_idx])
}

/// Formats Persian date matching OffDesk design: e.g. `"جمعه، ۶ آذر"` (without year).
pub fn format_persian_date(date: GregorianDate, use_persian_digits: bool) -> String {
    let jalali = gregorian_to_jalali(date.year, date.month, date.day);
    let month_idx = (jalali.month.saturating_sub(1) as usize).min(11);
    let day_str = if use_persian_digits {
        to_persian_digits(&jalali.day.to_string())
    } else {
        jalali.day.to_string()
    };
    format!(
        "{}، {} {}",
        date.weekday.persian_name(),
        day_str,
        PERSIAN_MONTHS[month_idx]
    )
}

/// Formats Gregorian date in American English without weekday: e.g. `"November 27, 2026"`.
pub fn format_gregorian_date_only(date: GregorianDate) -> String {
    let month_idx = (date.month.saturating_sub(1) as usize).min(11);
    format!("{} {}, {}", ENGLISH_MONTHS[month_idx], date.day, date.year)
}

/// Formats full Gregorian date in American English: e.g. `"Friday, November 27, 2026"`.
pub fn format_gregorian_date(date: GregorianDate) -> String {
    let month_idx = (date.month.saturating_sub(1) as usize).min(11);
    format!(
        "{}, {} {}, {}",
        date.weekday.english_name(),
        ENGLISH_MONTHS[month_idx],
        date.day,
        date.year
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_known_dates_including_1403_leap_year() {
        // 1403 was a Persian leap year (Esfand 30 = 2025-03-20)
        assert_eq!(
            gregorian_to_jalali(2025, 3, 20),
            JalaliDate {
                year: 1403,
                month: 12,
                day: 30
            }
        );
        assert_eq!(
            gregorian_to_jalali(2025, 3, 21),
            JalaliDate {
                year: 1404,
                month: 1,
                day: 1
            }
        );
        // 1404 is NOT leap (Esfand 29 = 2026-03-20)
        assert_eq!(
            gregorian_to_jalali(2026, 3, 20),
            JalaliDate {
                year: 1404,
                month: 12,
                day: 29
            }
        );
        assert_eq!(
            gregorian_to_jalali(2026, 3, 21),
            JalaliDate {
                year: 1405,
                month: 1,
                day: 1
            }
        );
        // 2026-11-27 -> 1405/09/06 (Azar 6)
        assert_eq!(
            gregorian_to_jalali(2026, 11, 27),
            JalaliDate {
                year: 1405,
                month: 9,
                day: 6
            }
        );
    }

    #[test]
    fn jdn_roundtrip_across_years() {
        for gy in [1999, 2000, 2020, 2024, 2025, 2026, 2029, 2030] {
            for gm in [1u8, 3, 6, 12] {
                for gd in [1u8, 19, 20, 21, 28] {
                    let jdn = gregorian_to_jdn(gy, gm, gd);
                    let jal = jdn_to_jalali(jdn);
                    let roundtrip = jalali_to_jdn(jal.year, jal.month, jal.day);
                    assert_eq!(jdn, roundtrip, "failed for {gy}-{gm}-{gd}");
                }
            }
        }
    }

    #[test]
    fn formats_persian_and_gregorian_strings() {
        let date = GregorianDate {
            year: 2026,
            month: 11,
            day: 27,
            weekday: weekday_from_gregorian(2026, 11, 27),
        };
        assert_eq!(date.weekday, Weekday::Friday);
        let fa = format_persian_date(date, true);
        assert_eq!(fa, "جمعه، ۶ آذر");
        assert!(!fa.contains("1405") && !fa.contains("۱۴۰۵"));
        assert!(fa.contains("آذر"));
        assert_eq!(format_persian_date(date, false), "جمعه، 6 آذر");
        assert_eq!(format_jalali_finglish(date), "6 AZAR");
        assert_eq!(format_gregorian_date_only(date), "November 27, 2026");
        assert_eq!(format_gregorian_date(date), "Friday, November 27, 2026");
    }

    #[test]
    fn formats_all_twelve_finglish_months_without_year() {
        let expected = [
            "1 FARVARDIN",
            "1 ORDIBEHESHT",
            "1 KHORDAD",
            "1 TIR",
            "1 MORDAD",
            "1 SHAHRIVAR",
            "1 MEHR",
            "1 ABAN",
            "1 AZAR",
            "1 DEY",
            "1 BAHMAN",
            "1 ESFAND",
        ];
        for (idx, exp) in expected.iter().enumerate() {
            let jdn = jalali_to_jdn(1405, (idx + 1) as u8, 1);
            let (gy, gm, gd) = jdn_to_gregorian(jdn);
            let date = GregorianDate {
                year: gy,
                month: gm,
                day: gd,
                weekday: weekday_from_gregorian(gy, gm, gd),
            };
            let formatted = format_jalali_finglish(date);
            assert_eq!(&formatted, exp);
            assert!(!formatted.contains("1405"));
        }
    }

    #[test]
    fn matches_nowruz_boundaries_2020_to_2035() {
        let cases = [
            (2020, 3, 20, 1399),
            (2021, 3, 21, 1400),
            (2022, 3, 21, 1401),
            (2023, 3, 21, 1402),
            (2024, 3, 20, 1403),
            (2025, 3, 21, 1404),
            (2026, 3, 21, 1405),
            (2027, 3, 21, 1406),
            (2028, 3, 20, 1407),
            (2029, 3, 20, 1408),
            (2030, 3, 21, 1409),
            (2031, 3, 21, 1410),
            (2032, 3, 20, 1411),
            (2033, 3, 20, 1412),
            (2034, 3, 21, 1413),
            (2035, 3, 21, 1414),
        ];
        for (gy, gm, gd, jy) in cases {
            assert_eq!(
                gregorian_to_jalali(gy, gm, gd),
                JalaliDate {
                    year: jy,
                    month: 1,
                    day: 1
                },
                "Nowruz mismatch at {gy}-{gm}-{gd}"
            );
        }
    }
}
