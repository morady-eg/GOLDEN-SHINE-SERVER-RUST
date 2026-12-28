/**
 * اختبارات الجزء ٠ على سيرفر شغال فعلاً (`wrangler dev`) وقاعدة D1 محلية.
 * التشغيل: node --test tests/
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const TOKEN = process.env.MIGRATE_TOKEN ?? "local-dev-migrate-token";
const get = (path, init) => fetch(`${BASE}${path}`, init);

test("الترحيلات بتتطبق مرة واحدة وبتتسجل", async () => {
  const first = await get("/v1/admin/migrate", {
    method: "POST",
    headers: { "x-migrate-token": TOKEN },
  });
  assert.equal(first.status, 200);
  const body = await first.json();
  assert.equal(Array.isArray(body.applied), true);
  assert.ok(body.applied.length > 0, "أول تشغيل لازم يطبق ترحيلات");
  assert.ok(body.applied.includes("0001_init"));
  assert.equal(body.pending, 0);

  const second = await get("/v1/admin/migrate", {
    method: "POST",
    headers: { "x-migrate-token": TOKEN },
  });
  assert.equal(second.status, 200);
  assert.deepEqual((await second.json()).applied, [], "تاني تشغيل ما يطبقش حاجة");
});

test("الترحيل مرفوض من غير توكن صحيح", async () => {
  const missing = await get("/v1/admin/migrate", { method: "POST" });
  assert.equal(missing.status, 403);
  assert.equal((await missing.json()).error.code, "forbidden");

  const wrong = await get("/v1/admin/migrate", {
    method: "POST",
    headers: { "x-migrate-token": "wrong-token" },
  });
  assert.equal(wrong.status, 403);
});

test("GET /v1/health بيرجّع نفس عقد الـAPI", async () => {
  const res = await get("/v1/health");
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("content-type"), "application/json; charset=utf-8");
  assert.equal(res.headers.get("cache-control"), "no-store");
  assert.equal(res.headers.get("x-frame-options"), "DENY");

  const body = await res.json();
  assert.deepEqual(Object.keys(body).sort(), [
    "deployment_id",
    "deployment_tag",
    "environment",
    "ok",
    "service",
    "time",
    "version",
  ]);
  assert.equal(body.ok, true);
  assert.equal(body.service, "golden-shine-payroll");
  assert.equal(body.environment, "local");
  assert.match(body.time, /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/);
});

test("GET / بيرجّع تعريف الخدمة", async () => {
  const res = await get("/");
  assert.equal(res.status, 200);
  assert.equal((await res.json()).service, "golden-shine-payroll");
});

test("مسار مش معروف بيرجّع 404 بشكل الخطأ الموحّد", async () => {
  const res = await get("/v1/nope");
  assert.equal(res.status, 404);
  assert.deepEqual(await res.json(), {
    error: { code: "not_found", message: "المسار غير موجود", details: null },
  });
});

test("طريقة غلط بترجّع 405 وهيدر allow", async () => {
  const res = await get("/v1/health", { method: "POST" });
  assert.equal(res.status, 405);
  assert.equal(res.headers.get("allow"), "GET");
  assert.equal((await res.json()).error.code, "method_not_allowed");
});
