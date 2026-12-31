/**
 * الجزء ٩ — الإعدادات والقواعد من الأدمن: إعادة التعيين للافتراضي.
 *
 * القرار (٣١ ديسمبر ٢٠٢٦): الافتراضي بيتقرا من القاعدة (`settings.default_value` و
 * `rule_limits.default_value`، ترحيل `0069`) مش من الكود — نفس قاعدة الكتالوج ٧.
 * `POST /v1/settings/:key/reset` لمدير التشغيل بس، بيكتب `audit_log`، و٤٢٢ لو القيمة
 * أصلاً على الافتراضي. الإعدادات الملغية ماب تتعدلش وماب تتعدلش (٤٢٢).
 */
import test from "node:test";
import assert from "node:assert/strict";
import { bootstrapAndRotate } from "./support.mjs";

import { sql } from "./local-sql.mjs";
const one = (out, key = "c") => Number((out.match(new RegExp(`"${key}":\\s*(-?\\d+)`)) || [])[1] ?? -1);

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const RUN = String(10 + Math.floor(Math.random() * 90));

const call = (method, path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method,
    headers: { "content-type": "application/json", ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
const post = (path, body, headers = {}) => call("POST", path, body, headers);
const get = (path, headers = {}) => call("GET", path, undefined, headers);
const put = (path, body, headers = {}) => call("PUT", path, body, headers);

let opsCached = null;
async function opsToken() {
  if (opsCached) return opsCached;
  await bootstrapAndRotate("01000000001");
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-settings-p9-ops",
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status}`);
  opsCached = (await res.json()).token;
  return opsCached;
}
const ops = async () => ({ authorization: `Bearer ${await opsToken()}` });

const byKey = (settings, key) => settings.find((row) => row.key === key);
const readSettings = async () => (await (await get("/v1/settings", await ops())).json()).settings;
const valueOf = async (key) => {
  const row = byKey(await readSettings(), key);
  assert.ok(row, `الإعداد ${key} مش موجود في GET /v1/settings`);
  return row.value;
};
const auditCount = (action, entityId) =>
  one(sql(`SELECT count(*) AS c FROM audit_log WHERE action = '${action}' AND entity_id = '${entityId}'`));

/** مشرف عام (دور `gs`) — لتأكيد إن الإعدادات وإعادتها لمدير التشغيل بس. */
async function supervisorToken(suffix) {
  const headers = await ops();
  // موبايل ورقم قومي فريدين كل تشغيل: الاختبارات تتعاد على نفس القاعدة من غير ٤٠٩.
  const mobile = `01000090${RUN}${suffix}`;
  const job = await post("/v1/job-titles", { name_ar: `وظيفة جزء ٩ ${suffix}-${RUN}`, department: "التنفيذ" }, headers);
  assert.ok([201, 409].includes(job.status), `الوظيفة ما اتعملتش: ${job.status}`);
  const jobId = job.status === 201 ? (await job.json()).id : null;
  assert.ok(jobId, "الوظيفة اتخلقت قبل كده بنفس الاسم");
  const shift = await post("/v1/shifts",
    { name_ar: `وردية جزء ٩ ${suffix}-${RUN}`, start_time: "08:00", duration_min: 480 }, headers);
  assert.equal(shift.status, 201, `الوردية ما اتعملتش: ${shift.status} ${await shift.clone().text()}`);
  const shiftId = (await shift.json()).id;
  const created = await post("/v1/employees", {
    name_ar: `مشرف جزء ٩ ${suffix}-${RUN}`,
    mobile,
    national_id: `29001019990${RUN}${suffix}`,
    job_id: jobId,
    shift_id: shiftId,
    hired_at: "2026-12-01",
  }, headers);
  assert.equal(created.status, 201, `الموظف ما اتخلقش: ${created.status} ${await created.clone().text()}`);
  const employeeId = (await created.json()).id;
  await post("/v1/users", { mobile, role_code: "gs", password: PASSWORD, employee_id: employeeId }, headers);

  const fingerprint = `device-gs-part9-${suffix}`;
  let login = await post("/v1/auth/login", { mobile, password: "Gs-Part9-2026!", device_fingerprint: fingerprint });
  if (login.status !== 200) {
    const first = await post("/v1/auth/login", { mobile, password: PASSWORD, device_fingerprint: fingerprint });
    assert.equal(first.status, 200, `دخول المشرف فشل: ${first.status}`);
    const rotated = await post("/v1/auth/password",
      { current_password: PASSWORD, new_password: "Gs-Part9-2026!" },
      { authorization: `Bearer ${(await first.json()).token}` });
    assert.equal(rotated.status, 200, `تغيير كلمة المشرف فشل: ${rotated.status}`);
    login = await post("/v1/auth/login", { mobile, password: "Gs-Part9-2026!", device_fingerprint: fingerprint });
  }
  assert.equal(login.status, 200, `دخول المشرف فشل: ${login.status}`);
  return (await login.json()).token;
}

test("الكتالوج: كل إعداد له افتراضي مسجّل، و`money.expense_cap_percent` معلّم ملغي", async () => {
  await opsToken();
  const settings = await readSettings();
  assert.ok(settings.length >= 60, `عدد الإعدادات ${settings.length}`);

  const missing = settings.filter((row) => row.default === undefined);
  assert.equal(missing.length, 0, `إعدادات من غير حقل افتراضي: ${missing.map((row) => row.key).join(", ")}`);

  // الصفوف اللي الترحيلات بتنشئها كلها ليها افتراضي. صفوف بتتزرع في اختبارات تانية (مفاتيح
  // مؤقتة في الجزء ٨) مش من الكتالوج، والافتراضي الغايب عليها بيرجع ٥٠٠ لو حد حاول يعيدها — وده
  // السلوك المتفق عليه (افتراضي غير مسجّل = ٥٠٠). عشان كده الفحص على مفاتيح الكتالوج.
  const nullDefaults = one(sql(
    "SELECT count(*) AS c FROM settings WHERE default_value IS NULL AND section IN " +
    "('alerts','apps','attendance','expenses','extra_shifts','jobs','leaves','money'," +
    "'notifications','payroll','penalties','security','shifts','sites')"));
  assert.equal(nullDefaults, 0, "كل صف من الترحيلات لازم يكون له default_value");
  const nullRuleDefaults = one(sql("SELECT count(*) AS c FROM rule_limits WHERE default_value IS NULL"));
  assert.equal(nullRuleDefaults, 0, "كل صف في rule_limits لازم يكون له default_value");

  const deprecated = settings.filter((row) => row.deprecated === true);
  assert.deepEqual(deprecated.map((row) => row.key), ["money.expense_cap_percent"],
    "الإعداد الملغي الوحيد هو النسبة القديمة لسقف المصاريف");
  assert.equal(deprecated[0].value, 100, "الصف سايبه بقيمته للتوافق");

  // أرقام الـ١٣ رقم كلها ليها افتراضي معروض، ما عدا شرائح التأخير (مش رقم، افتراضيها NULL).
  const moneyKeys = [
    "attendance.grace_minutes", "attendance.window_open_minutes", "attendance.window_close_minutes",
    "attendance.late_deduction_enabled", "attendance.rest_days_per_month",
    "attendance.late_minute_rate_piasters",
    "payroll.month_days", "payroll.paid_days_cap", "payroll.rest_cap_per_month",
  ];
  for (const key of moneyKeys) {
    const row = byKey(settings, key);
    assert.ok(row, `الإعداد ${key} مش موجود`);
    assert.notEqual(row.default, null, `${key} لازم يكون له افتراضي`);
  }
});

test("إعادة التعيين: ترجّع القيمة الافتراضية وتتسجل في audit_log", async () => {
  const headers = await ops();
  const key = "payroll.month_days";
  const original = await valueOf(key);
  const changed = original === 30 ? 29 : 30;

  const updated = await put(`/v1/settings/${key}`, { value: changed }, headers);
  assert.equal(updated.status, 200, `التعديل فشل: ${updated.status}`);
  assert.equal(await valueOf(key), changed, "التعديل سري على طول");

  const before = auditCount("settings.reset", key);
  const reset = await post(`/v1/settings/${key}/reset`, {}, headers);
  assert.equal(reset.status, 200, `الإعادة فشلت: ${reset.status} ${await reset.clone().text()}`);
  const body = await reset.json();
  assert.equal(body.value, original, "القيمة رجعت للافتراضي");
  assert.equal(body.old_value, changed, "الرد بيقول القيمة اللي كانت");
  assert.equal(body.reset, true, "الرد بيعلّم إنها إعادة تعيين");
  assert.equal(await valueOf(key), original, "القراءة بعد الإعادة = الافتراضي");

  const row = sql(`SELECT old_value, new_value FROM audit_log
                    WHERE action = 'settings.reset' AND entity_id = '${key}'
                    ORDER BY id DESC LIMIT 1`);
  assert.match(row, new RegExp(`"old_value":\\s*"?${changed}`), `التدقيق فيه القيمة القديمة: ${row}`);
  assert.match(row, new RegExp(`"new_value":\\s*"?${original}`), `التدقيق فيه القيمة الجديدة: ${row}`);
  assert.equal(auditCount("settings.reset", key), before + 1, "صف تدقيق واحد لكل إعادة");
});

