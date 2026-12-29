/**
 * الجزء ٤ بند ٣ — البصمة وتحديد حالة اليوم (classify) والمراجعة.
 * القواعد: الموقع والنطاق، الوردية الأقرب، التأخير، بصمة واحدة في اليوم،
 * بره كل المواقع = رفض، موقع تاني = مراجعة، أوفلاين = مراجعة،
 * والمراجعة مالهاش أثر لحد قرار ops (اعتماد = حضور، رفض = غياب).
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const JOB = "11111111-1111-4111-8111-111111111111";
const RUN = String(Date.now()).slice(-2);

const call = (method, path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method,
    headers: { "content-type": "application/json", ...headers },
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

/** موقع + وردية تبدأ قبل ٢٠ دقيقة من دلوقتي (النافذة مفتوحة) + موظف مربوط بيهم. */
async function makeWorker(suffix, options = {}) {
  const headers = await ops();
  const start = hhmm(new Date(cairoNow().getTime() - 20 * 60 * 1000));
  const shift = await (await post("/v1/shifts", {
    name_ar: `وردية بصمة ${suffix}`, start_time: start, duration_min: 480,
  }, headers)).json();
  const site = await (await post("/v1/sites", {
    name_ar: `موقع بصمة ${suffix}`, lat: 31.2001, lng: 29.9187,
  }, headers)).json();
  const other = await (await post("/v1/sites", {
    name_ar: `موقع تاني ${suffix}`, lat: 31.2400, lng: 29.9600,
  }, headers)).json();
  for (const target of [site, other]) {
    const attached = await put(`/v1/sites/${target.id}/shifts`, { shift_ids: [shift.id] }, headers);
    assert.equal(attached.status, 200, `ربط الوردية بالموقع فشل: ${attached.status}`);
  }
  const employee = await (await post("/v1/employees", {
    name_ar: `موظف بصمة ${suffix}`,
    mobile: `0100006${suffix}`,
    national_id: `2900101666${suffix}`,
    job_id: JOB,
    shift_id: shift.id,
    site_id: site.id,
    hired_at: "2026-12-01",
    ...options,
  }, headers)).json();
  assert.ok(employee.id, `الموظف ما اتخلقش: ${JSON.stringify(employee)}`);
  await post("/v1/users", {
    mobile: `0100005${suffix}`, role_code: "employee", password: PASSWORD, employee_id: employee.id,
  }, headers);
  const first = await post("/v1/auth/login", {
    mobile: `0100005${suffix}`, password: PASSWORD, device_fingerprint: `device-emp-att-${suffix}`,
  });
  const temp = (await first.json()).token;
  const final = `Emp-Att-${suffix}!`;
  await post("/v1/auth/password", { current_password: PASSWORD, new_password: final }, { authorization: `Bearer ${temp}` });
  const login = await post("/v1/auth/login", {
    mobile: `0100005${suffix}`, password: final, device_fingerprint: `device-emp-att-${suffix}`,
  });
  return {
    token: (await login.json()).token,
    employee,
    site,
    other,
    shift,
    start,
  };
}

test("بند ٣: بصمة في الموقع والوردية = حضور، والتأخير محسوب", async () => {
  const worker = await makeWorker(`${RUN}31`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const today = cairoNow().toISOString().slice(0, 10);

  const res = await post("/v1/attendance/check-in", {
    lat: 31.2001, lng: 29.9187, accuracy_m: 15, captured_at: isoUtc(),
  }, emp);
  assert.equal(res.status, 201, `البصمة فشلت: ${res.status} ${JSON.stringify(await res.clone().json().catch(() => null))}`);
  const body = await res.json();
  assert.equal(body.work_date, today, `يوم العمل: ${body.work_date}`);
  assert.equal(body.needs_review, false, `مش المفروض تروح مراجعة: ${body.review_reason}`);
  assert.equal(body.status, "late", `٢٠ دقيقة بعد البداية والسماحية ١٥ = متأخر: ${body.status}`);
  assert.ok(body.late_minutes >= 15 && body.late_minutes <= 25, `دقايق التأخير: ${body.late_minutes}`);

  // بصمة تانية في نفس اليوم = ٤٠٩.
  const second = await post("/v1/attendance/check-in", {
    lat: 31.2001, lng: 29.9187, accuracy_m: 15, captured_at: isoUtc(),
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
  assert.equal(outside.status, 403, `بره كل المواقع لازم ٤٠٣: ${outside.status}`);

  // في موقع تاني من مواقع الشركة: تتسجل + مراجعة.
  const otherSite = await post("/v1/attendance/check-in", {
    lat: 31.2400, lng: 29.9600, accuracy_m: 15, captured_at: isoUtc(),
  }, emp);
  assert.equal(otherSite.status, 201, `موقع تاني لازم تتسجل: ${otherSite.status}`);
  const otherBody = await otherSite.json();
  assert.equal(otherBody.needs_review, true, "موقع تاني = مراجعة");
  assert.equal(otherBody.counts_as_paid_day, false, "يوم المراجعة مش مدفوع");

  // أوفلاين على موقع الموظف: مراجعة.
  const offlineWorker = await makeWorker(`${RUN}33`);
  const offline = await post("/v1/attendance/check-in", {
    lat: 31.2001, lng: 29.9187, accuracy_m: 15, captured_at: isoUtc(), offline: true,
  }, { authorization: `Bearer ${offlineWorker.token}` });
  assert.equal(offline.status, 201, `أوفلاين لازم تتسجل: ${offline.status}`);
  assert.equal((await offline.json()).needs_review, true, "أوفلاين = مراجعة");
});

test("بند ٣: المراجعة مالهاش أثر لحد قرار ops — اعتماد = حضور، ورفض = غياب", async () => {
  const worker = await makeWorker(`${RUN}34`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const headers = await ops();

  const created = await (await post("/v1/attendance/check-in", {
    lat: 31.2400, lng: 29.9600, accuracy_m: 15, captured_at: isoUtc(),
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
    lat: 31.2400, lng: 29.9600, accuracy_m: 15, captured_at: isoUtc(),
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
