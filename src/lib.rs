//! سيرفر مرتبات جولدن شاين — نقطة الدخول.
//!
//! الجزء ٠ بس: الأرضية. مفيش منطق أعمال هنا.
//! كل طلب بيمر على `router::route`، وأي خطأ بيتحوّل لرد JSON موحّد في المكان ده وحده.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![deny(unsafe_code)]

mod config;
mod db;
mod error;
mod http;
mod log;
mod migrations;
mod parts;
mod router;
mod secure;

use worker::*;

/// الـCron: تسخين دوري.
///
/// أول هاش في الـisolate بياخد ~١١ مللي (تسخين JIT وبدء crypto)، وده فوق حد الخطة
/// المجانية (١٠ مللي). التسخين ده بيخلي أول دخول بعد سكون يلاقي الـisolate ساخن.
#[event(scheduled)]
pub async fn scheduled(_event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    log::install_panic_hook();
    // الجزء ٨: المهام المستحقة + الماسحات (تذكير بصم، تنبيه شهر جاهز). آمنة التكرار بمفاتيح فريدة.
    if let Err(error) = parts::notifications::cron::run(&env, false, None).await {
        let cfg = config::Config::from_env(&env);
        log::record_error(&cfg, "/v1/cron", "SCHEDULED", &error);
    }
    // الجزء ١٠: التصدير اليومي لـTigris (مرة واحدة بعد ٠٢:٠٠ UTC؛ آمن التكرار).
    let backup_cfg = config::Config::from_env(&env);
    parts::monitoring::backups::maybe_run_daily(&env, &backup_cfg).await;
    if let Ok(pepper) = env.secret("PASSWORD_PEPPER") {
        let _ = parts::security::hash::hash_password(
            &pepper.to_string(),
            "warmup-not-a-real-password",
            parts::security::hash::ITERATIONS,
        );
    }
}

#[event(fetch)]
pub async fn main(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    log::install_panic_hook();

    let cfg = config::Config::from_env(&env);
    let path = req.path();
    let method = router::method_name(&req.method()).to_string();

    match router::route(req, &env, &cfg).await {
        Ok(response) => Ok(response),
        Err(err) => {
            if err.status() >= 500 {
                log::record_error(&cfg, &path, &method, &err);
                // الجزء ١٠: نفس الخطأ بيتكتب في `error_log` عشان تقرير الأخطاء يقراه.
                parts::monitoring::errors::record(&env, &cfg, &path, &method, &err).await;
            }
            match http::error_response(&err) {
                Ok(response) => Ok(response),
                // آخر ملاذ: لو حتى بناء رد الخطأ فشل، رد بسيط بدل صفحة ١١٠١.
                Err(_) => Response::error("internal error", 500),
            }
        }
    }
}
