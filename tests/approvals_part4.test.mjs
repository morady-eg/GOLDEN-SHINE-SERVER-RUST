/**
 * الجزء ٤ — بند ١ (تكملة): طلبات موافقة مدير التشغيل.
 * كل فعل حساس من المشرف بيروح طلب معلّق («جاري المراجعة») ومعرّف طلب؛
 * اعتماد ops وحده نهائي؛ ممنوع حد يعتمد طلبه؛ المرفوض يفضل مرفوض؛
 * ومفتاح التجاوز (`final.*`) بيخلي الفعل يتنفّذ مباشرة.
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const RUN = String(10 + Math.floor(Math.random() * 90));
const JOB = "11111111-1111-4111-8111-111111111111";
const SHIFT = "33333333-3333-4333-8333-333333333333";
const SITE_A = "22222222-2222-4222-8222-222222222222";

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const call = (method, path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method,
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
const post = (path, body, headers = {}) => call("POST", path, body, headers);
const get = (path, headers = {}) => call("GET", path, undefined, headers);
const patch = (path, body, headers = {}) => call("PATCH", path, body, headers);
const put = (path, body, headers = {}) => call("PUT", path, body, headers);

// كل دخول لمدير التشغيل ببصمة جهاز مختلفة: الجلسة النشطة واحدة،
// فنفس البصمة في اختبارين متوازيين بتلغي توكن التاني.
let opSeq = 0;
async function opsToken() {
  opSeq += 1;
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: `device-approvals-ops-${opSeq}`,
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status}`);
  return (await res.json()).token;
}
const ops = async () => ({ authorization: `Bearer ${await opsToken()}` });

async function makeEmployee(headers, suffix, extra = {}) {
  const res = await post("/v1/employees", {
    name_ar: `موظف موافقات ${suffix}`,
    mobile: `0100007${suffix}`,
    national_id: `2900101777${suffix}`,
    job_id: JOB,
    shift_id: SHIFT,
    hired_at: "2026-12-01",
    ...extra,
  }, headers);
  assert.equal(res.status, 201, `إنشاء الموظف ${suffix} فشل: ${res.status}`);
  return res.json();
}

/** مستخدم بدور معيّن، بيغيّر كلمة السر المؤقتة ويرجّع توكنه. */
async function makeUser(headers, suffix, roleCode, password, employeeId) {
  const created = await post("/v1/users", {
    mobile: `0100008${suffix}`,
    role_code: roleCode,
    password,
    employee_id: employeeId,
  }, headers);
  assert.equal(created.status, 201, `إنشاء مستخدم ${roleCode} فشل: ${created.status}`);
  const id = (await created.json()).user_id;
  const first = await post("/v1/auth/login", {
    mobile: `0100008${suffix}`, password, device_fingerprint: `device-approvals-${suffix}`,
  });
  assert.equal(first.status, 200, `دخول ${roleCode} فشل: ${first.status}`);
  const temp = (await first.json()).token;
  const final = `${password}x`;
  const rotated = await post("/v1/auth/password",
    { current_password: password, new_password: final }, { authorization: `Bearer ${temp}` });
  assert.equal(rotated.status, 200, `تغيير كلمة ${roleCode} فشل: ${rotated.status}`);
  const login = await post("/v1/auth/login", {
    mobile: `0100008${suffix}`, password: final, device_fingerprint: `device-approvals-${suffix}`,
  });
  assert.equal(login.status, 200, `دخول ${roleCode} بعد التغيير فشل: ${login.status}`);
  const fresh = (await login.json()).token;
  return { id, token: fresh, headers: { authorization: `Bearer ${fresh}` } };
}

