/**
 * اختبار التأسيس المتزامن على قاعدة فاضية خاصة بيه: لازم يبقى فيه **مستخدم تشغيل واحد بس**
 * في القاعدة بعد محاولتين متزامنتين. الفائز بيتحدد من الطلب اللي رجع 201 (مش من جسم الاستجابة
 * اللي مش بيرجّع رقم الموبايل، ومش من ترتيب الطلبات).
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

test("تأسيسين متزامنين: واحد بس بينجح", async () => {
  await post("/v1/admin/migrate", {}, { "x-migrate-token": MIGRATE });
  const attempts = await Promise.all([
    post("/v1/bootstrap", { mobile: "01000000001", password: TEMP_PASSWORD }, { "x-bootstrap-token": BOOTSTRAP }),
    post("/v1/bootstrap", { mobile: "01000000002", password: TEMP_PASSWORD }, { "x-bootstrap-token": BOOTSTRAP }),
  ]);
  const codes = attempts.map((res) => res.status).sort();
  assert.deepEqual(codes, [201, 409], `النتايج كانت ${codes}`);

  // الفائز من الطلب اللي رجع 201 نفسه.
  const winnerIndex = attempts.findIndex((res) => res.status === 201);
  assert.ok(winnerIndex >= 0, "لازم واحد بس ينجح");
  const mobiles = ["01000000001", "01000000002"];
  const winnerMobile = mobiles[winnerIndex];
  const body = await attempts[winnerIndex].json();
  assert.equal(body.role, "ops");

  const loserMobile = mobiles[1 - winnerIndex];
  const loser = await post("/v1/auth/login", {
    mobile: loserMobile, password: TEMP_PASSWORD, device_fingerprint: "device-loser-000000000",
  });
  assert.equal(loser.status, 401);

  // الفائز بيغيّر الكلمة المؤقتة قبل أي شغل.
  const winnerLogin = await post("/v1/auth/login", {
    mobile: winnerMobile, password: TEMP_PASSWORD, device_fingerprint: "device-race-winner-001",
  });
  assert.equal(winnerLogin.status, 200);
  const changed = await post("/v1/auth/password",
    { current_password: TEMP_PASSWORD, new_password: PASSWORD },
    { authorization: `Bearer ${(await winnerLogin.json()).token}` });
  assert.equal(changed.status, 200, `تغيير الكلمة المؤقتة فشل: ${changed.status}`);
});

