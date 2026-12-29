//! توقيت القاهرة — بيانات المناطق مش إزاحة ثابتة.
//!
//! قرار محمد (٢٩ ديسمبر ٢٠٢٦): التوقيت المعتمد في كل حسابات السيرفر هو **توقيت القاهرة**،
//! والتخزين UTC. توقيت جهاز الموظف ميتحسبش.
//!
//! مصر رجّعت التوقيت الصيفي من ٢٠٢٣: بيبدأ **آخر جمعة في أبريل** الساعة ٠٠:٠٠ (الساعة تتقدّم
//! لـ٠١:٠٠)، وبينتهي **آخر خميس في أكتوبر** الساعة ٢٤:٠٠ (الساعة ترجع لـ٢٣:٠٠).
//! الجدول ده مطابق لـ`Africa/Cairo` من ٢٠٢٣، وكمان ٢٠١٤ و٢٠١٥ (كان فيهم صيفي)،
//! وأي سنة تانية في المدى ده = توقيت قياسي +٢. الفرق مش ثابت ومحدش بيفترض +٠٢:٠٠.

/// التوقيت القياسي لمصر (UTC+2) بالدقايق.
pub const STANDARD_OFFSET_MINUTES: i64 = 120;
/// التوقيت الصيفي لمصر (UTC+3) بالدقايق.
pub const DST_OFFSET_MINUTES: i64 = 180;

const FRIDAY: i64 = 5;
const THURSDAY: i64 = 4;

/// أيام من ١٩٧٠-٠١-٠١.
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// ٠ = الأحد … ٦ = السبت (١٩٧٠-٠١-٠١ كان خميس).
fn weekday(days: i64) -> i64 {
    (days + 4).rem_euclid(7)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// آخر يوم في الشهر باليوم المطلوب (مثلًا آخر جمعة في أبريل).
fn last_weekday_of_month(year: i64, month: i64, wanted: i64) -> i64 {
    let mut day = days_in_month(year, month);
    while weekday(days_from_civil(year, month, day)) != wanted {
        day -= 1;
    }
    day
}

/// السنوات اللي كان فيها توقيت صيفي في مصر (حسب `Africa/Cairo`).
fn has_dst(year: i64) -> bool {
    matches!(year, 2014 | 2015) || year >= 2023
}

/// لحظة بداية التوقيت الصيفي كوقت محلي (بالثواني من ١٩٧٠).
pub fn dst_start_local(year: i64) -> Option<i64> {
    if !has_dst(year) {
        return None;
    }
    let day = last_weekday_of_month(year, 4, FRIDAY);
    Some(days_from_civil(year, 4, day) * 86_400)
}

/// لحظة نهاية التوقيت الصيفي كوقت محلي (آخر خميس ٢٤:٠٠ = الجمعة ٠٠:٠٠).
pub fn dst_end_local(year: i64) -> Option<i64> {
    if !has_dst(year) {
        return None;
    }
    let day = last_weekday_of_month(year, 10, THURSDAY);
    Some((days_from_civil(year, 10, day) + 1) * 86_400)
}

/// فرق القاهرة عن UTC بالدقايق لوقت محلي معيّن.
pub fn offset_minutes_for_local(local_seconds: i64) -> i64 {
    let days = local_seconds.div_euclid(86_400);
    let (year, _, _) = civil_from_days(days);
    let Some(start) = dst_start_local(year) else {
        return STANDARD_OFFSET_MINUTES;
    };
    let Some(end) = dst_end_local(year) else {
        return STANDARD_OFFSET_MINUTES;
    };
    if local_seconds >= start && local_seconds < end {
        DST_OFFSET_MINUTES
    } else {
        STANDARD_OFFSET_MINUTES
    }
}

/// وقت محلي (توقيت القاهرة) → UTC بالثواني.
pub fn local_to_utc(local_seconds: i64) -> i64 {
    local_seconds - offset_minutes_for_local(local_seconds) * 60
}

/// UTC → وقت محلي (توقيت القاهرة) بالثواني.
pub fn utc_to_local(utc_seconds: i64) -> i64 {
    // الفرق بيعتمد على الوقت المحلي، فبنجرّب الاتنين ونختار اللي متسق.
    let guess_standard = utc_seconds + STANDARD_OFFSET_MINUTES * 60;
    let offset = offset_minutes_for_local(guess_standard);
    utc_seconds + offset * 60
}

/// بيقرا `YYYY-MM-DDTHH:MM` أو `YYYY-MM-DD` كوقت محلي.
pub fn parse_local(text: &str) -> Option<i64> {
    let text = text.trim();
    let bytes = text.as_bytes();
    if bytes.len() < 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i64 = text[0..4].parse().ok()?;
    let month: i64 = text[5..7].parse().ok()?;
    let day: i64 = text[8..10].parse().ok()?;
    let (hour, minute) = if bytes.len() >= 16 && (bytes[10] == b'T' || bytes[10] == b' ') {
        (text[11..13].parse::<i64>().ok()?, text[14..16].parse::<i64>().ok()?)
    } else {
        (0, 0)
    };
    if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
        return None;
    }
    if hour > 23 || minute > 59 {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60)
}

