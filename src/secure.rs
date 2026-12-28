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
