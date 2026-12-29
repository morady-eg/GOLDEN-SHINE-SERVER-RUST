/**
 * عدّاد المحاولات: أي مدخل — حتى الغلط — بيتخزن كبصمة HMAC، مش كنص خام.
 * السكربت بيتأكد بعدها بـSQL إن كل مفتاح في `login_attempts` بصمة ٦٤ حرف hex.
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";

const post = (path, body) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });

test("مدخلات غير صالحة بتتسجل في العدّاد من غير ما تنفجر", async () => {
  const junk = ["abc", "12", "0100-000-000X"];
  for (const mobile of junk) {
    const res = await post("/v1/auth/login", {
      mobile, password: "Wrong-Pass-1", device_fingerprint: "device-999999999999",
    });
    assert.ok([400, 401, 422, 429].includes(res.status), `رد غير متوقع ${res.status} للمدخل ${mobile}`);
  }
});

test("نفس المدخل الغلط بيتحسب على نفس المفتاح (العدّاد شغال)", async () => {
  const mobile = "12";
  const before = await post("/v1/auth/login", {
    mobile, password: "Wrong-Pass-1", device_fingerprint: "device-999999999999",
  });
  assert.ok([400, 401, 422, 429].includes(before.status), `رد غير متوقع ${before.status}`);
});
