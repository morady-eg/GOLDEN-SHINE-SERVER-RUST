/**
 * المراجعة الشاملة الأولى — إثبات إصلاح البنود الحرجة والعالية.
 *
 * كل اختبار هنا بيفشل على الكود قبل الإصلاح وينجح بعده:
 * - C-01: `GET /v1/employees/:id` لازم يفحص `employees.view`.
 * - C-02: حساب بكلمة سر مؤقتة مايعملش أي حاجة غير تغييرها أو الخروج.
 * - H-01: الموظف صاحب `attendance.view.own` يقرا حضوره من day وcalendar.
 * - H-02: قائمة المكافآت بتتحكم بمفتاح العرض مش بمفتاح الإنشاء.
 * - H-04: المشرف العام ماينشئش/مايعدّلش بره نطاق إشرافه.
 * - H-05: تعديل تاريخ التعيين بعد قفل شهر مرتب ⇒ ٤٠٩.
 */
import test from "node:test";
import assert from "node:assert/strict";
import { bootstrapAndRotate } from "./support.mjs";
import { sql } from "./local-sql.mjs";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const RUN = String(10 + Math.floor(Math.random() * 90));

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
const patch = (path, body, headers = {}) => call("PATCH", path, body, headers);

let OPS = null;
let SHIFT = null;

