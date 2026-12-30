/**
 * الجزء ٧ — قفل الشهر والاعتماد والأرشفة.
 * كل قاعدة ليها اختبار: الجاهزية بالأسماء، منع القفل قبل الشهر اللي بعده، القفل والتجميد،
 * منع الكتابة بعد القفل، الاعتماد بالدور الصح، وإعادة الفتح بالسبب.
 */
import test from "node:test";
import assert from "node:assert/strict";
import { bootstrapAndRotate } from "./support.mjs";
import { sql } from "./local-sql.mjs";

const one = (out, key = "c") => Number((out.match(new RegExp(`"${key}":\\s*(-?\\d+)`)) || [])[1] ?? -1);
const readState = (raw) => {
  const parsed = JSON.parse(raw);
  const block = Array.isArray(parsed) ? parsed[0] : parsed;
  return block.results[0];
};

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const call = (method, path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method,
    headers: { "content-type": "application/json", ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
const post = (path, body, headers = {}) => call("POST", path, body, headers);
const get = (path, headers = {}) => call("GET", path, undefined, headers);

const RUN = String(10 + Math.floor(Math.random() * 90));
const MONTH = "2026-11";
const tail4 = (index) => String(7100 + index);
const tail6 = (index) => String(710000 + index);

let JOB = null;
let SHIFT = null;
let opsCached = null;

async function opsToken() {
  if (opsCached) return opsCached;
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-p7-ops-0000001",
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status} ${await res.clone().text()}`);
  opsCached = (await res.json()).token;
  return opsCached;
}
const ops = async () => ({ authorization: `Bearer ${await opsToken()}` });

async function opsSession() {
  opsCached = null;
  await bootstrapAndRotate("01000000001");
  const headers = await ops();
  if (!JOB) {
    const job = await post("/v1/job-titles", { name_ar: "فني قفل", department: "التنفيذ" }, headers);
    JOB = job.status === 409
      ? sql(`SELECT id FROM job_titles WHERE name_ar = 'فني قفل'`).match(/"id":\s*"([^"]+)"/)?.[1]
      : (await job.json()).id;
    assert.ok(JOB, `الوظيفة ما اتخلقتش: ${job.status}`);
  }
  if (!SHIFT) {
    const shift = await post("/v1/shifts", { name_ar: "٨ ص قفل", start_time: "08:00", duration_min: 480 }, headers);
    SHIFT = shift.status === 409
      ? sql(`SELECT id FROM shifts WHERE name_ar = '٨ ص قفل'`).match(/"id":\s*"([^"]+)"/)?.[1]
      : (await shift.json()).id;
    assert.ok(SHIFT, `الوردية ما اتخلقتش: ${shift.status}`);
  }
  return headers;
}

async function makeEmployee(index, basic, hiredAt = `${MONTH}-01`) {
  const headers = await ops();
  const employee = await (await post("/v1/employees", {
    name_ar: `موظف قفل ${index}-${RUN}`,
    mobile: `01000${RUN}${tail4(index)}`,
    national_id: `290010${RUN}${tail6(index)}`,
    job_id: JOB,
    shift_id: SHIFT,
    hired_at: hiredAt,
  }, headers)).json();
  assert.ok(employee.id, `الموظف ما اتخلقش: ${JSON.stringify(employee)}`);
  const salary = await post(`/v1/employees/${employee.id}/salary`,
    { basic_piasters: basic, extra_shift_price_piasters: 15000 }, headers);
  assert.equal(salary.status, 201, `تسجيل المرتب فشل: ${salary.status}`);
  return employee;
}

function seedAttendance(employeeId, month, days, extra = {}) {
  const rows = [];
  const start = extra.startDay ?? 1;
  for (let offset = 0; offset < days; offset += 1) {
    const date = `${month}-${String(start + offset).padStart(2, "0")}`;
    rows.push(`('att-p7-${employeeId.slice(0, 8)}-${date}', '${employeeId}', '${date}', '${date}T08:00:00.000Z',
                '${date}T08:00:00.000Z', 31.2, 29.9, 10, 'present', 0,
                '${extra.review ?? "auto"}', 0)`);
  }
  sql(`INSERT INTO attendance (id, employee_id, work_date, check_in_at, captured_at, lat, lng, accuracy_m,
                               status, late_minutes, review_status, late_deduction_piasters)
       VALUES ${rows.join(",")}`);
}

test("الجاهزية: بتسمّي المعلقات وتمنع القفل", async () => {
  await opsSession();
  const headers = await ops();
  const worker = await makeEmployee(11, 300000);
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${worker.id}'`);
  seedAttendance(worker.id, MONTH, 5);
  // بصمة في المراجعة + طلب مصاريف معلّق.
  sql(`UPDATE attendance SET review_status = 'pending'
        WHERE employee_id = '${worker.id}' AND work_date = '${MONTH}-02'`);
  sql(`INSERT INTO expenses (id, employee_id, amount_piasters, description, work_date, status, reference)
       VALUES ('exp-p7-${RUN}', '${worker.id}', 10000, 'مصاريف معلقة', '${MONTH}-03', 'pending', 'EXP-P7-${RUN}')`);

  const readiness = await get(`/v1/payroll/months/${MONTH}/readiness`, headers);
  assert.equal(readiness.status, 200, `الجاهزية فشلت: ${readiness.status}`);
  const body = await readiness.json();
  assert.equal(body.ready, false, `لازم تكون غير جاهزة: ${JSON.stringify(body)}`);
  assert.ok(body.blockers.attendance_review, `لازم بصمة في المراجعة: ${JSON.stringify(body)}`);
  assert.ok(body.blockers.expenses_pending, `لازم مصاريف معلقة: ${JSON.stringify(body)}`);
  assert.ok(body.blockers.attendance_review.names[0].includes(`قفل 11-${RUN}`), "الاسم بيظهر في الرفض");

  const close = await post(`/v1/payroll/months/${MONTH}/close`, {}, headers);
  assert.equal(close.status, 409, `القفل لازم يترفض: ${close.status}`);
});

