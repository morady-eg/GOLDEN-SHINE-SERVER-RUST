/**
 * الجزء ٦ — المرتب وكشف الشهر.
 * كل قاعدة ليها اختبار: المعادلة والتقريب مرة واحدة، الأيام المدفوعة والراحة والسقوف،
 * ترتيب الخصم كإعداد، «غير مخصوم»، مجموع السطور = الصافي، والصلاحيات والشهر المستقبلي.
 */
import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { bootstrapAndRotate } from "./support.mjs";

function sql(statement) {
  return execFileSync("npx", [
    "wrangler", "d1", "execute", "gs-payroll-local", "--local", "--json", "--command", statement,
  ], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
}
const one = (out, key = "c") => Number((out.match(new RegExp(`"${key}":\\s*(-?\\d+)`)) || [])[1] ?? -1);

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
const put = (path, body, headers = {}) => call("PUT", path, body, headers);

const RUN = "61"; // كود السويت الثابت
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
  if (!JOB) {
    const job = await post("/v1/job-titles", { name_ar: "فني مرتبات", department: "التنفيذ" }, headers);
    JOB = (await job.json()).id;
    assert.ok(JOB, `إنشاء الوظيفة فشل: ${job.status}`);
  }
  if (!SHIFT) {
    const shift = await post("/v1/shifts", { name_ar: "٨ ص مرتبات", start_time: "08:00", duration_min: 480 }, headers);
    SHIFT = (await shift.json()).id;
    assert.ok(SHIFT, `إنشاء الوردية فشل: ${shift.status}`);
  }
  return headers;
}

/** موظف جديد بمرتب. */
async function makeEmployee(index, basic) {
  const headers = await ops();
  const employee = await (await post("/v1/employees", {
    name_ar: `موظف مرتب ${index}-${RUN}`,
    mobile: `0100003${tail4(index)}`,
    national_id: `29001026${tail6(index)}`,
    job_id: JOB,
    shift_id: SHIFT,
    hired_at: "2026-12-01",
  }, headers)).json();
  assert.ok(employee.id, `الموظف ما اتخلقش: ${JSON.stringify(employee)}`);
  const salary = await post(`/v1/employees/${employee.id}/salary`,
    { basic_piasters: basic, extra_shift_price_piasters: 15000 }, headers);
  assert.equal(salary.status, 201, `تسجيل المرتب فشل: ${salary.status}`);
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
  sql(`UPDATE employees SET hired_at = '2026-12-12' WHERE id = '${id}'`);
  seedAttendance(id, "2026-12", 20, { startDay: 12 });
  const headers = await ops();
  const computed = await post("/v1/payroll/months/2026-12/compute", {}, headers);
  assert.equal(computed.status, 200, `الحساب فشل: ${computed.status} ${await computed.clone().text()}`);
  const row = payslip("2026-12", id);
  assert.equal(one(row, "earned_piasters"), 333333, `المستحق لازم ٣٣٣٣٣٣: ${row}`);
  assert.equal(one(row, "paid_days"), 20, "٢٠ يوم مدفوعة");
  assert.equal(one(row, "net_piasters"), 333333, "الصافي = المستحق");
  assert.equal(one(lineSum("2026-12", id)), 333333, "مجموع السطور = الصافي");
});

test("التوزيع: مصاريف ← جزاءات ← تأخير، واللي مايلحقش ما يتخصمش", async () => {
  await opsSession();
  const worker = await makeEmployee(21, 300000); // ٣٠٠٠ جنيه
  const id = worker.id;
  seedAttendance(id, "2026-12", 30);
  // مصاريف ٢٠٠٠ + جزاء ١٠٠٠ + تأخير ٥٠٠، والأرضية ٥٠٠ ⇒ السقف ٢٥٠٠.
  sql(`INSERT INTO expenses (id, employee_id, amount_piasters, description, work_date, status, reference)
       VALUES ('exp-p6-${RUN}', '${id}', 200000, 'مصاريف', '2026-12-05', 'approved', 'EXP-P6-${RUN}')`);
  await seedPenalty(id, "2026-12", 100000, "a"); // ١٠٠٠ جنيه
  sql(`UPDATE attendance SET status = 'late', late_minutes = 20, late_deduction_piasters = 50000
        WHERE employee_id = '${id}' AND work_date = '2026-12-07'`);

  const headers = await ops();
  const computed = await post("/v1/payroll/months/2026-12/compute", {}, headers);
  assert.equal(computed.status, 200, `الحساب فشل: ${computed.status}`);

  const row = payslip("2026-12", id);
  assert.equal(one(row, "expenses_applied_piasters"), 200000, `المصاريف كاملة: ${row}`);
  assert.equal(one(row, "penalties_applied_piasters"), 50000, `الجزاء ٥٠٠ بس: ${row}`);
  assert.equal(one(row, "late_applied_piasters"), 0, `التأخير صفر: ${row}`);
  assert.equal(one(row, "deductions_applied_piasters"), 250000, "إجمالي المطبّق = السقف");
  assert.equal(one(row, "net_piasters"), 50000, `الصافي ٥٠٠ جنيه: ${row}`);
  assert.equal(one(lineSum("2026-12", id)), 50000, "مجموع السطور = الصافي");

  const unapplied = sql(`SELECT count(*) AS c FROM payslip_lines l JOIN payslips p ON p.id = l.payslip_id
                          WHERE p.month = '2026-12' AND p.employee_id = '${id}' AND l.applied = 0`);
  assert.equal(one(unapplied), 2, `سطرين «غير مخصوم» (الجزاء والتأخير): ${unapplied}`);
  const note = sql(`SELECT description FROM payslip_lines l JOIN payslips p ON p.id = l.payslip_id
                     WHERE p.month = '2026-12' AND p.employee_id = '${id}' AND l.applied = 0 LIMIT 1`);
  assert.match(note, /غير مخصوم/, "السطر بيوضح إنه غير مخصوم");
  assert.match(note, /100000|50000/, "السطر بيوضح الأصلي والمخصوم");
});