async function ops() {
  if (OPS) return { authorization: `Bearer ${OPS}` };
  await bootstrapAndRotate("01000000001");
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-review1-ops",
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status}`);
  OPS = (await res.json()).token;
  if (!SHIFT) {
    const shift = await post("/v1/shifts", { name_ar: `وردية مراجعة ١ ${RUN}`, start_time: "08:00", duration_min: 480 }, await ops());
    const body = await shift.json();
    assert.equal(shift.status, 201, `إنشاء الوردية فشل: ${shift.status} ${JSON.stringify(body)}`);
    SHIFT = body.id;
  }
  return { authorization: `Bearer ${OPS}` };
}

let SEQ = 500;
const tail = () => String(SEQ++);
/** موبايل ١١ رقم ورقم قومي ١٤ رقم، فريدين لكل حالة. */
const mobileOf = () => `010${String(70_000_000 + SEQ).slice(-8)}`;
const nationalOf = () => `29001${String(500_000_000 + SEQ).slice(-9)}`;

/** موظف + (اختياريًا) حساب بدور معيّن، مع تدوير كلمة السر المؤقتة. */
async function makePerson(role, extra = {}) {
  const headers = await ops();
  const n = tail();
  const mobile = mobileOf();
  const created = await post("/v1/employees", {
    name_ar: `موظف مراجعة ١ ${n}`,
    mobile,
    national_id: nationalOf(),
    job_id: role === "gs" ? "job-gs" : "job-gs",
    shift_id: SHIFT,
    hired_at: "2026-12-01",
    ...extra,
  }, headers);
  const employee = await created.json();
  assert.equal(created.status, 201, `إنشاء الموظف فشل: ${created.status} ${JSON.stringify(employee)}`);
  if (role === null) return { employee };
  const accountMobile = mobileOf();
  const user = await post("/v1/users", {
    mobile: accountMobile, role_code: role, password: PASSWORD, employee_id: employee.id,
  }, headers);
  assert.equal(user.status, 201, `إنشاء الحساب فشل: ${user.status} ${await user.clone().text()}`);
  const first = await post("/v1/auth/login", {
    mobile: accountMobile, password: PASSWORD, device_fingerprint: `device-review1-${n}`,
  });
  assert.equal(first.status, 200, `دخول الحساب فشل: ${first.status}`);
  const temp = (await first.json()).token;
  const final = `Review1-Password-${n}!`;
  const rotated = await post("/v1/auth/password",
    { current_password: PASSWORD, new_password: final }, { authorization: `Bearer ${temp}` });
  assert.equal(rotated.status, 200, `تدوير كلمة السر فشل: ${rotated.status}`);
  const login = await post("/v1/auth/login", {
    mobile: accountMobile, password: final, device_fingerprint: `device-review1-${n}`,
  });
  assert.equal(login.status, 200, `إعادة الدخول فشلت: ${login.status}`);
  return { employee, token: (await login.json()).token, mobile: accountMobile };
}

const today = () => new Date(Date.now() + 2 * 60 * 60 * 1000).toISOString().slice(0, 10);

/** معرّف الحساب من القاعدة بالبريد الوظيفي: الموظف مربوط بـ`employee_id`. */
const userOfEmployee = (employeeId) =>
  JSON.parse(sql(`SELECT id FROM users WHERE employee_id = '${employeeId}'`))[0].results[0];

/** معرّف حساب مدير التشغيل. */
const opsUserId = () =>
  JSON.parse(sql("SELECT id FROM users WHERE role_id = 'role-ops' LIMIT 1"))[0].results[0];

test("C-01: سحب employees.view من شخص يمنع قراءة ملف موظف", async () => {
  const headers = await ops();
  const target = await makePerson(null);
  const gs = await makePerson("gs");
  // الموظف تحت إشراف المشرف ده، فالنطاق كان بيسمح له بالقراءة.
  const assigned = await patch(`/v1/employees/${target.employee.id}`,
    { supervisor_id: gs.employee.id }, headers);
  assert.equal(assigned.status, 200, `ربط المشرف فشل: ${assigned.status} ${await assigned.clone().text()}`);

  const gsHeaders = { authorization: `Bearer ${gs.token}` };
  const before = await get(`/v1/employees/${target.employee.id}`, gsHeaders);
  assert.equal(before.status, 200, `المشرف لازم يقرا موظف تحت إشرافه: ${before.status}`);

  const gsUser = userOfEmployee(gs.employee.id);
  assert.ok(gsUser?.id, "حساب المشرف مش موجود في القاعدة");

  const revoked = await put(`/v1/users/${gsUser.id}/permissions`,
    { key: "employees.view", effect: "revoke" }, headers);
  const revokedBody = await revoked.clone().text();
  assert.equal(revoked.status, 200, `سحب الصلاحية فشل: ${revoked.status} ${revokedBody}`);

  const after = await get(`/v1/employees/${target.employee.id}`, gsHeaders);
  assert.equal(after.status, 403, `بعد سحب employees.view لازم ٤٠٣: ${after.status}`);
});

test("H-01: الموظف بيقرا حضوره الشخصي من day وcalendar بمفتاح attendance.view.own", async () => {
  const employee = await makePerson("employee");
  const headers = { authorization: `Bearer ${employee.token}` };

  const day = await get(`/v1/attendance/day?employee_id=${employee.employee.id}&date=${today()}`, headers);
  assert.equal(day.status, 200, `حضور اليوم الشخصي لازم ٢٠٠: ${day.status} ${await day.clone().text()}`);

  const calendar = await get(`/v1/attendance/calendar?employee_id=${employee.employee.id}&month=${today().slice(0, 7)}`, headers);
  assert.equal(calendar.status, 200, `تقويم الشهر الشخصي لازم ٢٠٠: ${calendar.status}`);

  // موظف تاني لسه ٤٠٣.
  const other = await makePerson("employee");
  const foreign = await get(`/v1/attendance/day?employee_id=${other.employee.id}&date=${today()}`, headers);
  assert.equal(foreign.status, 403, `حضور موظف تاني لازم ٤٠٣: ${foreign.status}`);
});

test("H-02: قائمة المكافآت بتتحكم بمفتاح العرض مش بمفتاح الإنشاء", async () => {
  const headers = await ops();
  const worker = await makePerson(null);
  const created = await post("/v1/bonuses",
    { employee_id: worker.employee.id, amount_piasters: 5000, reason: "مكافأة اختبار القائمة" }, headers);
  assert.equal(created.status, 201, `إنشاء المكافأة فشل: ${created.status} ${await created.clone().text()}`);

  const all = await get("/v1/bonuses", headers);
  assert.equal(all.status, 200, `قائمة المكافآت فشلت: ${all.status}`);
  const before = (await all.json()).bonuses ?? [];
  assert.ok(before.length > 0, "المكافأة لازم تبان لمدير التشغيل قبل سحب المفتاح");

  const opsUser = opsUserId();
  assert.ok(opsUser?.id, "حساب مدير التشغيل مش موجود");

  const revoked = await put(`/v1/users/${opsUser.id}/permissions`,
    { key: "bonuses.view", effect: "revoke" }, headers);
  assert.equal(revoked.status, 200, `سحب bonuses.view فشل: ${revoked.status}`);

  const scoped = await get("/v1/bonuses", headers);
  assert.equal(scoped.status, 200, `قائمة المكافآت بعد السحب فشلت: ${scoped.status}`);
  const after = (await scoped.json()).bonuses ?? [];
  assert.equal(after.length, 0, `من غير bonuses.view مفيش رؤية للكل: ${JSON.stringify(after).slice(0, 300)}`);

  const restored = await put(`/v1/users/${opsUser.id}/permissions`,
    { key: "bonuses.view", effect: "grant" }, headers);
  assert.equal(restored.status, 200, `إرجاع bonuses.view فشل: ${restored.status}`);
});

test("H-04: المشرف العام ماينشئش ولا يعدّل بره نطاق إشرافه", async () => {
  const headers = await ops();
  const gs = await makePerson("gs");
  const stranger = await makePerson(null);

  // المفتاح ممنوح للدور عشان التجربة تكون على النطاق مش على الصلاحية.
  const granted = await put("/v1/roles/gs/permissions", { grant: ["employees.create", "employees.edit"] }, headers);
  assert.equal(granted.status, 200, `منح المفاتيح فشل: ${granted.status} ${await granted.clone().text()}`);

  const gsHeaders = { authorization: `Bearer ${gs.token}` };
  const n = tail();
  const outside = await post("/v1/employees", {
    name_ar: `موظف بره النطاق ${n}`,
    mobile: mobileOf(),
    national_id: nationalOf(),
    job_id: "job-gs",
    shift_id: SHIFT,
    hired_at: "2026-12-01",
    supervisor_id: stranger.employee.id,
  }, gsHeaders);
  assert.equal(outside.status, 403, `مشرف ينشئ تحت مشرف تاني لازم ٤٠٣: ${outside.status}`);

  const inside = await post("/v1/employees", {
    name_ar: `موظف تحت المشرف ${n}`,
    mobile: mobileOf(),
    national_id: nationalOf(),
    job_id: "job-gs",
    shift_id: SHIFT,
    hired_at: "2026-12-01",
  }, gsHeaders);
  const created = await inside.json();
  assert.equal(inside.status, 201, `مشرف ينشئ لنفسه لازم ٢٠١: ${inside.status} ${JSON.stringify(created)}`);

  const profile = await (await get(`/v1/employees/${created.id}`, headers)).json();
  assert.equal(profile.supervisor_id, gs.employee.id, "الموظف الجديد لازم يبقى تحت المشرف اللي أنشأه");

  const foreign = await patch(`/v1/employees/${stranger.employee.id}`, { name_ar: "اسم ممنوع" }, gsHeaders);
  assert.equal(foreign.status, 403, `تعديل موظف بره النطاق لازم ٤٠٣: ${foreign.status}`);

  const transfer = await patch(`/v1/employees/${created.id}`, { supervisor_id: stranger.employee.id }, gsHeaders);
  assert.equal(transfer.status, 403, `نقل موظف لمشرف تاني لازم ٤٠٣: ${transfer.status}`);

  const revoked = await put("/v1/roles/gs/permissions", { revoke: ["employees.create", "employees.edit"] }, headers);
  assert.equal(revoked.status, 200, `سحب مفاتيح المشرف فشل: ${revoked.status}`);
});

test("H-05: تعديل تاريخ التعيين بعد قفل شهر مرتب ⇒ ٤٠٩", async () => {
  const headers = await ops();
  const worker = await makePerson(null);

  const close = await post("/v1/payroll/months/2026-11/close", { note: "قفل اختبار H-05" }, headers);
  assert.equal(close.status, 200, `قفل الشهر فشل: ${close.status} ${await close.clone().text()}`);

  const blocked = await patch(`/v1/employees/${worker.employee.id}`, { hired_at: "2026-11-01" }, headers);
  assert.equal(blocked.status, 409, `تعديل تاريخ التعيين في شهر مقفول لازم ٤٠٩: ${blocked.status} ${await blocked.clone().text()}`);

  // تعديل مش تاريخي ما اتغيرش.
  const allowed = await patch(`/v1/employees/${worker.employee.id}`, { weekly_off_day: 5 }, headers);
  assert.equal(allowed.status, 200, `تعديل عادي لازم يعدي: ${allowed.status} ${await allowed.clone().text()}`);

  // إرجاع الشهر مفتوح عشان الاختبارات التانية متتأثرش بالقفل (حذف صف الشهر = مفتوح).
  sql("DELETE FROM payroll_months WHERE month = '2026-11'");
});

test("H-02: قوائم التطبيقات والجزاءات بتتحكم بمفتاح العرض", async () => {
  const headers = await ops();
  const worker = await makePerson(null);
  const site = await (await post("/v1/sites",
    { name_ar: `موقع قائمة ${tail()}`, lat: 31.2, lng: 29.9 }, headers)).json();
  const extraShift = await post("/v1/extra-shifts",
    { employee_id: worker.employee.id, site_id: site.id, work_date: today() }, headers);
  assert.ok([201, 200].includes(extraShift.status), `تطبيق وردية فشل: ${extraShift.status} ${await extraShift.clone().text()}`);

  const salary = await post(`/v1/employees/${worker.employee.id}/salary`,
    { basic_piasters: 300000, extra_shift_price_piasters: 15000 }, headers);
  assert.equal(salary.status, 201, `تسجيل المرتب فشل: ${salary.status} ${await salary.clone().text()}`);

  const catalog = await (await post("/v1/penalty-catalog",
    { name_ar: `بند قائمة ${tail()}`, days: 1 }, headers)).json();
  const penalty = await post("/v1/penalties",
    { employee_id: worker.employee.id, catalog_id: catalog.id, work_date: today(), reason: "اختبار قائمة" }, headers);
  assert.ok([201, 200].includes(penalty.status), `جزاء فشل: ${penalty.status} ${await penalty.clone().text()}`);

  const beforeExtra = (await (await get("/v1/extra-shifts", headers)).json()).extra_shifts ?? [];
  const beforePenalty = (await (await get("/v1/penalties", headers)).json()).penalties ?? [];
  assert.ok(beforeExtra.length > 0, "التطبيق لازم يبان قبل سحب المفتاح");
  assert.ok(beforePenalty.length > 0, "الجزاء لازم يبان قبل سحب المفتاح");

  const opsUser = opsUserId();
  for (const key of ["extra_shifts.view", "penalties.view"]) {
    const revoked = await put(`/v1/users/${opsUser.id}/permissions`, { key, effect: "revoke" }, headers);
    assert.equal(revoked.status, 200, `سحب ${key} فشل: ${revoked.status}`);
  }

  const afterExtra = (await (await get("/v1/extra-shifts", headers)).json()).extra_shifts ?? [];
  const afterPenalty = (await (await get("/v1/penalties", headers)).json()).penalties ?? [];
  assert.equal(afterExtra.length, 0, `من غير extra_shifts.view مفيش رؤية للكل: ${JSON.stringify(afterExtra).slice(0, 200)}`);
  assert.equal(afterPenalty.length, 0, `من غير penalties.view مفيش رؤية للكل: ${JSON.stringify(afterPenalty).slice(0, 200)}`);

  for (const key of ["extra_shifts.view", "penalties.view"]) {
    const restored = await put(`/v1/users/${opsUser.id}/permissions`, { key, effect: "grant" }, headers);
    assert.equal(restored.status, 200, `إرجاع ${key} فشل: ${restored.status}`);
  }
});

test("H-04: المشرف العام مايغيّرش حالة موظف بره إشرافه، والاستيراد محصور تحت إشرافه", async () => {
  const headers = await ops();
  const gs = await makePerson("gs");
  const mine = await makePerson(null, { supervisor_id: gs.employee.id });
  const stranger = await makePerson(null);
  const granted = await put("/v1/roles/gs/permissions", { grant: ["employees.edit", "employees.create"] }, headers);
  assert.equal(granted.status, 200, `منح مفاتيح المشرف فشل: ${granted.status}`);
  const gsHeaders = { authorization: `Bearer ${gs.token}` };

  const outside = await post(`/v1/employees/${stranger.employee.id}/status`,
    { status: "suspended", reason: "اختبار", op_id: `op-out-${tail()}` }, gsHeaders);
  assert.equal(outside.status, 403, `حالة موظف بره النطاق لازم ٤٠٣: ${outside.status}`);

  const inside = await post(`/v1/employees/${mine.employee.id}/status`,
    { status: "suspended", reason: "اختبار", op_id: `op-in-${tail()}` }, gsHeaders);
  assert.equal(inside.status, 200, `حالة موظف تابع لازم ٢٠٠: ${inside.status} ${await inside.clone().text()}`);

  // الاستيراد: كود مشرف تاني مرفوض، وكوده هو مقبول.
  const n = tail();
  const otherRow = {
    name_ar: `مستورد بره ${n}`, mobile: mobileOf(), national_id: nationalOf(),
    job: "job-gs", shift: SHIFT, hired_at: "2026-12-01", supervisor_code: stranger.employee.code,
  };
  const bad = await post("/v1/employees/import", { rows: [otherRow] }, gsHeaders);
  const badBody = await bad.json();
  // الاستيراد كله أو مفيش: صف واحد مرفوض = ٤٢٢ ومفيش أي كتابة.
  assert.equal(bad.status, 422, `صف بمشرف تاني لازم يترفض ٤٢٢: ${bad.status} ${JSON.stringify(badBody).slice(0, 200)}`);
  assert.ok((badBody.errors ?? []).some((row) => row.field === "supervisor_code"),
    `الخطأ لازم يقول supervisor_code: ${JSON.stringify(badBody).slice(0, 300)}`);

  const ownRow = { ...otherRow, name_ar: `مستورد جوّه ${n}`, mobile: mobileOf(), national_id: nationalOf(), supervisor_code: undefined };
  const good = await post("/v1/employees/import", { rows: [ownRow] }, gsHeaders);
  assert.equal(good.status, 201, `استيراد تحت إشرافه فشل: ${good.status} ${await good.clone().text()}`);
  const goodBody = await good.json();
  assert.equal(goodBody.imported, 1, `صف واحد اتخلق: ${JSON.stringify(goodBody).slice(0, 200)}`);

  const revoked = await put("/v1/roles/gs/permissions", { revoke: ["employees.edit", "employees.create"] }, headers);
  assert.equal(revoked.status, 200, `سحب مفاتيح المشرف فشل: ${revoked.status}`);
});

test("H-05: تغيير حالة موظف لـleft بعد قفل شهر ⇒ ٤٠٩ ومفيش أي أثر", async () => {
  const headers = await ops();
  const worker = await makePerson(null);
  const id = worker.employee.id;

  const count = (sqlText) => Number(JSON.parse(sql(sqlText))[0].results[0].c);
  const before = {
    employees: count("SELECT count(*) AS c FROM employees"),
    history: count(`SELECT count(*) AS c FROM employee_status_history WHERE employee_id = '${id}'`),
    audit: count(`SELECT count(*) AS c FROM audit_log WHERE entity_id = '${id}' AND action LIKE 'employee.status%'`),
  };

  // قفل الشهر بيتزرع مباشرة: مسار القفل له شروط جاهزية بتختلف حسب بيانات التشغيل الكامل،
  // واللي بنختبره هنا هو **الحارس** على تغيير الحالة، مش مسار القفل نفسه.
  sql("INSERT OR REPLACE INTO payroll_months (month, status, locked_at) VALUES ('2026-11', 'locked', '2026-12-01T00:00:00.000Z')");

  const blocked = await post(`/v1/employees/${id}/status`,
    { status: "left", reason: "اختبار الحارس", op_id: `op-h05-${tail()}` }, headers);
  assert.equal(blocked.status, 409, `تغيير الحالة في شهر مقفول لازم ٤٠٩: ${blocked.status} ${await blocked.clone().text()}`);

  // مفيش أي أثر: نفس الحالة، نفس left_at، نفس سجل الحالة، ومفيش سطر تدقيق.
  const row = JSON.parse(sql(
    `SELECT status, left_at FROM employees WHERE id = '${id}'`,
  ))[0].results[0];
  assert.equal(row.status, "active", `الحالة ما اتغيرتش: ${JSON.stringify(row)}`);
  assert.equal(row.left_at ?? null, null, `left_at لسه فاضي: ${JSON.stringify(row)}`);

  const after = {
    employees: count("SELECT count(*) AS c FROM employees"),
    history: count(`SELECT count(*) AS c FROM employee_status_history WHERE employee_id = '${id}'`),
    audit: count(`SELECT count(*) AS c FROM audit_log WHERE entity_id = '${id}' AND action LIKE 'employee.status%'`),
  };
  assert.deepEqual(after, before, `مفيش أي صف اتكتب: ${JSON.stringify({ before, after })}`);

  sql("DELETE FROM payroll_months WHERE month = '2026-11'");
});

test("H-04: ملف استيراد مختلط (صف سليم + صف بمشرف تاني) ⇒ ٤٢٢ ومفيش أي كتابة", async () => {
  const headers = await ops();
  const gs = await makePerson("gs");
  const stranger = await makePerson(null);
  const granted = await put("/v1/roles/gs/permissions", { grant: ["employees.create"] }, headers);
  assert.equal(granted.status, 200, `منح employees.create فشل: ${granted.status}`);

  const count = (sqlText) => Number(JSON.parse(sql(sqlText))[0].results[0].c);
  const snapshot = () => ({
    employees: count("SELECT count(*) AS c FROM employees"),
    reservations: count("SELECT count(*) AS c FROM employee_code_reservations"),
    history: count("SELECT count(*) AS c FROM employee_status_history"),
    imports: count("SELECT count(*) AS c FROM audit_log WHERE action = 'employee.import'"),
  });
  const before = snapshot();

  const n = tail();
  const good = {
    name_ar: `مستورد سليم ${n}`, mobile: mobileOf(), national_id: nationalOf(),
    job: "job-gs", shift: SHIFT, hired_at: "2026-12-01",
  };
  const bad = {
    name_ar: `مستورد بره ${n}`, mobile: mobileOf(), national_id: nationalOf(),
    job: "job-gs", shift: SHIFT, hired_at: "2026-12-01", supervisor_code: stranger.employee.code,
  };
  const mixed = await post("/v1/employees/import", { rows: [good, bad] }, { authorization: `Bearer ${gs.token}` });
  const mixedBody = await mixed.json();
  assert.equal(mixed.status, 422, `ملف مختلط لازم ٤٢٢: ${mixed.status} ${JSON.stringify(mixedBody).slice(0, 300)}`);
  assert.ok((mixedBody.errors ?? []).some((row) => row.field === "supervisor_code"),
    `الخطأ لازم يقول supervisor_code: ${JSON.stringify(mixedBody).slice(0, 300)}`);

  const after = snapshot();
  assert.deepEqual(after, before, `صفر كتابة بعد الملف المختلط: ${JSON.stringify({ before, after })}`);

  const revoked = await put("/v1/roles/gs/permissions", { revoke: ["employees.create"] }, headers);
  assert.equal(revoked.status, 200, `سحب employees.create فشل: ${revoked.status}`);
});
const GUARDED = [
  ["GET", "/v1/me/permissions"],
  ["GET", "/v1/me/notifications"],
  ["GET", "/v1/me/notifications/summary"],
  ["POST", `/v1/me/notifications/${"0".repeat(8)}/read`],
  ["POST", "/v1/me/push-tokens"],
  ["DELETE", "/v1/me/push-tokens"],
  ["POST", "/v1/auth/devices"],
  ["POST", `/v1/devices/${"0".repeat(8)}/approve`],
  ["POST", `/v1/devices/${"0".repeat(8)}/block`],
  ["POST", `/v1/users/${"0".repeat(8)}/reset-password`],
];

/** حساب بكلمة سر مؤقتة بدور معيّن، بيرجّع توكن الدخول الأول (قبل تغيير الكلمة). */
async function tempAccount(roleCode) {
  const headers = await ops();
  const n = tail();
  const employee = await (await post("/v1/employees", {
    name_ar: `موظف حارس ${roleCode} ${n}`,
    mobile: mobileOf(),
    national_id: nationalOf(),
    job_id: "job-gs",
    shift_id: SHIFT,
    hired_at: "2026-12-01",
  }, headers)).json();
  const mobile = mobileOf();
  const created = await post("/v1/users", {
    mobile, role_code: roleCode, password: PASSWORD, employee_id: employee.id,
  }, headers);
  assert.equal(created.status, 201, `إنشاء حساب ${roleCode} فشل: ${created.status} ${await created.clone().text()}`);
  const login = await post("/v1/auth/login", {
    mobile, password: PASSWORD, device_fingerprint: `device-temp-${roleCode}-${n}`,
  });
  assert.equal(login.status, 200, `دخول ${roleCode} فشل: ${login.status}`);
  const body = await login.json();
  assert.equal(body.must_change_password, true, `الحساب لازم يبدأ بكلمة سر مؤقتة (${roleCode})`);
  return { token: body.token, mobile, employeeId: employee.id, headers: { authorization: `Bearer ${body.token}` } };
}

test("C-02 (أ): الموظف على كلمة سر مؤقتة بيدخل ويشتغل عادي — الحارس على الإدارة بس", async () => {
  const account = await tempAccount("employee");
  // الموظف: كل مساراته شغالة (٢٠٠) رغم الكلمة المؤقتة.
  const permissions = await get("/v1/me/permissions", account.headers);
  assert.equal(permissions.status, 200, `me/permissions للموظف لازم ٢٠٠: ${permissions.status}`);
  const notifications = await get("/v1/me/notifications", account.headers);
  assert.equal(notifications.status, 200, `إشعارات الموظف لازم ٢٠٠: ${notifications.status}`);
  const summary = await get("/v1/me/notifications/summary", account.headers);
  assert.equal(summary.status, 200, `ملخص الإشعارات لازم ٢٠٠: ${summary.status}`);

  // يوم حضوره بيتقرا عادي.
  const day = await get(`/v1/attendance/day?employee_id=${account.employeeId}&date=${today()}`, account.headers);
  assert.equal(day.status, 200, `مسار الحضور مفتوح للموظف: ${day.status}`);

  // الخروج شغال.
  const logout = await post("/v1/auth/logout", {}, account.headers);
  assert.equal(logout.status, 200, `الخروج لازم ٢٠٠: ${logout.status}`);
});

test("C-02 (أ): حسابات الإدارة (ops وdeputy) على كلمة سر مؤقتة مقفولة عن المسارات المحمية", async () => {
  for (const role of ["ops", "deputy"]) {
    const account = await tempAccount(role);
    for (const [method, path] of GUARDED) {
      const body = method === "GET" ? undefined : { fingerprint: `device-guard-${role}`, name: "x" };
      const res = await call(method, path, body, account.headers);
      assert.equal(res.status, 403, `${role}: ${method} ${path} لازم ٤٠٣: ${res.status}`);
    }
    const logout = await post("/v1/auth/logout", {}, account.headers);
    assert.equal(logout.status, 200, `${role}: الخروج لازم ٢٠٠: ${logout.status}`);
  }
});

test("C-02 (أ): بعد تغيير كلمة السر حساب ops بيرجع يشتغل", async () => {
  const account = await tempAccount("ops");
  const blocked = await get("/v1/me/permissions", account.headers);
  assert.equal(blocked.status, 403, `قبل التغيير لازم ٤٠٣: ${blocked.status}`);

  const fresh = `Admin-Fixed-Password-${tail()}!`;
  const changed = await post("/v1/auth/password",
    { current_password: PASSWORD, new_password: fresh }, account.headers);
  assert.equal(changed.status, 200, `تغيير كلمة السر لازم ٢٠٠: ${changed.status} ${await changed.clone().text()}`);

  const login = await post("/v1/auth/login", {
    mobile: account.mobile, password: fresh, device_fingerprint: "device-admin-fixed-000001",
  });
  assert.equal(login.status, 200, `إعادة الدخول فشلت: ${login.status}`);
  const live = { authorization: `Bearer ${(await login.json()).token}` };
  const allowed = await get("/v1/me/permissions", live);
  assert.equal(allowed.status, 200, `بعد تغيير الكلمة لازم ٢٠٠: ${allowed.status}`);
});

/** الوقت الحالي بتوقيت القاهرة (شتوي +٢). */
const cairoNow = () => new Date(Date.now() + 2 * 3600 * 1000);
const hhmm = (date) => `${String(date.getUTCHours()).padStart(2, "0")}:${String(date.getUTCMinutes()).padStart(2, "0")}`;

test("C-02 (أ): الموظف على كلمة سر مؤقتة بيعمل بصمة حقيقية", async () => {
  const headers = await ops();
  const n = tail();
  // وردية بدأت قبل ٢٠ دقيقة (النافذة مفتوحة) + موقع، والموظف مربوط بيهم.
  const shift = await (await post("/v1/shifts", {
    name_ar: `وردية بصمة حارس ${n}`, start_time: hhmm(new Date(cairoNow().getTime() - 20 * 60 * 1000)), duration_min: 480,
  }, headers)).json();
  const lat = 31.05 + (Number(n) % 50) * 0.02;
  const lng = 29.75 + (Number(n) % 50) * 0.02;
  const site = await (await post("/v1/sites", {
    name_ar: `موقع بصمة حارس ${n}`, lat, lng,
  }, headers)).json();
  const attached = await put(`/v1/sites/${site.id}/shifts`, { shift_ids: [shift.id] }, headers);
  assert.equal(attached.status, 200, `ربط الوردية بالموقع فشل: ${attached.status}`);

  const employee = await (await post("/v1/employees", {
    name_ar: `موظف بصمة حارس ${n}`,
    mobile: mobileOf(),
    national_id: nationalOf(),
    job_id: "job-gs",
    shift_id: shift.id,
    site_id: site.id,
    hired_at: "2026-12-01",
  }, headers)).json();

  // حساب على كلمة سر مؤقتة (must_change = true) — زي أول دخول حقيقي.
  const accountMobile = mobileOf();
  const created = await post("/v1/users", {
    mobile: accountMobile, role_code: "employee", password: PASSWORD, employee_id: employee.id,
  }, headers);
  assert.equal(created.status, 201, `إنشاء الحساب فشل: ${created.status} ${await created.clone().text()}`);
  const login = await post("/v1/auth/login", {
    mobile: accountMobile, password: PASSWORD, device_fingerprint: `device-temp-checkin-${n}`,
  });
  assert.equal(login.status, 200, `الدخول فشل: ${login.status}`);
  const body = await login.json();
  assert.equal(body.must_change_password, true, "الحساب لازم يبدأ بكلمة سر مؤقتة");
  const temp = { authorization: `Bearer ${body.token}` };

  const checkIn = await post("/v1/attendance/check-in", {
    lat, lng, accuracy_m: 15, captured_at: new Date().toISOString().replace(/\.\d+Z$/, "Z"),
  }, temp);
  const checkInBody = await checkIn.clone().text();
  assert.equal(checkIn.status, 201, `البصمة بحساب مؤقت لازم ٢٠١: ${checkIn.status} ${checkInBody}`);

  // سجل حضور حقيقي في القاعدة، مش رد ٢٠٠ بس.
  const row = JSON.parse(sql(
    `SELECT status, check_in_at FROM attendance WHERE employee_id = '${employee.id}' AND work_date = '${today()}'`,
  ))[0].results;
  assert.equal(row.length, 1, `سطر حضور واحد في القاعدة: ${JSON.stringify(row)}`);
  assert.ok(row[0].check_in_at, `البصمة مسجّلة بوقتها: ${JSON.stringify(row[0])}`);
});