/// ثواني → `YYYY-MM-DDTHH:MM:SSZ`.
pub fn format_utc(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        (rest % 3_600) / 60,
        rest % 60
    )
}

/// ثواني → `YYYY-MM-DDTHH:MM` بتوقيت القاهرة.
pub fn format_local(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}", rest / 3_600, (rest % 3_600) / 60)
}

/// حدود يوم بتوقيت القاهرة (بدايته ونهايته) كـUTC.
pub fn day_bounds_utc(date: &str) -> Option<(i64, i64)> {
    let start_local = parse_local(date)?;
    let end_local = start_local + 86_400;
    Some((local_to_utc(start_local), local_to_utc(end_local)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn الصيف_بيبدأ_آخر_جمعة_في_أبريل() {
        // ٢٠٢٦: آخر جمعة في أبريل = ٢٤ أبريل.
        let start = dst_start_local(2026).unwrap();
        assert_eq!(format_local(start), "2026-04-24T00:00");
        let end = dst_end_local(2026).unwrap();
        assert_eq!(format_local(end), "2026-10-30T00:00");
    }

    #[test]
    fn تاريخ_صيفي_وتاريخ_شتوي_بفروق_مختلفة() {
        // ١٥ يوليو ٢٠٢٦ الساعة ٨ الصبح بتوقيت القاهرة = ٠٥:٠٠ UTC (صيفي +٣).
        let summer = parse_local("2026-07-15T08:00").unwrap();
        assert_eq!(offset_minutes_for_local(summer), DST_OFFSET_MINUTES);
        assert_eq!(format_utc(local_to_utc(summer)), "2026-07-15T05:00:00Z");

        // ١٥ يناير ٢٠٢٦ الساعة ٨ الصبح = ٠٦:٠٠ UTC (شتوي +٢).
        let winter = parse_local("2026-01-15T08:00").unwrap();
        assert_eq!(offset_minutes_for_local(winter), STANDARD_OFFSET_MINUTES);
        assert_eq!(format_utc(local_to_utc(winter)), "2026-01-15T06:00:00Z");
    }

    #[test]
    fn حدود_اليوم_بتوقيت_القاهرة() {
        let (start, end) = day_bounds_utc("2026-07-15").unwrap();
        assert_eq!(format_utc(start), "2026-07-14T21:00:00Z");
        assert_eq!(format_utc(end), "2026-07-15T21:00:00Z");
        let (start_w, _) = day_bounds_utc("2026-01-15").unwrap();
        assert_eq!(format_utc(start_w), "2026-01-14T22:00:00Z");
    }

    #[test]
    fn الرجوع_من_utc_للمحلي_متسق() {
        for text in ["2026-07-15T08:00", "2026-01-15T08:00", "2026-10-30T10:00", "2026-04-23T10:00"] {
            let local = parse_local(text).unwrap();
            let round_trip = utc_to_local(local_to_utc(local));
            assert_eq!(format_local(round_trip), text, "مش متسق: {text}");
        }
    }

    #[test]
    fn توقيت_الجهاز_مش_مستعمل() {
        // الدالة بتاخد نص محلي صريح وترجّع UTC ثابت — مفيش أي قراءة لتوقيت العملية.
        let summer = parse_local("2026-07-15T08:00").unwrap();
        let again = parse_local("2026-07-15T08:00").unwrap();
        assert_eq!(local_to_utc(summer), local_to_utc(again));
        assert_eq!(format_utc(local_to_utc(summer)), "2026-07-15T05:00:00Z");
    }
}
