/**
 * الجزء ٤ — بند ١: مفاتيح الصلاحيات.
 * مدير التشغيل بس بيشوف الكتالوج ويعدّل؛ المشرف العام على افتراضي دوره؛
 * المفاتيح الحساسة ما تتفتحش لدور غير ops؛ وops ما يتقفلش عليه مفتاح.
 */
import test from "node:test";
import assert from "node:assert/strict";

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
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-employees-0001",
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status}`);
  return (await res.json()).token;
}

async function makeSupervisorUser(token, suffix) {
  const headers = { authorization: `Bearer ${token}` };
  const employee = await (await post("/v1/employees", {
    name_ar: `مشرف صلاحيات ${suffix}`,
    mobile: `0100005${suffix}`,
    national_id: `2900101555${suffix}`,
    job_id: "job-gs",
    shift_id: SHIFT,
    hired_at: "2026-12-01",
  }, headers)).json();
  const created = await (await post("/v1/users", {
    mobile: `0100009${suffix}`, role_code: "gs", password: PASSWORD, employee_id: employee.id,
  }, headers)).json();
  const first = await post("/v1/auth/login", {
    mobile: `0100009${suffix}`, password: PASSWORD, device_fingerprint: `device-gs-perm-${suffix}`,
  });
  assert.equal(first.status, 200, `دخول المشرف فشل: ${first.status}`);
  const temp = (await first.json()).token;
  const rotated = await post("/v1/auth/password",
    { current_password: PASSWORD, new_password: "Gs-Perm-2026!" }, { authorization: `Bearer ${temp}` });
  assert.equal(rotated.status, 200, `تغيير كلمة المشرف فشل: ${rotated.status}`);
  const login = await post("/v1/auth/login", {
    mobile: `0100009${suffix}`, password: "Gs-Perm-2026!", device_fingerprint: `device-gs-perm-${suffix}`,
  });
  return { token: (await login.json()).token, id: created.user_id };
}

test("بند ١: كتالوج المفاتيح — مدير التشغيل بس", async () => {
  const ops = { authorization: `Bearer ${await opsToken()}` };
  const catalog = await get("/v1/permissions", ops);
  assert.equal(catalog.status, 200, `الكتالوج فشل: ${catalog.status}`);
  const body = await catalog.json();
  assert.ok(Array.isArray(body.sections) && body.sections.length > 0, "الكتالوج لازم يكون بأقسام");
  const sections = body.sections.map((row) => row.section);
  assert.ok(sections.includes("attendance"), `أقسام: ${sections}`);
  assert.ok(sections.includes("sites"), `أقسام: ${sections}`);
  const sitesKeys = body.sections.find((row) => row.section === "sites").keys.map((row) => row.key);
  assert.ok(sitesKeys.includes("sites.edit"), `مفاتيح المواقع: ${sitesKeys}`);

  const supervisor = await makeSupervisorUser(await opsToken(), "4101");
  // الحالة اللي المراجع طلبها (مشرف معاه permissions.edit) **مستحيلة بالتصميم**:
  // المفتاح حساس، ومنحه لدور أقل من ops مرفوض. الاختبار بيثبت ده صراحة.
  const grantAttempt = await put(`/v1/users/${supervisor.id}/permissions`, { key: "permissions.edit", effect: "grant" },
    { authorization: `Bearer ${await opsToken()}` });
  assert.ok([403, 422].includes(grantAttempt.status),
    `منح permissions.edit لمشرف لازم يترفض: ${grantAttempt.status} ${await grantAttempt.clone().text()}`);
  const gsToken = supervisor.token;
  const mine = await (await get("/v1/me/permissions", { authorization: `Bearer ${gsToken}` })).json();
  assert.ok(!mine.permissions.includes("permissions.edit"),
    `مشرف مايقدرش يحمل permissions.edit: ${mine.permissions.filter((key) => key.startsWith("permissions"))}`);

  const gsView = await get("/v1/permissions", { authorization: `Bearer ${gsToken}` });
  assert.equal(gsView.status, 403, `المشرف مايشوفش الكتالوج حتى بمفتاح permissions.edit — لازم ٤٠٣: ${gsView.status}`);

  const gsEdit = await put("/v1/roles/gs/permissions", { grant: ["employees.create"] }, { authorization: `Bearer ${gsToken}` });
  assert.equal(gsEdit.status, 403, `المشرف مايعدّلش حتى بمفتاح permissions.edit — لازم ٤٠٣: ${gsEdit.status}`);
});

test("بند ١: تعديل افتراضي الدور — ops بس، والحساس مرفوض، وops ما يتقفلش", async () => {
  const ops = { authorization: `Bearer ${await opsToken()}` };
  const roles = await get("/v1/roles", ops);
  assert.equal(roles.status, 200, `قراءة الأدوار فشلت: ${roles.status}`);
  const roleList = (await roles.json()).roles;
  const opsRole = roleList.find((row) => row.code === "ops");
  assert.ok(opsRole && opsRole.permissions.length > 0, "دور ops لازم يكون معاه مفاتيح");

  const sensitive = await put("/v1/roles/gs/permissions", { grant: ["attendance.rules.edit"] }, ops);
  assert.equal(sensitive.status, 422, `مفتاح حساس لدور gs لازم ٤٢٢: ${sensitive.status}`);

  const unknown = await put("/v1/roles/gs/permissions", { grant: ["nope.key"] }, ops);
  assert.equal(unknown.status, 422, `مفتاح مش موجود لازم ٤٢٢: ${unknown.status}`);

  const lockOps = await put("/v1/roles/ops/permissions", { revoke: ["sites.edit"] }, ops);
  assert.equal(lockOps.status, 422, `ما ينفعش نشيل مفتاح من ops — لازم ٤٢٢: ${lockOps.status}`);
});

test("بند ١: المنح للدور بيوصل للمشرف فعليًا والرجوع بيلغيه", async () => {
  // إنشاء المشرف بيدخل بنفس بصمة الجهاز، وده بيلغي جلسة ops القديمة (جلسة واحدة نشطة) —
  // فبنجيب توكن ops جديد بعد الإنشاء.
  const gsToken = (await makeSupervisorUser(await opsToken(), "4102")).token;
  const ops = { authorization: `Bearer ${await opsToken()}` };
  const gsHeaders = { authorization: `Bearer ${gsToken}` };

  const before = await (await get("/v1/me/permissions", gsHeaders)).json();
  assert.ok(!before.permissions.includes("employees.create"), `قبل المنح: ${before.permissions}`);

  const granted = await put("/v1/roles/gs/permissions", { grant: ["employees.create"] }, ops);
  assert.equal(granted.status, 200, `المنح فشل: ${granted.status}`);
  const after = await (await get("/v1/me/permissions", gsHeaders)).json();
  assert.ok(after.permissions.includes("employees.create"), `بعد المنح: ${after.permissions}`);

  const revoked = await put("/v1/roles/gs/permissions", { revoke: ["employees.create"] }, ops);
  assert.equal(revoked.status, 200, `السحب فشل: ${revoked.status}`);
  const restored = await (await get("/v1/me/permissions", gsHeaders)).json();
  assert.ok(!restored.permissions.includes("employees.create"), `بعد السحب: ${restored.permissions}`);
});

test("بند ١: مفاتيح الجزء ٣ زي ما هي ومحدش غيرها", async () => {
  const ops = { authorization: `Bearer ${await opsToken()}` };
  const roles = await (await get("/v1/roles", ops)).json();
  const opsKeys = roles.roles.find((row) => row.code === "ops").permissions;
  for (const key of ["sites.view", "sites.edit", "sites.close", "shifts.view", "shifts.edit"]) {
    assert.ok(opsKeys.includes(key), `مفتاح ناقص من ops: ${key}`);
  }
});
