/**
 * الجزء ٦ — المرتب وكشف الشهر.
 * كل قاعدة ليها اختبار: المعادلة والتقريب مرة واحدة، الأيام المدفوعة والراحة والسقوف،
 * ترتيب الخصم كإعداد، «غير مخصوم»، مجموع السطور = الصافي، والصلاحيات والشهر المستقبلي.
 */
import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { bootstrapAndRotate } from "./support.mjs";

import { sql } from "./local-sql.mjs";
const one = (out, key = "c") => Number((out.match(new RegExp(`"${key}":\\s*(-?\\d+)`)) || [])[1] ?? -1);
/** نتيجة استعلام واحدة ككائن (بدل regex) — بنستخدمها لما نحتاج نصوص مش أرقام. */
const readState = (raw) => {
  const parsed = JSON.parse(raw);
  const block = Array.isArray(parsed) ? parsed[0] : parsed;
  return block.results[0];
};

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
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

const RUN = String(10 + Math.floor(Math.random() * 90)); // كود السويت، متجدد كل تشغيل عشان الاختبارات تتعاد على نفس القاعدة
/** الشهر الحالي بتوقيت القاهرة — الاختبارات بتحسب على تاريخ التشغيل مش شهر ثابت. */
const MONTH = (() => {
  // الشهر اللي فات كامل: كل أيامه عدّت، فالحساب مش بيتأثر بالنهارده ولا بالساعة.
  const now = new Date(Date.now() + 2 * 60 * 60 * 1000);
  now.setUTCDate(1);
  now.setUTCMonth(now.getUTCMonth() - 1);
  return now.toISOString().slice(0, 7);
})();
const tail4 = (index) => String(6100 + index);
const tail6 = (index) => String(610000 + index);

let JOB = null;
let SHIFT = null;
let opsCached = null;

async function opsToken() {
  if (opsCached) return opsCached;
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-payroll-ops-main",
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status}`);
  opsCached = (await res.json()).token;
  return opsCached;
}
const ops = async () => ({ authorization: `Bearer ${await opsToken()}` });

async function opsSession() {
  opsCached = null;
  await bootstrapAndRotate("01000000001");
  const headers = await ops();
  // الوظيفة والوردية بيتعملوا مرة واحدة؛ لو موجودين من تشغيل سابق على نفس القاعدة (٤٠٩)
  // بنقرا الـid من القاعدة — الاختبارات مستقلة عن ترتيب التشغيل.
  if (!JOB) {
    const job = await post("/v1/job-titles", { name_ar: "فني مرتبات", department: "التنفيذ" }, headers);
    JOB = job.status === 409
      ? sql(`SELECT id FROM job_titles WHERE name_ar = 'فني مرتبات'`).match(/"id":\s*"([^"]+)"/)?.[1]
      : (await job.json()).id;
    assert.ok(JOB, `إنشاء الوظيفة فشل: ${job.status}`);
  }
  if (!SHIFT) {
    const shift = await post("/v1/shifts", { name_ar: "٨ ص مرتبات", start_time: "08:00", duration_min: 480 }, headers);
    SHIFT = shift.status === 409
      ? sql(`SELECT id FROM shifts WHERE name_ar = '٨ ص مرتبات'`).match(/"id":\s*"([^"]+)"/)?.[1]
      : (await shift.json()).id;
    assert.ok(SHIFT, `إنشاء الوردية فشل: ${shift.status}`);
  }
  return headers;
}

/** موظف جديد بمرتب. */
async function makeEmployee(index, basic) {
  const headers = await ops();
  const employee = await (await post("/v1/employees", {
    name_ar: `موظف مرتب ${index}-${RUN}`,
    mobile: `01000${RUN}${tail4(index)}`,
    national_id: `290010${RUN}${tail6(index)}`,
    job_id: JOB,
    shift_id: SHIFT,
    hired_at: `${MONTH}-01`,
  }, headers)).json();
  assert.ok(employee.id, `الموظف ما اتخلقش: ${JSON.stringify(employee)}`);
  const salary = await post(`/v1/employees/${employee.id}/salary`,
    { basic_piasters: basic, extra_shift_price_piasters: 15000 }, headers);
  assert.equal(salary.status, 201, `تسجيل المرتب فشل: ${salary.status}`);
  // سعر المرتب لازم يسري من أول الشهر اللي بنحسبه، مش من تاريخ التشغيل — وإلا الشهر
  // اللي فات مالوش سعر والحساب بيطلع صفر.
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${employee.id}'`);
  return employee;
}

/** صفوف حضور لشهر معيّن (أيام ١..N). */
function seedAttendance(employeeId, month, days, extra = {}) {
  const rows = [];
  const start = extra.startDay ?? 1;
  for (let offset = 0; offset < days; offset += 1) {
    const day = start + offset;
    const date = `${month}-${String(day).padStart(2, "0")}`;
    rows.push(`('att-${employeeId.slice(0, 8)}-${date}', '${employeeId}', '${date}', '${date}T08:00:00.000Z',
                '${date}T08:00:00.000Z', 31.2, 29.9, 10, '${extra.status ?? "present"}', ${extra.late ?? 0},
                '${extra.review ?? "auto"}', ${extra.deduction ?? 0})`);
  }
  sql(`INSERT INTO attendance (id, employee_id, work_date, check_in_at, captured_at, lat, lng, accuracy_m,
                               status, late_minutes, review_status, late_deduction_piasters)
       VALUES ${rows.join(",")}`);
}


/**
 * جزاء نشط معتمد بمبلغ محدد. الكتالوج بيتعمل من الـAPI (عشان المفتاح الأجنبي)،
 * وصف الجزاء نفسه بيتزرع في القاعدة **مش من الـAPI**: حارس السقف في الجزء ٥ بيمنع
 * الوصول لحالة «الخصم أكبر من السقف» من باب الـAPI، والحالة دي بتحصل واقعيًا لما
 * الأساسي يتغيّر أو خصم تأخير يظهر بعد كده — وهي بالظبط اللي الجزء ٦ بيعالجها.
 */
async function seedPenalty(employeeId, month, amount, tag) {
  const headers = await ops();
  const catalog = await (await post("/v1/penalty-catalog",
    { name_ar: `جزاء مرتب ${tag}-${RUN}`, days: 1 }, headers)).json();
  assert.ok(catalog.id, `بند الجزاء ما اتخلقش: ${JSON.stringify(catalog)}`);
  sql(`INSERT INTO penalties (id, employee_id, catalog_id, amount_piasters, work_date, reason, status,
                              ops_approval_status, reference)
       VALUES ('pen-${tag}-${RUN}', '${employeeId}', '${catalog.id}', ${amount}, '${month}-06',
               'جزاء مرتب', 'active', 'not_required', 'PEN-${tag}-${RUN}')`);
}

const payslip = (month, employeeId) => sql(
  `SELECT paid_days, rest_days, earned_piasters, bonuses_piasters, extra_shifts_piasters,
          expenses_piasters, penalties_piasters, late_deduction_piasters,
          expenses_applied_piasters, penalties_applied_piasters, late_applied_piasters,
          deductions_applied_piasters, net_piasters, is_final
     FROM payslips WHERE month = '${month}' AND employee_id = '${employeeId}'`);

const lineSum = (month, employeeId) => sql(
  `SELECT COALESCE(SUM(CASE WHEN direction = 'addition' THEN amount_piasters ELSE -amount_piasters END), 0) AS c
     FROM payslip_lines l JOIN payslips p ON p.id = l.payslip_id
    WHERE p.month = '${month}' AND p.employee_id = '${employeeId}'`);

test("المعادلة: أساسي ٥٠٠٠ و٢٠ يوم مدفوعة = ٣٣٣٣٣٣ قرش بالظبط", async () => {
  await opsSession();
  const worker = await makeEmployee(11, 500000);
  const id = worker.id;
  // مدى ٢٠ يوم بالظبط (تعيين ١٢ ديسمبر) و٢٠ يوم حضور ⇒ مفيش أيام فاضية ⇒ مفيش راحة.
  sql(`UPDATE employees SET hired_at = '${MONTH}-12' WHERE id = '${id}'`);
  seedAttendance(id, `${MONTH}`, 20, { startDay: 12 });
  const headers = await ops();
  const computed = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(computed.status, 200, `الحساب فشل: ${computed.status} ${await computed.clone().text()}`);
  const row = payslip(`${MONTH}`, id);
  assert.equal(one(row, "earned_piasters"), 333333, `المستحق لازم ٣٣٣٣٣٣: ${row}`);
  assert.equal(one(row, "paid_days"), 20, "٢٠ يوم مدفوعة");
  assert.equal(one(row, "net_piasters"), 333333, "الصافي = المستحق");
  assert.equal(one(lineSum(`${MONTH}`, id)), 333333, "مجموع السطور = الصافي");
});

