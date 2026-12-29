/**
 * فرع المقارنة الخام في فحص التكرار مقصور على صفوف الترحيل اللي بصمتها NULL.
 * السكربت بيمسح بصمة 01000000802 قبل المرحلة دي، فمحاولة إنشاء حساب بنفس الرقم
 * لازم تترفض (المقارنة الخام شغالة في مكانها الصح بس).
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const MIGRATE = process.env.MIGRATE_TOKEN ?? "local-dev-migrate-token";
const BOOTSTRAP = process.env.BOOTSTRAP_TOKEN ?? "local-dev-bootstrap-token";
const OPS_MOBILE = "01000000001";
const PASSWORD = "Staging-Pass-1";

const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
  });

test("صف بصمته NULL لسه بيتلقط في فحص التكرار بالرقم الخام", async () => {
  await post("/v1/admin/migrate", {}, { "x-migrate-token": MIGRATE });
  await post("/v1/bootstrap", { mobile: OPS_MOBILE, password: PASSWORD }, { "x-bootstrap-token": BOOTSTRAP });
  const login = await post("/v1/auth/login", {
    mobile: OPS_MOBILE, password: PASSWORD, device_fingerprint: "device-duplegacy-ops-01",
  });
  assert.equal(login.status, 200);
  const token = (await login.json()).token;

  const created = await post("/v1/users", {
    mobile: "01000000802", role_code: "employee", password: "Employee-Pass-1",
  }, { authorization: `Bearer ${token}` });
  assert.equal(created.status, 409, `الرقم الموجود ببصمة NULL لازم يترفض كتكرار (${created.status})`);
});
