/**
 * اختبارات التزامن — بتشتغل على **قاعدة فاضية** لوحدها، قبل باقي الاختبارات،
 * لأن اختبار التأسيس المتزامن محتاج نظام لسه ما اتأسسش.
 * التشغيل: rm -rf .wrangler && (شغّل wrangler dev) && node --test tests/concurrency.test.mjs
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const MIGRATE = process.env.MIGRATE_TOKEN ?? "local-dev-migrate-token";
const BOOTSTRAP = process.env.BOOTSTRAP_TOKEN ?? "local-dev-bootstrap-token";
const PASSWORD = "Staging-Pass-1";

const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
  });

let opsMobile = null;
let opsToken = null;

async function ops() {
  if (opsToken) return opsToken;
  await post("/v1/admin/migrate", {}, { "x-migrate-token": MIGRATE });
  const candidates = [opsMobile, "01000000001", "01000000002"].filter(Boolean);
  for (const mobile of candidates) {
    const res = await post("/v1/auth/login", {
      mobile, password: PASSWORD, device_fingerprint: "device-ops-0000000000",
    });
    if (res.status === 200) {
      opsToken = (await res.json()).token;
      return opsToken;
    }
  }
  throw new Error("مفيش حساب تشغيل بعد اختبار التأسيس");
}

test("تأسيسين متزامنين: واحد بس بينجح", async () => {
  await post("/v1/admin/migrate", {}, { "x-migrate-token": MIGRATE });
  const attempts = await Promise.all([
    post("/v1/bootstrap", { mobile: "01000000001", password: PASSWORD }, { "x-bootstrap-token": BOOTSTRAP }),
    post("/v1/bootstrap", { mobile: "01000000002", password: PASSWORD }, { "x-bootstrap-token": BOOTSTRAP }),
  ]);
  const codes = attempts.map((res) => res.status).sort();
  assert.deepEqual(codes, [201, 409], `النتايج كانت ${codes}`);

  const winner = attempts.find((res) => res.status === 201);
  const body = await winner.json();
  assert.equal(body.role, "ops");
  // الرقم الفائز من جسم الاستجابة نفسه، مش تخمينًا من ترتيب الطلبات.
  opsMobile = body.user?.mobile;
  assert.ok(opsMobile, "لازم رقم الفائز يبقى في جسم الاستجابة");

  // المتسابق التاني ما أنشأش مستخدم: الدخول بالرقم التاني لازم يفشل
  const loserMobile = opsMobile === "01000000001" ? "01000000002" : "01000000001";
  const loser = await post("/v1/auth/login", {
    mobile: loserMobile, password: PASSWORD, device_fingerprint: "device-loser-000000000",
  });
  assert.equal(loser.status, 401);
});

test("نفس كود إعادة التعيين بيتأكد مرتين في نفس اللحظة: واحد بس بينجح", async () => {
  const token = await ops();
  await post("/v1/users", {
    mobile: "01000000071", role_code: "employee", password: "Employee-Pass-1",
  }, { authorization: `Bearer ${token}` });

  const reset = await (await post("/v1/auth/reset", { mobile: "01000000071" })).json();
  assert.equal(typeof reset.dev_code, "string");

  const both = await Promise.all([
    post("/v1/auth/reset/confirm", { mobile: "01000000071", code: reset.dev_code, new_password: "Brand-New-Pass-9" }),
    post("/v1/auth/reset/confirm", { mobile: "01000000071", code: reset.dev_code, new_password: "Another-Pass-99" }),
  ]);
  const codes = both.map((res) => res.status).sort();
  assert.deepEqual(codes, [200, 422], `النتايج كانت ${codes}`);
});

test("محاولات فاشلة متزامنة بتتسجل كلها والقفل بيشتغل", async () => {
  const token = await ops();
  await post("/v1/users", {
    mobile: "01000000072", role_code: "employee", password: "Employee-Pass-1",
  }, { authorization: `Bearer ${token}` });

  const wrong = await Promise.all([1, 2, 3].map((n) =>
    post("/v1/auth/login", {
      mobile: "01000000072", password: "Wrong-Pass-1", device_fingerprint: `device-wrong-00000000${n}`,
    })));
  assert.deepEqual(wrong.map((res) => res.status), [401, 401, 401]);

  const correct = await post("/v1/auth/login", {
    mobile: "01000000072", password: "Employee-Pass-1", device_fingerprint: "device-right-000000001",
  });
  assert.equal(correct.status, 429, "بعد ٣ محاولات فاشلة الحساب بيتقفل مؤقتًا");
});

test("دخول من جهازين في نفس اللحظة: جلسة واحدة بس بتفضل شغالة", async () => {
  const token = await ops();
  await post("/v1/users", {
    mobile: "01000000073", role_code: "employee", password: "Employee-Pass-1",
  }, { authorization: `Bearer ${token}` });

  const both = await Promise.all([
    post("/v1/auth/login", { mobile: "01000000073", password: "Employee-Pass-1", device_fingerprint: "device-one-00000000001" }),
    post("/v1/auth/login", { mobile: "01000000073", password: "Employee-Pass-1", device_fingerprint: "device-two-00000000002" }),
  ]);
  assert.deepEqual(both.map((res) => res.status), [200, 200]);
  const tokens = await Promise.all(both.map((res) => res.json().then((body) => body.token)));
  assert.equal(new Set(tokens).size, 2);

  const checks = await Promise.all(tokens.map((each) => post("/v1/auth/devices", {
    fingerprint: "device-check-0000000001", name: "فحص", platform: "android",
  }, { authorization: `Bearer ${each}` })));
  const alive = checks.filter((res) => res.status === 201).length;
  assert.equal(alive, 1, `عدد الجلسات الشغالة كان ${alive}`);
});
