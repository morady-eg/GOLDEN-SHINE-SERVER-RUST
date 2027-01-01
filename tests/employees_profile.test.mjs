/**
 * بند ٤ + بند ٥: إنشاء الموظف في معاملة واحدة، وقراءة الملف بفلترة الصلاحيات.
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const JOB = "11111111-1111-4111-8111-111111111111";
const SHIFT = "33333333-3333-4333-8333-333333333333";
const SITE = "22222222-2222-4222-8222-222222222222";

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: JSON.stringify(body),
  });
const get = (path, headers = {}) => fetch(`${BASE}${path}`, { headers });

async function login(mobile, fingerprint) {
  const res = await post("/v1/auth/login", { mobile, password: PASSWORD, device_fingerprint: fingerprint });
  assert.equal(res.status, 200, `دخول ${mobile} فشل: ${res.status}`);
  return (await res.json()).token;
}

const opsToken = () => login("01000000001", "device-profile-ops-001");

const employeeBody = (suffix, extra = {}) => ({
  name_ar: `موظف ملف ${suffix}`,
  mobile: `0100000${suffix}`,
  national_id: `2900101123${suffix}`,
  job_id: JOB,
  shift_id: SHIFT,
  hired_at: "2026-12-01",
  ...extra,
});

test("بند ٤: قسم من العميل 422، ووظيفة مش موجودة 422، ومن غير صلاحية 403", async () => {
  const token = await opsToken();

  const withDepartment = await post("/v1/employees", employeeBody("2001", { department: "المالية" }),
    { authorization: `Bearer ${token}` });
  assert.equal(withDepartment.status, 422, `قسم من العميل لازم 422: ${withDepartment.status}`);

  const badJob = await post("/v1/employees", { ...employeeBody("2002"), job_id: "no-such-job" },
    { authorization: `Bearer ${token}` });
  assert.equal(badJob.status, 422, `وظيفة مش موجودة لازم 422: ${badJob.status}`);

  const anonymous = await post("/v1/employees", employeeBody("2003"));
  assert.equal(anonymous.status, 401, `من غير توكن لازم 401: ${anonymous.status}`);
});

test("بند ٥: ops بيشوف كل حاجة، وmissing_fields بتتحسب", async () => {
  const token = await opsToken();
  const created = await post("/v1/employees", employeeBody("2004", { site_id: SITE }),
    { authorization: `Bearer ${token}` });
  assert.equal(created.status, 201, `الإنشاء فشل: ${created.status}`);
  const employee = await created.json();

  const profile = await get(`/v1/employees/${employee.id}`, { authorization: `Bearer ${token}` });
  assert.equal(profile.status, 200, `القراءة فشلت: ${profile.status}`);
  const body = await profile.json();
  assert.equal(body.code, employee.code);
  assert.equal(body.mobile, "01000002004", "ops لازم يشوف الموبايل مفكوك");
  assert.equal(body.national_id, "29001011232004", "ops لازم يشوف الرقم القومي مفكوك");
  assert.ok(body.missing_fields.includes("photo"), "الصورة ناقصة");
  assert.ok(body.missing_fields.includes("salary"), "المرتب ناقص");
  assert.ok(!body.missing_fields.includes("site"), "الموقع موجود");
  assert.equal(body.salary, undefined, "مفيش مرتب متسجل");
});

test("بند ٥: الموظف بيشوف ملفه بس ومن غير مرتب، وموظف تاني 403", async () => {
  const token = await opsToken();
  const first = await (await post("/v1/employees", employeeBody("2005"), { authorization: `Bearer ${token}` })).json();
  const second = await (await post("/v1/employees", employeeBody("2006"), { authorization: `Bearer ${token}` })).json();

  const userRes = await post("/v1/users", {
    mobile: "01000002005", role_code: "employee", password: PASSWORD, employee_id: first.id,
  }, { authorization: `Bearer ${token}` });
  assert.equal(userRes.status, 201, `إنشاء حساب الموظف فشل: ${userRes.status}`);

  // الحساب الجديد بيبدأ بكلمة سر مؤقتة، فلازم يغيّرها قبل أي شغل.
  const firstLogin = await post("/v1/auth/login", {
    mobile: "01000002005", password: PASSWORD, device_fingerprint: "device-profile-emp-000",
  });
  const tempToken = (await firstLogin.json()).token;
  const rotated = await post("/v1/auth/password",
    { current_password: PASSWORD, new_password: "Employee-Pass-2" },
    { authorization: `Bearer ${tempToken}` });
  assert.equal(rotated.status, 200, `تغيير كلمة الموظف فشل: ${rotated.status}`);
  const employeeToken = await (async () => {
    const res = await post("/v1/auth/login", {
      mobile: "01000002005", password: "Employee-Pass-2", device_fingerprint: "device-profile-emp-001",
    });
    assert.equal(res.status, 200, `دخول الموظف بعد التغيير فشل: ${res.status}`);
    return (await res.json()).token;
  })();

  const own = await get(`/v1/employees/${first.id}`, { authorization: `Bearer ${employeeToken}` });
  assert.equal(own.status, 200, `الموظف لازم يشوف ملفه: ${own.status}`);
  const ownBody = await own.json();
  assert.equal(ownBody.mobile, "01000002005");
  assert.equal(ownBody.salary, undefined, "الموظف مش بيشوف المرتب");

  const other = await get(`/v1/employees/${second.id}`, { authorization: `Bearer ${employeeToken}` });
  assert.equal(other.status, 403, `موظف تاني لازم 403: ${other.status}`);
});

test("بند ٥: المشرف العام بيشوف تابعيه بس، وغير التابع 403", async () => {
  const token = await opsToken();
  const headers = { authorization: `Bearer ${token}` };
  // بند ٥٦: الإشراف بيتطلب وظيفة بتسمح بالإشراف — المشرف هنا بوظيفة «مشرف عام».
  const supervisor = await (await post("/v1/employees", employeeBody("2010", { job_id: "job-gs" }), headers)).json();
  const subordinate = await (await post("/v1/employees", employeeBody("2011", { supervisor_id: supervisor.id }), headers)).json();
  const stranger = await (await post("/v1/employees", employeeBody("2012"), headers)).json();

  await post("/v1/users", {
    mobile: "01000002010", role_code: "gs", password: PASSWORD, employee_id: supervisor.id,
  }, headers);
  const gsLogin = await post("/v1/auth/login", {
    mobile: "01000002010", password: PASSWORD, device_fingerprint: "device-gs-scope-0001",
  });
  assert.equal(gsLogin.status, 200, `دخول gs فشل: ${gsLogin.status}`);
  const tempToken = (await gsLogin.json()).token;
  const rotated = await post("/v1/auth/password",
    { current_password: PASSWORD, new_password: "Gs-Pass-2026!" }, { authorization: `Bearer ${tempToken}` });
  assert.equal(rotated.status, 200, `تغيير كلمة gs فشل: ${rotated.status}`);
  const gsToken = (await (await post("/v1/auth/login", {
    mobile: "01000002010", password: "Gs-Pass-2026!", device_fingerprint: "device-gs-scope-0001",
  })).json()).token;

  const own = await get(`/v1/employees/${subordinate.id}`, { authorization: `Bearer ${gsToken}` });
  assert.equal(own.status, 200, `gs لازم يشوف تابعه: ${own.status}`);
  const ownBody = await own.json();
  assert.equal(ownBody.mobile, undefined, "gs ممنوع يشوف الموبايل");
  assert.equal(ownBody.national_id, undefined, "gs ممنوع يشوف الرقم القومي");

  const other = await get(`/v1/employees/${stranger.id}`, { authorization: `Bearer ${gsToken}` });
  assert.equal(other.status, 403, `غير التابع لازم 403: ${other.status}`);
});
