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

/// لحظة بداية الصيفي كـUTC (قبلها التوقيت القياسي).
fn dst_start_utc(year: i64) -> Option<i64> {
    dst_start_local(year).map(|local| local - STANDARD_OFFSET_MINUTES * 60)
}

/// لحظة نهاية الصيفي كـUTC (منها التوقيت القياسي).
fn dst_end_utc(year: i64) -> Option<i64> {
    dst_end_local(year).map(|local| local - DST_OFFSET_MINUTES * 60)
}

/// فرق القاهرة عن UTC بالدقايق لوقت محلي معيّن (بدون فحص الوجود).
fn offset_minutes_for_local_unchecked(local_seconds: i64) -> i64 {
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

/// فرق القاهرة عن UTC لوقت محلي، مع رفض الوقت غير الموجود.
pub fn offset_minutes_for_local(local_seconds: i64) -> Option<i64> {
    local_to_utc(local_seconds).map(|_| offset_minutes_for_local_unchecked(local_seconds))
}

/// هل الوقت المحلي ده مش موجود؟ (الساعة اللي بتتشال عند بداية الصيفي: ٠٠:٠٠–٠٠:٥٩)
pub fn local_time_missing(local_seconds: i64) -> bool {
    let days = local_seconds.div_euclid(86_400);
    let (year, _, _) = civil_from_days(days);
    match dst_start_local(year) {
        Some(start) => local_seconds >= start && local_seconds < start + 3_600,
        None => false,
    }
}

/// هل الوقت المحلي ده مكرر؟ (الساعة اللي بتتكرر عند نهاية الصيفي: ٢٣:٠٠–٢٣:٥٩)
pub fn local_time_ambiguous(local_seconds: i64) -> bool {
    let days = local_seconds.div_euclid(86_400);
    let (year, _, _) = civil_from_days(days);
    match dst_end_local(year) {
        Some(end) => local_seconds >= end - 3_600 && local_seconds < end,
        None => false,
    }
}

/// وقت محلي (توقيت القاهرة) → UTC بالثواني.
///
/// - الوقت غير الموجود (بداية الصيفي) بيترفض.
/// - الوقت المكرر (نهاية الصيفي) السياسة: **أول وقوع** = التوقيت الصيفي (الـUTC الأقدم).
pub fn local_to_utc(local_seconds: i64) -> Option<i64> {
    if local_time_missing(local_seconds) {
        return None;
    }
    if local_time_ambiguous(local_seconds) {
        return Some(local_seconds - DST_OFFSET_MINUTES * 60);
    }
    Some(local_seconds - offset_minutes_for_local_unchecked(local_seconds) * 60)
}

/// UTC → وقت محلي (توقيت القاهرة) بالثواني.
pub fn utc_to_local(utc_seconds: i64) -> i64 {
    let days = utc_seconds.div_euclid(86_400);
    let (year, _, _) = civil_from_days(days);
    let offset = match (dst_start_utc(year), dst_end_utc(year)) {
        (Some(start), Some(end)) if utc_seconds >= start && utc_seconds < end => DST_OFFSET_MINUTES,
        _ => STANDARD_OFFSET_MINUTES,
    };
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
/// تاريخ اليوم بتوقيت القاهرة (YYYY-MM-DD) من ثواني UTC.
/// كل حسابات التاريخ في السيرفر بتستخدم ده — `date('now')` في SQL ترجع UTC.
pub fn local_date(utc_seconds: i64) -> String {
    format_local(utc_to_local(utc_seconds))[..10].to_string()
}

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
    // نهاية اليوم اللي بيقع جوه الساعة المشطوبة (بداية الصيفي) = لحظة التحويل نفسها.
    let end = local_to_utc(end_local).unwrap_or(end_local - STANDARD_OFFSET_MINUTES * 60);
    // بداية اليوم اللي بيبدأ جوه الساعة المشطوبة = لحظة التحويل نفسها.
    let start = local_to_utc(start_local).unwrap_or(start_local - STANDARD_OFFSET_MINUTES * 60);
    Some((start, end))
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
    fn الوقت_المشطوب_عند_بداية_الصيفي_بيترفض() {
        // ٢٤ أبريل ٢٠٢٦: الساعة ٠٠:٠٠ بتتشال (٠٠:٠٠–٠٠:٥٩ مش موجودة).
        assert!(local_to_utc(parse_local("2026-04-24T00:30").unwrap()).is_none());
        assert!(local_to_utc(parse_local("2026-04-24T00:00").unwrap()).is_none());
        assert!(local_to_utc(parse_local("2026-04-24T01:00").unwrap()).is_some());
        assert!(local_to_utc(parse_local("2026-04-23T23:30").unwrap()).is_some());
    }

    #[test]
    fn الساعة_المكررة_عند_نهاية_الصيفي_أول_وقوع() {
        // ٢٩ أكتوبر ٢٠٢٦: ٢٣:٠٠–٢٣:٥٩ بتحصل مرتين. السياسة: أول وقوع (صيفي +٣).
        let ambiguous = parse_local("2026-10-29T23:30").unwrap();
        assert!(local_time_ambiguous(ambiguous));
        assert_eq!(format_utc(local_to_utc(ambiguous).unwrap()), "2026-10-29T20:30:00Z");
        // الاتجاه العكسي: UTC ٢١:٣٠ يوم ٢٩ أكتوبر = ٢٣:٣٠ يوم ٢٩ (مش ٠٠:٣٠ يوم ٣٠).
        let utc_2130 = days_from_civil(2026, 10, 29) * 86_400 + 21 * 3_600 + 30 * 60;
        assert_eq!(format_local(utc_to_local(utc_2130)), "2026-10-29T23:30");
        // وUTC ٢٠:٣٠ يوم ٢٩ (لسه صيفي) = ٢٣:٣٠ برضه.
        let utc_2030 = days_from_civil(2026, 10, 29) * 86_400 + 20 * 3_600 + 30 * 60;
        assert_eq!(format_local(utc_to_local(utc_2030)), "2026-10-29T23:30");
    }

    #[test]
    fn تاريخ_صيفي_وتاريخ_شتوي_بفروق_مختلفة() {
        // ١٥ يوليو ٢٠٢٦ الساعة ٨ الصبح بتوقيت القاهرة = ٠٥:٠٠ UTC (صيفي +٣).
        let summer = parse_local("2026-07-15T08:00").unwrap();
        assert_eq!(offset_minutes_for_local(summer), Some(DST_OFFSET_MINUTES));
        assert_eq!(format_utc(local_to_utc(summer).unwrap()), "2026-07-15T05:00:00Z");

        // ١٥ يناير ٢٠٢٦ الساعة ٨ الصبح = ٠٦:٠٠ UTC (شتوي +٢).
        let winter = parse_local("2026-01-15T08:00").unwrap();
        assert_eq!(offset_minutes_for_local(winter), Some(STANDARD_OFFSET_MINUTES));
        assert_eq!(format_utc(local_to_utc(winter).unwrap()), "2026-01-15T06:00:00Z");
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
    fn اليوم_اللي_فيه_تغيير_الساعة_بينتهي_عند_التحويل() {
        // ٢٣ أبريل ٢٠٢٦: نهايته ٢٤ أبريل ٠٠:٠٠ المحلي — الساعة دي مش موجودة، فالنهاية = لحظة التحويل.
        let (start, end) = day_bounds_utc("2026-04-23").unwrap();
        assert_eq!(format_utc(start), "2026-04-22T22:00:00Z");
        assert_eq!(format_utc(end), "2026-04-23T22:00:00Z");
        assert_eq!(end - start, 24 * 3_600, "يوم ٢٣ أبريل كامل ٢٤ ساعة");
        // ويوم ٢٤ أبريل (اللي بيبدأ بالتحويل) ٢٣ ساعة.
        let (start24, end24) = day_bounds_utc("2026-04-24").unwrap();
        assert_eq!(format_utc(start24), "2026-04-23T22:00:00Z");
        assert_eq!(format_utc(end24), "2026-04-24T21:00:00Z");
        assert_eq!(end24 - start24, 23 * 3_600, "يوم ٢٤ أبريل ٢٣ ساعة");
    }

    #[test]
    fn الرجوع_من_utc_للمحلي_متسق() {
        for text in ["2026-07-15T08:00", "2026-01-15T08:00", "2026-10-30T10:00", "2026-04-23T10:00"] {
            let local = parse_local(text).unwrap();
            let round_trip = utc_to_local(local_to_utc(local).unwrap());
            assert_eq!(format_local(round_trip), text, "مش متسق: {text}");
        }
    }

    #[test]
    fn تاريخ_القاهرة_مش_تاريخ_utc() {
        // ٢٢:٣٠ UTC في الشتاء = ٠٠:٣٠ تاني يوم بتوقيت القاهرة ⇒ التاريخ بيتقلب.
        assert_eq!(local_date(1_798_756_200), "2027-01-01");
        assert_eq!(format_utc(1_798_756_200), "2026-12-31T22:30:00Z");
        // ٢١:٣٠ UTC في الشتاء = ٢٣:٣٠ القاهرة، نفس اليوم.
        assert_eq!(local_date(1_798_752_600), "2026-12-31");
        // ٢١:٣٠ UTC في الصيف (+٣) = ٠٠:٣٠ تاني يوم.
        assert_eq!(format_utc(1_785_533_400), "2026-07-31T21:30:00Z");
        assert_eq!(local_date(1_785_533_400), "2026-08-01");
        // ٢٠:٣٠ UTC في الصيف = ٢٣:٣٠ القاهرة، نفس اليوم.
        assert_eq!(local_date(1_785_529_800), "2026-07-31");
    }

    #[test]
    fn توقيت_الجهاز_مش_مستعمل() {
        // الدالة بتاخد نص محلي صريح وترجّع UTC ثابت — مفيش أي قراءة لتوقيت العملية.
        let summer = parse_local("2026-07-15T08:00").unwrap();
        let again = parse_local("2026-07-15T08:00").unwrap();
        assert_eq!(local_to_utc(summer), local_to_utc(again));
        assert_eq!(format_utc(local_to_utc(summer).unwrap()), "2026-07-15T05:00:00Z");
    }
}
