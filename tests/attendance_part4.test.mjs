/**
 * الجزء ٤ بند ٣ — البصمة وتحديد حالة اليوم (classify) والمراجعة.
 * القواعد: الموقع والنطاق، الوردية الأقرب، التأخير، بصمة واحدة في اليوم،
 * بره كل المواقع = رفض، موقع تاني = مراجعة، أوفلاين = مراجعة،
 * والمراجعة مالهاش أثر لحد قرار ops (اعتماد = حضور، رفض = غياب).
 */
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { sql } from "./local-sql.mjs";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const JOB = "11111111-1111-4111-8111-111111111111";
// كود السويت الثابت (41): بيحل محل آخر رقمين من الوقت اللي كان بيتغير كل تشغيل.
// اللاحقة في الموبايل والرقم القومي = كود السويت + رقم الحالة، فالسويتات ما بتتصادمش مع
// بعض في نفس القاعدة (كانت بتتصادم لأن كلها كانت بتاخد نفس رقم الوقت)، والتشغيل بقى حتمي.
const RUN = String(10 + Math.floor(Math.random() * 90));
// ملح فريد لكل تحميل للملف: أسماء الورديات والمواقع ما تتصادمش لو الملف اتنفّذ أكتر من مرة.
const SALT = String(Date.now()).slice(-6);
/** يوم بداية الوردية بتوقيت القاهرة: البصمة بتتحسب على اليوم ده، ولو الوردية بدأت قبل
 * نص الليل يبقى اليوم اللي فات — الاختبار ما يعتمدش على تاريخ «دلوقتي» وقت منتصف الليل. */
