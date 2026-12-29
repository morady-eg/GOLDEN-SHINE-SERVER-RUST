/**
 * بند ١٣: استيراد الموظفين — كل الصفوف أو مفيش، وتقرير أخطاء قبل أي كتابة.
 */
import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";

const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
  });

async function opsToken() {
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-import-ops-0001",
  });
  assert.equal(res.status, 200, `دخول ops فشل: ${res.status}`);
  return (await res.json()).token;
}

const fixture = async () => JSON.parse(await readFile(new URL("./fixtures/employees-import.json", import.meta.url), "utf8"));

test("بند ١٣: فحص جاف بيرجّع كل الصفوف صالحة من غير أي كتابة", async () => {
  const token = await opsToken();
  const payload = await fixture();
  const res = await post("/v1/employees/import", { ...payload, dry_run: true },
    { authorization: `Bearer ${token}` });
  assert.equal(res.status, 200, `الفحص فشل: ${res.status}`);
  const body = await res.json();
  assert.equal(body.valid, 6, `الصالح ${body.valid}`);
  assert.deepEqual(body.errors, []);
});

test("بند ١٣: صف غلط واحد = مفيش أي كتابة، وتقرير مفصّل", async () => {
  const token = await opsToken();
  const payload = await fixture();
  const bad = {
    rows: [
      payload.rows[0],
      { ...payload.rows[1], mobile: payload.rows[0].mobile },        // مكرر جوه الملف
      { ...payload.rows[2], job: "وظيفة-مش-موجودة" },               // وظيفة مش موجودة
      { ...payload.rows[3], national_id: "123" },                    // رقم قومي غلط
    ],
  };
  const res = await post("/v1/employees/import", bad, { authorization: `Bearer ${token}` });
  assert.equal(res.status, 422, `لازم 422: ${res.status}`);
  const body = await res.json();
  assert.equal(body.ok, false);
  const fields = body.errors.map((error) => `${error.row}:${error.field}`).sort();
  assert.ok(fields.includes("2:mobile"), `مفيش خطأ تكرار: ${fields}`);
  assert.ok(fields.includes("3:job"), `مفيش خطأ وظيفة: ${fields}`);
  assert.ok(fields.includes("4:national_id"), `مفيش خطأ رقم قومي: ${fields}`);
});

test("بند ١٣: استيراد فعلي — ٦ موظفين بأكواد فريدة", async () => {
  const token = await opsToken();
  const payload = await fixture();
  const res = await post("/v1/employees/import", payload, { authorization: `Bearer ${token}` });
  assert.equal(res.status, 201, `الاستيراد فشل: ${res.status}`);
  const body = await res.json();
  assert.equal(body.imported, 6, `المستورد ${body.imported}`);
  const codes = body.employees.map((employee) => employee.code);
  assert.equal(new Set(codes).size, 6, `أكواد مكررة: ${codes}`);
  for (const code of codes) {
    assert.match(code, /^[0-9]{4}$/, `كود غلط: ${code}`);
  }
});

test("بند ١٣: إعادة نفس الملف 422 (تكرار مع الموجود)", async () => {
  const token = await opsToken();
  const payload = await fixture();
  const res = await post("/v1/employees/import", payload, { authorization: `Bearer ${token}` });
  assert.equal(res.status, 422, `إعادة الاستيراد لازم 422: ${res.status}`);
  const body = await res.json();
  assert.ok(body.errors.length >= 6, `عدد الأخطاء ${body.errors.length}`);
});

test("بند ١٣: تاريخ غلط بيتكشف في الفحص الجاف قبل أي حجز", async () => {
  const token = await opsToken();
  const payload = await fixture();
  const bad = { dry_run: true, rows: [{ ...payload.rows[0], mobile: "01000005099", national_id: "29001011235099", hired_at: "31-12-2026" }] };
  const res = await post("/v1/employees/import", bad, { authorization: `Bearer ${token}` });
  assert.equal(res.status, 422, `لازم 422: ${res.status}`);
  const body = await res.json();
  assert.ok(body.errors.some((error) => error.field === "hired_at"), `مفيش خطأ تاريخ: ${JSON.stringify(body.errors)}`);
});