test("الراحة والسقوف: موظف اتوظف نص الشهر", async () => {
  await opsSession();
  const worker = await makeEmployee(31, 300000);
  const id = worker.id;
  sql(`UPDATE employees SET hired_at = '2026-12-16' WHERE id = '${id}'`);
  seedAttendance(id, "2026-12", 10, { startDay: 16 });

  const headers = await ops();
  await post("/v1/payroll/months/2026-12/compute", {}, headers);
  const row = payslip("2026-12", id);
  // مدى ١٦..٣١ = ١٦ يوم، حضور ١٠، فاضي ٦، سقف الراحة min(4, floor(16/7)=2) = ٢ ⇒ مدفوع ١٢.
  assert.equal(one(row, "paid_days"), 12, `الأيام المدفوعة ١٢: ${row}`);
  assert.equal(one(row, "rest_days"), 2, `أيام الراحة ٢: ${row}`);
  assert.equal(one(row, "earned_piasters"), 120000, `المستحق = ٣٠٠٠ × ١٢ ÷ ٣٠ = ١٢٠٠ جنيه: ${row}`);
});

test("ترتيب الخصم إعداد: تغييره من الأدمن بيغيّر النتيجة", async () => {
  await opsSession();
  const worker = await makeEmployee(41, 300000);
  const id = worker.id;
  seedAttendance(id, "2026-12", 30);
  sql(`INSERT INTO expenses (id, employee_id, amount_piasters, description, work_date, status, reference)
       VALUES ('exp-p6b-${RUN}', '${id}', 200000, 'مصاريف', '2026-12-05', 'approved', 'EXP-P6B-${RUN}')`);
  await seedPenalty(id, "2026-12", 100000, "b");

  const headers = await ops();
  const first = await post("/v1/payroll/months/2026-12/compute", {}, headers);
  assert.equal(first.status, 200, `الحساب الأول فشل: ${first.status}`);
  assert.equal(one(payslip("2026-12", id), "expenses_applied_piasters"), 200000, "الافتراضي: المصاريف الأول");

  const changed = await put("/v1/settings/payroll.deduction_order", { value: "penalties,expenses,late" }, headers);
  assert.equal(changed.status, 200, `تغيير الإعداد فشل: ${changed.status}`);
  try {
    const second = await post("/v1/payroll/months/2026-12/compute", {}, headers);
    assert.equal(second.status, 200, `الحساب التاني فشل: ${second.status}`);
    const row = payslip("2026-12", id);
    assert.equal(one(row, "penalties_applied_piasters"), 100000, `الجزاء بقى الأول: ${row}`);
    assert.equal(one(row, "expenses_applied_piasters"), 150000, `المصاريف ١٥٠٠ بس: ${row}`);
    assert.equal(one(row, "deductions_applied_piasters"), 250000, "السقف زي ما هو");
  } finally {
    await put("/v1/settings/payroll.deduction_order", { value: "expenses,penalties,late" }, headers);
  }
});

test("الشهر المستقبلي مرفوض، والموظف مايشوفش كشفه قبل اعتماد الشهر", async () => {
  await opsSession();
  const worker = await makeEmployee(51, 300000);
  const id = worker.id;
  seedAttendance(id, "2026-12", 5);
  const headers = await ops();

  const future = await post("/v1/payroll/months/2027-06/compute", {}, headers);
  assert.equal(future.status, 422, `الشهر المستقبلي لازم ٤٢٢: ${future.status}`);

  await post("/v1/payroll/months/2026-12/compute", {}, headers);
  // حساب الموظف لنفسه: محتاج يوزر مربوط بالموظف.
  await post("/v1/users", {
    mobile: `0100004${tail4(51)}`, role_code: "employee", password: PASSWORD, employee_id: id,
  }, headers);
  const first = await post("/v1/auth/login", {
    mobile: `0100004${tail4(51)}`, password: PASSWORD, device_fingerprint: "device-p6-emp-000001",
  });
  assert.equal(first.status, 200, `دخول الموظف فشل: ${first.status} ${await first.clone().text()}`);
  const temp = (await first.json()).token;
  await post("/v1/auth/password", { current_password: PASSWORD, new_password: "Emp-P6-Pass-1" },
    { authorization: `Bearer ${temp}` });
  const login = await post("/v1/auth/login", {
    mobile: `0100004${tail4(51)}`, password: "Emp-P6-Pass-1", device_fingerprint: "device-p6-emp-000001",
  });
  const emp = { authorization: `Bearer ${(await login.json()).token}` };

  const before = await get("/v1/me/payslip?month=2026-12", emp);
  assert.equal(before.status, 403, `قبل الاعتماد ممنوع: ${before.status}`);

  sql(`INSERT OR REPLACE INTO payroll_months (month, status, approved_at) VALUES ('2026-12', 'approved', strftime('%Y-%m-%dT%H:%M:%fZ','now'))`);
  const after = await get("/v1/me/payslip?month=2026-12", emp);
  assert.equal(after.status, 200, `بعد الاعتماد مسموح: ${after.status}`);
  const body = await after.json();
  assert.equal(body.payslip.employee_id, id, "كشفه هو بس");
});
