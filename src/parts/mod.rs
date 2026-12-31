//! الأجزاء بترتيب `docs/reference/plan.md`. كل جزء في مجلد باسم رقمه.

#[path = "00_foundation/mod.rs"]
pub mod foundation;

#[path = "01_security/mod.rs"]
pub mod security;

#[path = "02_people/mod.rs"]
pub mod people;

#[path = "03_time/mod.rs"]
pub mod time;

#[path = "04_attendance/mod.rs"]
pub mod attendance;

#[path = "05_money/mod.rs"]
pub mod money;

#[path = "06_payroll/mod.rs"]
pub mod payroll;

#[path = "08_notifications/mod.rs"]
pub mod notifications;

#[path = "09_monitoring/mod.rs"]
pub mod monitoring;