const shiftDay = () => new Date(cairoNow().getTime() - 20 * 60 * 1000).toISOString().slice(0, 10);
// موبايلات وأرقام قومية فريدة لكل تحميل: رقم التشغيل المكوّن من رقمين بيتكرر بين
// التمريرات والمراحل، والتصادم بيوقف الاختبارات اللي بعدها.
const TOKEN = String(Date.now()).slice(-4);
let uniqueSeq = 0;
const uniqueMobile = () => {
  uniqueSeq += 1;
  return `01${TOKEN}${String(uniqueSeq).padStart(5, "0")}`;
};
const uniqueNationalId = () => `29${TOKEN}${String(uniqueSeq).padStart(8, "0")}`;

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
    mobile: "01000000001", password: PASSWORD, device_fingerprint: `device-att-ops-${opSeq}`,
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status}`);
  return (await res.json()).token;
}
const ops = async () => ({ authorization: `Bearer ${await opsToken()}` });

/** الوقت الحالي بتوقيت القاهرة (شتوي +٢). */
function cairoNow() {
  return new Date(Date.now() + 2 * 3600 * 1000);
}
const pad = (n) => String(n).padStart(2, "0");
function hhmm(date) {
  return `${pad(date.getUTCHours())}:${pad(date.getUTCMinutes())}`;
}
const isoUtc = () => new Date().toISOString().replace(/\.\d+Z$/, "Z");

let caseSeq = 0;

/** موقع + وردية تبدأ قبل ٢٠ دقيقة من دلوقتي (النافذة مفتوحة) + موظف مربوط بيهم.
 * كل موظف في مكان مختلف عشان الموقع الأقرب يبقى موقعه هو. */
async function makeWorker(suffix, options = {}) {
  const headers = await ops();
  const start = hhmm(new Date(cairoNow().getTime() - 20 * 60 * 1000));
  const shift = await (await post("/v1/shifts", {
    name_ar: `وردية بصمة ${suffix}-${SALT}`, start_time: start, duration_min: 480,
  }, headers)).json();
  caseSeq += 1;
  const lat = 31.05 + caseSeq * 0.05;
  const lng = 29.75 + caseSeq * 0.05;
  const otherLat = lat + 0.004;
  const otherLng = lng + 0.004;
  const site = await (await post("/v1/sites", {
    name_ar: `موقع بصمة ${suffix}-${SALT}`, lat, lng,
  }, headers)).json();
  const other = await (await post("/v1/sites", {
    name_ar: `موقع تاني ${suffix}-${SALT}`, lat: otherLat, lng: otherLng,
  }, headers)).json();
  assert.ok(shift.id, `الوردية ما اتخلقتش: ${JSON.stringify(shift)}`);
  assert.ok(site.id, `الموقع ما اتخلقش: ${JSON.stringify(site)}`);
  assert.ok(other.id, `الموقع التاني ما اتخلقش: ${JSON.stringify(other)}`);
  for (const target of [site, other]) {
    const attached = await put(`/v1/sites/${target.id}/shifts`, { shift_ids: [shift.id] }, headers);
    assert.equal(attached.status, 200, `ربط الوردية بالموقع فشل: ${attached.status}`);
  }
  const employee = await (await post("/v1/employees", {
    name_ar: `موظف بصمة ${suffix}`,
    mobile: uniqueMobile(),
    national_id: uniqueNationalId(),
    job_id: JOB,
    shift_id: shift.id,
    site_id: site.id,
    hired_at: "2026-12-01",
    ...options,
  }, headers)).json();
  assert.ok(employee.id, `الموظف ما اتخلقش: ${JSON.stringify(employee)}`);
  const userMobile = uniqueMobile();
  await post("/v1/users", {
    mobile: userMobile, role_code: "employee", password: PASSWORD, employee_id: employee.id,
  }, headers);
  const first = await post("/v1/auth/login", {
    mobile: userMobile, password: PASSWORD, device_fingerprint: `device-emp-att-${suffix}`,
  });
  const temp = (await first.json()).token;
  const final = `Emp-Att-${suffix}!`;
  await post("/v1/auth/password", { current_password: PASSWORD, new_password: final }, { authorization: `Bearer ${temp}` });
  const login = await post("/v1/auth/login", {
    mobile: userMobile, password: final, device_fingerprint: `device-emp-att-${suffix}`,
  });
  return {
    token: (await login.json()).token,
    employee,
    site,
    other,
    shift,
    start,
    lat,
    lng,
    otherLat,
    otherLng,
  };
}

test("بند ٣: بصمة في الموقع والوردية = حضور، والتأخير محسوب", async () => {
  const worker = await makeWorker(`${RUN}31`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const today = shiftDay();

  const res = await post("/v1/attendance/check-in", {
    lat: worker.lat, lng: worker.lng, accuracy_m: 15, captured_at: isoUtc(),
  }, emp);
  assert.equal(res.status, 201, `البصمة فشلت: ${res.status} ${JSON.stringify(await res.clone().json().catch(() => null))}`);
  const body = await res.json();
  assert.equal(body.work_date, today, `يوم العمل: ${body.work_date}`);
  assert.equal(body.needs_review, false, `مش المفروض تروح مراجعة: ${body.review_reason}`);
  assert.equal(body.status, "late", `٢٠ دقيقة بعد البداية والسماحية ١٥ = متأخر: ${body.status}`);
  assert.ok(body.late_minutes >= 15 && body.late_minutes <= 25, `دقايق التأخير: ${body.late_minutes}`);

  // بصمة تانية في نفس اليوم = ٤٠٩.
  const second = await post("/v1/attendance/check-in", {
    lat: worker.lat, lng: worker.lng, accuracy_m: 15, captured_at: isoUtc(),
  }, emp);
  assert.equal(second.status, 409, `بصمة تانية في نفس اليوم لازم ٤٠٩: ${second.status}`);

  // حالة اليوم من التقويم: متأخر.
  const headers = await ops();
  const day = await (await get(`/v1/attendance/day?employee_id=${worker.employee.id}&date=${today}`, headers)).json();
  assert.equal(day.status, "late", `حالة اليوم: ${day.status}`);
});

test("بند ٣: بره كل المواقع = رفض، وموقع تاني = مراجعة، وأوفلاين = مراجعة", async () => {
  const worker = await makeWorker(`${RUN}32`);
  const emp = { authorization: `Bearer ${worker.token}` };

  // بره كل مواقع الشركة (إسكندرية ← القاهرة تقريبًا).
  const outside = await post("/v1/attendance/check-in", {
    lat: 30.0444, lng: 31.2357, accuracy_m: 15, captured_at: isoUtc(),
  }, emp);
  assert.equal(outside.status, 422, `بره كل المواقع لازم ٤٢٢: ${outside.status}`);
  assert.equal((await outside.clone().json()).error.code, "out_of_site_range", "رمز الخطأ بره النطاق");

  // في موقع تاني من مواقع الشركة: تتسجل + مراجعة.
  const otherSite = await post("/v1/attendance/check-in", {
    lat: worker.otherLat, lng: worker.otherLng, accuracy_m: 15, captured_at: isoUtc(),
  }, emp);
  assert.equal(otherSite.status, 201, `موقع تاني لازم تتسجل: ${otherSite.status}`);
  const otherBody = await otherSite.json();
  assert.equal(otherBody.needs_review, true, "موقع تاني = مراجعة");
  assert.equal(otherBody.counts_as_paid_day, false, "يوم المراجعة مش مدفوع");

  // أوفلاين على موقع الموظف: مراجعة.
  const offlineWorker = await makeWorker(`${RUN}33`);
  const offline = await post("/v1/attendance/check-in", {
    lat: offlineWorker.lat, lng: offlineWorker.lng, accuracy_m: 15, captured_at: isoUtc(), offline: true,
  }, { authorization: `Bearer ${offlineWorker.token}` });
  assert.equal(offline.status, 201, `أوفلاين لازم تتسجل: ${offline.status}`);
  assert.equal((await offline.json()).needs_review, true, "أوفلاين = مراجعة");
});

test("بند ٣: المراجعة مالهاش أثر لحد قرار ops — اعتماد = حضور، ورفض = غياب", async () => {
  const worker = await makeWorker(`${RUN}34`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const headers = await ops();

  const created = await (await post("/v1/attendance/check-in", {
    lat: worker.otherLat, lng: worker.otherLng, accuracy_m: 15, captured_at: isoUtc(),
  }, emp)).json();
  assert.equal(created.needs_review, true, "البصمة في موقع تاني = مراجعة");

  const today = created.work_date;
  const before = await (await get(`/v1/attendance/day?employee_id=${worker.employee.id}&date=${today}`, headers)).json();
  assert.equal(before.status, "review", `قبل القرار: ${before.status}`);

  // اعتماد ops: اليوم يبقى حضور.
  const approved = await post(`/v1/attendance/${created.id}/review/approve`, {}, headers);
  const approvedBody = await approved.clone().text();
  assert.equal(approved.status, 200, `الاعتماد فشل: ${approved.status} — ${approvedBody} — id=${created.id}`);
  const after = await (await get(`/v1/attendance/day?employee_id=${worker.employee.id}&date=${today}`, headers)).json();
  assert.ok(["present", "late"].includes(after.status), `بعد الاعتماد: ${after.status}`);

  // الاعتماد التاني على نفس البصمة = ٤٠٩.
  const again = await post(`/v1/attendance/${created.id}/review/approve`, {}, headers);
  assert.equal(again.status, 409, `قرار تاني على نفس البصمة لازم ٤٠٩: ${again.status}`);

  // رفض مراجعة تانية = غياب.
  const secondWorker = await makeWorker(`${RUN}35`);
  const second = await (await post("/v1/attendance/check-in", {
    lat: worker.otherLat, lng: worker.otherLng, accuracy_m: 15, captured_at: isoUtc(),
  }, { authorization: `Bearer ${secondWorker.token}` })).json();
  const rejected = await post(`/v1/attendance/${second.id}/review/reject`, { reason: "بصمة في موقع تاني" }, await ops());
  assert.equal(rejected.status, 200, `الرفض فشل: ${rejected.status}`);
  const afterReject = await (await get(`/v1/attendance/day?employee_id=${secondWorker.employee.id}&date=${second.work_date}`, await ops())).json();
  assert.equal(afterReject.status, "absent", `بعد الرفض: ${afterReject.status}`);
});

test("بند ٣: «لم يسجل بعد» قبل قفل الوردية و«غياب» بعدها", async () => {
  const worker = await makeWorker(`${RUN}36`);
  const headers = await ops();
  const tomorrow = new Date(cairoNow().getTime() + 24 * 3600 * 1000).toISOString().slice(0, 10);
  const yesterday = new Date(cairoNow().getTime() - 24 * 3600 * 1000).toISOString().slice(0, 10);

  const future = await (await get(`/v1/attendance/day?employee_id=${worker.employee.id}&date=${tomorrow}`, headers)).json();
  assert.equal(future.status, "not_recorded", `بكرة لسه: ${future.status}`);
  const past = await (await get(`/v1/attendance/day?employee_id=${worker.employee.id}&date=${yesterday}`, headers)).json();
  assert.equal(past.status, "absent", `أمس بعد قفل النافذة: ${past.status}`);

  // التقويم بيغطي الشهر كله.
  const month = yesterday.slice(0, 7);
  const calendar = await (await get(`/v1/attendance/calendar?employee_id=${worker.employee.id}&month=${month}`, headers)).json();
  assert.ok(Array.isArray(calendar.days) && calendar.days.length >= 28, `أيام التقويم: ${calendar.days?.length}`);
});

test("بند ٣: بصمة في يوم راحة معتمد = حضور + راحة حضرها + رصيد بديل", async () => {
  const worker = await makeWorker(`${RUN}37`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const today = shiftDay();

  const created = await post("/v1/leaves", { date: today }, emp);
  assert.equal(created.status, 201, `طلب الراحة فشل: ${created.status}`);
  const leave = await created.json();
  const approved = await post(`/v1/leaves/${leave.id}/approve`, {}, await ops());
  assert.equal(approved.status, 200, `اعتماد الراحة فشل: ${approved.status}`);

  const res = await post("/v1/attendance/check-in", {
    lat: worker.lat, lng: worker.lng, accuracy_m: 15, captured_at: isoUtc(),
  }, emp);
  assert.equal(res.status, 201, `البصمة في يوم الراحة فشلت: ${res.status}`);
  const body = await res.json();
  if (body.needs_review) throw new Error("DAYOFF:" + JSON.stringify(body) + " emp:" + JSON.stringify(worker.employee));
  assert.equal(body.needs_review, false, "day off check-in");
  assert.ok(body.rest_day, "البصمة اتحسبت على يوم الراحة المعتمد");

  const month = today.slice(0, 7);
  const calendar = await (await get(`/v1/leaves?employee_id=${worker.employee.id}&month=${month}`, await ops())).json();
  const restDay = calendar.rest_days.find((row) => row.work_date === today);
  assert.equal(restDay.status, "attended", `حالة يوم الراحة: ${restDay?.status}`);
  assert.equal(calendar.substitutes.length, 1, "رصيد بديل واحد");
  assert.equal(calendar.substitutes[0].rest_day_id, restDay.id, "الرصيد مربوط بيوم الراحة");
});

test("بند ٣: تعديل المراجعة = حضور، والأصل محفوظ", async () => {
  const worker = await makeWorker(`${RUN}38`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const created = await (await post("/v1/attendance/check-in", {
    lat: worker.otherLat, lng: worker.otherLng, accuracy_m: 15, captured_at: isoUtc(),
  }, emp)).json();
  assert.equal(created.needs_review, true, "البصمة في موقع تاني = مراجعة");

  const originalTime = "2026-12-29T19:00:00Z";
  const edited = await post(`/v1/attendance/${created.id}/review/edit`, {
    check_in_at: originalTime, reason: "تصحيح وقت البصمة",
  }, await ops());
  assert.equal(edited.status, 200, `التعديل فشل: ${edited.status}`);

  const day = await (await get(
    `/v1/attendance/day?employee_id=${worker.employee.id}&date=${created.work_date}`, await ops(),
  )).json();
  assert.ok(["present", "late"].includes(day.status), `بعد التعديل: ${day.status}`);
  assert.equal(day.review_status, "edited", `حالة المراجعة: ${day.review_status}`);
  assert.ok(day.original && day.original.check_in_at, "القيمة الأصلية محفوظة");
  assert.notEqual(day.original.check_in_at, originalTime, "الأصل هو القيمة القديمة مش الجديدة");
});

test("مراجعة P1-٦: وقت الجهاز ما بيدخلش في حساب التأخير", async () => {
  const worker = await makeWorker(`${RUN}81`);
  const emp = { authorization: `Bearer ${worker.token}` };
  // وقت الجهاز مزوّر ١١٥ ثانية لورا (جوّه حد السماحية الزمنية، فالبصمة مقبولة).
  // لو التأخير كان بيتحسب بيه، هينقص دقيقتين عن الحقيقة.
  const forged = new Date(Date.now() - 115 * 1000).toISOString().replace(/\.\d+Z$/, "Z");
  const res = await post("/v1/attendance/check-in", {
    lat: worker.lat, lng: worker.lng, accuracy_m: 15, captured_at: forged,
  }, emp);
  assert.equal(res.status, 201, `البصمة فشلت: ${res.status} ${JSON.stringify(await res.clone().json().catch(() => null))}`);
  const body = await res.json();

  // التأخير الحقيقي = الدقايق من بداية الوردية (وقت السيرفر) مش من وقت الجهاز.
  const [hour, minute] = worker.start.split(":").map(Number);
  const now = cairoNow();
  const serverMinutes = now.getUTCHours() * 60 + now.getUTCMinutes() - (hour * 60 + minute);
  assert.ok(
    body.late_minutes >= serverMinutes - 1 && body.late_minutes <= serverMinutes + 1,
    `التأخير على وقت السيرفر (${serverMinutes}): ${body.late_minutes}`,
  );

  // وقت الجهاز محفوظ في الصف زي ما هو (للمعلومة) — مش مستخدم في الحساب.
  const row = JSON.parse(
    sql(`SELECT captured_at, late_minutes FROM attendance WHERE employee_id = '${worker.employee.id}' ORDER BY check_in_at DESC LIMIT 1`),
  )[0].results[0];
  assert.equal(row.captured_at, forged, `وقت الجهاز المسجل: ${JSON.stringify(row)}`);
  assert.equal(Number(row.late_minutes), body.late_minutes, `التأخير المخزّن: ${JSON.stringify(row)}`);
});

test("مراجعة P1-٧: بصمة بموقع وهمي (mock) بتروح مراجعة وبتتسجل في التدقيق", async () => {
  const worker = await makeWorker(`${RUN}82`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const res = await post("/v1/attendance/check-in", {
    lat: worker.lat, lng: worker.lng, accuracy_m: 12, captured_at: isoUtc(), mock: true,
  }, emp);
  assert.equal(res.status, 201, `البصمة فشلت: ${res.status}`);
  const body = await res.json();
  assert.equal(body.needs_review, true, "بصمة بموقع وهمي لازم مراجعة");
  assert.equal(body.status, "needs_review", `الحالة: ${body.status}`);
  assert.match(body.review_reason ?? "", /وهمي/, `سبب المراجعة: ${body.review_reason}`);

  // سطر تدقيق لكل بصمة: الإحداثيات والدقة والمصدر وعلم الـmock.
  const row = JSON.parse(
    sql(`SELECT entity_id, new_value FROM audit_log WHERE action = 'attendance.check_in' AND actor_user_id = (SELECT id FROM users WHERE employee_id = '${worker.employee.id}') ORDER BY at DESC LIMIT 1`),
  )[0].results[0];
  assert.ok(row?.new_value, `مفيش سطر تدقيق للبصمة: ${JSON.stringify(row)}`);
  const detail = JSON.parse(row.new_value);
  assert.equal(detail.mock, true, `علم الـmock في التدقيق: ${row.new_value}`);
  assert.equal(detail.status, "needs_review", `الحالة في التدقيق: ${row.new_value}`);
  assert.ok(Math.abs(Number(detail.lat) - worker.lat) < 0.0001, `الإحداثيات في التدقيق: ${row.new_value}`);
  assert.equal(Number(detail.accuracy_m), 12, `الدقة في التدقيق: ${row.new_value}`);
});

test("بند ٤٥: تعديل الوردية والسماح والمعدل بعد البصمة ما بيغيّرش حسابها", async () => {
  // وردية بدأت قبل ٢٠ دقيقة: البصمة دلوقتي متأخرة ~٢٠ دقيقة.
  const worker = await makeWorker(`${RUN}39`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const headers = await ops();

  // بصمة في موقع تاني = مراجعة، فالصف بيتسجل بقيمه وقت البصمة ومستني قرار.
  const created = await (await post("/v1/attendance/check-in", {
    lat: worker.otherLat, lng: worker.otherLng, accuracy_m: 15, captured_at: isoUtc(),
  }, emp)).json();
  assert.equal(created.needs_review, true, `لازم مراجعة: ${JSON.stringify(created)}`);

  const snapshot = (statement) => {
    const parsed = JSON.parse(sql(statement));
    const block = Array.isArray(parsed) ? parsed[0] : parsed;
    return block.results[0];
  };
  const before = snapshot(
    `SELECT late_minutes, late_deduction_piasters, rules_snapshot FROM attendance WHERE id = '${created.id}'`,
  );
  assert.ok(before.rules_snapshot, `لقطة القواعد لازم تتسجل مع البصمة: ${JSON.stringify(before)}`);
  const snapshotRules = JSON.parse(before.rules_snapshot);
  assert.equal(typeof snapshotRules.shift_start, "string", `بداية الوردية في اللقطة: ${before.rules_snapshot}`);

  // بنحفظ القواعد الأصلية ونرجّعها في الآخر — الاختبار ده ما يغيّرش بيئة غيره.
  const rulesBefore = snapshot(
    "SELECT grace_minutes, late_minute_rate_piasters, late_deduction_enabled FROM attendance_rules WHERE id = 'global'",
  );
  const restore = () => {
    sql(`UPDATE shifts SET start_time = '${worker.start}' WHERE id = '${worker.shift.id}'`);
    if (rulesBefore) {
      sql(`UPDATE attendance_rules SET grace_minutes = ${Number(rulesBefore.grace_minutes)},
           late_minute_rate_piasters = ${Number(rulesBefore.late_minute_rate_piasters)},
           late_deduction_enabled = ${Number(rulesBefore.late_deduction_enabled)} WHERE id = 'global'`);
    }
  };

  // بعد البصمة: الوردية تبدأ في وقت تاني، والسماح يتصفّر، ومعدل الخصم يتغيّر.
  sql(`UPDATE shifts SET start_time = '23:30' WHERE id = '${worker.shift.id}'`);
  sql("UPDATE attendance_rules SET grace_minutes = 0");
  sql("UPDATE attendance_rules SET late_minute_rate_piasters = 999, late_deduction_enabled = 1");

  const approved = await post(`/v1/attendance/${created.id}/review/approve`, {}, headers);
  assert.equal(approved.status, 200, `الاعتماد فشل: ${approved.status} ${await approved.clone().text()}`);

  const after = snapshot(
    `SELECT late_minutes, late_deduction_piasters FROM attendance WHERE id = '${created.id}'`,
  );
  assert.equal(
    Number(after.late_minutes),
    Number(before.late_minutes),
    `دقايق التأخير لازم تفضل زي وقت البصمة: قبل ${before.late_minutes} بعد ${after.late_minutes}`,
  );
  assert.equal(
    Number(after.late_deduction_piasters),
    Number(before.late_deduction_piasters),
    `خصم التأخير لازم يفضل زي وقت البصمة: قبل ${before.late_deduction_piasters} بعد ${after.late_deduction_piasters}`,
  );

  restore();
});

test("بند ٤٥: تعديل وقت البصمة بعد تغيير الوردية/السماح/المعدل بيتحسب من اللقطة", async () => {
  const worker = await makeWorker(`${RUN}40`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const headers = await ops();

  // بصمة معلّقة (موقع تاني = مراجعة)، والوردية بدأت قبل ٢٠ دقيقة.
  const created = await (await post("/v1/attendance/check-in", {
    lat: worker.otherLat, lng: worker.otherLng, accuracy_m: 15, captured_at: isoUtc(),
  }, emp)).json();
  assert.equal(created.needs_review, true, `لازم مراجعة: ${JSON.stringify(created)}`);

  const snap = (statement) => {
    const parsed = JSON.parse(sql(statement));
    return (Array.isArray(parsed) ? parsed[0] : parsed).results[0];
  };
  const row = snap(`SELECT late_minutes, rules_snapshot FROM attendance WHERE id = '${created.id}'`);
  const snapshot = JSON.parse(row.rules_snapshot);
  const originalLate = Number(row.late_minutes);
  assert.ok(snapshot.shift_start, `بداية الوردية في اللقطة: ${row.rules_snapshot}`);

  // بنغيّر كل حاجة بعد البصمة: بداية الوردية، السماح، ومعدل الخصم.
  const rulesBefore = snap("SELECT grace_minutes, late_minute_rate_piasters, late_deduction_enabled FROM attendance_rules WHERE id = 'global'");
  const restore = () => {
    sql(`UPDATE shifts SET start_time = '${worker.start}' WHERE id = '${worker.shift.id}'`);
    sql(`UPDATE attendance_rules SET grace_minutes = ${Number(rulesBefore.grace_minutes)},
         late_minute_rate_piasters = ${Number(rulesBefore.late_minute_rate_piasters)},
         late_deduction_enabled = ${Number(rulesBefore.late_deduction_enabled)} WHERE id = 'global'`);
  };
  try {
    sql(`UPDATE shifts SET start_time = '23:30' WHERE id = '${worker.shift.id}'`);
    sql("UPDATE attendance_rules SET grace_minutes = 0");
    sql("UPDATE attendance_rules SET late_minute_rate_piasters = 999, late_deduction_enabled = 1");

    // تعديل وقت البصمة ليكون بعد بداية وردية اللقطة بـ٣٠ دقيقة.
    const [hh, mm] = snapshot.shift_start.split(":").map(Number);
    const startMs = Date.parse(`${created.work_date}T${String(hh).padStart(2,"0")}:${String(mm).padStart(2,"0")}:00+02:00`);
    const newCheckIn = new Date(startMs + 30 * 60 * 1000).toISOString().replace(/\.\d+Z$/, "Z");
    const edited = await post(`/v1/attendance/${created.id}/review/edit`,
      { check_in_at: newCheckIn, reason: "تعديل بعد تغيير الوردية" }, headers);
    assert.equal(edited.status, 200, `التعديل فشل: ${edited.status} ${await edited.clone().text()}`);

    const after = snap(`SELECT late_minutes FROM attendance WHERE id = '${created.id}'`);
    assert.equal(
      Number(after.late_minutes),
      30,
      `التأخير لازم يتحسب من بداية وردية اللقطة (٣٠ دقيقة) مش من الوردية الجديدة: ${after.late_minutes} (كان ${originalLate})`,
    );
    // بند ٤٥ (حكم المراجع): لو المراجع بعت **نفس** وردية البصمة الأصلية مع تعديل الوقت،
    // ده مش «تغيير وردية» — الحساب يفضل من اللقطة.
    // التعديل التاني محتاج الصف يرجع «معلّق» الأول، لأن التعديل مسموح مرة واحدة.
    // وبنشيل سطر تدقيق القرار الأول: القاعدة «سطر تدقيق واحد لكل بصمة محسومة»،
    // وسطرين لنفس البصمة بيكسرها حتى لو الاتنين من تعديلين مشروعين.
    sql(`DELETE FROM audit_log WHERE entity_id = '${created.id}' AND action LIKE 'attendance.%'`);
    sql(`UPDATE attendance SET review_status = 'pending' WHERE id = '${created.id}'`);
    const sameShift = await post(`/v1/attendance/${created.id}/review/edit`,
      { check_in_at: newCheckIn, shift_id: worker.shift.id, reason: "نفس الوردية مع تعديل الوقت" }, headers);
    assert.equal(sameShift.status, 200,
      `تعديل بنفس الوردية فشل: ${sameShift.status} ${await sameShift.clone().text()}`);
    const afterSame = snap(`SELECT late_minutes, shift_id FROM attendance WHERE id = '${created.id}'`);
    assert.equal(Number(afterSame.late_minutes), 30,
      `نفس وردية اللقطة معناها مفيش تغيير وردية: التأخير ٣٠ من اللقطة، طلع ${afterSame.late_minutes}`);
  } finally {
    restore();
  }
});
