/**
 * حساب قديم/مستورد بصمته NULL: لازم يتعبّى تلقائيًا عند أول دخول بدل ما يتقفل.
 * السكربت بيمسح بصمة حساب من حسابات التصدير قبل المرحلة دي (SQL مباشر).
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const LEGACY_RESET_MOBILE = process.env.LEGACY_RESET_MOBILE ?? "01000000802";
const LEGACY_LOGIN_MOBILE = process.env.LEGACY_LOGIN_MOBILE ?? "01000000904";

const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
  });

test("حساب بصمته NULL يسترجع كلمته بالبصمة والتعبئة التلقائية", async () => {
  // الترتيب مقصود: الاسترجاع الأول (البصمة لسه NULL)، وبعده الدخول.
  const reset = await (await post("/v1/auth/reset", {
    mobile: `+20${LEGACY_RESET_MOBILE.slice(1)}`,
  })).json();
  assert.equal(typeof reset.dev_code, "string", "طلب الكود لحساب بصمته NULL لازم يلاقيه");

  const confirm = await post("/v1/auth/reset/confirm", {
    mobile: `+20${LEGACY_RESET_MOBILE.slice(1)}`, code: reset.dev_code, new_password: "Legacy-Pass-2026",
  });
  assert.equal(confirm.status, 200, "تأكيد الاسترجاع لحساب بصمته NULL لازم ينجح");

  const login = await post("/v1/auth/login", {
    mobile: LEGACY_RESET_MOBILE, password: "Legacy-Pass-2026",
    device_fingerprint: "device-legacy-0802-0001",
  });
  assert.equal(login.status, 200, "بعد الاسترجاع الدخول بكلمة المرور الجديدة لازم يشتغل");
});

test("حساب بصمته NULL بيدخل ويتعبّى تلقائيًا", async () => {
  const first = await post("/v1/auth/login", {
    mobile: LEGACY_LOGIN_MOBILE, password: "Employee-Pass-1",
    device_fingerprint: "device-legacy-0802-0001",
  });
  assert.equal(first.status, 200, "الحساب اللي بصمته NULL لازم يدخل بدل ما يتقفل");

  // بعد التعبئة، نفس الرقم بصيغة دولية لازم يلاقيه برضه.
  const second = await post("/v1/auth/login", {
    mobile: `+20${LEGACY_LOGIN_MOBILE.slice(1)}`, password: "Employee-Pass-1",
    device_fingerprint: "device-legacy-0802-0001",
  });
  assert.equal(second.status, 200, "بعد التعبئة البحث بيمشي على البصمة");
});
