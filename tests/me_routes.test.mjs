/**
 * مسارات «حسابي» (طلب محمد، ٢ يناير ٢٠٢٧):
 * `GET /v1/me`, `/v1/me/devices`, `/v1/me/file`, `/v1/me/photo`, `/v1/me/objections`.
 *
 * القاعدة اللي كل اختبار هنا بيحرسها: كل مسار بيرجّع **صاحب الحساب بس**،
 * ومن غير أي بيانات مالية، والملف من نفس معالج `/v1/employees/:id`.
 */
import test from "node:test";
import assert from "node:assert/strict";
import { bootstrapAndRotate } from "./support.mjs";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const RUN = String(10 + Math.floor(Math.random() * 90));
const PNG =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

const __clientIp = () =>
  `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const call = (method, path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method,
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
const post = (path, body, headers = {}) => call("POST", path, body, headers);
const get = (path, headers = {}) => call("GET", path, undefined, headers);
const put = (path, body, headers = {}) => call("PUT", path, body, headers);

let OPS = null;
let SHIFT = null;
let SEQ = 700;

async function ops() {
  if (OPS) return { authorization: `Bearer ${OPS}` };
  await bootstrapAndRotate("01000000001");
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-me-ops-000000",
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status}`);
  OPS = (await res.json()).token;
  if (!SHIFT) {
    const shift = await post("/v1/shifts", {
      name_ar: `وردية حسابي ${RUN}`, start_time: "08:00", duration_min: 480,
    }, await ops());
    const body = await shift.json();
    assert.equal(shift.status, 201, `إنشاء الوردية فشل: ${shift.status} ${JSON.stringify(body)}`);
    SHIFT = body.id;
  }
  return { authorization: `Bearer ${OPS}` };
}

const mobileOf = () => `010${String(70_000_000 + SEQ).slice(-8)}`;
const nationalOf = () => `29001${String(500_000_000 + SEQ).slice(-9)}`;

/** موظف + حساب بدور معيّن، مع تدوير كلمة السر المؤقتة. */
async function makePerson(role) {
  const headers = await ops();
  const n = SEQ++;
  const mobile = mobileOf();
  const created = await post("/v1/employees", {
    name_ar: `موظف حسابي ${n}`,
    mobile,
    national_id: nationalOf(),
    job_id: "job-gs",
    shift_id: SHIFT,
    hired_at: "2026-12-01",
  }, headers);
  const employee = await created.json();
  assert.equal(created.status, 201, `إنشاء الموظف فشل: ${created.status} ${JSON.stringify(employee)}`);
  const accountMobile = mobileOf();
  const user = await post("/v1/users", {
    mobile: accountMobile, role_code: role, password: PASSWORD, employee_id: employee.id,
  }, headers);
  assert.equal(user.status, 201, `إنشاء الحساب فشل: ${user.status} ${await user.clone().text()}`);
  const first = await post("/v1/auth/login", {
    mobile: accountMobile, password: PASSWORD, device_fingerprint: `device-me-${n}-${RUN}000`,
  });
  assert.equal(first.status, 200, `دخول الحساب فشل: ${first.status}`);
  const temp = (await first.json()).token;
  const final = `Me-Routes-${n}!`;
  const rotated = await post("/v1/auth/password",
    { current_password: PASSWORD, new_password: final }, { authorization: `Bearer ${temp}` });
  assert.equal(rotated.status, 200, `تدوير كلمة السر فشل: ${rotated.status}`);
  const login = await post("/v1/auth/login", {
    mobile: accountMobile, password: final, device_fingerprint: `device-me-${n}-${RUN}000`,
  });
  assert.equal(login.status, 200, `إعادة الدخول فشلت: ${login.status}`);
  return {
    employee,
    token: (await login.json()).token,
    mobile: accountMobile,
    deviceFingerprint: `device-me-${n}-${RUN}000`,
  };
}

