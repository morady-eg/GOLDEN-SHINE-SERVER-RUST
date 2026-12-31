/**
 * اختبارات الجزء ١ على سيرفر شغال وقاعدة D1 محلية.
 * التشغيل: node --test "tests/*.test.mjs"
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const MIGRATE = process.env.MIGRATE_TOKEN ?? "local-dev-migrate-token";
const BOOTSTRAP = process.env.BOOTSTRAP_TOKEN ?? "local-dev-bootstrap-token";
const PASSWORD = "Staging-Pass-1";
const TEMP_PASSWORD = "Temp-Pass-2026!";

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: JSON.stringify(body),
  });

test("الترحيلات بتتطبق مرة واحدة", async () => {
  const res = await post("/v1/admin/migrate", {}, { "x-migrate-token": MIGRATE });
  assert.equal(res.status, 200);
  const second = await post("/v1/admin/migrate", {}, { "x-migrate-token": MIGRATE });
  assert.deepEqual((await second.json()).applied, []);
});

test("التأسيس بيقبل مرة واحدة بس", async () => {
  // كلمة السر المؤقتة: السيرفر بيفرض تغييرها قبل أي شغل تاني.
  const first = await post("/v1/bootstrap", { mobile: "01000000001", password: TEMP_PASSWORD },
    { "x-bootstrap-token": BOOTSTRAP });
  assert.equal(first.status, 201);
  const body = await first.json();
  assert.equal(body.role, "ops");

  const second = await post("/v1/bootstrap", { mobile: "01000000009", password: TEMP_PASSWORD },
    { "x-bootstrap-token": BOOTSTRAP });
  assert.equal(second.status, 409);

  // تغيير الكلمة المؤقتة للحقيقية عشان باقي الاختبارات تشتغل.
  const login = await post("/v1/auth/login", {
    mobile: "01000000001", password: TEMP_PASSWORD, device_fingerprint: "device-rotate-sec-0001",
  });
  assert.equal(login.status, 200);
  const changed = await post("/v1/auth/password",
    { current_password: TEMP_PASSWORD, new_password: PASSWORD },
    { authorization: `Bearer ${(await login.json()).token}` });
  assert.equal(changed.status, 200, `تغيير الكلمة المؤقتة فشل: ${changed.status}`);
});

test("التأسيس مرفوض من غير توكن", async () => {
  const res = await post("/v1/bootstrap", { mobile: "01000000008", password: PASSWORD });
  assert.equal(res.status, 403);
});

test("الدخول بيرجّع توكن وصلاحيات", async () => {
  const res = await post("/v1/auth/login", {
    mobile: "01000000001",
    password: PASSWORD,
    device_fingerprint: "device-aaaaaaaaaaaa",
    platform: "android",
  });
  assert.equal(res.status, 200);
  const body = await res.json();
  assert.equal(body.token.length, 64);
  assert.equal(body.user.role, "ops");
  assert.ok(body.permissions.includes("audit.view"));
  // قاعدة ٢٣ ديسمبر: الجلسة مفتوحة لحد تغيير كلمة المرور أو جهاز جديد، مش ١٢ ساعة
  const yearAhead = new Date(Date.now() + 365 * 24 * 3600 * 1000).toISOString();
  assert.ok(body.expires_at > yearAhead, "الجلسة لازم تكون طويلة الأجل");
});

test("جلسة واحدة لكل حساب: الدخول من جهاز تاني بيلغي الأولى", async () => {
  const first = await (await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-bbbbbbbbbbbb",
  })).json();
  const second = await (await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-cccccccccccc",
  })).json();

  const old = await fetch(`${BASE}/v1/me/permissions`, { headers: { authorization: `Bearer ${first.token}` } });
  assert.equal(old.status, 401);
  const fresh = await fetch(`${BASE}/v1/me/permissions`, { headers: { authorization: `Bearer ${second.token}` } });
  assert.equal(fresh.status, 200);
});

test("كلمة مرور غلط بترجّع 401 ونفس شكل الخطأ", async () => {
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: "Wrong-Pass-1", device_fingerprint: "device-dddddddddddd",
  });
  assert.equal(res.status, 401);
  const body = await res.json();
  assert.equal(body.error.code, "unauthorized");
  assert.equal(body.error.message, "الجلسة منتهية أو مش موجودة");
});

test("حساب مش موجود بيرجّع نفس الرد بالظبط", async () => {
  const res = await post("/v1/auth/login", {
    mobile: "01000000007", password: PASSWORD, device_fingerprint: "device-eeeeeeeeeeee",
  });
  assert.equal(res.status, 401);
  assert.equal((await res.json()).error.code, "unauthorized");
});

test("٣ محاولات غلط بيقفلوا المحاولات بعدها (قفل مؤقت ١٥ دقيقة)", async () => {
  // بنستخدم حساب مش موجود عشان ما نقفلش حساب ops المستخدم في باقي الاختبارات
  const mobile = "01000000099";
  for (let i = 0; i < 3; i += 1) {
    await post("/v1/auth/login", {
      mobile, password: "Wrong-Pass-1", device_fingerprint: "device-ffffffffffff",
    });
  }
  const res = await post("/v1/auth/login", {
    mobile, password: PASSWORD, device_fingerprint: "device-111111111111",
  });
  assert.equal(res.status, 429);
  assert.equal((await res.json()).error.code, "too_many_requests");
});

test("الخروج: توكن غير موجود بيرجّع 401 مش نجاح كاذب", async () => {
  const res = await fetch(`${BASE}/v1/auth/logout`, { method: "POST", headers: { authorization: "Bearer deadbeef" } });
  assert.equal(res.status, 401);
});

test("الخروج بيلغي التوكن الحقيقي", async () => {
  const login = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-logout-00000001",
  });
  assert.equal(login.status, 200);
  const token = (await login.json()).token;

  const res = await fetch(`${BASE}/v1/auth/logout`, { method: "POST", headers: { authorization: `Bearer ${token}` } });
  assert.equal(res.status, 200);
  const after = await fetch(`${BASE}/v1/me/permissions`, { headers: { authorization: `Bearer ${token}` } });
  assert.equal(after.status, 401);
});
