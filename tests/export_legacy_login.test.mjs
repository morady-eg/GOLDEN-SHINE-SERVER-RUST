/**
 * حساب قديم/مستورد بصمته NULL: لازم يتعبّى تلقائيًا عند أول دخول بدل ما يتقفل.
 * السكربت بيمسح بصمة حساب من حسابات التصدير قبل المرحلة دي (SQL مباشر).
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const LEGACY_MOBILE = process.env.LEGACY_MOBILE ?? "01000000802";

const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
  });

test("حساب بصمته NULL بيدخل ويتعبّى تلقائيًا", async () => {
  const first = await post("/v1/auth/login", {
    mobile: LEGACY_MOBILE, password: "Employee-Pass-1",
    device_fingerprint: "device-legacy-0802-0001",
  });
  assert.equal(first.status, 200, "الحساب اللي بصمته NULL لازم يدخل بدل ما يتقفل");

  // بعد التعبئة، نفس الرقم بصيغة دولية لازم يلاقيه برضه.
  const second = await post("/v1/auth/login", {
    mobile: `+20${LEGACY_MOBILE.slice(1)}`, password: "Employee-Pass-1",
    device_fingerprint: "device-legacy-0802-0001",
  });
  assert.equal(second.status, 200, "بعد التعبئة البحث بيمشي على البصمة");
});
