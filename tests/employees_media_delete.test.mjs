/**
 * بند ٩ + ١٠ + ١١ + ١٢: الصورة، بطاقة الرقم القومي، المواقع/الوظائف/الورديات،
 * وحذف الموظف نهائيًا (والكود يفضل محجوز).
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const JOB = "11111111-1111-4111-8111-111111111111";
const SHIFT = "33333333-3333-4333-8333-333333333333";
const SITE = "22222222-2222-4222-8222-222222222222";

// صورة PNG صغيرة حقيقية (١×١).
const PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

const send = (method, path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method,
    headers: { "content-type": "application/json", ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });

async function opsToken() {
  const res = await send("POST", "/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-media-ops-0001",
  });
  assert.equal(res.status, 200, `دخول ops فشل: ${res.status}`);
  return (await res.json()).token;
}

async function makeEmployee(token, suffix) {
  const res = await send("POST", "/v1/employees", {
    name_ar: `موظف وسائط ${suffix}`,
    mobile: `0100000${suffix}`,
    national_id: `2900101123${suffix}`,
    job_id: JOB,
    shift_id: SHIFT,
    hired_at: "2026-12-01",
  }, { authorization: `Bearer ${token}` });
  assert.equal(res.status, 201, `إنشاء ${suffix} فشل: ${res.status}`);
  return res.json();
}

test("بند ٩: صورة الموظف — نوع غلط مرفوض، والصورة بتتخزن وتتستبدل", async () => {
  const token = await opsToken();
  const employee = await makeEmployee(token, "4001");
  const headers = { authorization: `Bearer ${token}` };

  const wrongType = await send("PUT", `/v1/employees/${employee.id}/photo`,
    { mime_type: "image/jpeg", data: PNG }, headers);
  assert.equal(wrongType.status, 422, `نوع مش مطابق لازم 422: ${wrongType.status}`);

  const ok = await send("PUT", `/v1/employees/${employee.id}/photo`,
    { mime_type: "image/png", data: PNG }, headers);
  assert.equal(ok.status, 200, `الرفع فشل: ${ok.status}`);

  const profile = await (await fetch(`${BASE}/v1/employees/${employee.id}`,
    { headers })).json();
  assert.equal(profile.photo, true, "الصورة لازم تبقى موجودة");
  assert.ok(!profile.missing_fields.includes("photo"), "الصورة مش ناقصة");
});

test("بند ١٠: بطاقة الرقم القومي — وجه وضهر، والمشرف العام ممنوع", async () => {
  const token = await opsToken();
  const employee = await makeEmployee(token, "4002");
  const headers = { authorization: `Bearer ${token}` };

  for (const side of ["front", "back"]) {
    const res = await send("PUT", `/v1/employees/${employee.id}/id-cards/${side}`,
      { mime_type: "image/png", data: PNG }, headers);
    assert.equal(res.status, 200, `رفع ${side} فشل: ${res.status}`);
  }
  const badSide = await send("PUT", `/v1/employees/${employee.id}/id-cards/side`,
    { mime_type: "image/png", data: PNG }, headers);
  assert.equal(badSide.status, 404, `وجه غير معروف لازم 404: ${badSide.status}`);

  // المشرف العام ممنوع من البطاقة.
  await send("POST", "/v1/users", { mobile: "01000004002", role_code: "gs", password: PASSWORD }, headers);
  const gsLogin = await send("POST", "/v1/auth/login", {
    mobile: "01000004002", password: PASSWORD, device_fingerprint: "device-media-gs-0001",
  });
  const gsToken = (await gsLogin.json()).token;
  const forbidden = await send("PUT", `/v1/employees/${employee.id}/id-cards/front`,
    { mime_type: "image/png", data: PNG }, { authorization: `Bearer ${gsToken}` });
  assert.equal(forbidden.status, 403, `gs ممنوع من البطاقة: ${forbidden.status}`);
});

test("بند ١١: وظيفة وموقع ووردية جديدة، وإغلاق الموقع بيسيب الموظف بدون موقع", async () => {
  const token = await opsToken();
  const headers = { authorization: `Bearer ${token}` };

  const job = await send("POST", "/v1/job-titles",
    { name_ar: `مسمى ${Date.now()}`, department: "التشغيل" }, headers);
  assert.equal(job.status, 201, `الوظيفة فشلت: ${job.status}`);

  const shift = await send("POST", "/v1/shifts",
    { name_ar: `وردية ${Date.now()}`, start_time: "09:00", duration_min: 480 }, headers);
  assert.equal(shift.status, 201, `الوردية فشلت: ${shift.status}`);

  const site = await send("POST", "/v1/sites",
    { name_ar: `موقع ${Date.now()}`, lat: 31.2, lng: 29.9, radius_m: 200 }, headers);
  assert.equal(site.status, 201, `الموقع فشل: ${site.status}`);
  const siteId = (await site.json()).id;

  const employee = await makeEmployee(token, "4003");
  const patched = await send("PATCH", `/v1/employees/${employee.id}`, { site_id: siteId }, headers);
  assert.equal(patched.status, 200, `ربط الموقع فشل: ${patched.status}`);

  const closed = await send("POST", `/v1/sites/${siteId}/close`, { reason: "نقل" }, headers);
  assert.equal(closed.status, 200, `الإغلاق فشل: ${closed.status}`);

  const profile = await (await fetch(`${BASE}/v1/employees/${employee.id}`, { headers })).json();
  assert.equal(profile.site_id, null, "الموظف بقى بدون موقع");

  const again = await send("POST", `/v1/sites/${siteId}/close`, {}, headers);
  assert.equal(again.status, 409, `إغلاق تاني لازم 409: ${again.status}`);
});

test("بند ١٢: حذف الموظف بيشيل كل حاجة، والكود يفضل محجوز", async () => {
  const token = await opsToken();
  const headers = { authorization: `Bearer ${token}` };
  const employee = await makeEmployee(token, "4004");

  await send("POST", `/v1/employees/${employee.id}/salary`, { basic_piasters: 400000 }, headers);
  await send("PUT", `/v1/employees/${employee.id}/photo`, { mime_type: "image/png", data: PNG }, headers);
  await send("POST", "/v1/users", {
    mobile: "01000004004", role_code: "employee", password: PASSWORD, employee_id: employee.id,
  }, headers);

  const deleted = await send("DELETE", `/v1/employees/${employee.id}`, undefined, headers);
  assert.equal(deleted.status, 200, `الحذف فشل: ${deleted.status}`);

  const gone = await fetch(`${BASE}/v1/employees/${employee.id}`, { headers });
  assert.equal(gone.status, 404, `الموظف لازم يختفي: ${gone.status}`);

  // الكود ما بيرجعش: موظف جديد بياخد كود مختلف.
  const next = await makeEmployee(token, "4005");
  assert.notEqual(next.code, employee.code, "الكود القديم اترجع تاني");
});

test("بند ١٢: حساب الموظف بيتقفل ومش بيدخل بعد الحذف", async () => {
  const token = await opsToken();
  const headers = { authorization: `Bearer ${token}` };
  const employee = await makeEmployee(token, "4006");
  await send("POST", "/v1/users", {
    mobile: "01000004006", role_code: "employee", password: PASSWORD, employee_id: employee.id,
  }, headers);
  const before = await send("POST", "/v1/auth/login", {
    mobile: "01000004006", password: PASSWORD, device_fingerprint: "device-media-emp-0001",
  });
  assert.equal(before.status, 200, `دخول قبل الحذف فشل: ${before.status}`);

  await send("DELETE", `/v1/employees/${employee.id}`, undefined, headers);
  const after = await send("POST", "/v1/auth/login", {
    mobile: "01000004006", password: PASSWORD, device_fingerprint: "device-media-emp-0002",
  });
  assert.equal(after.status, 401, `بعد الحذف ممنوع يدخل: ${after.status}`);
});