test("إعادة التعيين: ٤٢٢ لو مفيش تغيير، ٤٠٤ لمفتاح مجهول، و٤٢٢ للملغي", async () => {
  const headers = await ops();
  const key = "payroll.month_days";
  // نضمن إن القيمة على الافتراضي الأول (مهما كانت حالة التشغيل اللي قبلنا)، وبعدها الإعادة = ٤٢٢.
  await post(`/v1/settings/${key}/reset`, {}, headers);
  const noChange = await post(`/v1/settings/${key}/reset`, {}, headers);
  assert.equal(noChange.status, 422, `إعادة على الافتراضي = ٤٢٢: ${noChange.status}`);

  const unknown = await post("/v1/settings/foo.bar/reset", {}, headers);
  assert.equal(unknown.status, 404, `مفتاح مجهول = ٤٠٤: ${unknown.status}`);

  // الإعداد الملغي: مابيتعدلش ومابيتعادش تعيينه، عشان مايوهمش بتحكم مش موجود.
  const editDeprecated = await put("/v1/settings/money.expense_cap_percent", { value: 50 }, headers);
  assert.equal(editDeprecated.status, 422, `تعديل ملغي = ٤٢٢: ${editDeprecated.status}`);
  const resetDeprecated = await post("/v1/settings/money.expense_cap_percent/reset", {}, headers);
  assert.equal(resetDeprecated.status, 422, `إعادة تعيين ملغي = ٤٢٢: ${resetDeprecated.status}`);
});

