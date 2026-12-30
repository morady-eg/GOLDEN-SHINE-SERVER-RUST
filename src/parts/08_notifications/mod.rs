//! الجزء ٨ — الإشعارات والمهام المجدولة.
//!
//! المبدأ: كل إشعار بيتسجل في `notifications` الأول (in-app)، وبعدها بيتحاول يتدفع push.
//! التنفيذ بيتمرة واحدة لكل سبب: `dedupe_key` فريد في `notifications` و`jobs`.

pub mod cron;
pub mod events;
pub mod feed;
pub mod jobs;
pub mod push;
pub mod tokens;