test("التوزيع: جزاءات ← مصاريف ← تأخير، واللي مايلحقش ما يتخصمش", async () => {
  await opsSession();
  const worker = await makeEmployee(21, 300000); // ٣٠٠٠ جنيه
  const id = worker.id;
  seedAttendance(id, `${MONTH}`, 30);
  // مصاريف ٢٠٠٠ + جزاء ١٠٠٠ + تأخير ٥٠٠، والأرضية ٥٠٠ ⇒ السقف ٢٥٠٠.
  sql(`INSERT INTO expenses (id, employee_id, amount_piasters, description, work_date, status, reference)
       VALUES ('exp-p6-${RUN}', '${id}', 200000, 'مصاريف', '${MONTH}-05', 'approved', 'EXP-P6-${RUN}')`);
  await seedPenalty(id, `${MONTH}`, 100000, "a"); // ١٠٠٠ جنيه
  sql(`UPDATE attendance SET status = 'late', late_minutes = 20, late_deduction_piasters = 50000
        WHERE employee_id = '${id}' AND work_date = '${MONTH}-07'`);

  const headers = await ops();
  const computed = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(computed.status, 200, `الحساب فشل: ${computed.status}`);

  const row = payslip(`${MONTH}`, id);
  // الترتيب الافتراضي (قرار ٣٠ ديسمبر): جزاءات ← مصاريف ← تأخير. المساحة = ٣٠٠٠ − ٥٠٠ = ٢٥٠٠.
  assert.equal(one(row, "penalties_applied_piasters"), 100000, `الجزاء ١٠٠٠ كامل: ${row}`);
  assert.equal(one(row, "expenses_applied_piasters"), 140000, `المصاريف ١٤٠٠ بس: ${row}`);
  assert.equal(one(row, "late_applied_piasters"), 0, `التأخير صفر: ${row}`);
  assert.equal(one(row, "deductions_applied_piasters"), 240000, "إجمالي المطبّق = السقف");
  assert.equal(one(row, "net_piasters"), 50000, `الصافي ٥٠٠ جنيه: ${row}`);
  assert.equal(one(lineSum(`${MONTH}`, id)), 50000, "مجموع السطور = الصافي");

  const unapplied = sql(`SELECT count(*) AS c FROM payslip_lines l JOIN payslips p ON p.id = l.payslip_id
                          WHERE p.month = '${MONTH}' AND p.employee_id = '${id}' AND l.applied = 0`);
  assert.equal(one(unapplied), 2, `سطرين «غير مخصوم» (الجزاء والتأخير): ${unapplied}`);
  const note = sql(`SELECT description FROM payslip_lines l JOIN payslips p ON p.id = l.payslip_id
                     WHERE p.month = '${MONTH}' AND p.employee_id = '${id}' AND l.applied = 0 LIMIT 1`);
  assert.match(note, /غير مخصوم/, "السطر بيوضح إنه غير مخصوم");
  assert.match(note, /100000|50000|140000|200000/, "السطر بيوضح الأصلي والمخصوم");
});

test("الراحة والسقوف: موظف اتوظف نص الشهر", async () => {
  await opsSession();
  const worker = await makeEmployee(31, 300000);
  const id = worker.id;
  sql(`UPDATE employees SET hired_at = '${MONTH}-16' WHERE id = '${id}'`);
  seedAttendance(id, `${MONTH}`, 10, { startDay: 16 });

  const headers = await ops();
  await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  const row = payslip(`${MONTH}`, id);
  // مدى ١٦..٣١ = ١٦ يوم، حضور ١٠، ومفيش أيام راحة **مسجلة** ⇒ الأيام الفاضية غياب غير مدفوع.
  assert.equal(one(row, "paid_days"), 10, `الأيام المدفوعة ١٠: ${row}`);
  assert.equal(one(row, "rest_days"), 0, `أيام الراحة ٠ (الفاضي مش راحة): ${row}`);
  assert.equal(one(row, "earned_piasters"), 100000, `المستحق = ٣٠٠٠ × ١٠ ÷ ٣٠ = ١٠٠٠ جنيه: ${row}`);
});

test("ترتيب الخصم إعداد: تغييره من الأدمن بيغيّر النتيجة", async () => {
  await opsSession();
  const worker = await makeEmployee(41, 300000);
  const id = worker.id;
  seedAttendance(id, `${MONTH}`, 30);
  sql(`INSERT INTO expenses (id, employee_id, amount_piasters, description, work_date, status, reference)
       VALUES ('exp-p6b-${RUN}', '${id}', 200000, 'مصاريف', '${MONTH}-05', 'approved', 'EXP-P6B-${RUN}')`);
  await seedPenalty(id, `${MONTH}`, 100000, "b");

  const headers = await ops();
  const first = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(first.status, 200, `الحساب الأول فشل: ${first.status}`);
  assert.equal(one(payslip(`${MONTH}`, id), "penalties_applied_piasters"), 100000,
    "الافتراضي (قرار ٣٠ ديسمبر): الجزاءات الأول");

  const changed = await put("/v1/settings/payroll.deduction_order", { value: "expenses,penalties,late" }, headers);
  assert.equal(changed.status, 200, `تغيير الإعداد فشل: ${changed.status}`);
  try {
    const second = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
    assert.equal(second.status, 200, `الحساب التاني فشل: ${second.status}`);
    const row = payslip(`${MONTH}`, id);
    assert.equal(one(row, "expenses_applied_piasters"), 200000, `المصاريف بقت الأول: ${row}`);
    assert.equal(one(row, "penalties_applied_piasters"), 40000, `الجزاء ٤٠٠ بس: ${row}`);
    assert.equal(one(row, "deductions_applied_piasters"), 240000, "السقف زي ما هو");
  } finally {
    await put("/v1/settings/payroll.deduction_order", { value: "penalties,expenses,late" }, headers);
  }
});

test("الشهر المستقبلي مرفوض، والموظف مايشوفش كشفه قبل اعتماد الشهر", async () => {
  await opsSession();
  const worker = await makeEmployee(51, 300000);
  const id = worker.id;
  seedAttendance(id, `${MONTH}`, 5);
  const headers = await ops();

  const future = await post("/v1/payroll/months/2027-06/compute", {}, headers);
  assert.equal(future.status, 422, `الشهر المستقبلي لازم ٤٢٢: ${future.status}`);

  await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  // حساب الموظف لنفسه: محتاج يوزر مربوط بالموظف.
  await post("/v1/users", {
    mobile: `01001${RUN}${tail4(51)}`, role_code: "employee", password: PASSWORD, employee_id: id,
  }, headers);
  const first = await post("/v1/auth/login", {
    mobile: `01001${RUN}${tail4(51)}`, password: PASSWORD, device_fingerprint: "device-p6-emp-000001",
  });
  assert.equal(first.status, 200, `دخول الموظف فشل: ${first.status} ${await first.clone().text()}`);
  const temp = (await first.json()).token;
  await post("/v1/auth/password", { current_password: PASSWORD, new_password: "Emp-P6-Pass-1" },
    { authorization: `Bearer ${temp}` });
  const login = await post("/v1/auth/login", {
    mobile: `01001${RUN}${tail4(51)}`, password: "Emp-P6-Pass-1", device_fingerprint: "device-p6-emp-000001",
  });
  const emp = { authorization: `Bearer ${(await login.json()).token}` };

  const before = await get(`/v1/me/payslip?month=${MONTH}`, emp);
  assert.equal(before.status, 403, `قبل الاعتماد ممنوع: ${before.status}`);

  sql(`INSERT OR REPLACE INTO payroll_months (month, status, approved_at) VALUES ('${MONTH}', 'approved', strftime('%Y-%m-%dT%H:%M:%fZ','now'))`);
  const after = await get(`/v1/me/payslip?month=${MONTH}`, emp);
  assert.equal(after.status, 200, `بعد الاعتماد مسموح: ${after.status}`);
  const body = await after.json();
  assert.equal(body.payslip.employee_id, id, "كشفه هو بس");
  // تنظيف: الشهر رجع مفتوح عشان الاختبارات اللي بعده تحسب (الجزء ٧ بيمنع الحساب في شهر مقفول).
  sql(`DELETE FROM payroll_months WHERE month = '${MONTH}'`);
});