/** مشرف عام + موظف تابع له، ومعاه `employees.edit` كمنح شخصي. */
async function supervisor(suffix) {
  const admin = await ops();
  const employee = await makeEmployee(admin, suffix);
  const user = await makeUser(admin, suffix, "gs", "Gs-Appr-2026!", employee.id);
  const granted = await put(`/v1/users/${user.id}/permissions`,
    { key: "employees.edit", effect: "grant" }, await ops());
  assert.equal(granted.status, 200,
    `منح employees.edit فشل: ${granted.status} ${await granted.text()} user=${user.id}`);
  const mine = await (await get("/v1/me/permissions", user.headers)).json();
  const finalKeys = mine.permissions.filter((key) => key.startsWith("final."));
  assert.deepEqual(finalKeys, [], `المشرف عنده مفاتيح تجاوز من غير منح: ${finalKeys}`);
  return { employee, user, headers: user.headers, permissions: mine.permissions };
}

test("بند ٤-١: تعديل موقع الموظف من المشرف بيروح طلب معلّق مش تنفيذ", async () => {
  const gsUser = await supervisor("6001");
  // H-04: المشرف بيعدّل موظفينه بس، فالموظف لازم يكون تحت إشرافه.
  const target = await makeEmployee(await ops(), "6002", { site_id: SITE_A, supervisor_id: gsUser.employee.id });

  const res = await patch(`/v1/employees/${target.id}`, { site_id: "" }, gsUser.headers);
  assert.equal(res.status, 202, `التعديل الحساس لازم ٢٠٢: ${res.status}`);
  const body = await res.json();
  assert.equal(body.status, "pending_approval", `الحالة: ${body.status}`);
  assert.equal(body.request_ids.length, 1, `عدد الطلبات: ${body.request_ids.length}`);

  // مفيش تغيير قبل الاعتماد.
  const profile = await (await get(`/v1/employees/${target.id}`, await ops())).json();
  assert.equal(profile.site_id, SITE_A, `الموقع اتغير قبل الاعتماد: ${profile.site_id}`);

  const mine = await (await get("/v1/approvals", gsUser.headers)).json();
  const request = mine.requests.find((row) => row.id === body.request_ids[0]);
  assert.ok(request, "الطلب مش ظاهر للمشرف اللي عمله");
  assert.equal(request.status, "pending");
  assert.equal(request.kind, "site_transfer");
  assert.equal(request.target_employee_id, target.id);

  const all = await (await get("/v1/approvals", await ops())).json();
  assert.ok(all.requests.some((row) => row.id === request.id), "مدير التشغيل لازم يشوف الطلب");
});

test("بند ٤-١: اعتماد ops بينفّذ مرة واحدة، والمشرف مايعتمدش طلبه", async () => {
  const gsUser = await supervisor("6011");
  const target = await makeEmployee(await ops(), "6012", { site_id: SITE_A, supervisor_id: gsUser.employee.id });

  const raw = await patch(`/v1/employees/${target.id}`, { site_id: "" }, gsUser.headers);
  const rawText = await raw.text();
  assert.equal(raw.status, 202, `طلب المشرف لازم ٢٠٢: ${raw.status} ${rawText}`);
  const requestId = JSON.parse(rawText).request_ids[0];

  const self = await post(`/v1/approvals/${requestId}/approve`, {}, gsUser.headers);
  assert.equal(self.status, 403, `المشرف مايعتمدش طلبه — لازم ٤٠٣: ${self.status}`);

  const approved = await post(`/v1/approvals/${requestId}/approve`, {}, await ops());
  assert.equal(approved.status, 200, `الاعتماد فشل: ${approved.status}`);
  const decided = await approved.json();
  assert.equal(decided.status, "approved");
  assert.equal(decided.applied, true, `applied: ${decided.applied}`);

  const profile = await (await get(`/v1/employees/${target.id}`, await ops())).json();
  assert.equal(profile.site_id, null, `الموقع لسه ${profile.site_id}`);

  const again = await post(`/v1/approvals/${requestId}/approve`, {}, await ops());
  assert.equal(again.status, 409, `اعتماد تاني لنفس الطلب لازم ٤٠٩: ${again.status}`);
  const rejected = await post(`/v1/approvals/${requestId}/reject`, {}, await ops());
  assert.equal(rejected.status, 409, `رفض طلب معتمد لازم ٤٠٩: ${rejected.status}`);
});

