/**
 * بند ٦ + ٧ + ٨: تعديل الملف، حالة الموظف، والمرتب بتاريخ سريان.
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const JOB = "11111111-1111-4111-8111-111111111111";
const SHIFT = "33333333-3333-4333-8333-333333333333";
const SITE = "22222222-2222-4222-8222-222222222222";

const send = (method, path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method,
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const post = (path, body, headers = {}) => send("POST", path, body, headers);
const patch = (path, body, headers = {}) => send("PATCH", path, body, headers);

async function opsToken() {
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-edit-ops-0001",
  });
  assert.equal(res.status, 200, `دخول ops فشل: ${res.status}`);
  return (await res.json()).token;
}

async function makeEmployee(token, suffix, extra = {}) {
  const res = await post("/v1/employees", {
    name_ar: `موظف تعديل ${suffix}`,
    mobile: `0100000${suffix}`,
    national_id: `2900101123${suffix}`,
    job_id: JOB,
    shift_id: SHIFT,
    hired_at: "2026-12-01",
    ...extra,
  }, { authorization: `Bearer ${token}` });
  assert.equal(res.status, 201, `إنشاء ${suffix} فشل: ${res.status}`);
  return res.json();
}

test("بند ٦: تعديل بيغيّر القسم من الوظيفة ويسجل التغيير، والكود مرفوض", async () => {
  const token = await opsToken();
  const employee = await makeEmployee(token, "3001");

  const code = await patch(`/v1/employees/${employee.id}`, { code: "9999" },
    { authorization: `Bearer ${token}` });
  assert.equal(code.status, 422, `الكود لازم يترفض: ${code.status}`);

  const department = await patch(`/v1/employees/${employee.id}`, { department: "المالية" },
    { authorization: `Bearer ${token}` });
  assert.equal(department.status, 422, `القسم لازم يترفض: ${department.status}`);

  const update = await patch(`/v1/employees/${employee.id}`,
    { site_id: SITE, weekly_off_day: 5, name_ar: "موظف تعديل ٣٠٠١ المعدل" },
    { authorization: `Bearer ${token}` });
  assert.equal(update.status, 200, `التعديل فشل: ${update.status}`);
  const body = await update.json();
  assert.deepEqual(body.changed.sort(), ["name_ar", "site_id", "weekly_off_day"].sort());

  const profile = await (await fetch(`${BASE}/v1/employees/${employee.id}`,
    { headers: { authorization: `Bearer ${token}` } })).json();
  assert.equal(profile.site_id, SITE);
  assert.equal(profile.weekly_off_day, 5);
  assert.ok(!profile.missing_fields.includes("site"), "الموقع بقى موجود");
});

test("بند ٧: انتقالات الحالة المسموحة بس، ونفس العلامة مرتين 409", async () => {
  const token = await opsToken();
  const employee = await makeEmployee(token, "3002");
  const headers = { authorization: `Bearer ${token}` };

  const suspended = await post(`/v1/employees/${employee.id}/status`,
    { status: "suspended", reason: "إجازة", op_id: "op-status-3002-0001" }, headers);
  assert.equal(suspended.status, 200, `التعليق فشل: ${suspended.status}`);

  const duplicate = await post(`/v1/employees/${employee.id}/status`,
    { status: "suspended", reason: "إجازة", op_id: "op-status-3002-0001" }, headers);
  assert.equal(duplicate.status, 409, `نفس العلامة لازم 409: ${duplicate.status}`);

  const illegal = await post(`/v1/employees/${employee.id}/status`,
    { status: "left", op_id: "op-status-3002-0002" }, headers);
  assert.equal(illegal.status, 200, `التعليق ← منتهي مسموح: ${illegal.status}`);

  const terminal = await post(`/v1/employees/${employee.id}/status`,
    { status: "active", op_id: "op-status-3002-0003" }, headers);
  assert.equal(terminal.status, 409, `منتهي ما بيرجعش: ${terminal.status}`);
});

test("بند ٨: أول مرتب بيسري من أول الشهر الحالي، والتعديل من أول الشهر اللي بعده، والموظف ممنوع يعدّل", async () => {
  const token = await opsToken();
  const employee = await makeEmployee(token, "3003");
  const headers = { authorization: `Bearer ${token}` };

  const salary = await post(`/v1/employees/${employee.id}/salary`,
    { basic_piasters: 500000, extra_shift_price_piasters: 10000 }, headers);
  assert.equal(salary.status, 201, `إضافة المرتب فشلت: ${salary.status}`);
  const body = await salary.json();
  assert.match(body.effective_from, /^\d{4}-\d{2}-01$/, `تاريخ سريان غلط: ${body.effective_from}`);
  // قرار ٣٠ ديسمبر ٢٠٢٦: أول مرتب ساري من أول الشهر الحالي.
  // الشهر بتوقيت القاهرة (+٢ شتوي) — نفس توقيت السيرفر.
  const now = new Date(Date.now() + 2 * 60 * 60 * 1000);
  const currentMonth = `${now.getUTCFullYear()}-${String(now.getUTCMonth() + 1).padStart(2, "0")}-01`;
  assert.equal(body.effective_from, currentMonth, `أول مرتب لازم يبدأ من الشهر الحالي: ${body.effective_from}`);

  // التعديل بعد كده بيسري من أول الشهر اللي بعده، فتسجيل تاني بينجح بتاريخ مختلف.
  const again = await post(`/v1/employees/${employee.id}/salary`,
    { basic_piasters: 600000 }, headers);
  assert.equal(again.status, 201, `تعديل المرتب لازم ينجح بتاريخ سريان جديد: ${again.status}`);
  const changed = await again.json();
  assert.notEqual(changed.effective_from, body.effective_from, "تاريخ السريان لازم يتغيّر");
  assert.ok(changed.effective_from > body.effective_from, "التعديل بيسري من الشهر اللي بعده");

  // نفس تاريخ السريان تاني = 409.
  const duplicate = await post(`/v1/employees/${employee.id}/salary`,
    { basic_piasters: 700000 }, headers);
  assert.equal(duplicate.status, 409, `نفس تاريخ السريان لازم 409: ${duplicate.status}`);

  // الموظف نفسه: ممنوع يعدّل مرتبه حتى لو عنده الصلاحية.
  await post("/v1/users", {
    mobile: "01000003003", role_code: "employee", password: PASSWORD, employee_id: employee.id,
  }, headers);
  const employeeLogin = await post("/v1/auth/login", {
    mobile: "01000003003", password: PASSWORD, device_fingerprint: "device-edit-emp-0001",
  });
  assert.equal(employeeLogin.status, 200);
  const employeeToken = (await employeeLogin.json()).token;
  // تاريخ السريان من الجسم: مرفوض صراحةً (٤٢٢) مش متجاهَل بصمت.
  const dated = await post(`/v1/employees/${employee.id}/salary`,
    { basic_piasters: 800000, effective_from: "2026-12-01" }, headers);
  assert.equal(dated.status, 422, `effective_from في الجسم لازم ٤٢٢: ${dated.status}`);
  const datedBody = await dated.text();
  assert.match(datedBody, /تاريخ سريان المرتب بيتحدد من السيرفر/,
    `الرسالة توضح إن التاريخ من السيرفر: ${datedBody.slice(0, 200)}`);
  // نفس الرفض للاسم التاني للحقل.
  const datedAlt = await post(`/v1/employees/${employee.id}/salary`,
    { basic_piasters: 800000, effective_date: "2026-12-01" }, headers);
  assert.equal(datedAlt.status, 422, `effective_date في الجسم لازم ٤٢٢: ${datedAlt.status}`);
  assert.match(await datedAlt.text(), /تاريخ سريان المرتب بيتحدد من السيرفر/,
    "الرسالة واضحة كمان مع effective_date");

  const forbidden = await post(`/v1/employees/${employee.id}/salary`,
    { basic_piasters: 900000 }, { authorization: `Bearer ${employeeToken}` });
  assert.equal(forbidden.status, 403, `الموظف لازم يترفض: ${forbidden.status}`);
});

test("بند ٦: PATCH بيقدر يفضّي المشرف والموقع (NULL فعلي)", async () => {
  const token = await opsToken();
  const headers = { authorization: `Bearer ${token}` };
  const supervisor = await makeEmployee(token, "3010");
  const employee = await makeEmployee(token, "3011", { supervisor_id: supervisor.id, site_id: SITE });

  const before = await (await fetch(`${BASE}/v1/employees/${employee.id}`, { headers })).json();
  assert.equal(before.supervisor_id, supervisor.id);
  assert.equal(before.site_id, SITE);

  const cleared = await patch(`/v1/employees/${employee.id}`, { supervisor_id: "", site_id: "" }, headers);
  assert.equal(cleared.status, 200, `التفريغ فشل: ${cleared.status}`);

  const after = await (await fetch(`${BASE}/v1/employees/${employee.id}`, { headers })).json();
  assert.equal(after.supervisor_id, null, `المشرف لسه ${after.supervisor_id}`);
  assert.equal(after.site_id, null, `الموقع لسه ${after.site_id}`);
});

test("بند ١٤: تاريخ تعيين غلط في PATCH = 422 مش 500", async () => {
  const token = await opsToken();
  const created = await makeEmployee(token, "4010");
  const bad = await patch(`/v1/employees/${created.id}`, { hired_at: "2026-12-01T10:00X" }, { authorization: `Bearer ${token}` });
  assert.equal(bad.status, 422, `تاريخ غلط لازم ٤٢٢: ${bad.status}`);
  const fine = await patch(`/v1/employees/${created.id}`, { hired_at: "2026-12-02T10:00:00Z" }, { authorization: `Bearer ${token}` });
  assert.equal(fine.status, 200, `تاريخ ووقت كامل لازم يعدي: ${fine.status}`);
});

test("بند ١٥: تاريخ بمسافة في PATCH = 422", async () => {
  const token = await opsToken();
  const created = await makeEmployee(token, "4011");
  const bad = await patch(`/v1/employees/${created.id}`, { hired_at: " 2026-12-01" }, { authorization: `Bearer ${token}` });
  assert.equal(bad.status, 422, `تاريخ بمسافة لازم ٤٢٢: ${bad.status}`);
});