test("الراحة من السجلات: ١٠ حضور + ١٠ غياب + ٤ راحات معتمدة ⇒ مدفوع ١٤", async () => {
  await opsSession();
  const worker = await makeEmployee(61, 300000); // ٣٠٠٠ جنيه ⇒ ١٠٠ جنيه/يوم
  const id = worker.id;
  sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${id}'`);
  // الأساسي لازم يبدأ مع نفس الشهر، وإلا الشهر مالوش سعر (makeEmployee بيحط تاريخ النهارده).
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${id}'`);
  seedAttendance(id, `${MONTH}`, 10); // ١..١٠ حضور
  // ١١..٢٠ غياب (مفيش صفوف حضور)، و١١..١٤ راحات مسجلة ومعتمدة.
  sql(`INSERT INTO rest_days (id, employee_id, work_date, status, source) VALUES
        ('rd-${RUN}-11', '${id}', '${MONTH}-11', 'approved', 'request'),
        ('rd-${RUN}-12', '${id}', '${MONTH}-12', 'approved', 'request'),
        ('rd-${RUN}-13', '${id}', '${MONTH}-13', 'approved', 'request'),
        ('rd-${RUN}-14', '${id}', '${MONTH}-14', 'approved', 'request')`);

  const headers = await ops();
  const computed = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(computed.status, 200, `الحساب فشل: ${computed.status}`);
  const row = payslip(`${MONTH}`, id);
  assert.equal(one(row, "rest_days"), 4, `أربع راحات مسجلة: ${row}`);
  assert.equal(one(row, "paid_days"), 13, `مدفوع ١٣ = ٣٠ − ١٧ غياب (١٠ حضور + ٤ راحة): ${row}`);
  assert.equal(one(row, "earned_piasters"), 130000, `المستحق ١٣ يوم = ١٣٠٠ جنيه: ${row}`);
  assert.equal(one(lineSum(`${MONTH}`, id)), 130000, "مجموع السطور = الصافي");
});

test("الإيقاف والعودة: أيام ١٠–١٩ غير مدفوعة والمدى بيرجع يبدأ من العودة", async () => {
  await opsSession();
  const worker = await makeEmployee(71, 300000);
  const id = worker.id;
  sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${id}'`);
  // الأساسي لازم يبدأ مع نفس الشهر، وإلا الشهر مالوش سعر (makeEmployee بيحط تاريخ النهارده).
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${id}'`);
  seedAttendance(id, `${MONTH}`, 9); // ١..٩
  seedAttendance(id, `${MONTH}`, 11, { startDay: 20 }); // ٢٠..٣٠
  sql(`INSERT INTO employee_status_history (id, employee_id, status, effective_at) VALUES
        ('sh-${RUN}-s', '${id}', 'suspended', '${MONTH}-10T00:00:00.000Z'),
        ('sh-${RUN}-a', '${id}', 'active', '${MONTH}-20T00:00:00.000Z')`);

  const headers = await ops();
  const computed = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(computed.status, 200, `الحساب فشل: ${computed.status}`);
  const row = payslip(`${MONTH}`, id);
  assert.equal(one(row, "paid_days"), 20, `٢٠ يوم مدفوعة (١–٩ و٢٠–٣٠): ${row}`);
  assert.equal(one(row, "earned_piasters"), 200000, `المستحق ٢٠ يوم = ٢٠٠٠ جنيه: ${row}`);
  const range = sql(`SELECT json_extract(notes_json, '$.range_days') AS c FROM payslips
                      WHERE month = '${MONTH}' AND employee_id = '${id}'`);
  assert.equal(one(range), 21, `المدى ٣١ − ١٠ أيام إيقاف = ٢١: ${range}`);
  const suspLines = sql(`SELECT count(*) AS c FROM payslip_lines l JOIN payslips p ON p.id = l.payslip_id
                          WHERE p.month = '${MONTH}' AND p.employee_id = '${id}' AND l.kind = 'basic_day'
                            AND l.work_date BETWEEN '${MONTH}-10' AND '${MONTH}-19'`);
  assert.equal(one(suspLines), 0, `مفيش سطر حضور في أيام الإيقاف: ${suspLines}`);
});

test("الإجمالي بيتكتب: gross = المستحق + المكافآت + الورديات الإضافية", async () => {
  await opsSession();
  const worker = await makeEmployee(81, 300000);
  const id = worker.id;
  sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${id}'`);
  // الأساسي لازم يبدأ مع نفس الشهر، وإلا الشهر مالوش سعر (makeEmployee بيحط تاريخ النهارده).
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${id}'`);
  seedAttendance(id, `${MONTH}`, 30);
  sql(`INSERT INTO bonuses (id, employee_id, amount_piasters, reason, work_date, status, reference)
       VALUES ('bon-p6-${RUN}', '${id}', 50000, 'مكافأة', '${MONTH}-03', 'active', 'BON-P6-${RUN}')`);
  const headers = await ops();
  await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  const row = sql(`SELECT gross_piasters, earned_piasters, bonuses_piasters, extra_shifts_piasters,
                          net_piasters, recorded_rest_days, net_floor_piasters
                     FROM payslips WHERE month = '${MONTH}' AND employee_id = '${id}'`);
  assert.equal(one(row, "gross_piasters"),
    one(row, "earned_piasters") + one(row, "bonuses_piasters") + one(row, "extra_shifts_piasters"),
    `الإجمالي = المستحق + المكافآت: ${row}`);
  assert.equal(one(row, "gross_piasters"), 340000, `الإجمالي ٣٤٠٠ جنيه: ${row}`);
  assert.equal(one(row, "net_piasters"), 340000, "الصافي = الإجمالي (مفيش خصومات)");
});

test("حالات الحدود: خصومات صفر، خصم أكبر من المستحق، بند صفر، وأكتر من بند من نفس الصنف", async () => {
  await opsSession();
  const headers = await ops();

  // (أ) مفيش أي خصومات: الصافي = المستحق، وكل المطبّق صفر.
  const clean = await makeEmployee(91, 300000);
  sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${clean.id}'`);
  seedAttendance(clean.id, `${MONTH}`, 30);

  // (ب) خصم أكبر من المستحق + بند بمبلغ صفر + بندين جزاء من نفس الصنف.
  const heavy = await makeEmployee(92, 300000);
  sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${heavy.id}'`);
  seedAttendance(heavy.id, `${MONTH}`, 30);
  sql(`INSERT INTO expenses (id, employee_id, amount_piasters, description, work_date, status, reference)
       VALUES ('exp-p6c-${RUN}', '${heavy.id}', 900000, 'مصاريف كبيرة', '${MONTH}-04', 'approved', 'EXP-P6C-${RUN}')`);
  await seedPenalty(heavy.id, `${MONTH}`, 0, "z");
  await seedPenalty(heavy.id, `${MONTH}`, 10000, "m");
  await seedPenalty(heavy.id, `${MONTH}`, 20000, "n");

  await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);

  const cleanRow = payslip(`${MONTH}`, clean.id);
  assert.equal(one(cleanRow, "deductions_applied_piasters"), 0, `مفيش خصومات: ${cleanRow}`);
  assert.equal(one(cleanRow, "net_piasters"), one(cleanRow, "earned_piasters"), "الصافي = المستحق");

  const heavyRow = payslip(`${MONTH}`, heavy.id);
  const floor = one(sql(`SELECT net_floor_piasters AS c FROM payslips WHERE month = '${MONTH}'
                          AND employee_id = '${heavy.id}'`));
  // الترتيب الافتراضي: الجزاءات الأول (صفر + ١٠٠ + ٢٠٠ = ٣٠٠ جنيه)، والباقي للمصاريف.
  assert.equal(one(heavyRow, "penalties_applied_piasters"), 30000, `الجزاءات ٣٠٠ كاملة: ${heavyRow}`);
  assert.equal(one(heavyRow, "expenses_applied_piasters"),
    one(heavyRow, "earned_piasters") - floor - 30000, `الباقي للمصاريف: ${heavyRow}`);
  assert.equal(one(heavyRow, "net_piasters"), floor, `الصافي = الأرضية ${floor}: ${heavyRow}`);
  assert.equal(one(lineSum(`${MONTH}`, heavy.id)), floor, "مجموع السطور = الصافي");
  const zeroLine = sql(`SELECT count(*) AS c FROM payslip_lines l JOIN payslips p ON p.id = l.payslip_id
                         WHERE p.month = '${MONTH}' AND p.employee_id = '${heavy.id}' AND l.kind = 'penalty'
                           AND l.amount_piasters = 0`);
  assert.equal(one(zeroLine), 1, `سطر البند الصفري موجود بمبلغه (٠): ${zeroLine}`);
  const penLines = sql(`SELECT count(*) AS c FROM payslip_lines l JOIN payslips p ON p.id = l.payslip_id
                         WHERE p.month = '${MONTH}' AND p.employee_id = '${heavy.id}' AND l.kind = 'penalty'`);
  assert.ok(one(penLines) >= 3, `٣ سطور جزاء (صفر + ١٠٠ + ٢٠٠): ${penLines}`);
});

