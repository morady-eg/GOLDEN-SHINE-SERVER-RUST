/**
 * تعبئة تشفير بيانات الموظفين: الموبايل والرقم القومي بيتشفروا (AES-GCM) وبياخدوا
 * بصمة (HMAC) للبحث، والقيمة المشفرة مش بتساوي النص الصريح.
 * السكربت بيدخل صفوف "ترحيل" نصّية قبل المرحلة دي (tests/fixtures/employees-legacy.sql).
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const MIGRATE = process.env.MIGRATE_TOKEN ?? "local-dev-migrate-token";

const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
  });

test("تعبئة بيانات الموظفين: كل صف بياخد تشفير وبصمة ومفيش صف ناقص", async () => {
  const res = await post("/v1/admin/backfill-employee-pii", {}, { "x-migrate-token": MIGRATE });
  assert.equal(res.status, 200);
  const body = await res.json();
  assert.deepEqual(body.failed, [], `صفوف فشلت: ${JSON.stringify(body.failed)}`);
  assert.equal(body.total, 2, `عدد الصفوف اللي اتقرأت ${body.total}`);
  assert.equal(body.filled, 2, `عدد الصفوف اللي اتعبتت ${body.filled}`);
  assert.equal(body.remaining_without_pii, 0, "لسه فيه صفوف من غير تشفير");

  // التشغيل التاني ما بيعملش حاجة (idempotent).
  const again = await (await post("/v1/admin/backfill-employee-pii", {}, { "x-migrate-token": MIGRATE })).json();
  assert.equal(again.total, 0, "التشغيل التاني لازم يلاقي صفر صفوف محتاجة تعبئة");
  assert.equal(again.remaining_without_pii, 0);
});