test("بند ٤-١: المرفوض يفضل مرفوض ومفيش تنفيذ", async () => {
  const gsUser = await supervisor("6021");
  const target = await makeEmployee(await ops(), "6022", { supervisor_id: gsUser.employee.id });

  const otherShift = await (await post("/v1/shifts",
    { name_ar: "وردية موافقات ٦٠٢٢", start_time: "20:00", duration_min: 480 }, await ops())).json();
  const raw = await patch(`/v1/employees/${target.id}`, { shift_id: otherShift.id }, gsUser.headers);
  const rawText = await raw.text();
  assert.equal(raw.status, 202, `طلب تغيير الوردية لازم ٢٠٢: ${raw.status} ${rawText}`);
  const requestId = JSON.parse(rawText).request_ids[0];

  const rejected = await post(`/v1/approvals/${requestId}/reject`, { reason: "مش دلوقتي" }, await ops());
  assert.equal(rejected.status, 200, `الرفض فشل: ${rejected.status}`);
  const decided = await rejected.json();
  assert.equal(decided.status, "rejected");
  assert.equal(decided.applied, false, `applied بعد الرفض: ${decided.applied}`);

  const profile = await (await get(`/v1/employees/${target.id}`, await ops())).json();
  assert.equal(profile.shift_id, SHIFT, `الوردية اتغيرت بعد الرفض: ${profile.shift_id}`);

  const approveAfter = await post(`/v1/approvals/${requestId}/approve`, {}, await ops());
  assert.equal(approveAfter.status, 409, `اعتماد طلب مرفوض لازم ٤٠٩: ${approveAfter.status}`);
});

test("بند ٤-١: مفتاح التجاوز — ops مباشرة، وحامله كمان", async () => {
  const target = await makeEmployee(await ops(), "6031");

  const direct = await patch(`/v1/employees/${target.id}`, { site_id: SITE_A }, await ops());
  assert.equal(direct.status, 200, `ops لازم ينفّذ مباشرة: ${direct.status}`);
  const directBody = await direct.json();
  assert.ok(directBody.changed.includes("site_id"), `تغييرات ops: ${directBody.changed}`);

  // نائب المدير بمفتاح `final.site_transfer` شخصي — بيتنفّذ مباشرة من غير طلب.
  const admin = await ops();
  const deputyEmployee = await makeEmployee(admin, "6032");
  const deputy = await makeUser(admin, "6032", "deputy", "Deputy-Appr-2026!", deputyEmployee.id);
  for (const key of ["employees.edit", "final.site_transfer"]) {
    const granted = await put(`/v1/users/${deputy.id}/permissions`, { key, effect: "grant" }, await ops());
    assert.equal(granted.status, 200, `منح ${key} فشل: ${granted.status} ${await granted.text()}`);
  }
  const deputyLogin = await post("/v1/auth/login", {
    mobile: "01000086032", password: "Deputy-Appr-2026!x", device_fingerprint: "device-approvals-6032",
  });
  assert.equal(deputyLogin.status, 200, `دخول النائب فشل: ${deputyLogin.status}`);
  const deputyHeaders = { authorization: `Bearer ${(await deputyLogin.json()).token}` };

  const viaDeputy = await patch(`/v1/employees/${target.id}`, { site_id: "" }, deputyHeaders);
  assert.equal(viaDeputy.status, 200, `حامل المفتاح لازم ينفّذ مباشرة: ${viaDeputy.status}`);
  const profile = await (await get(`/v1/employees/${target.id}`, await ops())).json();
  assert.equal(profile.site_id, null, `الموقع لسه ${profile.site_id}`);
});