test("ترتيب الخصم الناقص أو المكرر = ٥٠٠، مش ترتيب مخترع", async () => {
  await opsSession();
  const headers = await ops();
  const worker = await makeEmployee(95, 300000);
  sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${worker.id}'`);
  seedAttendance(worker.id, `${MONTH}`, 5);

  sql(`UPDATE settings SET value = 'expenses,expenses,late' WHERE key = 'payroll.deduction_order'`);
  try {
    const dup = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
    assert.equal(dup.status, 500, `الترتيب المكرر لازم ٥٠٠: ${dup.status}`);
  } finally {
    sql(`UPDATE settings SET value = 'penalties,expenses,late' WHERE key = 'payroll.deduction_order'`);
  }
  sql(`UPDATE settings SET value = 'expenses,late' WHERE key = 'payroll.deduction_order'`);
  try {
    const missing = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
    assert.equal(missing.status, 500, `الترتيب الناقص لازم ٥٠٠: ${missing.status}`);
  } finally {
    sql(`UPDATE settings SET value = 'penalties,expenses,late' WHERE key = 'payroll.deduction_order'`);
  }
  const ok = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(ok.status, 200, `بعد رجوع الإعداد الحساب بيمشي: ${ok.status}`);
});

test("أيام الشهر: ٢٨ و٢٩ و٣٠ و٣١", async () => {
  await opsSession();
  const headers = await ops();
  const cases = [["2026-01", 31], ["2026-02", 28], ["2026-04", 30], ["2024-02", 29]];
  for (const [index, [month, days]] of cases.entries()) {
    const worker = await makeEmployee(97 + index, 300000);
    const id = worker.id;
    sql(`UPDATE employees SET hired_at = '${month}-01' WHERE id = '${id}'`);
    sql(`UPDATE employee_salaries SET effective_from = '${month}-01' WHERE employee_id = '${id}'`);
    seedAttendance(id, month, days);
    const computed = await post(`/v1/payroll/months/${month}/compute`, {}, headers);
    assert.equal(computed.status, 200, `حساب ${month} فشل: ${computed.status}`);
    const row = sql(`SELECT paid_days, earned_piasters, json_extract(notes_json, '$.range_days') AS rd,
                            json_extract(notes_json, '$.month_days') AS md, rest_days
                       FROM payslips WHERE month = '${month}' AND employee_id = '${id}'`);
    // الكسر ثابت ٣٠ يوم (قاعدة «الشهر ٣٠ يوم»)، والمدى هو طول الشهر الفعلي.
    assert.equal(one(row, "md"), 30, `كسر الحساب ٣٠ يوم في ${month}: ${row}`);
    assert.equal(one(row, "rd"), days, `مدى ${month} = ${days} يوم: ${row}`);
    assert.equal(one(row, "rest_days"), 0, `مفيش راحات مسجلة في ${month}: ${row}`);
    const paid = one(row, "paid_days");
    assert.equal(paid, 30, `الشهر الكامل = ٣٠ مدفوعة مهما كان طول الشهر: ${row}`);
    const expected = Math.floor((300000 * paid * 2 + 30) / 60);
    assert.equal(one(row, "earned_piasters"), expected, `المستحق بكسر ٣٠ يوم في ${month}: ${row}`);
  }
});

test("الأرضية حد للخصم مش ضمان صرف: مستحق ٣٠٠ وخصم ٥٠٠ ⇒ صافي ٣٠٠", async () => {
  await opsSession();
  const headers = await ops();

  // (أ) المستحق أقل من الأرضية: مفيش أي خصم، والصافي = المستحق.
  const small = await makeEmployee(101, 300000);
  sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${small.id}'`);
  seedAttendance(small.id, `${MONTH}`, 3); // ٣ أيام ⇒ ٣٠٠ جنيه
  sql(`INSERT INTO expenses (id, employee_id, amount_piasters, description, work_date, status, reference)
       VALUES ('exp-p6f1-${RUN}', '${small.id}', 50000, 'مصاريف', '${MONTH}-02', 'approved', 'EXP-P6F1-${RUN}')`);

  // (ب) المستحق ٤٠٠٠ وخصومات ٥٠٠٠ ⇒ المطبّق ٣٥٠٠ والصافي ٥٠٠.
  const big = await makeEmployee(102, 400000);
  sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${big.id}'`);
  seedAttendance(big.id, `${MONTH}`, 30);
  sql(`INSERT INTO expenses (id, employee_id, amount_piasters, description, work_date, status, reference)
       VALUES ('exp-p6f2-${RUN}', '${big.id}', 300000, 'مصاريف', '${MONTH}-02', 'approved', 'EXP-P6F2-${RUN}')`);
  await seedPenalty(big.id, `${MONTH}`, 200000, "f");

  const computed = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(computed.status, 200, `الحساب فشل: ${computed.status}`);

  const smallRow = payslip(`${MONTH}`, small.id);
  assert.equal(one(smallRow, "earned_piasters"), 20000, `المستحق ٢٠٠ جنيه (٢ يوم): ${smallRow}`);
  assert.equal(one(smallRow, "deductions_applied_piasters"), 0, `مفيش خصم تحت الأرضية: ${smallRow}`);
  assert.equal(one(smallRow, "net_piasters"), 20000, `الصافي ٢٠٠ (مش ٥٠٠): ${smallRow}`);
  assert.equal(one(lineSum(`${MONTH}`, small.id)), 20000, "مجموع السطور = الصافي");

  const bigRow = payslip(`${MONTH}`, big.id);
  assert.equal(one(bigRow, "earned_piasters"), 386667, `المستحق ٣٨٦٦٦٧ (٤٠٠٠ ÷ ٣٠ × ٢٩): ${bigRow}`);
  assert.equal(one(bigRow, "deductions_applied_piasters"), 336667, `المطبّق ٣٣٦٦٦٧ = المستحق − الأرضية: ${bigRow}`);
  assert.equal(one(bigRow, "net_piasters"), 50000, `الصافي ٥٠٠: ${bigRow}`);
  assert.equal(one(lineSum(`${MONTH}`, big.id)), 50000, "مجموع السطور = الصافي");
});

test("إعادة حساب الشهر مرتين: نفس الأرقام، والرصيد الزيادة ما بيتاكلش", async () => {
  await opsSession();
  const headers = await ops();
  const worker = await makeEmployee(111, 300000);
  const id = worker.id;
  sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${id}'`);
  // الأساسي لازم يبدأ مع نفس الشهر، وإلا الشهر مالوش سعر (makeEmployee بيحط تاريخ النهارده).
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${id}'`);
  seedAttendance(id, `${MONTH}`, 10); // ١..١٠ حضور
  // راحتين مسجلتين معتمدتين (١١ و١٢).
  sql(`INSERT INTO rest_days (id, employee_id, work_date, status, source) VALUES
        ('rd-${RUN}-a1', '${id}', '${MONTH}-11', 'approved', 'request'),
        ('rd-${RUN}-a2', '${id}', '${MONTH}-12', 'approved', 'request')`);
  // ٣ أيام بديل متاحة في الشهر: السقف ٤، والمسجل ٢ ⇒ لازم يستهلك ٢ بس ويسيب ١ متاح.
  sql(`INSERT INTO rest_days (id, employee_id, work_date, status, source) VALUES
        ('rd-${RUN}-s1', '${id}', '${MONTH}-21', 'cancelled', 'ops'),
        ('rd-${RUN}-s2', '${id}', '${MONTH}-22', 'cancelled', 'ops'),
        ('rd-${RUN}-s3', '${id}', '${MONTH}-23', 'cancelled', 'ops')`);
  sql(`INSERT INTO rest_day_substitutes (id, employee_id, rest_day_id, work_date, month, status) VALUES
        ('sub-${RUN}-1', '${id}', 'rd-${RUN}-s1', '${MONTH}-21', '${MONTH}', 'available'),
        ('sub-${RUN}-2', '${id}', 'rd-${RUN}-s2', '${MONTH}-22', '${MONTH}', 'available'),
        ('sub-${RUN}-3', '${id}', 'rd-${RUN}-s3', '${MONTH}-23', '${MONTH}', 'available')`);

  const first = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(first.status, 200, `الحساب الأول فشل: ${first.status}`);
  const row1 = payslip(`${MONTH}`, id);
  const second = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(second.status, 200, `الحساب التاني فشل: ${second.status}`);
  const row2 = payslip(`${MONTH}`, id);

  assert.equal(one(row1, "paid_days"), 13, `مدفوع ١٣ (٣٠ − ١٧ غياب): ${row1}`);
  assert.equal(one(row1, "rest_days"), 4, `راحة ٤ بالسقف: ${row1}`);
  assert.equal(one(row1, "earned_piasters"), 130000, `المستحق ١٣٠٠ جنيه: ${row1}`);
  for (const key of ["paid_days", "rest_days", "earned_piasters", "deductions_applied_piasters", "net_piasters"]) {
    assert.equal(one(row2, key), one(row1, key), `إعادة الحساب لازم تطلع نفس ${key}: ${row1} ≠ ${row2}`);
  }

  const used = sql(`SELECT count(*) AS c FROM rest_day_substitutes
                     WHERE employee_id = '${id}' AND month = '${MONTH}' AND status = 'used'`);
  const left = sql(`SELECT count(*) AS c FROM rest_day_substitutes
                     WHERE employee_id = '${id}' AND month = '${MONTH}' AND status = 'available'`);
  assert.equal(one(used), 2, `اتستهلك ٢ بس: ${used}`);
  assert.equal(one(left), 1, `الباقي متاح ما اتاكلش: ${left}`);
  const linked = sql(`SELECT count(*) AS c FROM rest_day_substitutes s
                        JOIN payslips p ON p.id = s.used_by_payslip_id
                       WHERE s.employee_id = '${id}' AND p.month = '${MONTH}'`);
  assert.equal(one(linked), 2, `كل استهلاك مربوط بالكشف اللي استهلكه: ${linked}`);
});

