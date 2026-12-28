//! اللوج: رسالة واحدة لكل خطأ، وبلا أي سر.
//!
//! القاعدة: اللوج ما بياخدش رؤوس ولا جسم الطلب. بيسجل المسار والطريقة ورمز الخطأ بس.
//! ولو حصلت رسالة فيها حاجة شكلها سر، `redact` بتمسحها قبل الكتابة.

use worker::console_error;

use crate::config::Config;
use crate::error::ApiError;

/// خطاف الذعر: بيسجل رسالة مختصرة ومنقّحة بدل ما الصفحة تطلع ١١٠١ من غير أي أثر.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        console_error!("panic: {}", redact(&info.to_string()));
    }));
}

pub fn record_error(cfg: &Config, path: &str, method: &str, err: &ApiError) {
    console_error!(
        "{{\"level\":\"error\",\"env\":\"{}\",\"path\":\"{}\",\"method\":\"{}\",\"code\":\"{}\",\"detail\":\"{}\"}}",
        redact(&cfg.environment),
        redact(path),
        redact(method),
        err.code(),
        redact(err.log_message())
    );
}

/// تشيل أي كلمة شكلها سر: توكن، مفتاح، JWT، أو رقم طويل (رقم قومي أو تليفون).
pub fn redact(text: &str) -> String {
    text.split_whitespace()
        .map(|word| {
            let trimmed = word.trim_matches(|c: char| c == '"' || c == ',' || c == '\'');
            if looks_secret(trimmed) {
                "[redacted]".to_string()
            } else {
                word.to_string()
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

fn looks_secret(word: &str) -> bool {
    if word.len() >= 24
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
    {
        return true;
    }
    if word.starts_with("ghp_") || word.starts_with("eyJ") || word.starts_with("Bearer") {
        return true;
    }
    if word.len() >= 9 && word.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    false
}