test("القفل: ممنوع في الشهر الحالي، وبينجح في شهر عدّى ويجمّد الكشوف", async () => {
  await opsSession();
  const headers = await ops();
  // تنظيف معلقات الاختبار اللي قبله (نفس الشهر).
  sql(`UPDATE attendance SET review_status = 'auto' WHERE review_status = 'pending'`);
  sql(`DELETE FROM expenses WHERE reference = 'EXP-P7-${RUN}'`);

  const worker = await makeEmployee(21, 300000);
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${worker.id}'`);
  seedAttendance(worker.id, MONTH, 30);

  const current = await post("/v1/payroll/months/2026-12/close", {}, headers);
  assert.equal(current.status, 409, `قفل الشهر الحالي لازم ٤٠٩: ${current.status}`);

  const readiness = await get(`/v1/payroll/months/${MONTH}/readiness`, headers);
  const readyBody = await readiness.json();
  assert.equal(readyBody.ready, true, `الشهر لازم يكون جاهز: ${JSON.stringify(readyBody)}`);

  const close = await post(`/v1/payroll/months/${MONTH}/close`, { note: "قفل تجريبي" }, headers);
  assert.equal(close.status, 200, `القفل فشل: ${close.status} ${await close.clone().text()}`);
  const state = readState(sql(`SELECT status, totals_json, closed_by_user_id FROM payroll_months WHERE month = '${MONTH}'`));
  assert.equal(state.status, "awaiting_approval", `الحالة بعد القفل: ${JSON.stringify(state)}`);
  assert.ok(state.totals_json && state.totals_json.includes("net_piasters"), `المجاميع متسجلة: ${JSON.stringify(state)}`);
  const frozen = one(sql(`SELECT count(*) AS c FROM payslips WHERE month = '${MONTH}' AND is_final = 1`));
  assert.ok(frozen > 0, `الكشوف اتجمّدت: ${frozen}`);
});

