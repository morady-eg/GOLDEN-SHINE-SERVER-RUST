//! مقارنات الأسرار بزمن ثابت. ممنوع `==` على أي سر.

/// مقارنة نصين في زمن ثابت بالنسبة للطول الأطول.
pub fn ct_eq(left: &str, right: &str) -> bool {
    let a = left.as_bytes();
    let b = right.as_bytes();
    // الفرق في الطول بيتحسب في ٦٤ بت: التحويل لـu8 كان بيصفّر فروق من مضاعفات ٢٥٦.
    let mut diff: u64 = (a.len() ^ b.len()) as u64;
    let len = a.len().max(b.len());
    for index in 0..len {
        let x = *a.get(index).unwrap_or(&0);
        let y = *b.get(index).unwrap_or(&0);
        diff |= (x ^ y) as u64;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::ct_eq;

    #[test]
    fn equal_strings_match() {
        assert!(ct_eq("same-value", "same-value"));
    }

    #[test]
    fn different_content_fails() {
        assert!(!ct_eq("same-value", "same-valuE"));
        assert!(!ct_eq("a", "b"));
    }

    #[test]
    fn different_lengths_fail() {
        assert!(!ct_eq("short", "longer-value"));
        assert!(!ct_eq("", "x"));
    }

    /// الطول بيتفرق ٢٥٦ بالظبط: التحويل القديم لـu8 كان بيحوّل الفرق لصفر،
    /// والمقارنة كانت بتعدّي لو المحتوى متطابق في الجزء المشترك.
    #[test]
    fn length_difference_of_256_is_detected() {
        let short = "a".repeat(256);
        let long = format!("{}b", short);
        assert!(!ct_eq(&short, &long));
        assert!(!ct_eq(&long, &short));
    }

    #[test]
    fn length_difference_of_512_is_detected() {
        let short = "x".repeat(100);
        let long = format!("{}{}", short, "y".repeat(512));
        assert!(!ct_eq(&short, &long));
    }
}