test("الإيقاف: حضور جوّه الإيقاف ما يتحسبش، ودورتين إيقاف/عودة في نفس الشهر", async () => {
  await opsSession();
  const headers = await ops();
  const worker = await makeEmployee(112, 300000);
  const id = worker.id;
  sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${id}'`);
  // الأساسي لازم يبدأ مع نفس الشهر، وإلا الشهر مالوش سعر (makeEmployee بيحط تاريخ النهارده).
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${id}'`);
  seedAttendance(id, `${MONTH}`, 5); // ١..٥
  seedAttendance(id, `${MONTH}`, 1, { startDay: 7 }); // بصمة مزروعة جوّه الإيقاف (٦–١٠)
  seedAttendance(id, `${MONTH}`, 6, { startDay: 25 }); // ٢٥..٣٠
  sql(`INSERT INTO employee_status_history (id, employee_id, status, effective_at) VALUES
        ('sh-${RUN}-s1', '${id}', 'suspended', '${MONTH}-06T00:00:00.000Z'),
        ('sh-${RUN}-a1', '${id}', 'active', '${MONTH}-11T00:00:00.000Z'),
        ('sh-${RUN}-s2', '${id}', 'suspended', '${MONTH}-20T00:00:00.000Z'),
        ('sh-${RUN}-a2', '${id}', 'active', '${MONTH}-25T00:00:00.000Z')`);

  const computed = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(computed.status, 200, `الحساب فشل: ${computed.status}`);
  const row = payslip(`${MONTH}`, id);
  // إيقاف ٦–١٠ (٥ أيام) و٢٠–٢٤ (٥ أيام) = ١٠ ⇒ المدى ٢١، والحضور ١١ (١٢ مستبعد).
  assert.equal(one(row, "paid_days"), 11, `مدفوع ١١: ${row}`);
  assert.equal(one(row, "earned_piasters"), 110000, `المستحق ١١٠٠ جنيه: ${row}`);
  const range = sql(`SELECT json_extract(notes_json, '$.range_days') AS c FROM payslips
                      WHERE month = '${MONTH}' AND employee_id = '${id}'`);
  assert.equal(one(range), 21, `المدى ٢١: ${range}`);
  const inside = sql(`SELECT count(*) AS c FROM payslip_lines l JOIN payslips p ON p.id = l.payslip_id
                       WHERE p.month = '${MONTH}' AND p.employee_id = '${id}' AND l.kind = 'basic_day'
                         AND l.work_date = '${MONTH}-07'`);
  assert.equal(one(inside), 0, `مفيش سطر حضور جوّه الإيقاف: ${inside}`);
});

test("رصيد البديل والراحة المسجلة جوّه الإيقاف ما يتحسبوش (دورتين إيقاف/عودة)", async () => {
  await opsSession();
  const headers = await ops();
  const worker = await makeEmployee(113, 300000);
  const id = worker.id;
  sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${id}'`);
  // الأساسي لازم يبدأ مع نفس الشهر، وإلا الشهر مالوش سعر (makeEmployee بيحط تاريخ النهارده).
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${id}'`);
  seedAttendance(id, `${MONTH}`, 5); // ١..٥
  seedAttendance(id, `${MONTH}`, 6, { startDay: 25 }); // ٢٥..٣٠
  sql(`INSERT INTO employee_status_history (id, employee_id, status, effective_at) VALUES
        ('sh-${RUN}-t1', '${id}', 'suspended', '${MONTH}-06T00:00:00.000Z'),
        ('sh-${RUN}-t2', '${id}', 'active', '${MONTH}-11T00:00:00.000Z'),
        ('sh-${RUN}-t3', '${id}', 'suspended', '${MONTH}-20T00:00:00.000Z'),
        ('sh-${RUN}-t4', '${id}', 'active', '${MONTH}-25T00:00:00.000Z')`);
  // راحتين معتمدتين جوّه الإيقاف (٧ و٢١) — مش مدفوعتين.
  sql(`INSERT INTO rest_days (id, employee_id, work_date, status, source) VALUES
        ('rd-${RUN}-x1', '${id}', '${MONTH}-07', 'approved', 'request'),
        ('rd-${RUN}-x2', '${id}', '${MONTH}-21', 'approved', 'request')`);
  // رصيد بديل: ٢ جوّه الإيقاف (٨ و٢٢) وواحد في فترة مدفوعة (١٥).
  sql(`INSERT INTO rest_days (id, employee_id, work_date, status, source) VALUES
        ('rd-${RUN}-y1', '${id}', '${MONTH}-08', 'cancelled', 'ops'),
        ('rd-${RUN}-y2', '${id}', '${MONTH}-22', 'cancelled', 'ops'),
        ('rd-${RUN}-y3', '${id}', '${MONTH}-15', 'cancelled', 'ops')`);
  sql(`INSERT INTO rest_day_substitutes (id, employee_id, rest_day_id, work_date, month, status) VALUES
        ('sub-${RUN}-x1', '${id}', 'rd-${RUN}-y1', '${MONTH}-08', '${MONTH}', 'available'),
        ('sub-${RUN}-x2', '${id}', 'rd-${RUN}-y2', '${MONTH}-22', '${MONTH}', 'available'),
        ('sub-${RUN}-x3', '${id}', 'rd-${RUN}-y3', '${MONTH}-15', '${MONTH}', 'available')`);

  const computed = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(computed.status, 200, `الحساب فشل: ${computed.status}`);
  const row = payslip(`${MONTH}`, id);
  assert.equal(one(row, "rest_days"), 1, `راحة واحدة بس (البديل اللي في فترة مدفوعة): ${row}`);
  assert.equal(one(row, "paid_days"), 12, `مدفوع ١٢ = ١١ حضور + ١ بديل: ${row}`);
  assert.equal(one(row, "earned_piasters"), 120000, `المستحق ١٢٠٠ جنيه: ${row}`);
  // الهوية مش العدد: اللي يومه ١٥/١٢ (فترة مدفوعة) هو اللي يستهلك، والاتنين التانيين يفضلوا متاحين.
  const state = () => sql(`SELECT
      (SELECT group_concat(id) FROM rest_day_substitutes
        WHERE employee_id = '${id}' AND month = '${MONTH}' AND status = 'used') AS used,
      (SELECT group_concat(id) FROM rest_day_substitutes
        WHERE employee_id = '${id}' AND month = '${MONTH}' AND status = 'available') AS avail,
      (SELECT count(*) FROM rest_day_substitutes
        WHERE employee_id = '${id}' AND month = '${MONTH}' AND status = 'used') AS used_count`);
  const after = readState(state());
  assert.equal(after.used, `sub-${RUN}-x3`, `اللي اتهلك لازم يكون رصيد ١٥/١٢: ${JSON.stringify(after)}`);
  assert.equal(after.used_count, 1, `اتستهلك واحد بس: ${JSON.stringify(after)}`);
  const avail = String(after.avail ?? "").split(",");
  assert.ok(avail.includes(`sub-${RUN}-x1`), `رصيد ٨/١٢ فضل متاح: ${JSON.stringify(after)}`);
  assert.ok(avail.includes(`sub-${RUN}-x2`), `رصيد ٢٢/١٢ فضل متاح: ${JSON.stringify(after)}`);

  // الثبات: إعادة الحساب مرتين بنفس الأرقام ونفس هوية الرصيد المستهلك.
  for (const round of [1, 2]) {
    const again = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
    assert.equal(again.status, 200, `إعادة الحساب ${round} فشلت: ${again.status}`);
    const againRow = payslip(`${MONTH}`, id);
    for (const key of ["paid_days", "rest_days", "earned_piasters", "net_piasters"]) {
      assert.equal(one(againRow, key), one(row, key), `إعادة ${round}: ${key} اتغير`);
    }
    const againState = readState(state());
    assert.equal(againState.used, `sub-${RUN}-x3`,
      `إعادة ${round}: هوية الرصيد المستهلك اتغيرت: ${JSON.stringify(againState)}`);
    assert.equal(againState.used_count, 1, `إعادة ${round}: واحد مستهلك بس: ${JSON.stringify(againState)}`);
  }
});

