/**
 * بند ١٣: استيراد الموظفين — كل الصفوف أو مفيش، وتقرير أخطاء قبل أي كتابة.
 */
import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: JSON.stringify(body),
  });

async function opsToken() {
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-import-ops-0001",
  });
  assert.equal(res.status, 200, `دخول ops فشل: ${res.status}`);
  return (await res.json()).token;
}

// أرقام فريدة لكل تشغيل: الاختبارات ما تعتمدش على إن القاعدة فاضية ولا على ترتيب التشغيل.
const SEED = String(Math.floor(Math.random() * 9000) + 1000);
const uniqueMobile = (index) => `010${SEED}${String(index).padStart(4, "0")}`;
const uniqueNationalId = (index) => `2900101${SEED.slice(0, 3)}${String(index).padStart(4, "0")}`;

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

test("بند ١٤: تاريخ زي 2026-12-01T10:00X بيتكشف في الفحص الجاف (مطابقة الـtrigger)", async () => {
  const token = await opsToken();
  const payload = await fixture();
  const bad = {
    dry_run: true,
    rows: [{ ...payload.rows[0], mobile: "01000005098", national_id: "29001011235098", hired_at: "2026-12-01T10:00X" }],
  };
  const res = await post("/v1/employees/import", bad, { authorization: `Bearer ${token}` });
  assert.equal(res.status, 422, `لازم 422: ${res.status}`);
  const body = await res.json();
  assert.ok(body.errors.some((error) => error.field === "hired_at"), JSON.stringify(body.errors));

  const ok = {
    dry_run: true,
    rows: [{ ...payload.rows[0], mobile: "01000005097", national_id: "29001011235097", hired_at: "2026-12-01T10:00:00Z" }],
  };
  const fine = await post("/v1/employees/import", ok, { authorization: `Bearer ${token}` });
  assert.equal(fine.status, 200, `تاريخ ووقت كامل لازم يعدي: ${fine.status}`);
});

test("بند ١٤: استيراد ٥٠٠ صف — كل الأكواد مختلفة ومحجوزة", async () => {
  const token = await opsToken();
  const payload = await fixture();
  const template = payload.rows[0];
  const rows = Array.from({ length: 500 }, (_, index) => ({
    ...template,
    name_ar: `موظف استيراد ${SEED}-${7000 + index}`,
    mobile: uniqueMobile(index),
    national_id: uniqueNationalId(index),
    hired_at: "2026-12-01",
  }));
  const res = await post("/v1/employees/import", { rows }, { authorization: `Bearer ${token}` });
  const body = await res.json();
  assert.equal(res.status, 201, `استيراد ٥٠٠ صف فشل: ${res.status} ${JSON.stringify(body).slice(0, 300)}`);
  assert.equal(body.imported, 500, `عدد المستورد ${body.imported}`);
  const codes = body.employees.map((employee) => employee.code);
  assert.equal(new Set(codes).size, 500, "فيه كود مكرر جوه الملف");
  for (const code of codes) {
    assert.match(code, /^[0-9]{4}$/, `كود غلط: ${code}`);
  }
});

test("بند ١٥: كود محجوز ما بيتعادش استخدامه بعد حذف الموظف", async () => {
  const token = await opsToken();
  const headers = { authorization: `Bearer ${token}` };
  const payload = await fixture();
  const row = { ...payload.rows[0], mobile: "01000006701", national_id: "29001011236701", hired_at: "2026-12-01" };

  const first = await post("/v1/employees/import", { rows: [row] }, headers);
  assert.equal(first.status, 201, `الاستيراد الأول فشل: ${first.status}`);
  const created = (await first.json()).employees[0];

  const removed = await fetch(`${BASE}/v1/employees/${created.id}`, { method: "DELETE", headers });
  assert.equal(removed.status, 200, `حذف الموظف فشل: ${removed.status}`);

  const second = await post("/v1/employees/import", { rows: [row] }, headers);
  assert.equal(second.status, 201, `إعادة الاستيراد بعد الحذف فشلت: ${second.status}`);
  const secondCode = (await second.json()).employees[0].code;
  assert.notEqual(secondCode, created.code, `الكود المحجوز اتعاد استخدامه بعد الحذف: ${secondCode}`);
});

