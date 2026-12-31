/**
 * قبول ملف التصدير (golden-shine-hr-staging): الحسابات اللي في الملف بتتحمّل على
 * السكيما، التعبئة بتغطيها كلها، وكل حساب بيتلاقى برقمه — العدد المطلوب ٥/٥.
 *
 * الأرقام والأدوار مأخوذة من ملف التصدير نفسه (٥ حسابات: ops + ٢ employee + ٢ gs).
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

// نفس الحسابات اللي في ملف التصدير (mobile + role) — من غير أي تغيير في الأرقام.
const EXPORT_USERS = [
  { mobile: "01000000000", role: "ops" },
  { mobile: "01000000002", role: "employee" },
  { mobile: "01000000003", role: "employee" },
  { mobile: "01000000802", role: "gs" },
  { mobile: "01000000904", role: "gs" },
];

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
    mobile: OPS_MOBILE, password: PASSWORD, device_fingerprint: "device-export-ops-000001",
  });
  assert.equal(res.status, 200, "دخول مدير التشغيل فشل");
  return (await res.json()).token;
}

test("قبول التصدير: تحميل الحسابات، تعبئة البصمة، و٥/٥ بيتلاقوا بأرقامهم", async () => {
  const token = await opsToken();

  // ١) تحميل حسابات الملف على السكيما (كل رقم زي ما هو في التصدير).
  for (const user of EXPORT_USERS) {
    const res = await post("/v1/users", {
      mobile: user.mobile, role_code: user.role, password: EMPLOYEE_PASSWORD,
    }, { authorization: `Bearer ${token}` });
    assert.equal(res.status, 201, `تحميل ${user.mobile} فشل: ${res.status}`);
  }

  // ٢) التعبئة: كل حساب لازم ياخد بصمة، ومفيش صف فاضل.
  const backfill = await post("/v1/admin/backfill-mobile-index", {}, { "x-migrate-token": MIGRATE });
  assert.equal(backfill.status, 200);
  const filled = await backfill.json();
  assert.deepEqual(filled.failed, [], `صفوف فشلت: ${JSON.stringify(filled.failed)}`);
  assert.equal(filled.remaining_without_hash, 0, `لسه فيه حسابات من غير بصمة: ${JSON.stringify(filled)}`);

  // ٣) فحص القبول: ٥/٥.
  const verify = await post("/v1/admin/verify-mobile-index", {}, { "x-migrate-token": MIGRATE });
  assert.equal(verify.status, 200);
  const result = await verify.json();
  // القاعدة فاضية في المرحلة دي: ٥ حسابات التصدير + حساب مدير التشغيل = ٦.
  assert.equal(result.total, EXPORT_USERS.length + 1, `عدد الحسابات اللي اتفحصت ${result.total}`);
  assert.equal(result.ok, result.total,
    `فحص القبول ${result.ok}/${result.total} — الفاشل: ${JSON.stringify(result.failed)}`);
  assert.equal(result.ok, EXPORT_USERS.length + 1, "كل الحسابات لازم تتلاقى برقمها");

  // ٤) كل حساب بيدخل برقمه (٥/٥).
  let loggedIn = 0;
  const failures = [];
  for (const user of EXPORT_USERS) {
    const res = await post("/v1/auth/login", {
      mobile: user.mobile, password: EMPLOYEE_PASSWORD,
      device_fingerprint: `device-export-${user.mobile}-01`,
    });
    if (res.status === 200) loggedIn += 1;
    else failures.push(`${user.mobile}: ${res.status}`);
  }
  assert.equal(loggedIn, EXPORT_USERS.length,
    `دخول ${loggedIn}/${EXPORT_USERS.length} — الفاشل: ${failures.join(", ")}`);
});