test("إيقاف موجود قبل الحساب: رصيد البديل ما بيتستهلكش ويومه ما بيتحسبش", async () => {
  await opsSession();
  const headers = await ops();
  const worker = await makeEmployee(114, 300000);
  const id = worker.id;
  sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${id}'`);
  // الأساسي لازم يبدأ مع نفس الشهر، وإلا الشهر مالوش سعر (makeEmployee بيحط تاريخ النهارده).
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${id}'`);
  seedAttendance(id, `${MONTH}`, 30);
  // رصيد بديل يومه ١٨/١٢، والإيقاف ١٧–٢٠ موجود **قبل** الحساب (الضمانة الحقيقية:
  // الحراسة جوه جملة الاستهلاك + الفلتر في العدّ بيقروا الحالة السارية وقت التنفيذ).
  sql(`INSERT INTO rest_days (id, employee_id, work_date, status, source)
       VALUES ('rd-${RUN}-z1', '${id}', '${MONTH}-18', 'cancelled', 'ops')`);
  sql(`INSERT INTO rest_day_substitutes (id, employee_id, rest_day_id, work_date, month, status)
       VALUES ('sub-${RUN}-z1', '${id}', 'rd-${RUN}-z1', '${MONTH}-18', '${MONTH}', 'available')`);
  sql(`INSERT INTO employee_status_history (id, employee_id, status, effective_at) VALUES
        ('sh-${RUN}-z1', '${id}', 'suspended', '${MONTH}-17T00:00:00.000Z'),
        ('sh-${RUN}-z2', '${id}', 'active', '${MONTH}-21T00:00:00.000Z')`);

  const res = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(res.status, 200, `الحساب فشل: ${res.status}`);
  const sub = readState(sql(`SELECT status, used_by_payslip_id FROM rest_day_substitutes
                              WHERE id = 'sub-${RUN}-z1'`));
  assert.equal(sub.status, "available", `الرصيد ما اتستهلكش (يومه جوّه إيقاف): ${JSON.stringify(sub)}`);
  assert.equal(sub.used_by_payslip_id, null, "ومفيش كشف مربوط بيه");
  const row = sql(`SELECT rest_days, substitute_rest_days, paid_days
                     FROM payslips WHERE month = '${MONTH}' AND employee_id = '${id}'`);
  assert.equal(one(row, "substitute_rest_days"), 0, `مفيش رصيد بديل محتسب: ${row}`);
  assert.equal(one(row, "rest_days"), 0, `مفيش راحة محتسبة: ${row}`);
  assert.equal(one(row, "paid_days"), 26, `المدفوع = أيام الحضور بره الإيقاف (٢٦): ${row}`);
});

test("تأخير في يوم إيقاف: صفر خصم وصفر سطر تأخير", async () => {
  await opsSession();
  const headers = await ops();
  const worker = await makeEmployee(115, 300000);
  const id = worker.id;
  sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${id}'`);
  // الأساسي لازم يبدأ مع نفس الشهر، وإلا الشهر مالوش سعر (makeEmployee بيحط تاريخ النهارده).
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${id}'`);
  seedAttendance(id, `${MONTH}`, 30);
  // يوم ١٢/١٢ متأخر ٣٠ دقيقة بخصم ٥٠٠٠، وهو جوّه إيقاف ١٠–١٤.
  sql(`UPDATE attendance SET status = 'late', late_minutes = 30, late_deduction_piasters = 5000
        WHERE employee_id = '${id}' AND work_date = '${MONTH}-12'`);
  sql(`INSERT INTO employee_status_history (id, employee_id, status, effective_at) VALUES
        ('sh-${RUN}-w1', '${id}', 'suspended', '${MONTH}-10T00:00:00.000Z'),
        ('sh-${RUN}-w2', '${id}', 'active', '${MONTH}-15T00:00:00.000Z')`);

  const computed = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(computed.status, 200, `الحساب فشل: ${computed.status}`);
  const row = sql(`SELECT late_deduction_piasters, late_minutes, late_applied_piasters, net_piasters
                     FROM payslips WHERE month = '${MONTH}' AND employee_id = '${id}'`);
  assert.equal(one(row, "late_deduction_piasters"), 0, `مفيش خصم تأخير: ${row}`);
  assert.equal(one(row, "late_minutes"), 0, `مفيش دقايق تأخير محتسبة: ${row}`);
  const lateLines = sql(`SELECT count(*) AS c FROM payslip_lines l JOIN payslips p ON p.id = l.payslip_id
                          WHERE p.month = '${MONTH}' AND p.employee_id = '${id}' AND l.kind = 'late'`);
  assert.equal(one(lateLines), 0, `مفيش سطر تأخير: ${lateLines}`);
});

// ============ الجزء ٩ — الأرقام اللي بتحرك فلوس: تعديلها من الأدمن بيغيّر المرتب ============
// كل رقم من الـ١٣ رقم ليه اختبار هنا أو في `settings_reset_part9.test.mjs`.
// الاختبار بيرجّع الإعداد لقيمته الأصلية في الآخر، لأن ترتيب تشغيل الملفات مش مضمون.

async function settingValue(key) {
  const list = (await (await get("/v1/settings", await ops())).json()).settings;
  const row = list.find((item) => item.key === key);
  assert.ok(row, `الإعداد ${key} مش موجود في GET /v1/settings`);
  return Number(row.value);
}

async function setSetting(key, value) {
  const res = await put(`/v1/settings/${key}`, { value }, await ops());
  assert.equal(res.status, 200, `تعديل ${key} فشل: ${res.status} ${await res.clone().text()}`);
}

function auditCount(action, entityId) {
  return one(sql(`SELECT count(*) AS c FROM audit_log WHERE action = '${action}' AND entity_id = '${entityId}'`));
}

test("بند ٥٧/٦١: الشهر ٣٠ يوم ثابت — الإعداد مقفول، وشهر ٣١ يوم ما يدفعش أكتر من ٣٠، وفبراير بيدفع الأساسي", async () => {
  await opsSession();
  const headers = await ops();

  // ١) اليومية = الأساسي ÷ ٣٠ مهما كان الشهر، والإعداد مقفول (٤٢٢) والمستحق ما بيتغيرش.
  const worker = await makeEmployee(131, 420000); // ٤٢٠٠ جنيه
  const id = worker.id;
  sql(`UPDATE employees SET hired_at = '2026-11-01' WHERE id = '${id}'`);
  sql(`UPDATE employee_salaries SET effective_from = '2026-11-01' WHERE employee_id = '${id}'`);
  seedAttendance(id, "2026-11", 14);
  const earned = async (month) => {
    const res = await post(`/v1/payroll/months/${month}/compute`, {}, headers);
    assert.equal(res.status, 200, `الحساب فشل: ${res.status} ${await res.clone().text()}`);
    return one(payslip(month, id), "earned_piasters");
  };
  // ٤٢٠٠ ÷ ٣٠ × ١٤ = ١٩٦٠ جنيه.
  assert.equal(await earned("2026-11"), 196000, "اليومية = الأساسي ÷ ٣٠");
  for (const value of [28, 31]) {
    const res = await put("/v1/settings/payroll.month_days", { value }, headers);
    assert.equal(res.status, 422, `تعديل عدد أيام الشهر لازم يترفض (${value})`);
  }
  assert.equal(await earned("2026-11"), 196000, "المستحق ما اتغيرش بعد محاولة التعديل");
  assert.equal(await settingValue("payroll.month_days"), 30, "الإعداد ثابت على ٣٠");

  // ٢) شهر ٣١ يوم من غير غياب: بيدفع الأساسي كامل، مش ٣١/٣٠ منه.
  const decWorker = await makeEmployee(132, 420000);
  const decId = decWorker.id;
  sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${decId}'`);
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${decId}'`);
  seedAttendance(decId, `${MONTH}`, 31);
  const decRes = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(decRes.status, 200, `حساب ديسمبر فشل: ${decRes.status}`);
  const dec = payslip(`${MONTH}`, decId);
  assert.equal(one(dec, "paid_days"), 30, "شهر ٣١ يوم: الأيام المدفوعة ٣٠ بس");
  assert.equal(one(dec, "earned_piasters"), 420000, "شهر ٣١ يوم بيدفع الأساسي كامل مش أكتر");

  // ٣) فبراير من غير غياب: الأساسي كامل.
  const febWorker = await makeEmployee(133, 420000);
  const febId = febWorker.id;
  sql(`UPDATE employees SET hired_at = '2026-02-01' WHERE id = '${febId}'`);
  sql(`UPDATE employee_salaries SET effective_from = '2026-02-01' WHERE employee_id = '${febId}'`);
  seedAttendance(febId, "2026-02", 28);
  const febRes = await post("/v1/payroll/months/2026-02/compute", {}, headers);
  assert.equal(febRes.status, 200, `حساب فبراير فشل: ${febRes.status}`);
  assert.equal(one(payslip("2026-02", febId), "earned_piasters"), 420000, "فبراير من غير غياب = الأساسي كامل");
  // التسوية تبان في استجابة الشهر: طول فبراير الحقيقي ٢٨، والكسر الثابت ٣٠.
  const febSummary = await (await get("/v1/payroll/months/2026-02/summary", headers)).json();
  const febRow = febSummary.payslips.find((row) => row.employee_id === febId);
  assert.ok(febRow, `صف فبراير في الملخص: ${JSON.stringify(febSummary).slice(0, 300)}`);
  assert.equal(febRow.month_days_actual, 28, `طول فبراير الحقيقي في الاستجابة: ${JSON.stringify(febRow)}`);
  assert.equal(febRow.paid_days, 30, "وفبراير بيدفع ٣٠ يوم");
});