test("بند ١٥: تصادم كود في الاستيراد — إعادة محاولة بكود تاني", async () => {
  const token = await opsToken();
  const headers = { authorization: `Bearer ${token}`, "x-fault": "import_code_conflict" };
  const payload = await fixture();
  const row = { ...payload.rows[0], mobile: "01000006702", national_id: "29001011236702", hired_at: "2026-12-01" };
  const res = await post("/v1/employees/import", { rows: [row] }, headers);
  const body = await res.json();
  assert.equal(res.status, 201, `التصدّم المفروض يعيد المحاولة وينجح: ${res.status} ${JSON.stringify(body).slice(0, 200)}`);
  assert.equal(body.imported, 1, `عدد المستورد ${body.imported}`);
});

test("بند ١٥: تاريخ بمسافة في الطرفين = 422 في الفحص الجاف", async () => {
  const token = await opsToken();
  const payload = await fixture();
  const row = { ...payload.rows[0], mobile: "01000006703", national_id: "29001011236703", hired_at: " 2026-12-01" };
  const res = await post("/v1/employees/import", { dry_run: true, rows: [row] }, { authorization: `Bearer ${token}` });
  assert.equal(res.status, 422, `تاريخ بمسافة لازم ٤٢٢: ${res.status}`);
  const body = await res.json();
  assert.ok(body.errors.some((error) => error.field === "hired_at"), JSON.stringify(body.errors));
});

test("بند ١٦: استيرادين متزامنين بعدة صفوف — مفيش كود مكرر", async () => {
  const token = await opsToken();
  const headers = { authorization: `Bearer ${token}` };
  const payload = await fixture();
  const template = payload.rows[0];
  const makeRows = (base) =>
    Array.from({ length: 3 }, (_, index) => {
      const serial = String(base + index);
      return {
        ...template,
        name_ar: `موظف متزامن ${serial}`,
        mobile: `0100007${serial}`,
        national_id: `2900101777${serial}`,
        hired_at: "2026-12-01",
      };
    });

  const [left, right] = await Promise.all([
    post("/v1/employees/import", { rows: makeRows(8100) }, headers),
    post("/v1/employees/import", { rows: makeRows(8200) }, headers),
  ]);
  assert.equal(left.status, 201, `الاستيراد الأول فشل: ${left.status}`);
  assert.equal(right.status, 201, `الاستيراد التاني فشل: ${right.status}`);
  const codes = [...(await left.json()).employees, ...(await right.json()).employees].map((row) => row.code);
  assert.equal(codes.length, 6, `عدد الصفوف ${codes.length}`);
  assert.equal(new Set(codes).size, 6, `أكواد مكررة بين الاستيرادين: ${codes}`);
});

test("بند ١٦: تصادم كود محقون بعدة صفوف — إعادة المحاولة بتنجح", async () => {
  const token = await opsToken();
  const headers = { authorization: `Bearer ${token}`, "x-fault": "import_code_conflict" };
  const payload = await fixture();
  const template = payload.rows[0];
  const rows = Array.from({ length: 3 }, (_, index) => {
    const serial = String(8300 + index);
    return {
      ...template,
      name_ar: `موظف تصادم ${serial}`,
      mobile: `0100007${serial}`,
      national_id: `2900101777${serial}`,
      hired_at: "2026-12-01",
    };
  });
  const res = await post("/v1/employees/import", { rows }, headers);
  const body = await res.json();
  assert.equal(res.status, 201, `التصادم المحقون فشل: ${res.status} ${JSON.stringify(body).slice(0, 200)}`);
  assert.equal(body.imported, 3, `عدد المستورد ${body.imported}`);
  const codes = body.employees.map((row) => row.code);
  assert.equal(new Set(codes).size, 3, `أكواد مكررة: ${codes}`);
});

test("بند ١٦: تاريخ بمسافة في النهاية = 422", async () => {
  const token = await opsToken();
  const payload = await fixture();
  const row = { ...payload.rows[0], mobile: "01000006704", national_id: "29001011236704", hired_at: "2026-12-01 " };
  const res = await post("/v1/employees/import", { dry_run: true, rows: [row] }, { authorization: `Bearer ${token}` });
  assert.equal(res.status, 422, `تاريخ بمسافة في النهاية لازم ٤٢٢: ${res.status}`);
  const body = await res.json();
  assert.ok(body.errors.some((error) => error.field === "hired_at"), JSON.stringify(body.errors));
});