test("بند ٤-١: مفيش خلط تعديلات في طلب واحد، والمشرف مايشوفش طلبات غيره", async () => {
  const first = await supervisor("6041");
  const second = await supervisor("6042");
  const target = await makeEmployee(await ops(), "6043", { supervisor_id: first.employee.id });

  const mixed = await patch(`/v1/employees/${target.id}`,
    { site_id: SITE_A, name_ar: "اسم جديد للموظف" }, first.headers);
  assert.equal(mixed.status, 422, `خلط التعديلات لازم ٤٢٢: ${mixed.status} ${await mixed.text()}`);

  const created = await patch(`/v1/employees/${target.id}`, { site_id: SITE_A }, first.headers);
  assert.equal(created.status, 202, `طلب المشرف الأول لازم ٢٠٢: ${created.status}`);
  const requestId = (await created.json()).request_ids[0];

  const otherList = await (await get("/v1/approvals", second.headers)).json();
  assert.ok(!otherList.requests.some((row) => row.id === requestId),
    "مشرف تاني شاف طلب مش بتاعه");

  const otherApprove = await post(`/v1/approvals/${requestId}/approve`, {}, second.headers);
  assert.equal(otherApprove.status, 403, `مشرف من غير مفتاح مايعتمدش — لازم ٤٠٣: ${otherApprove.status}`);
});

test("بند ٤-١: مفتاح التجاوز بيتفتح للمشرف العام — للدور وللشخص", async () => {
  const gsUser = await supervisor("6051");
  const target = await makeEmployee(await ops(), "6052", { supervisor_id: gsUser.employee.id });

  // ١) للدور كله: ops بيفتح final.expenses لدور gs (كان ٤٢٢ قبل ترحيل 0052).
  const granted = await put("/v1/roles/gs/permissions", { grant: ["final.expenses"] }, await ops());
  assert.equal(granted.status, 200, `فتح final.expenses لدور gs فشل: ${granted.status} ${await granted.text()}`);
  const mine = await (await get("/v1/me/permissions", gsUser.headers)).json();
  assert.ok(mine.permissions.includes("final.expenses"),
    `المشرف ما خدش المفتاح بعد فتحه للدور: ${mine.permissions.filter((k) => k.startsWith("final."))}`);

  // ٢) نفس المفتاح بالتنفيذ: final.site_transfer للدور، والمشرف بينقل مباشرة من غير طلب.
  const transfer = await put("/v1/roles/gs/permissions", { grant: ["final.site_transfer"] }, await ops());
  assert.equal(transfer.status, 200, `فتح final.site_transfer لدور gs فشل: ${transfer.status}`);
  const direct = await patch(`/v1/employees/${target.id}`, { site_id: SITE_A }, gsUser.headers);
  assert.equal(direct.status, 200, `المشرف حامل المفتاح لازم ينفّذ مباشرة: ${direct.status} ${await direct.text()}`);
  const profile = await (await get(`/v1/employees/${target.id}`, await ops())).json();
  assert.equal(profile.site_id, SITE_A, `الموقع ما اتغيرش: ${profile.site_id}`);

  // ٣) الحساس التاني زي ما هو: min_rank = 2، فالمشرف ماياخدش attendance.rules.edit.
  const other = await put("/v1/roles/gs/permissions", { grant: ["attendance.rules.edit"] }, await ops());
  assert.equal(other.status, 422, `مفتاح بحد رتبة ٢ لازم ٤٢٢ للمشرف: ${other.status}`);

  // رجوع الحالة زي ما كانت.
  const revoke = await put("/v1/roles/gs/permissions",
    { revoke: ["final.expenses", "final.site_transfer"] }, await ops());
  assert.equal(revoke.status, 200, `سحب المفاتيح فشل: ${revoke.status}`);
  const after = await (await get("/v1/me/permissions", gsUser.headers)).json();
  assert.ok(!after.permissions.some((key) => key.startsWith("final.")),
    `مفاتيح لسه موجودة بعد السحب: ${after.permissions.filter((k) => k.startsWith("final."))}`);
});