async function setSalary(employeeId, basic) {
  const res = await post(`/v1/employees/${employeeId}/salary`, { basic_piasters: basic }, await ops());
  assert.equal(res.status, 201, `تسجيل المرتب فشل: ${res.status} ${await res.clone().text()}`);
}

test("‏/v1/me: الحساب وملفه ومفاتيحه في نداء واحد، ومن غير بيانات مالية", async () => {
  const worker = await makePerson("employee");
  const headers = { authorization: `Bearer ${worker.token}` };

  const res = await get("/v1/me", headers);
  assert.equal(res.status, 200, `‏/v1/me لازم ٢٠٠: ${res.status} ${await res.clone().text()}`);
  const body = await res.json();

  assert.equal(body.user.employee_id, worker.employee.id, "الحساب مربوط بملف الموظف الصح");
  assert.equal(body.user.role, "employee", "الدور صح");
  assert.equal(body.user.mobile, worker.mobile, "الموبايل بيرجع لصاحبه");
  assert.equal(body.must_change_password, false, "كلمة السر اتغيرت خلاص");
  assert.ok(Array.isArray(body.permissions) && body.permissions.length > 0, "المفاتيح موجودة");
  assert.ok(body.permissions.includes("objections.view"), "مفتاح عرض الاعتراضات موجود للموظف");

  assert.equal(body.employee.id, worker.employee.id, "الملف بتاع صاحب الحساب");
  assert.equal(body.employee.national_id?.length, 14, "الرقم القومي كامل لصاحبه");
  assert.ok(!("salary" in body.employee), "مفيش أي بيانات مالية في الرد");
});

test("‏/v1/me و/v1/me/file: من غير توكن ٤٠١، وحساب من غير ملف ٤٠٣ على file", async () => {
  const anonymous = await get("/v1/me");
  assert.equal(anonymous.status, 401, `‏/v1/me من غير توكن لازم ٤٠١: ${anonymous.status}`);
  const anonymousFile = await get("/v1/me/file");
  assert.equal(anonymousFile.status, 401, `‏/v1/me/file من غير توكن لازم ٤٠١: ${anonymousFile.status}`);

  // حساب مدير التشغيل مالوش ملف موظف: النداء العام ينفع، والملف ٤٠٣ مفهومة.
  const headers = await ops();
  const me = await get("/v1/me", headers);
  assert.equal(me.status, 200, `‏/v1/me لمدير التشغيل لازم ٢٠٠: ${me.status}`);
  assert.equal((await me.json()).employee, null, "حساب من غير ملف موظف: employee = null");

  const file = await get("/v1/me/file", headers);
  assert.equal(file.status, 403, `‏/v1/me/file لحساب من غير ملف لازم ٤٠٣: ${file.status}`);
});

test("‏/v1/me/file: ملفي أنا بس", async () => {
  const first = await makePerson("employee");
  const second = await makePerson("employee");

  const mine = await get("/v1/me/file", { authorization: `Bearer ${first.token}` });
  assert.equal(mine.status, 200, `‏/v1/me/file لازم ٢٠٠: ${mine.status} ${await mine.clone().text()}`);
  const body = await mine.json();
  assert.equal(body.id, first.employee.id, "الرد فيه ملفي أنا");
  assert.equal(body.mobile, first.mobile, "موبايلي أنا");
  assert.ok(!("salary" in body), "مفيش مرتب في ملفي");

  const other = await get("/v1/me/file", { authorization: `Bearer ${second.token}` });
  assert.equal(other.status, 200, `ملف الموظف التاني لنفسه لازم ٢٠٠: ${other.status}`);
  assert.equal((await other.json()).id, second.employee.id, "كل واحد بيشوف ملفه هو");
});

