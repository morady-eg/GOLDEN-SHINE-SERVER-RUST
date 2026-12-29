//! نوع الخطأ الوحيد لطبقة الـHTTP. كل خطأ ليه رمز ثابت ورسالة عربية ورمز حالة.
//! التفاصيل الداخلية بتتكتب في اللوج بس، ومابتوصلش للعميل.

#[derive(Debug)]
pub enum ApiError {
    NotFound,
    MethodNotAllowed(&'static [&'static str]),
    Unauthorized,
    Forbidden(&'static str),
    Validation(&'static str),
    Conflict(&'static str),
    /// بصمة بره نطاق المواقع: ٤٢٢ برمز خاص، عشان التطبيق يقول للموظف السبب الحقيقي.
    /// الـ٤٠٣ بتفضل للصلاحيات بس.
    OutOfSiteRange(&'static str),
    TooManyRequests,
    /// رسالة داخلية للوج فقط. العميل بياخد رسالة عامة.
    Internal(&'static str),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.code())
    }
}

impl ApiError {
    pub fn status(&self) -> u16 {
        match self {
            ApiError::NotFound => 404,
            ApiError::MethodNotAllowed(_) => 405,
            ApiError::Unauthorized => 401,
            ApiError::Forbidden(_) => 403,
            ApiError::OutOfSiteRange(_) => 422,
            ApiError::Validation(_) => 422,
            ApiError::Conflict(_) => 409,
            ApiError::TooManyRequests => 429,
            ApiError::Internal(_) => 500,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            ApiError::NotFound => "not_found",
            ApiError::MethodNotAllowed(_) => "method_not_allowed",
            ApiError::Unauthorized => "unauthorized",
            ApiError::Forbidden(_) => "forbidden",
            ApiError::OutOfSiteRange(_) => "out_of_site_range",
            ApiError::Validation(_) => "validation",
            ApiError::Conflict(_) => "conflict",
            ApiError::TooManyRequests => "too_many_requests",
            ApiError::Internal(_) => "internal_error",
        }
    }

    /// الرسالة اللي العميل بيشوفها. عربية، ومفيش فيها أي تفصيلة داخلية.
    pub fn client_message(&self) -> &'static str {
        match self {
            ApiError::NotFound => "المسار غير موجود",
            ApiError::MethodNotAllowed(_) => "الطريقة غير مسموحة على المسار ده",
            ApiError::Unauthorized => "الجلسة منتهية أو مش موجودة",
            ApiError::Forbidden(_) => "مش معاك صلاحية للعملية دي",
            ApiError::OutOfSiteRange(_) => "إنت بره نطاق المواقع",
            ApiError::Validation(message) => message,
            ApiError::Conflict(message) => message,
            ApiError::TooManyRequests => "محاولات كتير — استنى شوية وحاول تاني",
            ApiError::Internal(_) => "حصل خطأ غير متوقع — اتسجل في السجل",
        }
    }

    /// تفصيلة للوج فقط.
    pub fn log_message(&self) -> &'static str {
        match self {
            ApiError::NotFound => "not_found",
            ApiError::MethodNotAllowed(_) => "method_not_allowed",
            ApiError::Unauthorized => "unauthorized",
            ApiError::Forbidden(detail) => detail,
            ApiError::OutOfSiteRange(detail) => detail,
            ApiError::Validation(detail) => detail,
            ApiError::Conflict(detail) => detail,
            ApiError::TooManyRequests => "too_many_requests",
            ApiError::Internal(detail) => detail,
        }
    }

    pub fn allow(&self) -> Option<&'static [&'static str]> {
        match self {
            ApiError::MethodNotAllowed(allowed) => Some(allowed),
            _ => None,
        }
    }
}
