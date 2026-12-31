/**
 * التأسيس بكلمة سر مؤقتة: مفيش أي شغل قبل تغييرها.
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const BOOTSTRAP = process.env.BOOTSTRAP_TOKEN ?? "local-dev-bootstrap-token";
const TEMP = "Temp-Pass-2026!";
const FINAL = "Staging-Pass-1";

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: JSON.stringify(body),
  });

test("أول دخول بيرجّع must_change_password وأي طلب تاني 403", async () => {
  const bootstrap = await post("/v1/bootstrap", { mobile: "01000000001", password: TEMP },
    { "x-bootstrap-token": BOOTSTRAP });
  assert.equal(bootstrap.status, 201);

  const login = await post("/v1/auth/login", {
    mobile: "01000000001", password: TEMP, device_fingerprint: "device-mustchange-0001",
  });
  assert.equal(login.status, 200);
  const session = await login.json();
  assert.equal(session.must_change_password, true, "لازم يطلب تغيير كلمة السر");
  const token = session.token;

  const blocked = await post("/v1/users", {
    mobile: "01000000077", role_code: "employee", password: "Employee-Pass-1",
  }, { authorization: `Bearer ${token}` });
  assert.equal(blocked.status, 403, `لازم يترفض قبل التغيير: ${blocked.status}`);

  const change = await post("/v1/auth/password",
    { current_password: TEMP, new_password: FINAL }, { authorization: `Bearer ${token}` });
  assert.equal(change.status, 200, `التغيير فشل: ${change.status}`);

  const relogin = await post("/v1/auth/login", {
    mobile: "01000000001", password: FINAL, device_fingerprint: "device-mustchange-0001",
  });
  assert.equal(relogin.status, 200);
  const fresh = await relogin.json();
  assert.equal(fresh.must_change_password, false);

  const allowed = await post("/v1/users", {
    mobile: "01000000077", role_code: "employee", password: "Employee-Pass-1",
  }, { authorization: `Bearer ${fresh.token}` });
  assert.equal(allowed.status, 201, `بعد التغيير لازم يشتغل: ${allowed.status}`);
});
