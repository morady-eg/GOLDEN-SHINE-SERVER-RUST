/**
 * بند ٣: كود الموظف — ٤ أرقام، بيتولّد على السيرفر، مرفوض من العميل،
 * ومحجوز للأبد (مستحيل يتكرر حتى مع طلبين متزامنين).
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const JOB = "11111111-1111-4111-8111-111111111111";
const SHIFT = "33333333-3333-4333-8333-333333333333";

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: JSON.stringify(body),
  });

async function opsToken() {
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-employees-0001",
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status}`);
  return (await res.json()).token;
}

const employee = (suffix) => ({
  name_ar: `موظف تجريبي ${suffix}`,
  mobile: `0100000${suffix}`,
  national_id: `2900101123${suffix}`,
  job_id: JOB,
  shift_id: SHIFT,
  hired_at: "2026-12-01",
});

test("إنشاء موظف: الكود ٤ أرقام وبيتولّد على السيرفر", async () => {
  const token = await opsToken();
  const res = await post("/v1/employees", employee("1001"), { authorization: `Bearer ${token}` });
  assert.equal(res.status, 201, `الإنشاء فشل: ${res.status}`);
  const body = await res.json();
  assert.match(body.code, /^[0-9]{4}$/, `الكود مش ٤ أرقام: ${body.code}`);
  assert.equal(body.department, "الأمن", "القسم لازم ييجي من الوظيفة");
});

test("كود من العميل مرفوض 422", async () => {
  const token = await opsToken();
  const res = await post("/v1/employees", { ...employee("1002"), code: "1234" },
    { authorization: `Bearer ${token}` });
  assert.equal(res.status, 422, `كان لازم يترفض: ${res.status}`);
});

test("موبايل مكرر 409", async () => {
  const token = await opsToken();
  const first = await post("/v1/employees", employee("1003"), { authorization: `Bearer ${token}` });
  assert.equal(first.status, 201);
  const again = await post("/v1/employees", { ...employee("1003"), national_id: "29001011239999" },
    { authorization: `Bearer ${token}` });
  assert.equal(again.status, 409, `كان لازم 409: ${again.status}`);
});

test("طلبين متزامنين: كودين مختلفين ومفيش تكرار", async () => {
  const token = await opsToken();
  const [a, b] = await Promise.all([
    post("/v1/employees", employee("1004"), { authorization: `Bearer ${token}` }),
    post("/v1/employees", employee("1005"), { authorization: `Bearer ${token}` }),
  ]);
  assert.equal(a.status, 201, `الأول فشل: ${a.status}`);
  assert.equal(b.status, 201, `التاني فشل: ${b.status}`);
  const codes = [(await a.json()).code, (await b.json()).code];
  assert.match(codes[0], /^[0-9]{4}$/);
  assert.match(codes[1], /^[0-9]{4}$/);
  assert.notEqual(codes[0], codes[1], `نفس الكود اتولّد مرتين: ${codes[0]}`);
});

test("بند ١٥: تاريخ بمسافة في الإنشاء = 422", async () => {
  const token = await opsToken();
  const res = await post("/v1/employees", { ...employee("4020"), hired_at: " 2026-12-01" }, { authorization: `Bearer ${token}` });
  assert.equal(res.status, 422, `تاريخ بمسافة لازم ٤٢٢: ${res.status}`);
});
