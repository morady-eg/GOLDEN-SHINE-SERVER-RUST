//! إعدادات التشغيل المقروءة من البيئة. مكان واحد بس، ومفيش قراءة بيئة في أي مكان تاني.

use worker::Env;

pub struct Config {
    pub environment: String,
    pub app_version: String,
    pub migrate_token: Option<String>,
    pub bootstrap_token: Option<String>,
}

impl Config {
    pub fn from_env(env: &Env) -> Self {
        Config {
            // في بناء الإنتاج (من غير ميزة حقن الأعطال) الغياب بيتعامل كـproduction،
            // مش كـlocal: إعداد ناقص ما يفتحش باب الميزات التطويرية بصمت.
            environment: env
                .var("ENVIRONMENT")
                .map(|value| value.to_string())
                .unwrap_or_else(|_| {
                    if cfg!(feature = "fault-injection") {
                        "local".to_string()
                    } else {
                        "production".to_string()
                    }
                }),
            app_version: env
                .var("APP_VERSION")
                .map(|value| value.to_string())
                .unwrap_or_else(|_| "0.1.0".to_string()),
            migrate_token: env.secret("MIGRATE_TOKEN").ok().map(|value| value.to_string()),
            bootstrap_token: env.secret("BOOTSTRAP_TOKEN").ok().map(|value| value.to_string()),
        }
    }
}