test("‏/v1/me/devices: أجهزتي أنا بس", async () => {
  const first = await makePerson("employee");
  const second = await makePerson("employee");

  const mine = await get("/v1/me/devices", { authorization: `Bearer ${first.token}` });
  assert.equal(mine.status, 200, `‏/v1/me/devices لازم ٢٠٠: ${mine.status}`);
  const devices = (await mine.json()).devices;
  assert.ok(Array.isArray(devices) && devices.length >= 1, "الحساب داخل من جهاز، لازم يظهر");
  assert.equal(devices[0].approved, true, "الجهاز اللي دخل منه معتمد");
  assert.equal(devices[0].blocked, false, "والجهاز مش محظور");

  const theirs = (await (await get("/v1/me/devices", { authorization: `Bearer ${second.token}` })).json()).devices;
  const mineIds = new Set(devices.map((row) => row.id));
  assert.ok(theirs.length >= 1, "التاني كمان عنده جهاز");
  for (const row of theirs) {
    assert.ok(!mineIds.has(row.id), "قائمة الأجهزة مابتخلطش حسابين");
  }
});

test("‏/v1/me/photo: بايتات صورتي، ومفيش صورة لحد تاني", async () => {
  const worker = await makePerson("employee");
  const other = await makePerson("employee");
  const headers = { authorization: `Bearer ${worker.token}` };

  const before = await get("/v1/me/photo", headers);
  assert.equal(before.status, 404, `من غير صورة لازم ٤٠٤: ${before.status}`);

  const uploaded = await put(`/v1/employees/${worker.employee.id}/photo`,
    { mime_type: "image/png", data: PNG }, await ops());
  assert.equal(uploaded.status, 200, `رفع الصورة فشل: ${uploaded.status} ${await uploaded.clone().text()}`);

  const mine = await get("/v1/me/photo", headers);
  assert.equal(mine.status, 200, `صورتي لازم ٢٠٠: ${mine.status}`);
  assert.equal(mine.headers.get("content-type"), "image/png", "نوع الصورة زي ما اتخزنت");
  const bytes = Buffer.from(await mine.arrayBuffer());
  assert.equal(bytes.toString("base64"), PNG, "البايتات هي هي اللي اترفعت");
  assert.ok(mine.headers.get("etag"), "البصمة في etag");

  // موظف تاني مالوش صورة، فبيرجع ٤٠٤ — مفيش صورة حد بتتسرّب.
  const foreign = await get("/v1/me/photo", { authorization: `Bearer ${other.token}` });
  assert.equal(foreign.status, 404, `صورة موظف تاني ماتوصلش: ${foreign.status}`);
});

test("‏/v1/me/objections: اعتراضاتي أنا بس", async () => {
  const worker = await makePerson("employee");
  const other = await makePerson("employee");
  await setSalary(worker.employee.id, 600000);
  await setSalary(other.employee.id, 600000);
  const headers = await ops();
  const emp = { authorization: `Bearer ${worker.token}` };

  const expense = await (await post("/v1/expenses", { amount_piasters: 9000 }, emp)).json();
  const approved = await post(`/v1/expenses/${expense.id}/approve`, {}, headers);
  assert.equal(approved.status, 200, `اعتماد المصروف فشل: ${approved.status} ${await approved.clone().text()}`);
  const created = await post("/v1/objections",
    { target_type: "expense", target_id: expense.id, text: "المبلغ غلط" }, emp);
  assert.equal(created.status, 201, `الاعتراض فشل: ${created.status} ${await created.clone().text()}`);

  const mine = await get("/v1/me/objections", emp);
  assert.equal(mine.status, 200, `‏/v1/me/objections لازم ٢٠٠: ${mine.status} ${await mine.clone().text()}`);
  const rows = (await mine.json()).objections;
  assert.equal(rows.length, 1, "اعتراض واحد بس لصاحبه");
  assert.equal(rows[0].employee_id, worker.employee.id, "الاعتراض بتاع صاحب الحساب");

  const theirs = await get("/v1/me/objections", { authorization: `Bearer ${other.token}` });
  assert.equal(theirs.status, 200, `قائمة التاني لازم ٢٠٠: ${theirs.status}`);
  assert.equal((await theirs.json()).objections.length, 0, "مفيش اعتراضات حد تاني");
});
