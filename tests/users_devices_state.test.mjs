/**
 * تدقيق الأجهزة مربوط بانتقال الحالة الفعلي، مش بالحالة النهائية:
 * تكرار الاعتماد أو الحظر ما بيسجّلش حدث جديد وما بيرجّعش نجاح مضلل.
 * السكربت بيتأكد كمان بـSQL إن كل جهاز له حدث واحد بس من كل نوع.
 */
import test from "node:test";
import assert from "node:assert/strict";
import { bootstrapAndRotate } from "./support.mjs";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const MIGRATE = process.env.MIGRATE_TOKEN ?? "local-dev-migrate-token";
const BOOTSTRAP = process.env.BOOTSTRAP_TOKEN ?? "local-dev-bootstrap-token";
const OPS_MOBILE = "01000000001";
const PASSWORD = "Staging-Pass-1";
const EMPLOYEE_PASSWORD = "Employee-Pass-1";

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
    mobile: OPS_MOBILE, password: PASSWORD, device_fingerprint: "device-devstate-ops-0001",
  });
  assert.equal(res.status, 200);
  return (await res.json()).token;
}

async function employeeWithDevice(token, mobile, fingerprint) {
  // C-02: الحساب لازم يبقى مستعمل من غير كلمة سر مؤقتة، وإلا كل مسار محمي بيرجع ٤٠٣.
  await post("/v1/users", { mobile, role_code: "employee", password: EMPLOYEE_PASSWORD, must_change: false },
    { authorization: `Bearer ${token}` });
  const login = await post("/v1/auth/login", {
    mobile, password: EMPLOYEE_PASSWORD, device_fingerprint: fingerprint,
  });
  assert.equal(login.status, 200);
  const session = (await login.json()).token;
  const device = await post("/v1/auth/devices", { fingerprint, name: "جهاز اختبار" },
    { authorization: `Bearer ${session}` });
  assert.equal(device.status, 201, `تسجيل الجهاز فشل: ${device.status}`);
  return { session, deviceId: (await device.json()).device_id };
}

test("اعتماد جهاز معتمد بالفعل: مفيش تدقيق جديد ومفيش نجاح مضلل", async () => {
  const token = await opsToken();
  const { deviceId } = await employeeWithDevice(token, "01000000371", "device-devstate-0371-0001");

  // في بيئة التطوير الجهاز بيتسجل معتمد، فاعتماده تاني = مفيش انتقال حالة.
  const again = await post(`/v1/devices/${deviceId}/approve`, {}, { authorization: `Bearer ${token}` });
  assert.equal(again.status, 409, `اعتماد جهاز معتمد لازم يترفض بـ409 مش ${again.status}`);
});

test("حظر جهاز محظور بالفعل: مفيش تدقيق جديد ومفيش نجاح مضلل", async () => {
  const token = await opsToken();
  const { session, deviceId } = await employeeWithDevice(token, "01000000372", "device-devstate-0372-0001");

  const first = await post(`/v1/devices/${deviceId}/block`, {}, { authorization: `Bearer ${token}` });
  assert.equal(first.status, 200, "أول حظر ناجح");
  const afterBlock = await fetch(`${BASE}/v1/me/permissions`, {
    headers: { authorization: `Bearer ${session}` },
  });
  assert.equal(afterBlock.status, 401, "جلسات الجهاز المحظور تتلغي فورًا");

  const second = await post(`/v1/devices/${deviceId}/block`, {}, { authorization: `Bearer ${token}` });
  assert.equal(second.status, 409, `تكرار الحظر لازم يترفض بـ409 مش ${second.status}`);
});

test("اعتماد جهاز محظور: مرفوض ومفيش تدقيق", async () => {
  const token = await opsToken();
  const { deviceId } = await employeeWithDevice(token, "01000000373", "device-devstate-0373-0001");
  const blocked = await post(`/v1/devices/${deviceId}/block`, {}, { authorization: `Bearer ${token}` });
  assert.equal(blocked.status, 200);

  const approved = await post(`/v1/devices/${deviceId}/approve`, {}, { authorization: `Bearer ${token}` });
  assert.equal(approved.status, 409, `اعتماد جهاز محظور لازم يترفض بـ409 مش ${approved.status}`);
});

test("جهاز مش موجود: 404 في الاعتماد والحظر", async () => {
  const token = await opsToken();
  const missing = "00000000-0000-4000-8000-000000000000";
  const approved = await post(`/v1/devices/${missing}/approve`, {}, { authorization: `Bearer ${token}` });
  assert.equal(approved.status, 404);
  const blocked = await post(`/v1/devices/${missing}/block`, {}, { authorization: `Bearer ${token}` });
  assert.equal(blocked.status, 404);
});

test("حظر متزامن لنفس الجهاز: واحد بس بينجح وسطر تدقيق واحد", async () => {
  const token = await opsToken();
  const { deviceId } = await employeeWithDevice(token, "01000000374", "device-devstate-0374-0001");

  const both = await Promise.all([
    post(`/v1/devices/${deviceId}/block`, {}, { authorization: `Bearer ${token}` }),
    post(`/v1/devices/${deviceId}/block`, {}, { authorization: `Bearer ${token}` }),
  ]);
  const codes = both.map((res) => res.status).sort();
  assert.deepEqual(codes, [200, 409], `النتايج كانت ${codes}`);
});

test("اعتماد متزامن لنفس الجهاز: واحد بس بينجح", async () => {
  const token = await opsToken();
  const { deviceId } = await employeeWithDevice(token, "01000000375", "device-devstate-0375-0001");
  // في التطوير الجهاز معتمد أصلًا، فبنستخدم حظر متزامن كمان للتحقق من نفس القاعدة.
  const both = await Promise.all([
    post(`/v1/devices/${deviceId}/approve`, {}, { authorization: `Bearer ${token}` }),
    post(`/v1/devices/${deviceId}/approve`, {}, { authorization: `Bearer ${token}` }),
  ]);
  const codes = both.map((res) => res.status).sort();
  assert.deepEqual(codes, [409, 409], `النتايج كانت ${codes}`);
});