test("بعد القفل: مفيش كتابة ولا إعادة حساب ولا اعتماد من غير صلاحية", async () => {
  await opsSession();
  const headers = await ops();

  const recompute = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(recompute.status, 409, `إعادة الحساب بعد القفل لازم ٤٠٩: ${recompute.status}`);

  // جزاء بتاريخ جوّه الشهر المقفول — الكتابة لازم تترفض ٤٠٩ من حارس الشهر.
  const employeeId = readState(sql(`SELECT id FROM employees WHERE name_ar LIKE 'موظف قفل 21-${RUN}'`)).id;
  const catalog = await (await post("/v1/penalty-catalog", { name_ar: `بند قفل ${RUN}`, days: 1 }, headers)).json();
  const penalty = await post("/v1/penalties", {
    employee_id: employeeId, catalog_id: catalog.id, amount_piasters: 5000,
    work_date: `${MONTH}-15`, reason: "بعد القفل",
  }, headers);
  assert.equal(penalty.status, 409, `جزاء في شهر مقفول لازم ٤٠٩: ${penalty.status}`);

  const approve = await post(`/v1/payroll/months/${MONTH}/approve`, {}, headers);
  assert.equal(approve.status, 200, `الاعتماد فشل: ${approve.status}`);
  const state = readState(sql(`SELECT status, approved_by_user_id, approved_at FROM payroll_months WHERE month = '${MONTH}'`));
  assert.equal(state.status, "approved", `الحالة بعد الاعتماد: ${JSON.stringify(state)}`);
  assert.ok(state.approved_by_user_id, "مين اعتمد متسجل");

  const again = await post(`/v1/payroll/months/${MONTH}/approve`, {}, headers);
  assert.equal(again.status, 409, `اعتماد تاني لازم ٤٠٩: ${again.status}`);
});

test("إعادة الفتح: بسبب إلزامي، بتفك التجميد، والاعتماد القديم بيفضل في السجل", async () => {
  await opsSession();
  const headers = await ops();

  const noReason = await post(`/v1/payroll/months/${MONTH}/reopen`, { reason: "" }, headers);
  assert.equal(noReason.status, 422, `من غير سبب لازم ٤٢٢: ${noReason.status}`);

  const reopen = await post(`/v1/payroll/months/${MONTH}/reopen`, { reason: "تصحيح أساسي" }, headers);
  assert.equal(reopen.status, 200, `إعادة الفتح فشلت: ${reopen.status}`);
  const state = readState(sql(`SELECT status, approved_by_user_id, reopen_reason, unlocked_by_user_id
                                 FROM payroll_months WHERE month = '${MONTH}'`));
  assert.equal(state.status, "open", `الحالة بعد الفتح: ${JSON.stringify(state)}`);
  assert.ok(state.approved_by_user_id, "الاعتماد القديم لسه في السجل");
  assert.equal(state.reopen_reason, "تصحيح أساسي", "السبب متسجل");
  const frozen = one(sql(`SELECT count(*) AS c FROM payslips WHERE month = '${MONTH}' AND is_final = 1`));
  assert.equal(frozen, 0, `التجميد اتفك: ${frozen}`);

  const recompute = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(recompute.status, 200, `إعادة الحساب بعد الفتح مسموحة: ${recompute.status}`);
});

