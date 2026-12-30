//! إنشاء الإشعارات: صف in-app بمفتاح فريد، وبعدها محاولة دفع فورية.

use worker::*;

use crate::error::ApiError;
use crate::parts::security::routes::bound;
use super::push;

/// إشعار جاهز للتسجيل.
pub struct Draft<'a> {
    pub user_id: &'a str,
    pub employee_id: Option<&'a str>,
    pub kind: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub data_json: &'a str,
    pub dedupe_key: &'a str,
}

#[derive(serde::Deserialize)]
struct InsertedRow {
    id: String,
    user_id: String,
    title_ar: String,
    body_ar: String,
    data_json: String,
}

/// بيسجل الإشعار بمفتاحه الفريد. بيرجّع `true` لو اتسجل جديد، و`false` لو نفس المفتاح موجود.
///
/// الدفع بيتم مرة واحدة بس عند أول تسجيل — التكرار ما بيبعتش إشعار تاني.
pub async fn create(
    env: &Env,
    db: &D1Database,
    draft: Draft<'_>,
    req: Option<&Request>,
) -> Result<bool, ApiError> {
    let rows = bound(
        db,
        "INSERT OR IGNORE INTO notifications
           (id, user_id, employee_id, kind, title_ar, body_ar, data_json, dedupe_key)
         VALUES (lower(hex(randomblob(16))), ?1, ?2, ?3, ?4, ?5, ?6, ?7)
         RETURNING id, user_id, title_ar, body_ar, data_json",
        &[
            wasm_bindgen::JsValue::from_str(draft.user_id),
            match draft.employee_id {
                Some(value) => wasm_bindgen::JsValue::from_str(value),
                None => wasm_bindgen::JsValue::NULL,
            },
            wasm_bindgen::JsValue::from_str(draft.kind),
            wasm_bindgen::JsValue::from_str(draft.title),
            wasm_bindgen::JsValue::from_str(draft.body),
            wasm_bindgen::JsValue::from_str(draft.data_json),
            wasm_bindgen::JsValue::from_str(draft.dedupe_key),
        ],
    )?
    .all()
    .await
    .map_err(|_| ApiError::Internal("failed to insert notification"))?;
    let inserted = rows
        .results::<InsertedRow>()
        .map_err(|_| ApiError::Internal("failed to decode notification"))?;
    let Some(row) = inserted.into_iter().next() else {
        return Ok(false);
    };
    let item = push::Notification {
        id: row.id,
        user_id: row.user_id,
        title_ar: row.title_ar,
        body_ar: row.body_ar,
        data_json: row.data_json,
    };
    // نفس مسار الإرسال الموحّد: حجز ذري، وبعدين دفع. فشل الدفع ما يفشلش تسجيل الإشعار.
    push::barrier_before_claim(env, db, req).await?;
    if let Ok(Some(lease)) = push::claim(db, &item.id).await {
        let _ = push::deliver(env, db, &item, &lease, req).await;
    }
    Ok(true)
}

/// إشعار اعتماد المصروف: للموظف صاحب الطلب، مرة واحدة لكل حركة.
pub async fn expense_approved(
    env: &Env,
    db: &D1Database,
    user_id: &str,
    employee_id: &str,
    expense_id: &str,
    amount_piasters: i64,
    req: Option<&Request>,
) -> Result<bool, ApiError> {
    create(
        env,
        db,
        Draft {
            user_id,
            employee_id: Some(employee_id),
            kind: "expense_approved",
            title: "طلب المصاريف اتعمد",
            body: &format!("طلب مصاريفك بمبلغ {} جنيه اتعمد.", amount_piasters / 100),
            data_json: &format!("{{\"expense_id\":\"{expense_id}\",\"screen\":\"expenses\"}}"),
            dedupe_key: &format!("expense_approved:{expense_id}"),
        },
        req,
    )
    .await
}

/// إشعار رفض المصروف: للموظف صاحب الطلب، مرة واحدة لكل حركة.
pub async fn expense_rejected(
    env: &Env,
    db: &D1Database,
    user_id: &str,
    employee_id: &str,
    expense_id: &str,
    req: Option<&Request>,
) -> Result<bool, ApiError> {
    create(
        env,
        db,
        Draft {
            user_id,
            employee_id: Some(employee_id),
            kind: "expense_rejected",
            title: "طلب المصاريف اترفض",
            body: "طلب مصاريفك اترفض. افتح الطلب عشان تشوف السبب.",
            data_json: &format!("{{\"expense_id\":\"{expense_id}\",\"screen\":\"expenses\"}}"),
            dedupe_key: &format!("expense_rejected:{expense_id}"),
        },
        req,
    )
    .await
}