test("بند ٤-١: دور الموظف ما يقدرش يحمل أي مفتاح من الستة", async () => {
  const keys = [
    "final.expenses", "final.weekly_leave", "final.attendance_review",
    "final.extra_shifts", "final.work_time_change", "final.site_transfer",
  ];
  for (const key of keys) {
    const roleGrant = await put("/v1/roles/employee/permissions", { grant: [key] }, await ops());
    assert.equal(roleGrant.status, 422, `${key} لدور الموظف لازم ٤٢٢: ${roleGrant.status}`);
  }

  const staff = await makeUser(await ops(), "6061", "employee", "Emp-Final-2026!");
  const personGrant = await put(`/v1/users/${staff.id}/permissions`,
    { key: "final.expenses", effect: "grant" }, await ops());
  assert.equal(personGrant.status, 403, `منح ${"final.expenses"} لموظف لازم ٤٠٣: ${personGrant.status}`);
});

test("بند ٣٨: موظف واحد = حساب واحد، والربط بموظف مش موجود بيترفض", async () => {
  const headers = await ops();
  const employee = await makeEmployee(headers, `${RUN}38`);
  const base = { role_code: "gs", password: PASSWORD, employee_id: employee.id };

  const first = await post("/v1/users", { ...base, mobile: `010000838${RUN}`.slice(0, 15) }, headers);
  assert.equal(first.status, 201, `أول حساب للموظف لازم ينجح: ${first.status} ${await first.clone().text()}`);

  // نفس الموظف بحساب تاني ⇒ مرفوض (قيد فريد في القاعدة + فحص في المسار).
  const second = await post("/v1/users", { ...base, mobile: `010000839${RUN}`.slice(0, 15) }, headers);
  assert.equal(second.status, 409, `حساب تاني لنفس الموظف لازم ٤٠٩: ${second.status} ${await second.clone().text()}`);

  // موظف مش موجود ⇒ 422 برسالة واضحة، مش 500 ولا حساب يتيم.
  const ghost = await post("/v1/users",
    { ...base, mobile: `010000840${RUN}`.slice(0, 15), employee_id: "00000000-0000-0000-0000-000000000000" }, headers);
  assert.equal(ghost.status, 422, `ربط بموظف مش موجود لازم ٤٢٢: ${ghost.status} ${await ghost.clone().text()}`);

  // الحسابات الإدارية من غير موظف لسه مسموحة (القيد جزئي).
  const admin = await post("/v1/users",
    { mobile: `010000841${RUN}`.slice(0, 15), role_code: "gs", password: PASSWORD }, headers);
  assert.equal(admin.status, 201, `حساب من غير موظف لازم ينجح: ${admin.status} ${await admin.clone().text()}`);
});

test("بند ٣٨: حسابان متزامنان لنفس الموظف ⇒ واحد ٢٠١ والتاني ٤٠٩ (مش ٥٠٠)", async () => {
  const headers = await ops();
  const employee = await makeEmployee(headers, `${RUN}39`);
  const base = { role_code: "employee", password: PASSWORD, employee_id: employee.id };
  // موبايل صحيح الطول والبادىء (010 + ٧ أرقام + خانة تمييز) — «01» لوحدها بترفض ٤٢٢.
  const stamp = String(Date.now()).slice(-7);
  const attempt = (suffix) => post("/v1/users", { ...base, mobile: `010${stamp}${suffix}` }, headers);
  const results = await Promise.all([attempt("1"), attempt("2")]);
  const statuses = results.map((response) => response.status).sort();
  assert.deepEqual(statuses, [201, 409], `واحد بس ينجح والتاني ٤٠٩: ${statuses}`);
  const rejected = results.find((response) => response.status === 409);
  const body = await rejected.json();
  assert.equal(body.error.code, "conflict", `كود الرفض: ${JSON.stringify(body)}`);
});