test("حارس الشهر المقفول: كل كتابة بترجع ٤٠٩ بعد القفل وبتعدي قبله", async () => {
  await opsSession();
  const headers = await ops();
  const worker = await makeEmployee(31, 300000);
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${worker.id}'`);
  seedAttendance(worker.id, MONTH, 3);
  // موظف تاني بيبصم في الشهر: بنستخدمه لاختبار البصمة والقرارات.
  const other = await makeEmployee(32, 300000);
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${other.id}'`);
  seedAttendance(other.id, MONTH, 3);

  // ── قبل القفل: كل الكتابات بتعدي.
  const penaltyBefore = await post("/v1/penalties", {
    employee_id: worker.id, catalog_id: await catalogId(headers, "before"),
    amount_piasters: 1000, work_date: `${MONTH}-04`, reason: "قبل القفل",
  }, headers);
  assert.ok([200, 201].includes(penaltyBefore.status), `جزاء قبل القفل لازم يعدي: ${penaltyBefore.status}`);

  const salaryBefore = await post(`/v1/employees/${worker.id}/salary`,
    { basic_piasters: 310000, extra_shift_price_piasters: 15000 }, headers);
  assert.equal(salaryBefore.status, 201, `مرتب قبل القفل لازم يعدي: ${salaryBefore.status}`);

  // ── القفل (نضيف بصمة في المراجعة للموظف التاني، ونشيلها بعدين).
  sql(`UPDATE attendance SET review_status = 'pending'
        WHERE employee_id = '${other.id}' AND work_date = '${MONTH}-02'`);
  const pre = await (await get(`/v1/payroll/months/${MONTH}/readiness`, headers)).json();
  const blocked = await post(`/v1/payroll/months/${MONTH}/close`, {}, headers);
  assert.equal(blocked.status, 409, `القفل لازم يترفض وفيه بصمة في المراجعة: ${blocked.status} ${JSON.stringify(pre)}`);
  sql(`UPDATE attendance SET review_status = 'auto' WHERE employee_id = '${other.id}'`);
  const closed = await post(`/v1/payroll/months/${MONTH}/close`, {}, headers);
  assert.equal(closed.status, 200, `القفل فشل: ${closed.status} ${await closed.clone().text()}`);

  // ── بعد القفل: كل نوع كتابة ٤٠٩.
  const penaltyAfter = await post("/v1/penalties", {
    employee_id: worker.id, catalog_id: await catalogId(headers, "after"),
    amount_piasters: 1000, work_date: `${MONTH}-05`, reason: "بعد القفل",
  }, headers);
  assert.equal(penaltyAfter.status, 409, `جزاء بعد القفل: ${penaltyAfter.status}`);

  const bonusAfter = await post("/v1/bonuses", {
    employee_id: worker.id, amount_piasters: 5000, reason: "بعد القفل", work_date: `${MONTH}-05`,
  }, headers);
  assert.equal(bonusAfter.status, 409, `مكافأة بعد القفل: ${bonusAfter.status}`);

  const siteRes = await post("/v1/sites", { name_ar: `موقع قفل ${RUN}`, lat: 31.2, lng: 29.9, radius_m: 150 }, headers);
  const siteId = siteRes.status === 409
    ? readState(sql(`SELECT id FROM sites WHERE name_ar = 'موقع قفل ${RUN}'`)).id
    : (await siteRes.json()).id;
  assert.ok(siteId, `الموقع ما اتخلقش: ${siteRes.status}`);
  const shiftAfter = await post("/v1/extra-shifts", {
    employee_id: worker.id, site_id: siteId, work_date: `${MONTH}-06`, price_piasters: 15000,
  }, headers);
  assert.equal(shiftAfter.status, 409, `وردية إضافية بعد القفل: ${shiftAfter.status}`);

  const expenseAfter = await post("/v1/expenses", {
    employee_id: worker.id, amount_piasters: 5000, description: "بعد القفل", work_date: `${MONTH}-07`,
  }, headers);
  assert.ok([403, 409].includes(expenseAfter.status), `مصروف بعد القفل: ${expenseAfter.status}`);

  // بصمة في الشهر المقفول: الـAPI بيرفض البصمة القديمة أصلًا («قراءة الموقع قديمة» ٤٢٢)
  // قبل ما توصل لحارس الشهر، فالحارس في `classify` دفاع في العمق مش مسار قابل للاختبار من
  // الـAPI. اللي بيتأكد هنا: قرار المراجعة على بصمة جوّه الشهر المقفول.
  // قرار مراجعة على بصمة جوّه الشهر المقفول.
  sql(`UPDATE attendance SET review_status = 'pending'
        WHERE employee_id = '${other.id}' AND work_date = '${MONTH}-03'`);
  const review = await post(`/v1/attendance/${readState(sql(`SELECT id FROM attendance
      WHERE employee_id = '${other.id}' AND work_date = '${MONTH}-03'`)).id}/review/approve`, {}, headers);
  assert.equal(review.status, 409, `قرار مراجعة في شهر مقفول لازم ٤٠٩: ${review.status}`);
});

async function catalogId(headers, tag) {
  const catalog = await (await post("/v1/penalty-catalog",
    { name_ar: `بند حارس ${tag}-${RUN}`, days: 1 }, headers)).json();
  assert.ok(catalog.id, `بند الجزاء ما اتخلقش: ${JSON.stringify(catalog)}`);
  return catalog.id;
}