test("الجزء ٩: تعديل payroll.paid_days_cap بيغيّر الأيام المدفوعة والمستحق", async () => {
  await opsSession();
  const headers = await ops();
  const original = await settingValue("payroll.paid_days_cap");
  const other = 20;
  const worker = await makeEmployee(122, 300000); // ٣٠٠٠ جنيه
  const id = worker.id;
  sql(`UPDATE employees SET hired_at = '2026-10-01' WHERE id = '${id}'`);
  sql(`UPDATE employee_salaries SET effective_from = '2026-10-01' WHERE employee_id = '${id}'`);
  seedAttendance(id, "2026-10", 30);
  const read = async () => {
    const res = await post("/v1/payroll/months/2026-10/compute", {}, headers);
    assert.equal(res.status, 200, `الحساب فشل: ${res.status} ${await res.clone().text()}`);
    const row = payslip("2026-10", id);
    return { paid: one(row, "paid_days"), earned: one(row, "earned_piasters") };
  };
  const auditsBefore = auditCount("settings.updated", "payroll.paid_days_cap");
  try {
    const full = await read();
    // أكتوبر ٣١ يوم: ٣٠ حضور ⇒ غياب يوم ⇒ ٢٩ مدفوعة (اليوم الـ٣١ بيتخصم لو غياب).
    assert.equal(full.paid, 29, `٢٩ يوم مدفوعة بسقف ${original}`);
    assert.equal(full.earned, 290000, "٣٠٠٠ ÷ ٣٠ × ٢٩ = ٢٩٠٠ جنيه");
    await setSetting("payroll.paid_days_cap", other);
    const capped = await read();
    assert.equal(capped.paid, other, `الأيام المدفوعة اتنزلت لـ${other}`);
    assert.equal(capped.earned, 200000, "٣٠٠٠ ÷ ٣٠ × ٢٠ = ٢٠٠٠ جنيه");
  } finally {
    await put("/v1/settings/payroll.paid_days_cap", { value: original }, headers);
  }
  assert.ok(
    auditCount("settings.updated", "payroll.paid_days_cap") > auditsBefore,
    "تعديل الإعداد لازم يتسجل في audit_log",
  );
});

test("الجزء ٩: تعديل payroll.rest_cap_per_month بيغيّر أيام الراحة المدفوعة", async () => {
  await opsSession();
  const headers = await ops();
  const original = await settingValue("payroll.rest_cap_per_month");
  const other = 2;
  const worker = await makeEmployee(123, 300000);
  const id = worker.id;
  sql(`UPDATE employees SET hired_at = '2026-09-01' WHERE id = '${id}'`);
  sql(`UPDATE employee_salaries SET effective_from = '2026-09-01' WHERE employee_id = '${id}'`);
  seedAttendance(id, "2026-09", 26);
  // ٤ أيام راحة معتمدة في آخر الشهر: بالسقف الافتراضي كلها مدفوعة، وبسقف ٢ اتنين بس.
  sql(`INSERT INTO rest_days (id, employee_id, work_date, status, source) VALUES
        ('rd9-${RUN}-a1', '${id}', '2026-09-27', 'approved', 'ops'),
        ('rd9-${RUN}-a2', '${id}', '2026-09-28', 'approved', 'ops'),
        ('rd9-${RUN}-a3', '${id}', '2026-09-29', 'approved', 'ops'),
        ('rd9-${RUN}-a4', '${id}', '2026-09-30', 'approved', 'ops')`);
  const read = async () => {
    const res = await post("/v1/payroll/months/2026-09/compute", {}, headers);
    assert.equal(res.status, 200, `الحساب فشل: ${res.status} ${await res.clone().text()}`);
    const row = payslip("2026-09", id);
    return { rest: one(row, "rest_days"), paid: one(row, "paid_days"), earned: one(row, "earned_piasters") };
  };
  const auditsBefore = auditCount("settings.updated", "payroll.rest_cap_per_month");
  try {
    const full = await read();
    assert.equal(full.rest, 4, `٤ أيام راحة بسقف ${original}`);
    assert.equal(full.paid, 30, "٢٦ حضور + ٤ راحة = ٣٠");
    assert.equal(full.earned, 300000, "المستحق = الأساسي");
    await setSetting("payroll.rest_cap_per_month", other);
    const capped = await read();
    assert.equal(capped.rest, other, `أيام الراحة اتنزلت لـ${other}`);
    assert.equal(capped.paid, 28, "٢٦ + ٢ = ٢٨");
    assert.equal(capped.earned, 280000, "٣٠٠٠ ÷ ٣٠ × ٢٨ = ٢٨٠٠ جنيه");
  } finally {
    await put("/v1/settings/payroll.rest_cap_per_month", { value: original }, headers);
  }
  assert.ok(
    auditCount("settings.updated", "payroll.rest_cap_per_month") > auditsBefore,
    "تعديل الإعداد لازم يتسجل في audit_log",
  );
});

test("بند ٥٧/٦١: الغياب بيخصم من ٣٠، ويوم المراجعة ما بيدفعش، والشهر الجزئي بأيام الحضور", async () => {
  await opsSession();
  const headers = await ops();
  const setup = async (index, hiredAt) => {
    const worker = await makeEmployee(index, 420000); // ٤٢٠٠ جنيه ⇒ ١٤٠ جنيه/يوم
    sql(`UPDATE employees SET hired_at = '${hiredAt}' WHERE id = '${worker.id}'`);
    sql(`UPDATE employee_salaries SET effective_from = '${hiredAt}' WHERE employee_id = '${worker.id}'`);
    return worker.id;
  };
  const compute = async (month) => {
    const res = await post(`/v1/payroll/months/${month}/compute`, {}, headers);
    assert.equal(res.status, 200, `الحساب فشل: ${res.status} ${await res.clone().text()}`);
  };
  const slip = (month, id) => payslip(month, id);

  // ١) شهر ٣١ يوم فيه غياب يوم واحد: ٢٩ يوم مدفوعة مش ٣٠.
  const absentId = await setup(134, `${MONTH}-01`);
  seedAttendance(absentId, `${MONTH}`, 30); // ٣٠ حضور من ٣١ يوم ⇒ غياب يوم
  await compute(`${MONTH}`);
  assert.equal(one(slip(`${MONTH}`, absentId), "paid_days"), 29, "غياب يوم في شهر ٣١ ⇒ ٢٩ مدفوعة");
  assert.equal(one(slip(`${MONTH}`, absentId), "earned_piasters"), 406000, "٤٢٠٠ ÷ ٣٠ × ٢٩ = ٤٠٦٠ جنيه");

  // ٢) يوم تحت المراجعة: لا حضور ولا غياب، وما بيدفعش ⇒ ٢٩ من ٣٠.
  const reviewId = await setup(135, "2026-11-01");
  seedAttendance(reviewId, "2026-11", 29);
  seedAttendance(reviewId, "2026-11", 1, { startDay: 30, status: "needs_review", review: "pending" });
  await compute("2026-11");
  assert.equal(one(slip("2026-11", reviewId), "paid_days"), 29, "يوم مراجعة ⇒ ٢٩ مدفوعة");
  assert.equal(one(slip("2026-11", reviewId), "earned_piasters"), 406000, "يوم المراجعة ما ادفعش");

  // ٣) الشهر الجزئي: تعيين في النص ⇒ أيام الحضور × اليومية من غير تسوية لـ٣٠.
  const partialId = await setup(136, "2026-11-10");
  seedAttendance(partialId, "2026-11", 21, { startDay: 10 });
  await compute("2026-11");
  assert.equal(one(slip("2026-11", partialId), "paid_days"), 21, "شهر جزئي: ٢١ يوم حضور");
  assert.equal(one(slip("2026-11", partialId), "earned_piasters"), 294000, "٢١ × ١٤٠ = ٢٩٤٠ جنيه");
});