test("إعادة التعيين لقواعد الحضور: ترجّع افتراضي القاعدة المسجّل", async () => {
  const headers = await ops();
  const key = "attendance.grace_minutes";
  const original = await valueOf(key);
  const changed = original === 20 ? 18 : 20;

  const updated = await put(`/v1/settings/${key}`, { value: changed }, headers);
  assert.equal(updated.status, 200, `التعديل فشل: ${updated.status} ${await updated.clone().text()}`);
  assert.equal(await valueOf(key), changed);

  const before = auditCount("settings.reset", "global");
  const reset = await post(`/v1/settings/${key}/reset`, {}, headers);
  assert.equal(reset.status, 200, `الإعادة فشلت: ${reset.status} ${await reset.clone().text()}`);
  assert.equal((await reset.json()).value, original, "رجعت لافتراضيها");
  assert.equal(await valueOf(key), original);

  const row = sql(`SELECT old_value, new_value FROM audit_log
                    WHERE action = 'settings.reset' AND entity_type = 'attendance_rules'
                    ORDER BY id DESC LIMIT 1`);
  assert.match(row, new RegExp(`"old_value":\\s*"?${changed}`), `التدقيق فيه القيمة القديمة: ${row}`);
  assert.match(row, new RegExp(`"new_value":\\s*"?${original}`), `التدقيق فيه القيمة الجديدة: ${row}`);
  assert.equal(auditCount("settings.reset", "global"), before + 1);
});

test("إعادة التعيين لمدير التشغيل بس", async () => {
  const gm = await supervisorToken("1");
  const forbidden = await post("/v1/settings/payroll.month_days/reset", {}, { authorization: `Bearer ${gm}` });
  assert.equal(forbidden.status, 403, `المشرف العام مابيعيدش تعيين إعداد: ${forbidden.status}`);
  const anonymous = await post("/v1/settings/payroll.month_days/reset", {});
  assert.equal(anonymous.status, 401, `من غير توكن = ٤٠١: ${anonymous.status}`);
});

test("حدود إعداد تشفير كلمة المرور: ٥٠٠٠٠–١٠٠٠٠٠", async () => {
  const headers = await ops();
  const row = byKey(await readSettings(), "security.password_iterations");
  assert.ok(row, "إعداد تشفير كلمة المرور مش موجود");
  assert.equal(row.min, 50000, "الحد الأدنى مسجّل");
  assert.equal(row.max, 100000, "الحد الأقصى = سقف WebCrypto");
  assert.equal(row.value, 100000, "القيمة الحالية زي ما هي");

  const low = await put("/v1/settings/security.password_iterations", { value: 40000 }, headers);
  assert.equal(low.status, 422, `أقل من الحد = ٤٢٢: ${low.status}`);
  const high = await put("/v1/settings/security.password_iterations", { value: 200000 }, headers);
  assert.equal(high.status, 422, `أعلى من الحد = ٤٢٢: ${high.status}`);
  assert.equal(await valueOf("security.password_iterations"), 100000, "القيمة ماتغيرتش");
});
