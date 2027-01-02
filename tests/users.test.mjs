/**
 * اختبارات إدارة المستخدمين وإعادة تعيين كلمة المرور والأجهزة.
 * بتشتغل بعد tests/security.test.mjs (نفس القاعدة).
 */
import test from "node:test";
import assert from "node:assert/strict";
import { bootstrapAndRotate } from "./support.mjs";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const MIGRATE = process.env.MIGRATE_TOKEN ?? "local-dev-migrate-token";
const BOOTSTRAP = process.env.BOOTSTRAP_TOKEN ?? "local-dev-bootstrap-token";
const OPS_MOBILE = "01000000001";
const PASSWORD = "Staging-Pass-1";

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: JSON.stringify(body),
  });

async function opsToken() {
  await post("/v1/admin/migrate", {}, { "x-migrate-token": MIGRATE });
  await bootstrapAndRotate(OPS_MOBILE);
  const res = await post("/v1/auth/login", {
    mobile: OPS_MOBILE, password: PASSWORD, device_fingerprint: "device-ops-0000000000",
  });
  const body = await res.json();
  return body.token;
}

test("مدير التشغيل بيعمل مستخدم بدور deputy", async () => {
  const token = await opsToken();
  const res = await post("/v1/users", {
    mobile: "01000000055", role_code: "deputy", password: "Deputy-Pass-123",
  }, { authorization: `Bearer ${token}` });
  assert.equal(res.status, 201);
  const body = await res.json();
  assert.match(body.user_id, /^[0-9a-f-]{36}$/);
});

test("إنشاء مستخدم بدور مش موجود بيترفض", async () => {
  const token = await opsToken();
  const res = await post("/v1/users", {
    mobile: "01000000056", role_code: "gm", password: "Deputy-Pass-123",
  }, { authorization: `Bearer ${token}` });
  assert.equal(res.status, 422);
  assert.equal((await res.json()).error.code, "validation");
});

test("إنشاء مستخدم من غير صلاحية بيترفض", async () => {
  const token = await opsToken();
  const res = await post("/v1/users", {
    mobile: "01000000057", role_code: "employee", password: "Employee-Pass-1",
  }, { authorization: "Bearer not-a-real-token" });
  assert.equal(res.status, 401);
  const _ = token;
});

test("القفل بيمنع الدخول وفك القفل بيرجّعه", async () => {
  const token = await opsToken();
  const created = await (await post("/v1/users", {
    mobile: "01000000058", role_code: "employee", password: "Employee-Pass-1",
  }, { authorization: `Bearer ${token}` })).json();

  const blocked = await post(`/v1/users/${created.user_id}/block`, { reason: "اختبار" }, { authorization: `Bearer ${token}` });
  assert.equal(blocked.status, 200);

  const loginBlocked = await post("/v1/auth/login", {
    mobile: "01000000058", password: "Employee-Pass-1", device_fingerprint: "device-emp-0000000001",
  });
  assert.equal(loginBlocked.status, 403);

  const unblocked = await post(`/v1/users/${created.user_id}/unblock`, {}, { authorization: `Bearer ${token}` });
  assert.equal(unblocked.status, 200);

  const loginOk = await post("/v1/auth/login", {
    mobile: "01000000058", password: "Employee-Pass-1", device_fingerprint: "device-emp-0000000001",
  });
  assert.equal(loginOk.status, 200);
});

test("إعادة تعيين كلمة المرور: الكود بيلغي كلمة المرور القديمة", async () => {
  const token = await opsToken();
  await post("/v1/users", {
    mobile: "01000000059", role_code: "employee", password: "Employee-Pass-1",
  }, { authorization: `Bearer ${token}` });

  const reset = await (await post("/v1/auth/reset", { mobile: "01000000059" })).json();
  assert.equal(reset.ok, true);
  assert.equal(typeof reset.dev_code, "string");

  const confirm = await post("/v1/auth/reset/confirm", {
    mobile: "01000000059", code: reset.dev_code, new_password: "Brand-New-Pass-9",
  });
  assert.equal(confirm.status, 200);

  const oldLogin = await post("/v1/auth/login", {
    mobile: "01000000059", password: "Employee-Pass-1", device_fingerprint: "device-emp-0000000002",
  });
  assert.equal(oldLogin.status, 401);

  const newLogin = await post("/v1/auth/login", {
    mobile: "01000000059", password: "Brand-New-Pass-9", device_fingerprint: "device-emp-0000000002",
  });
  assert.equal(newLogin.status, 200);
});

test("إعادة التعيين لحساب مش موجود بترجّع نفس الرد", async () => {
  const res = await post("/v1/auth/reset", { mobile: "01000000077" });
  assert.equal(res.status, 200);
  const body = await res.json();
  assert.equal(body.ok, true);
  assert.equal(body.dev_code, undefined);
});

test("تسجيل الجهاز بيرجّع معرّف", async () => {
  const token = await opsToken();
  const res = await post("/v1/auth/devices", {
    fingerprint: "device-ops-0000000000", name: "جهاز الاختبار", platform: "android",
  }, { authorization: `Bearer ${token}` });
  assert.equal(res.status, 201);
  assert.match((await res.json()).device_id, /^[0-9a-f-]{36}$/);
});

test("كود إعادة التعيين بيتستخدم مرة واحدة بس", async () => {
  const token = await opsToken();
  await post("/v1/users", {
    mobile: "01000000061", role_code: "employee", password: "Employee-Pass-1",
  }, { authorization: `Bearer ${token}` });

  const reset = await (await post("/v1/auth/reset", { mobile: "01000000061" })).json();
  assert.equal(typeof reset.dev_code, "string");
  assert.equal(reset.dev_code.length, 8);

  const first = await post("/v1/auth/reset/confirm", {
    mobile: "01000000061", code: reset.dev_code, new_password: "Brand-New-Pass-9",
  });
  assert.equal(first.status, 200);

  const second = await post("/v1/auth/reset/confirm", {
    mobile: "01000000061", code: reset.dev_code, new_password: "Another-Pass-99",
  });
  assert.equal(second.status, 422);
});

test("حساب مقفول: جلسته القديمة بتبطل فورًا (فحص الحالة جوه الاستعلام)", async () => {
  const token = await opsToken();
  // C-02: الحساب لازم يبقى مستعمل (من غير كلمة سر مؤقتة) عشان me/permissions ترجع ٢٠٠.
  const created = await post("/v1/users", {
    mobile: "01000000081", role_code: "employee", password: "Employee-Pass-1", must_change: false,
  }, { authorization: `Bearer ${token}` });
  assert.equal(created.status, 201);
  const userId = (await created.json()).user_id;

  const login = await post("/v1/auth/login", {
    mobile: "01000000081", password: "Employee-Pass-1", device_fingerprint: "device-locked-00000001",
  });
  assert.equal(login.status, 200);
  const employeeToken = (await login.json()).token;

  const before = await fetch(`${BASE}/v1/me/permissions`, {
    headers: { authorization: `Bearer ${employeeToken}` },
  });
  assert.equal(before.status, 200);

  const blocked = await post(`/v1/users/${userId}/block`, { reason: "اختبار" }, { authorization: `Bearer ${token}` });
  assert.equal(blocked.status, 200);

  // نفس التوكن، بعد القفل: لازم يترفض من غير ما نلغي الجلسة يدويًا
  const after = await fetch(`${BASE}/v1/me/permissions`, {
    headers: { authorization: `Bearer ${employeeToken}` },
  });
  assert.equal(after.status, 401);
});
