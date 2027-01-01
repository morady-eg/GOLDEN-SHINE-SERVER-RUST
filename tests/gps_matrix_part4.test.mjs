/**
 * الجزء ٤ — مصفوفة GPS: كل حالة بالأرقام، والنتيجة الفعلية من السيرفر.
 * كل الحدود من الإعدادات (دقة، عمر القراءة، النطاق، النقطتين، المسافة)،
 * والاختبار بيثبت إن تغييرها من الأدمن بيغيّر النتيجة.
 *
 * الحالات مكتوبة كسطور `CASE|...` عشان تتقري كجدول.
 */
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const JOB = "11111111-1111-4111-8111-111111111111";
// بادئة الموبايل والرقم القومي هنا خاصة بالسويت دي (`0100009` / `2900101777`): البادئة
// القديمة (`0100006` / `2900101666`) كانت بتتصادم مع موبايلات استيراد الموظفين
// (`0100006` + 7000..7499) لما آخر رقمين من الوقت يطلعوا 70–74، فالاختبار كان بيسقط
// بشكل متقطع بسبب «الموبايل مستخدم بالفعل».
// كود السويت الثابت (43): بيحل محل آخر رقمين من الوقت اللي كان بيتغير كل تشغيل.
// اللاحقة في الموبايل والرقم القومي = كود السويت + رقم الحالة، فالسويتات ما بتتصادمش مع
// بعض في نفس القاعدة (كانت بتتصادم لأن كلها كانت بتاخد نفس رقم الوقت)، والتشغيل بقى حتمي.
const RUN = String(10 + Math.floor(Math.random() * 90));
const METERS_PER_DEG_LAT = 111_320;

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const call = (method, path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method,
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
const post = (path, body, headers = {}) => call("POST", path, body, headers);
const get = (path, headers = {}) => call("GET", path, undefined, headers);
const put = (path, body, headers = {}) => call("PUT", path, body, headers);

let opSeq = 0;
async function opsToken() {
  opSeq += 1;
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: `device-gps-ops-${opSeq}`,
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status}`);
  return (await res.json()).token;
}
const ops = async () => ({ authorization: `Bearer ${await opsToken()}` });

const pad = (n) => String(n).padStart(2, "0");
const cairoNow = () => new Date(Date.now() + 2 * 3600 * 1000);
function hhmm(date) {
  return `${pad(date.getUTCHours())}:${pad(date.getUTCMinutes())}`;
}
function capturedAgo(seconds) {
  return new Date(Date.now() - seconds * 1000).toISOString().replace(/\.\d+Z$/, "Z");
}
const shiftMeters = (meters) => meters / METERS_PER_DEG_LAT;

let caseSeq = 0;

/** موقع (بنقطة تانية اختيارية) + وردية نافذتها مفتوحة + موظف مربوط بيهم.
 * كل حالة ليها مكان مختلف عشان الموقع الأقرب يبقى موقع الموظف نفسه. */
async function makeWorker(suffix, options = {}) {
  const headers = await ops();
  const start = hhmm(new Date(cairoNow().getTime() - 20 * 60 * 1000));
  const shift = await (await post("/v1/shifts", {
    name_ar: `وردية GPS ${suffix}`, start_time: start, duration_min: 480,
  }, headers)).json();
  caseSeq += 1;
  const lat = options.lat ?? 31.05 + caseSeq * 0.06;
  const lng = options.lng ?? 29.75 + caseSeq * 0.06;
  const siteBody = { name_ar: `موقع GPS ${suffix}`, lat, lng };
  if (options.secondPoint) {
    siteBody.second_lat = options.secondPoint.lat;
    siteBody.second_lng = options.secondPoint.lng;
  }
  const site = await (await post("/v1/sites", siteBody, headers)).json();
  assert.ok(site.id, `الموقع ما اتخلقش: ${JSON.stringify(site)}`);
  await put(`/v1/sites/${site.id}/shifts`, { shift_ids: [shift.id] }, headers);
  const employee = await (await post("/v1/employees", {
    name_ar: `موظف GPS ${suffix}`,
    mobile: `0100009${suffix}`,
    national_id: `2900101777${suffix}`,
    job_id: JOB,
    shift_id: shift.id,
    site_id: site.id,
    hired_at: "2026-12-01",
  }, headers)).json();
  assert.ok(employee.id, `الموظف ما اتخلقش: ${JSON.stringify(employee)}`);
  await post("/v1/users", {
    mobile: `0100005${suffix}`, role_code: "employee", password: PASSWORD, employee_id: employee.id,
  }, headers);
  const first = await post("/v1/auth/login", {
    mobile: `0100005${suffix}`, password: PASSWORD, device_fingerprint: `device-emp-gps-${suffix}`,
  });
  const temp = (await first.json()).token;
  const final = `Emp-Gps-${suffix}!`;
  await post("/v1/auth/password", { current_password: PASSWORD, new_password: final }, { authorization: `Bearer ${temp}` });
  const login = await post("/v1/auth/login", {
    mobile: `0100005${suffix}`, password: final, device_fingerprint: `device-emp-gps-${suffix}`,
  });
  return { token: (await login.json()).token, employee, site, shift, lat, lng };
}

/** نتيجة بصمة واحدة بصيغة موحّدة للجدول. */
async function attempt(worker, { lat, lng, accuracy, ageSeconds = 20, offline = false }) {
  const res = await post("/v1/attendance/check-in", {
    lat: lat ?? worker.lat,
    lng: lng ?? worker.lng,
    accuracy_m: accuracy,
    captured_at: capturedAgo(ageSeconds),
    offline,
  }, { authorization: `Bearer ${worker.token}` });
  const body = await res.json().catch(() => ({}));
  const verdict =
    res.status === 201
      ? body.needs_review
        ? "مراجعة"
        : body.status === "late"
          ? "مقبولة (متأخر)"
          : "مقبولة"
      : res.status === 422 || res.status === 403
        ? "مرفوضة"
        : `خطأ ${res.status}`;
  return { status: res.status, verdict, reason: body.review_reason ?? body?.error?.message ?? "", body };
}

function log(row) {
  fs.appendFileSync("/tmp/gps-results.jsonl", `${JSON.stringify(row)}\n`);
}

test("مصفوفة GPS: الحالات الثمانية بالأرقام", async () => {

  // ١) دقة ٦٠ م، عمر القراءة ٣٠ ثانية، جوه النطاق.
  let worker = await makeWorker(`${RUN}41`);
  let result = await attempt(worker, { accuracy: 60, ageSeconds: 30 });
  log({ case: "١", input: "دقة ٦٠ م، قراءة ٣٠ ث، جوه النطاق", result: result.verdict, why: result.reason || "مفيش مراجعة" });
  assert.equal(result.status, 201, "١: لازم تتقبل");
  assert.equal(result.body.needs_review, false, "١: مفيش مراجعة");

  // ٢) دقة ١٠٠ م (الحد بالظبط).
  worker = await makeWorker(`${RUN}42`);
  result = await attempt(worker, { accuracy: 100 });
  log({ case: "٢", input: "دقة ١٠٠ م (= الحد)", result: result.verdict, why: result.reason || "الحد نفسه مسموح" });
  assert.equal(result.status, 201, "٢: الحد نفسه مسموح");
  assert.equal(result.body.needs_review, false, "٢: مفيش مراجعة عند الحد");

  // ٣) دقة ١٢٠ م (أكتر من الحد).
  worker = await makeWorker(`${RUN}43`);
  result = await attempt(worker, { accuracy: 120 });
  log({ case: "٣", input: "دقة ١٢٠ م (> الحد ١٠٠)", result: result.verdict, why: result.reason });
  assert.equal(result.status, 201, "٣: تتسجل");
  assert.equal(result.body.needs_review, true, "٣: مراجعة");

  // ٤) قراءة عمرها ١٣٠ ثانية.
  worker = await makeWorker(`${RUN}44`);
  result = await attempt(worker, { accuracy: 20, ageSeconds: 130 });
  log({ case: "٤", input: "قراءة عمرها ١٣٠ ث (> ١٢٠)", result: result.verdict, why: result.reason });
  assert.equal(result.status, 422, "٤: مرفوضة");

  // ٥) قراءة عمرها ٩٠ ثانية.
  worker = await makeWorker(`${RUN}45`);
  result = await attempt(worker, { accuracy: 20, ageSeconds: 90 });
  log({ case: "٥", input: "قراءة عمرها ٩٠ ث (< ١٢٠)", result: result.verdict, why: result.reason || "مفيش مراجعة" });
  assert.equal(result.status, 201, "٥: تتقبل");

  // ٦) موقع بنقطتين والموظف عند النقطة التانية.
  const base = { lat: 31.3100, lng: 30.0100 };
  const second = { lat: base.lat + shiftMeters(220), lng: base.lng };
  worker = await makeWorker(`${RUN}46`, { lat: base.lat, lng: base.lng, secondPoint: second });
  result = await attempt(worker, { lat: second.lat + shiftMeters(40), lng: second.lng, accuracy: 20 });
  log({ case: "٦", input: "نقطة تانية على ٢٢٠ م والموظف عندها +٤٠ م", result: result.verdict, why: result.reason || "اتحسبت على النقطة التانية" });
  assert.equal(result.status, 201, "٦: تتقبل عند النقطة التانية");
  assert.equal(result.body.needs_review, false, "٦: مفيش مراجعة");

  // ٧) ١٤٠ متر من المركز (جوه ١٥٠)، و١٦٠ متر (بره).
  worker = await makeWorker(`${RUN}47`, { lat: 31.4200, lng: 30.1200 });
  result = await attempt(worker, { lat: 31.4200 + shiftMeters(140), lng: 30.1200, accuracy: 20 });
  log({ case: "٧أ", input: "مسافة ١٤٠ م (< نطاق ١٥٠)", result: result.verdict, why: result.reason || "جوه النطاق" });
  assert.equal(result.status, 201, "٧أ: جوه النطاق");

  const outsideWorker = await makeWorker(`${RUN}48`, { lat: 31.5200, lng: 30.2200 });
  result = await attempt(outsideWorker, { lat: 31.5200 + shiftMeters(160), lng: 30.2200, accuracy: 20 });
  log({ case: "٧ب", input: "مسافة ١٦٠ م (> نطاق ١٥٠)", result: result.verdict, why: result.reason });
  assert.equal(result.status, 422, "٧ب: بره النطاق ومفيش موقع تاني = ٤٢٢");
  assert.equal(result.body?.error?.code, "out_of_site_range", "٧ب: رمز الخطأ");

  // ٨) أوفلاين مع إشارة ضعيفة.
  worker = await makeWorker(`${RUN}49`);
  result = await attempt(worker, { accuracy: 150, offline: true });
  log({ case: "٨", input: "أوفلاين + دقة ١٥٠ م", result: result.verdict, why: result.reason });
  assert.equal(result.status, 201, "٨: تتسجل");
  assert.equal(result.body.needs_review, true, "٨: مراجعة");

});

test("مصفوفة GPS: الحدود من الإعدادات وتغييرها بيغيّر النتيجة", async () => {

  // أ) الدقة: نخليها ٦٠ → دقة ١٠٠ تبقى مراجعة.
  let worker = await makeWorker(`${RUN}51`);
  assert.equal((await put("/v1/settings/attendance.max_accuracy_m", { value: 60 }, await ops())).status, 200, "تعديل حد الدقة");
  let result = await attempt(worker, { accuracy: 100 });
  log({ case: "أ", input: "الحد ٦٠ من الأدمن + دقة ١٠٠", result: result.verdict, why: result.reason });
  assert.equal(result.body.needs_review, true, "أ: بعد تخفيض الحد بقت مراجعة");
  await put("/v1/settings/attendance.max_accuracy_m", { value: 100 }, await ops());

  // ب) عمر القراءة: نخليه ٦٠ ثانية → قراءة ٩٠ ثانية تترفض.
  worker = await makeWorker(`${RUN}52`);
  assert.equal((await put("/v1/settings/attendance.max_reading_age_seconds", { value: 60 }, await ops())).status, 200, "تعديل عمر القراءة");
  result = await attempt(worker, { accuracy: 20, ageSeconds: 90 });
  log({ case: "ب", input: "الحد ٦٠ ث من الأدمن + قراءة ٩٠ ث", result: result.verdict, why: result.reason });
  assert.equal(result.status, 422, "ب: بقت مرفوضة");
  await put("/v1/settings/attendance.max_reading_age_seconds", { value: 120 }, await ops());

  // ج) النطاق: نخلي نطاق الموقع ١٠٠ → مسافة ١٤٠ تبقى بره.
  worker = await makeWorker(`${RUN}53`, { lat: 31.6200, lng: 30.3200 });
  assert.equal((await call("PATCH", `/v1/sites/${worker.site.id}`, { radius_m: 100 }, await ops())).status, 200, "تعديل نطاق الموقع");
  result = await attempt(worker, { lat: 31.6200 + shiftMeters(140), lng: 30.3200, accuracy: 20 });
  log({ case: "ج", input: "نطاق ١٠٠ من الأدمن + مسافة ١٤٠", result: result.verdict, why: result.reason });
  assert.equal(result.status, 422, "ج: بقت بره النطاق");
  assert.equal(result.body?.error?.code, "out_of_site_range", "ج: رمز الخطأ");

  // د) سويتش الرفض بره كل المواقع: نخليه ٠ → نفس الحالة تبقى مراجعة مش رفض.
  assert.equal((await put("/v1/settings/attendance.reject_outside_company", { value: false }, await ops())).status, 200, "قفل سويتش الرفض");
  const outsideWorker = await makeWorker(`${RUN}54`, { lat: 31.7200, lng: 30.4200 });
  result = await attempt(outsideWorker, { lat: 31.7200 + shiftMeters(160), lng: 30.4200, accuracy: 20 });
  log({ case: "د", input: "سويتش الرفض ٠ + مسافة ١٦٠", result: result.verdict, why: result.reason });
  assert.equal(result.status, 201, "د: بقت تتسجل");
  assert.equal(result.body.needs_review, true, "د: ومراجعة");
  await put("/v1/settings/attendance.reject_outside_company", { value: true }, await ops());
});
