/**
 * الجزء ٤ — إعدادات السيرفر: قراءة وتعديل لمدير التشغيل بس، والتغيير بيسري فورًا.
 * القاعدة (٢٩ ديسمبر ٢٠٢٦): مفيش رقم أو قاعدة في الكود، وكل قيمة من القاعدة.
 */
import test from "node:test";
import assert from "node:assert/strict";

import { sql } from "./local-sql.mjs";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const SHIFT = "33333333-3333-4333-8333-333333333333";

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const call = (method, path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method,
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
const post = (path, body, headers = {}) => call("POST", path, body, headers);
const get = (path, headers = {}) => call("GET", path, undefined, headers);
const put = (path, body, headers = {}) => call("PUT", path, body, headers);

async function opsToken() {
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-settings-0001",
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status}`);
  return (await res.json()).token;
}

/** مشرف عام بحساب كامل (توكن جاهز). */
async function supervisorToken(suffix) {
  const ops = await opsToken();
  const headers = { authorization: `Bearer ${ops}` };
  const employee = await (await post("/v1/employees", {
    name_ar: `مشرف إعدادات ${suffix}`,
    mobile: `0100007${suffix}`,
    national_id: `2900101777${suffix}`,
    job_id: "job-gs",
    shift_id: SHIFT,
    hired_at: "2026-12-01",
  }, headers)).json();
  await post("/v1/users", {
    mobile: `0100008${suffix}`, role_code: "gs", password: PASSWORD, employee_id: employee.id,
  }, headers);
  const first = await post("/v1/auth/login", {
    mobile: `0100008${suffix}`, password: PASSWORD, device_fingerprint: `device-gs-settings-${suffix}`,
  });
  assert.equal(first.status, 200, `دخول المشرف فشل: ${first.status}`);
  const temp = (await first.json()).token;
  const rotated = await post("/v1/auth/password",
    { current_password: PASSWORD, new_password: "Gs-Settings-2026!" }, { authorization: `Bearer ${temp}` });
  assert.equal(rotated.status, 200, `تغيير كلمة المشرف فشل: ${rotated.status}`);
  const login = await post("/v1/auth/login", {
    mobile: `0100008${suffix}`, password: "Gs-Settings-2026!", device_fingerprint: `device-gs-settings-${suffix}`,
  });
  return (await login.json()).token;
}

const byKey = (settings, key) => settings.find((row) => row.key === key);

/** لاحقة فريدة لكل تشغيل: الاختبارات بتتشغّل على نفس القاعدة أكتر من مرة. */
// كود السويت الثابت (45): بيحل محل آخر رقمين من الوقت اللي كان بيتغير كل تشغيل.
// اللاحقة في الموبايل والرقم القومي = كود السويت + رقم الحالة، فالسويتات ما بتتصادمش مع
// بعض في نفس القاعدة (كانت بتتصادم لأن كلها كانت بتاخد نفس رقم الوقت)، والتشغيل بقى حتمي.
const RUN = String(10 + Math.floor(Math.random() * 90));

test("الإعدادات: مدير التشغيل بس، والقيم من القاعدة", async () => {
  const ops = { authorization: `Bearer ${await opsToken()}` };
  const listed = await get("/v1/settings", ops);
  assert.equal(listed.status, 200, `قراءة الإعدادات فشلت: ${listed.status}`);
  const settings = (await listed.json()).settings;
  assert.ok(Array.isArray(settings) && settings.length >= 40, `عدد الإعدادات: ${settings.length}`);

  // قيم المواصفة موجودة في القاعدة مش في الكود.
  assert.equal(byKey(settings, "leave.weekly_limit").value, 1, "الحد الأسبوعي للراحة");
  assert.equal(byKey(settings, "leave.monthly_limit").value, 4, "الحد الشهري للراحة");
  assert.equal(byKey(settings, "attendance.reject_outside_company").value, true, "الرفض بره كل المواقع");
  assert.equal(byKey(settings, "attendance.reject_out_of_site").value, false, "موقع تاني = مراجعة مش رفض");

  // قواعد الحضور بتتقرا من نفس الواجهة، ومصدرها مكتوب.
  const window_rule = byKey(settings, "attendance.window_close_minutes");
  assert.ok(window_rule, "نافذة البصمة لازم تكون في القائمة");
  assert.equal(window_rule.source, "attendance_rules", `المصدر: ${window_rule.source}`);
  assert.equal(window_rule.value, 180, "٣ ساعات");

  // مشرف عام: مايشوفش ومايعدّلش.
  const gs = { authorization: `Bearer ${await supervisorToken(`${RUN}01`)}` };
  const gsList = await get("/v1/settings", gs);
  assert.equal(gsList.status, 403, `المشرف مايشوفش الإعدادات — لازم ٤٠٣: ${gsList.status}`);
  const gsEdit = await put("/v1/settings/leave.weekly_limit", { value: 3 }, gs);
  assert.equal(gsEdit.status, 403, `المشرف مايعدّلش — لازم ٤٠٣: ${gsEdit.status}`);

  // مفتاح مش موجود، وقيمة بره الحدود.
  const ops2 = { authorization: `Bearer ${await opsToken()}` };
  assert.equal((await put("/v1/settings/nope.key", { value: 1 }, ops2)).status, 404, "مفتاح مش موجود");
  assert.equal((await put("/v1/settings/leave.weekly_limit", { value: 99 }, ops2)).status, 422,
    "قيمة بره الحدود لازم ٤٢٢");
  assert.equal((await put("/v1/settings/leave.paid", { value: "أيوه" }, ops2)).status, 422,
    "السويتش ما يقبلش نص");
});

test("الإعدادات: تغيير قيمة من غير كود بيغيّر النتيجة", async () => {
  const ops = { authorization: `Bearer ${await opsToken()}` };
  const shift = await (await post("/v1/shifts", {
    name_ar: `وردية إعدادات ${Date.now()}`, start_time: "08:00", duration_min: 480,
  }, ops)).json();
  assert.ok(shift.id, "الوردية ما اتخلقتش");

  const windowBefore = await (await get(`/v1/attendance-rules/window?shift_id=${shift.id}&date=2026-12-01`, ops)).json();
  assert.equal(windowBefore.closes_at, "2026-12-01T09:00:00Z", `النافذة الافتراضية: ${windowBefore.closes_at}`);

  // ١٨٠ → ٢٤٠ دقيقة من نفس واجهة الإعدادات، من غير أي كود جديد.
  const changed = await put("/v1/settings/attendance.window_close_minutes", { value: 240 }, ops);
  assert.equal(changed.status, 200, `التعديل فشل: ${changed.status}`);
  const windowAfter = await (await get(`/v1/attendance-rules/window?shift_id=${shift.id}&date=2026-12-01`, ops)).json();
  assert.equal(windowAfter.closes_at, "2026-12-01T10:00:00Z", `بعد التعديل: ${windowAfter.closes_at}`);

  // الرجوع للقيمة الأصلية.
  const restored = await put("/v1/settings/attendance.window_close_minutes", { value: 180 }, ops);
  assert.equal(restored.status, 200, `الرجوع فشل: ${restored.status}`);
  const windowRestored = await (await get(`/v1/attendance-rules/window?shift_id=${shift.id}&date=2026-12-01`, ops)).json();
  assert.equal(windowRestored.closes_at, "2026-12-01T09:00:00Z", "القيمة رجعت زي ما كانت");
});

test("الإعدادات: سويتش من القاعدة بيغيّر السلوك، ومفيش تعديل من غير تغيير", async () => {
  const ops = { authorization: `Bearer ${await opsToken()}` };

  // موقع للقراءة السارية (نفس مسار الجزء ٣).
  const site = await (await post("/v1/sites", {
    name_ar: `موقع إعدادات ${Date.now()}`, lat: 31.2, lng: 29.9,
  }, ops)).json();
  assert.ok(site.id, "الموقع ما اتخلقش");

  // سويتش خصم التأخير: بنقراه من القاعدة، بنقلبه، ونتأكد إن السلوك اتغير، وبعدين نرجّعه.
  const before = byKey((await (await get("/v1/settings", ops)).json()).settings, "attendance.late_deduction_enabled");
  const starting = before.value === true;
  const effectiveBefore = await (await get(`/v1/attendance-rules/effective?site_id=${site.id}`, ops)).json();
  assert.equal(effectiveBefore.rules.late_deduction_enabled === 1, starting, "القيمة السارية زي ما هي في الإعدادات");

  const toggled = await put("/v1/settings/attendance.late_deduction_enabled", { value: !starting }, ops);
  assert.equal(toggled.status, 200, `قلب السويتش فشل: ${toggled.status}`);
  const effectiveAfter = await (await get(`/v1/attendance-rules/effective?site_id=${site.id}`, ops)).json();
  assert.equal(effectiveAfter.rules.late_deduction_enabled === 1, !starting, "السويتش اتقلب من الإعدادات");

  // نفس القيمة تاني = ٤٢٢ (مفيش تعديل وهمي ولا سطر تدقيق فاضي).
  const again = await put("/v1/settings/attendance.late_deduction_enabled", { value: !starting }, ops);
  assert.equal(again.status, 422, `نفس القيمة لازم ٤٢٢: ${again.status}`);

  const restored = await put("/v1/settings/attendance.late_deduction_enabled", { value: starting }, ops);
  assert.equal(restored.status, 200, "الرجوع للقيمة الأولى");
});

test("الإعدادات: security.password_iterations بيتحكم فعلاً في تكرارات الهاش", async () => {
  const ops = { authorization: `Bearer ${await opsToken()}` };
  const key = "security.password_iterations";
  const before = byKey((await (await get("/v1/settings", ops)).json()).settings, key);
  assert.equal(before.deprecated, false, "الإعداد مش ملغي — بقى بيتحكم في الهاش");
  const original = before.value;
  const changed = original === 4000 ? 4200 : 4000;
  const suffix = `${RUN}77`;
  const userMobile = `0100009${suffix}`;
  try {
    const edited = await put(`/v1/settings/${key}`, { value: changed }, ops);
    assert.equal(edited.status, 200, `تعديل تكرارات الهاش فشل: ${edited.status} ${await edited.clone().text()}`);

    // مستخدم جديد بعد التعديل: لازم يتخزن برقم التكرارات الجديد.
    const employee = await (await post("/v1/employees", {
      name_ar: `موظف تكرارات ${suffix}`,
      mobile: `0100005${suffix}`,
      national_id: `2900101666${suffix}`,
      job_id: "job-marble",
      shift_id: SHIFT,
      hired_at: "2026-12-01",
    }, ops)).json();
    assert.ok(employee.id, `الموظف ما اتخلقش: ${JSON.stringify(employee)}`);
    const created = await post("/v1/users", {
      mobile: userMobile, role_code: "employee", password: PASSWORD, employee_id: employee.id,
    }, ops);
    assert.equal(created.status, 201, `إنشاء المستخدم فشل: ${created.status} ${await created.clone().text()}`);
    const stored = sql(`SELECT password_iterations FROM users ORDER BY created_at DESC, rowid DESC LIMIT 1`);
    assert.match(stored, new RegExp(`"password_iterations":\\s*${changed}`),
      `تكرارات الهاش المخزنة لازم تساوي الإعداد (${changed}): ${stored}`);

    // دخول بكلمة السر المؤقتة بيشتغل بالرقم المخزّن.
    const login = await post("/v1/auth/login", {
      mobile: userMobile, password: PASSWORD, device_fingerprint: `device-iter-${suffix}`,
    });
    assert.equal(login.status, 200, `دخول المستخدم الجديد فشل: ${login.status} ${await login.clone().text()}`);

    // تغيير الإعداد بعد كده ما بيكسرش كلمة السر القديمة: التحقق بيستخدم رقم المستخدم.
    const reverted = await put(`/v1/settings/${key}`, { value: original }, ops);
    assert.equal(reverted.status, 200, `إرجاع الإعداد فشل: ${reverted.status}`);
    const again = await post("/v1/auth/login", {
      mobile: userMobile, password: PASSWORD, device_fingerprint: `device-iter-${suffix}`,
    });
    assert.equal(again.status, 200, `الدخول بعد تغيير الإعداد فشل: ${again.status} ${await again.clone().text()}`);

    // بره المدى المسموح: ٤٢٢ مش قيمة صامتة.
    const tooLow = await put(`/v1/settings/${key}`, { value: 500 }, ops);
    assert.equal(tooLow.status, 422, `قيمة أقل من الحد الأدنى = ٤٢٢: ${tooLow.status}`);
  } finally {
    await put(`/v1/settings/${key}`, { value: original }, ops);
  }
});