test("H-03: يوم راحة اتحضر مايزوّدش يوم مدفوع (حضور + راحة + بديل)", async () => {
  await opsSession();
  const headers = await ops();
  // موظفين متطابقين: واحد فيهم يوم راحة ١١ اتحضر واتولد له بديل، والتاني لأ.
  const withRest = await makeEmployee(311, 300000);
  const withoutRest = await makeEmployee(312, 300000);
  for (const id of [withRest.id, withoutRest.id]) {
    sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${id}'`);
    sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${id}'`);
    seedAttendance(id, `${MONTH}`, 11);
  }
  sql(`INSERT INTO rest_days (id, employee_id, work_date, status, source) VALUES
        ('rd-h03-${RUN}', '${withRest.id}', '${MONTH}-11', 'attended', 'request')`);
  sql(`INSERT INTO rest_day_substitutes (id, employee_id, rest_day_id, work_date, month, status) VALUES
        ('sub-h03-${RUN}', '${withRest.id}', 'rd-h03-${RUN}', '${MONTH}-25', '${MONTH}', 'available')`);

  const computed = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(computed.status, 200, `الحساب فشل: ${computed.status} ${await computed.clone().text()}`);
  const a = payslip(`${MONTH}`, withRest.id);
  const b = payslip(`${MONTH}`, withoutRest.id);
  // اليوم اللي اتحضر فيه بيتحسب حضور مرة واحدة: نفس الأيام المدفوعة زي الموظف التاني
  // اللي ملوش راحة خالص. قبل الإصلاح كان بيزيد يوم (حضور + راحة) فوق البديل.
  // يوم واحد زيادة بس: البديل (تعويض الشغل يوم الراحة) — مش اتنين (راحة + بديل).
  assert.equal(one(a, "paid_days"), one(b, "paid_days") + 1, `الزيادة لازم تكون البديل بس: ${a} ≠ ${b}`);
  assert.equal(one(a, "rest_days"), 1, `راحة واحدة بس (البديل): ${a}`);
  // المبلغ النهائي: يوم واحد زيادة بس (البديل) × اليومية.
  assert.equal(one(a, "earned_piasters"), one(b, "earned_piasters") + 10000,
    `المستحق لازم يزيد يوم واحد (١٠٠ جنيه) مش اتنين: ${a} ≠ ${b}`);
  assert.equal(one(a, "net_piasters"), one(b, "net_piasters") + 10000,
    `الصافي كمان بيزيد يوم واحد: ${a} ≠ ${b}`);
});

test("H-07: إعداد leave.paid بيوقف دفع الراحة فعلاً", async () => {
  await opsSession();
  const headers = await ops();
  const worker = await makeEmployee(321, 300000);
  const control = await makeEmployee(322, 300000);
  const id = worker.id;
  sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${control.id}'`);
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${control.id}'`);
  seedAttendance(control.id, `${MONTH}`, 10);
  sql(`UPDATE employees SET hired_at = '${MONTH}-01' WHERE id = '${id}'`);
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${id}'`);
  seedAttendance(id, `${MONTH}`, 10);
  sql(`INSERT INTO rest_days (id, employee_id, work_date, status, source) VALUES
        ('rd-h07-${RUN}-1', '${id}', '${MONTH}-11', 'approved', 'request'),
        ('rd-h07-${RUN}-2', '${id}', '${MONTH}-12', 'approved', 'request')`);

  const paid = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(paid.status, 200, `الحساب فشل: ${paid.status}`);
  const paidRow = payslip(`${MONTH}`, id);
  assert.equal(one(paidRow, "rest_days"), 2, `الراحة مدفوعة والإعداد مفتوح: ${paidRow}`);

  // قفل الدفع: الراحة تفضل مسجلة، بس مش مدفوعة، والأيام المدفوعة تنزل.
  sql("UPDATE settings SET value = '0' WHERE key = 'leave.paid'");
  const unpaid = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(unpaid.status, 200, `إعادة الحساب فشلت: ${unpaid.status} ${await unpaid.clone().text()}`);
  const unpaidRow = payslip(`${MONTH}`, id);
  assert.equal(one(unpaidRow, "rest_days"), 0, `الإعداد مقفول ⇒ مفيش راحة مدفوعة: ${unpaidRow}`);
  assert.ok(one(unpaidRow, "paid_days") < one(paidRow, "paid_days"),
    `الأيام المدفوعة لازم تنزل: ${unpaidRow} ≠ ${paidRow}`);
  const controlRow = payslip(`${MONTH}`, control.id);
  assert.equal(one(unpaidRow, "paid_days"), one(controlRow, "paid_days"),
    `مع الإعداد المقفول الأيام المدفوعة = موظف ملوش راحة: ${unpaidRow} ≠ ${controlRow}`);
  // المبلغ: الراحتين بيساووا ٢٠٠ جنيه (اليومية ١٠٠)، وبيختفوا من المستحق والصافي.
  assert.equal(one(paidRow, "earned_piasters") - one(unpaidRow, "earned_piasters"), 20000,
    `فرق المستحق لازم ٢٠٠ جنيه: ${paidRow} ≠ ${unpaidRow}`);
  assert.equal(one(paidRow, "net_piasters") - one(unpaidRow, "net_piasters"), 20000,
    `فرق الصافي لازم ٢٠٠ جنيه: ${paidRow} ≠ ${unpaidRow}`);
  assert.equal(one(unpaidRow, "earned_piasters"), one(controlRow, "earned_piasters"),
    `المستحق مع الإعداد المقفول = موظف ملوش راحة: ${unpaidRow} ≠ ${controlRow}`);
  sql("UPDATE settings SET value = '1' WHERE key = 'leave.paid'");
});

test("H-06: خصم الدقيقة ÷ ٤٨٠ من الحساب لحد كشف المرتب (٣٣٣ قرش مش ٦٦٧)", async () => {
  await opsSession();
  const headers = await ops();
  // وردية ٤ ساعات: قبل الإصلاح كانت بتخلي الدقيقة بضعف القيمة.
  const shortShift = await (await post("/v1/shifts",
    { name_ar: `وردية ٤ ساعات H06 ${RUN}`, start_time: "08:00", duration_min: 240 }, headers)).json();
  const worker = await (await post("/v1/employees", {
    name_ar: `موظف تأخير H06 ${RUN}`,
    mobile: `01000${RUN}9901`,
    national_id: `290010${RUN}990001`,
    job_id: JOB,
    shift_id: shortShift.id,
    hired_at: `${MONTH}-01`,
  }, headers)).json();
  await post(`/v1/employees/${worker.id}/salary`,
    { basic_piasters: 300000, extra_shift_price_piasters: 15000 }, headers);
  sql(`UPDATE employee_salaries SET effective_from = '${MONTH}-01' WHERE employee_id = '${worker.id}'`);
  // القواعد العامة في `attendance_rules` (مش جدول الإعدادات)، والشرائح بتتشال عشان
  // الحساب يمشي على اليومية.
  sql("UPDATE attendance_rules SET late_deduction_enabled = 1, late_deduction_tiers_json = NULL WHERE id = 'global'");

  // بصمة معلّقة: ١٦ دقيقة تأخير على وردية ٢٤٠ دقيقة، من غير لقطة قواعد
  // (الاعتماد هو اللي بيعيد حساب الخصم).
  const attendanceId = `att-h06-${RUN}`;
  sql(`INSERT INTO attendance (id, employee_id, work_date, check_in_at, captured_at, lat, lng, accuracy_m,
                               status, late_minutes, review_status, late_deduction_piasters, shift_id)
       VALUES ('${attendanceId}', '${worker.id}', '${MONTH}-05', '${MONTH}-05T08:16:00.000Z',
               '${MONTH}-05T08:16:00.000Z', 31.2, 29.9, 10, 'needs_review', 16, 'pending', 0, '${shortShift.id}')`);

  const approved = await post(`/v1/attendance/${attendanceId}/review/approve`, { reason: "اعتماد اختبار H-06" }, headers);
  assert.equal(approved.status, 200, `اعتماد البصمة فشل: ${approved.status} ${await approved.clone().text()}`);

  const stored = Number(JSON.parse(sql(
    `SELECT late_deduction_piasters AS v FROM attendance WHERE id = '${attendanceId}'`,
  ))[0].results[0].v);
  // (٣٠٠٠ ÷ ٣٠) ÷ ٤٨٠ = ٠٫٢٠٨٣ جنيه للدقيقة × ١٦ = ٣٣٣ قرش. بوردية ٢٤٠ كان بيطلع ٦٦٧.
  assert.equal(stored, 333, `خصم التأخير المخزّن لازم ٣٣٣ قرش: ${stored}`);

  // نفس اليوم حضور كامل + باقي الشهر، عشان الكشف يحسب الخصم.
  seedAttendance(worker.id, `${MONTH}`, 29, { startDay: 6 });
  const computed = await post(`/v1/payroll/months/${MONTH}/compute`, {}, headers);
  assert.equal(computed.status, 200, `الحساب فشل: ${computed.status} ${await computed.clone().text()}`);
  const row = payslip(`${MONTH}`, worker.id);
  assert.equal(one(row, "late_deduction_piasters"), 333, `الكشف لازم يحمل ٣٣٣ قرش خصم تأخير: ${row}`);
});
