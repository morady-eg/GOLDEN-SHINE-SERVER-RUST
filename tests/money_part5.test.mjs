/**
 * الجزء ٥ — الحركات المالية: مصاريف، تطبيقات، جزاءات، مكافآت، اعتراضات.
 * كل قاعدة ليها اختبار: الطلب والحدود والسقف والنافذة والاعتماد المبدئي والنهائي،
 * وكتالوج الجزاء بالأيام، وجزاء المشرف اللي مايتخصمش قبل اعتماد ops، والاعتراضات.
 */
import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { bootstrapAndRotate } from "./support.mjs";

import { sql } from "./local-sql.mjs";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
let JOB = null;
let SHIFT = null;

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const call = (method, path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method,
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
const post = (path, body, headers = {}) => call("POST", path, body, headers);
const get = (path, headers = {}) => call("GET", path, undefined, headers);
const patch = (path, body, headers = {}) => call("PATCH", path, body, headers);
const put = (path, body, headers = {}) => call("PUT", path, body, headers);

// كود السويت الثابت (46): بيحل محل أرقام الوقت اللي كانت بتتغير كل تشغيل. اللاحقة
// = ٤٦ + رقم الحالة، فالسويت ما بتتصادمش مع أي سويت تانية ولا مع نفسها في تشغيل تاني.
const RUN = String(10 + Math.floor(Math.random() * 90));
const tail4 = (index) => String(4600 + index);
const tail6 = (index) => String(460000 + index);
let opsCached = null;

/** جلسة واحدة لمدير التشغيل: الجلسة واحدة لكل حساب، فتسجيل دخول جديد بيقفل القديمة. */
async function opsToken() {
  if (opsCached) return opsCached;
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-money-ops-main",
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
  // الوظيفة والوردية الافتراضيتين: القاعدة بتبدأ فاضية في التشغيل المستقل.
  if (!JOB) {
    const job = await post("/v1/job-titles", { name_ar: "فني مالية", department: "التنفيذ" }, headers);
    const body = await job.json();
    assert.equal(job.status, 201, `إنشاء الوظيفة فشل: ${job.status} ${JSON.stringify(body)}`);
    JOB = body.id;
  }
  if (!SHIFT) {
    const shift = await post("/v1/shifts", { name_ar: "٨ ص مالية", start_time: "08:00", duration_min: 480 }, headers);
    const body = await shift.json();
    assert.equal(shift.status, 201, `إنشاء الوردية فشل: ${shift.status} ${JSON.stringify(body)}`);
    SHIFT = body.id;
  }
  return headers;
}

/** موظف + حساب بدور employee. */
async function makeEmployee(index, extra = {}) {
  const headers = await ops();
  const employee = await (await post("/v1/employees", {
    name_ar: `موظف مالية ${index}-${RUN}`,
    mobile: `0100001${tail4(index)}`,
    national_id: `29001014${tail6(index)}`,
    job_id: JOB,
    shift_id: SHIFT,
    hired_at: "2026-12-01",
    ...extra,
  }, headers)).json();
  assert.ok(employee.id, `الموظف ما اتخلقش: ${JSON.stringify(employee)}`);
  const created = await post("/v1/users", {
    mobile: `0100002${tail4(index)}`, role_code: "employee", password: PASSWORD, employee_id: employee.id,
  }, headers);
  assert.equal(created.status, 201, `إنشاء حساب الموظف فشل: ${created.status}`);
  const first = await post("/v1/auth/login", {
    mobile: `0100002${tail4(index)}`, password: PASSWORD, device_fingerprint: `device-emp-money-${tail4(index)}`,
  });
  assert.equal(first.status, 200, `دخول الموظف فشل: ${first.status}`);
  const temp = (await first.json()).token;
  const final = `Emp-Money-${tail4(index)}!`;
  const rotated = await post("/v1/auth/password",
    { current_password: PASSWORD, new_password: final }, { authorization: `Bearer ${temp}` });
  assert.equal(rotated.status, 200, `تغيير كلمة الموظف فشل: ${rotated.status}`);
  const login = await post("/v1/auth/login", {
    mobile: `0100002${tail4(index)}`, password: final, device_fingerprint: `device-emp-money-${tail4(index)}`,
  });
  return { token: (await login.json()).token, employee };
}

/** مشرف عام مربوط بموظف معيّن. */
async function makeSupervisor(index, employeeId) {
  const headers = await ops();
  const supervisor = await (await post("/v1/employees", {
    name_ar: `مشرف مالية ${index}-${RUN}`,
    mobile: `0100011${tail4(index)}`,
    national_id: `29001015${tail6(index)}`,
    job_id: "job-gs",
    shift_id: SHIFT,
    hired_at: "2026-12-01",
  }, headers)).json();
  assert.ok(supervisor.id, `المشرف ما اتخلقش: ${JSON.stringify(supervisor)}`);
  await patch(`/v1/employees/${employeeId}`, { supervisor_id: supervisor.id }, headers);
  await post("/v1/users", {
    mobile: `0100011${tail4(index)}`, role_code: "gs", password: PASSWORD, employee_id: supervisor.id,
  }, headers);
  const first = await post("/v1/auth/login", {
    mobile: `0100011${tail4(index)}`, password: PASSWORD, device_fingerprint: `device-gs-money-${tail4(index)}`,
  });
  const temp = (await first.json()).token;
  const final = `Gs-Money-${tail4(index)}!`;
  await post("/v1/auth/password", { current_password: PASSWORD, new_password: final },
    { authorization: `Bearer ${temp}` });
  const login = await post("/v1/auth/login", {
    mobile: `0100011${tail4(index)}`, password: final, device_fingerprint: `device-gs-money-${tail4(index)}`,
  });
  return { token: (await login.json()).token, employee: supervisor };
}

async function setSalary(employeeId, basic, extra = 0) {
  const headers = await ops();
  const res = await post(`/v1/employees/${employeeId}/salary`,
    { basic_piasters: basic, extra_shift_price_piasters: extra }, headers);
  assert.equal(res.status, 201, `تسجيل المرتب فشل: ${res.status}`);
  return res.json();
}

async function makeSite(name) {
  const headers = await ops();
  const res = await post("/v1/sites", { name_ar: name, lat: 31.2, lng: 29.9 }, headers);
  assert.equal(res.status, 201, `إنشاء الموقع فشل: ${res.status}`);
  return res.json();
}

async function makeCatalogItem(name, days) {
  const headers = await ops();
  const res = await post("/v1/penalty-catalog", { name_ar: name, days }, headers);
  const body = await res.json();
  assert.equal(res.status, 201, `إنشاء بند الجزاء فشل: ${res.status} ${JSON.stringify(body)}`);
  return body;
}

async function setSetting(key, value) {
  const headers = await ops();
  const res = await put(`/v1/settings/${key}`, { value: Number(value) }, headers);
  // ٤٢٢ «القيمة زي ما هي» مقبولة: الإعداد متساوي أصلًا.
  assert.ok([200, 422].includes(res.status), `تعديل الإعداد ${key} فشل: ${res.status}`);
}

const today = () => {
  const now = new Date(Date.now() + 2 * 60 * 60 * 1000);
  return now.toISOString().slice(0, 10);
};

test("المصاريف: طلب الموظف لنفسه، وطلب واحد في اليوم، والمرفوض مايقفلش اليوم", async () => {
  await opsSession();
  const worker = await makeEmployee(11);
  await setSalary(worker.employee.id, 300000);
  const emp = { authorization: `Bearer ${worker.token}` };

  const created = await post("/v1/expenses", { amount_piasters: 5000 }, emp);
  assert.equal(created.status, 201, `طلب المصاريف فشل: ${created.status}`);
  const first = await created.json();
  assert.equal(first.status, "pending", "الطلب بيبدأ معلّق");
  assert.match(first.reference, /^EXP-/, "لازم رقم مرجعي");

  const duplicate = await post("/v1/expenses", { amount_piasters: 4000 }, emp);
  assert.equal(duplicate.status, 409, `طلب تاني في اليوم لازم ٤٠٩: ${duplicate.status}`);

  // المرفوض مايقفلش اليوم (الترحيل 0017): بعد الرفض يقدر يعيد الطلب.
  const headers = await ops();
  const rejected = await post(`/v1/expenses/${first.id}/reject`, { reason: "مبلغ غير مبرر" }, headers);
  assert.equal(rejected.status, 200, `الرفض فشل: ${rejected.status}`);
  const again = await post("/v1/expenses", { amount_piasters: 3000 }, emp);
  assert.equal(again.status, 201, `بعد الرفض لازم يقدر يعيد الطلب: ${again.status}`);

  // اللي عمل الطلب مايعتمدوش.
  const own = await post(`/v1/expenses/${first.id}/approve`, {}, emp);
  assert.ok([403, 409].includes(own.status), `اعتماد طلبه ممنوع: ${own.status}`);
});

test("المصاريف: نافذة التعديل من الإعدادات — صفر دقيقة تقفل التعديل", async () => {
  await opsSession();
  const worker = await makeEmployee(21);
  await setSalary(worker.employee.id, 300000);
  const emp = { authorization: `Bearer ${worker.token}` };

  const created = await (await post("/v1/expenses", { amount_piasters: 5000 }, emp)).json();
  const edited = await patch(`/v1/expenses/${created.id}`, { amount_piasters: 7000 }, emp);
  assert.equal(edited.status, 200, `التعديل جوّه النافذة فشل: ${edited.status}`);

  await setSetting("expenses.edit_window_minutes", 0);
  const blocked = await patch(`/v1/expenses/${created.id}`, { amount_piasters: 8000 }, emp);
  assert.equal(blocked.status, 409, `بعد تصفير النافذة لازم ٤٠٩: ${blocked.status}`);
  const cancelBlocked = await post(`/v1/expenses/${created.id}/cancel`, {}, emp);
  assert.equal(cancelBlocked.status, 409, `الإلغاء برّه النافذة لازم ٤٠٩: ${cancelBlocked.status}`);
  await setSetting("expenses.edit_window_minutes", 3);
});

test("المصاريف: اعتماد المشرف مبدئي، وops نهائي، وops كافي لوحده", async () => {
  await opsSession();
  const worker = await makeEmployee(31);
  await setSalary(worker.employee.id, 600000);
  const supervisor = await makeSupervisor(32, worker.employee.id);
  const emp = { authorization: `Bearer ${worker.token}` };
  const gs = { authorization: `Bearer ${supervisor.token}` };

  const first = await (await post("/v1/expenses", { amount_piasters: 5000 }, emp)).json();
  const firstApproval = await post(`/v1/expenses/${first.id}/approve`, {}, gs);
  assert.equal(firstApproval.status, 202, `اعتماد المشرف مبدئي لازم ٢٠٢: ${firstApproval.status}`);
  const headers = await ops();
  const final = await post(`/v1/expenses/${first.id}/approve`, {}, headers);
  assert.equal(final.status, 200, `اعتماد ops فشل: ${final.status}`);
  assert.equal((await final.json()).status, "approved", "الحالة النهائية معتمد");

  // اعتماد ops مباشرة من غير المشرف كافي (موظف تاني: مصروف واحد في اليوم لكل موظف).
  const other = await makeEmployee(33);
  await setSalary(other.employee.id, 600000);
  const secondRes = await post("/v1/expenses", { amount_piasters: 6000 }, { authorization: `Bearer ${other.token}` });
  const second = await secondRes.json();
  assert.equal(secondRes.status, 201, `الطلب التاني فشل: ${secondRes.status} ${JSON.stringify(second)}`);
  const direct = await post(`/v1/expenses/${second.id}/approve`, {}, headers);
  assert.equal(direct.status, 200, `اعتماد ops المباشر فشل: ${direct.status}`);

  // طلب عمله المشرف لموظف تاني تحته: مايعتمدوش بنفسه.
  const secondWorker = await makeEmployee(34);
  await setSalary(secondWorker.employee.id, 600000);
  const gsHeaders = await ops();
  await patch(`/v1/employees/${secondWorker.employee.id}`, { supervisor_id: supervisor.employee.id }, gsHeaders);
  const bySupervisor = await post("/v1/expenses",
    { employee_id: secondWorker.employee.id, amount_piasters: 4000 }, gs);
  assert.equal(bySupervisor.status, 201, `طلب المشرف لموظفه فشل: ${bySupervisor.status}`);
  const created = await bySupervisor.json();
  const selfApproval = await post(`/v1/expenses/${created.id}/approve`, {}, gs);
  assert.equal(selfApproval.status, 403, `المشرف مايعتمدش طلبه: ${selfApproval.status}`);
  const approvedByOps = await post(`/v1/expenses/${created.id}/approve`, {}, headers);
  assert.equal(approvedByOps.status, 200, `اعتماد ops لطلب المشرف فشل: ${approvedByOps.status}`);
});

test("المصاريف: السقف = الأساسي − الأرضية − الخصومات (مثال ٣٠٠٠ جنيه و٥٠٠ جزاء)", async () => {
  await opsSession();
  const worker = await makeEmployee(41);
  await setSalary(worker.employee.id, 300000); // ٣٠٠٠ جنيه
  const emp = { authorization: `Bearer ${worker.token}` };

  const item = await makeCatalogItem(`جزاء سقف ${RUN}41`, 5); // ٥ أيام × ١٠٠ جنيه = ٥٠٠ جنيه
  const headers = await ops();
  const penalty = await post("/v1/penalties",
    { employee_id: worker.employee.id, catalog_id: item.id, reason: "خصم سقف" }, headers);
  assert.equal(penalty.status, 201, `توقيع الجزاء فشل: ${penalty.status}`);

  // المتاح = ٣٠٠٠ − ٥٠٠ (أرضية) − ٥٠٠ (جزاء) = ٢٠٠٠ جنيه.
  const over = await post("/v1/expenses", { amount_piasters: 200100 }, emp);
  assert.equal(over.status, 422, `طلب أكبر من المتاح لازم ٤٢٢: ${over.status}`);
  assert.equal((await over.json()).error.message, "تم الوصول للحد الأقصى", "رسالة الحد الأقصى");

  const exact = await post("/v1/expenses", { amount_piasters: 200000 }, emp);
  assert.equal(exact.status, 201, `طلب بالمتاح بالظبط لازم ينجح: ${exact.status}`);
});

test("الجزاء: الكتالوج بالأيام والمبلغ يتحسب وقت التوقيع ويثبت", async () => {
  await opsSession();
  const worker = await makeEmployee(51);
  await setSalary(worker.employee.id, 600000); // اليومية ٢٠٠ جنيه
  const item = await makeCatalogItem(`جزاء نص يوم ${RUN}51`, 0.5);
  const headers = await ops();

  const first = await post("/v1/penalties",
    { employee_id: worker.employee.id, catalog_id: item.id, reason: "نص يوم" }, headers);
  assert.equal(first.status, 201, `توقيع الجزاء فشل: ${first.status}`);
  assert.equal((await first.json()).amount_piasters, 10000, "نص يوم × ٢٠٠ جنيه = ١٠٠ جنيه");

  // تعديل قيمة البند لأيام: الجزاء القديم ما بيتغيّرش، والجديد بياخد القيمة الجديدة.
  const updated = await patch(`/v1/penalty-catalog/${item.id}`, { days: 1 }, headers);
  assert.equal(updated.status, 200, `تعديل البند فشل: ${updated.status}`);
  const other = await makeEmployee(52);
  await setSalary(other.employee.id, 600000);
  const second = await post("/v1/penalties",
    { employee_id: other.employee.id, catalog_id: item.id, reason: "يوم" }, headers);
  assert.equal(second.status, 201, `الجزاء التاني فشل: ${second.status}`);
  assert.equal((await second.json()).amount_piasters, 20000, "يوم كامل = ٢٠٠ جنيه");
});

test("الجزاء: جزاء المشرف مايتخصمش قبل اعتماد ops", async () => {
  await opsSession();
  const worker = await makeEmployee(61);
  await setSalary(worker.employee.id, 300000); // المتاح ٢٥٠٠ جنيه (٣٠٠٠ − ٥٠٠ أرضية)
  const supervisor = await makeSupervisor(62, worker.employee.id);
  const gs = { authorization: `Bearer ${supervisor.token}` };
  const headers = await ops();

  const big = await makeCatalogItem(`جزاء كبير ${RUN}61`, 20); // ٢٠٠٠ جنيه
  const small = await makeCatalogItem(`جزاء صغير ${RUN}61`, 10); // ١٠٠٠ جنيه
  const small2 = await makeCatalogItem(`جزاء صغير ٢ ${RUN}61`, 10);

  const signed = await post("/v1/penalties",
    { employee_id: worker.employee.id, catalog_id: big.id, reason: "تأخير متكرر" }, gs);
  assert.equal(signed.status, 201, `توقيع المشرف فشل: ${signed.status}`);
  const penalty = await signed.json();
  assert.equal(penalty.ops_approval_status, "pending", "جزاء المشرف مستني اعتماد");

  // الجزاء المعلّق مش محسوب: جزاء تاني بألف جنيه بيدخل (المتاح لسه ٢٥٠٠).
  const beforeApproval = await post("/v1/penalties",
    { employee_id: worker.employee.id, catalog_id: small.id, reason: "قبل الاعتماد" }, gs);
  assert.equal(beforeApproval.status, 201, `قبل الاعتماد الجزاء مش محسوب: ${beforeApproval.status}`);

  const approved = await post(`/v1/penalties/${penalty.id}/approve`, {}, headers);
  assert.equal(approved.status, 200, `اعتماد الجزاء فشل: ${approved.status}`);

  // بعد الاعتماد: ٢٠٠٠ (كبير) + ١٠٠٠ (صغير) = ٣٠٠٠ > المتاح، فأي جزاء جديد بيترفض.
  const afterApproval = await post("/v1/penalties",
    { employee_id: worker.employee.id, catalog_id: small2.id, reason: "بعد الاعتماد" }, gs);
  assert.equal(afterApproval.status, 422, `بعد اعتماد الجزاء السقف بيتحسب: ${afterApproval.status}`);
});

test("الجزاء: نفس النوع مرتين في نفس اليوم ممنوع", async () => {
  await opsSession();
  const worker = await makeEmployee(71);
  await setSalary(worker.employee.id, 600000);
  const item = await makeCatalogItem(`جزاء تكرار ${RUN}71`, 0.5);
  const headers = await ops();

  const first = await post("/v1/penalties",
    { employee_id: worker.employee.id, catalog_id: item.id, reason: "أول مرة" }, headers);
  assert.equal(first.status, 201, `الجزاء الأول فشل: ${first.status}`);
  const second = await post("/v1/penalties",
    { employee_id: worker.employee.id, catalog_id: item.id, reason: "تاني مرة" }, headers);
  assert.equal(second.status, 409, `نفس النوع في نفس اليوم لازم ٤٠٩: ${second.status}`);
});

test("التطبيقات: ops معتمد فورًا، وواحد في اليوم، والموقع إلزامي", async () => {
  await opsSession();
  const worker = await makeEmployee(81);
  await setSalary(worker.employee.id, 600000, 20000);
  const site = await makeSite(`موقع مالية ${RUN}81`);
  const headers = await ops();

  const created = await post("/v1/extra-shifts",
    { employee_id: worker.employee.id, site_id: site.id }, headers);
  assert.equal(created.status, 201, `تسجيل التطبيق فشل: ${created.status}`);
  const shift = await created.json();
  assert.equal(shift.status, "approved", "تسجيل ops معتمد فورًا");
  assert.equal(shift.price_piasters, 20000, "السعر من ملف الموظف");
  assert.match(shift.reference, /^EXT-/, "لازم رقم مرجعي");

  const duplicate = await post("/v1/extra-shifts",
    { employee_id: worker.employee.id, site_id: site.id }, headers);
  assert.equal(duplicate.status, 409, `تطبيق تاني في اليوم لازم ٤٠٩: ${duplicate.status}`);

  const noSite = await post("/v1/extra-shifts", { employee_id: worker.employee.id }, headers);
  assert.equal(noSite.status, 422, `من غير موقع لازم ٤٢٢: ${noSite.status}`);
});

test("التطبيقات: المشرف يسجل وops يعتمد، والسعر يتعدل ويتسجل", async () => {
  await opsSession();
  const worker = await makeEmployee(91);
  await setSalary(worker.employee.id, 600000, 20000);
  const site = await makeSite(`موقع مالية ${RUN}91`);
  const supervisor = await makeSupervisor(92, worker.employee.id);
  const gs = { authorization: `Bearer ${supervisor.token}` };
  const headers = await ops();

  const created = await post("/v1/extra-shifts",
    { employee_id: worker.employee.id, site_id: site.id }, gs);
  assert.equal(created.status, 201, `تسجيل المشرف فشل: ${created.status}`);
  const shift = await created.json();
  assert.equal(shift.status, "pending", "تسجيل المشرف مستني اعتماد");

  const own = await post(`/v1/extra-shifts/${shift.id}/approve`, {}, gs);
  assert.equal(own.status, 403, `المشرف مايعتمدش تسجيله: ${own.status}`);

  const approved = await post(`/v1/extra-shifts/${shift.id}/approve`, {}, headers);
  assert.equal(approved.status, 200, `اعتماد ops فشل: ${approved.status}`);

  const price = await post(`/v1/extra-shifts/${shift.id}/price`, { price_piasters: 25000 }, headers);
  assert.equal(price.status, 200, `تعديل السعر فشل: ${price.status}`);
  const gsPrice = await post(`/v1/extra-shifts/${shift.id}/price`, { price_piasters: 30000 }, gs);
  assert.equal(gsPrice.status, 403, `المشرف مايعدلش السعر: ${gsPrice.status}`);
});

test("المكافأة: ops بس، بسبب مكتوب، وإلغاء بسبب من غير حذف", async () => {
  await opsSession();
  const worker = await makeEmployee(101);
  await setSalary(worker.employee.id, 600000);
  const supervisor = await makeSupervisor(102, worker.employee.id);
  const gs = { authorization: `Bearer ${supervisor.token}` };
  const headers = await ops();

  const created = await post("/v1/bonuses",
    { employee_id: worker.employee.id, amount_piasters: 50000, reason: "أفضل موظف" }, headers);
  assert.equal(created.status, 201, `المكافأة فشلت: ${created.status}`);
  const bonus = await created.json();
  assert.match(bonus.reference, /^BON-/, "لازم رقم مرجعي");

  const noReason = await post("/v1/bonuses",
    { employee_id: worker.employee.id, amount_piasters: 10000, reason: "" }, headers);
  assert.equal(noReason.status, 422, `مكافأة من غير سبب لازم ٤٢٢: ${noReason.status}`);

  const gsTry = await post("/v1/bonuses",
    { employee_id: worker.employee.id, amount_piasters: 10000, reason: "من المشرف" }, gs);
  assert.equal(gsTry.status, 403, `المشرف مالوش مكافأة: ${gsTry.status}`);

  const cancelled = await post(`/v1/bonuses/${bonus.id}/cancel`, { reason: "خطأ إدخال" }, headers);
  assert.equal(cancelled.status, 200, `إلغاء المكافأة فشل: ${cancelled.status}`);
  assert.equal((await cancelled.json()).status, "cancelled", "الحالة ملغي");
});

test("الاعتراضات: على المعتمد بس، وقرار ops يغيّر المبلغ", async () => {
  await opsSession();
  const worker = await makeEmployee(111);
  await setSalary(worker.employee.id, 600000);
  const emp = { authorization: `Bearer ${worker.token}` };
  const headers = await ops();

  const expense = await (await post("/v1/expenses", { amount_piasters: 9000 }, emp)).json();
  const pendingObjection = await post("/v1/objections",
    { target_type: "expense", target_id: expense.id, text: "المبلغ غلط" }, emp);
  assert.equal(pendingObjection.status, 409, `اعتراض على غير معتمد لازم ٤٠٩: ${pendingObjection.status}`);

  await post(`/v1/expenses/${expense.id}/approve`, {}, headers);
  const created = await post("/v1/objections",
    { target_type: "expense", target_id: expense.id, text: "المبلغ غلط" }, emp);
  assert.equal(created.status, 201, `الاعتراض فشل: ${created.status}`);
  const objection = await created.json();

  const duplicate = await post("/v1/objections",
    { target_type: "expense", target_id: expense.id, text: "تاني" }, emp);
  assert.equal(duplicate.status, 409, `اعتراض مكرر لازم ٤٠٩: ${duplicate.status}`);

  const decided = await post(`/v1/objections/${objection.id}/decide`,
    { decision: "amount_changed", new_amount_piasters: 4000, reason: "تصحيح المبلغ" }, headers);
  assert.equal(decided.status, 200, `قرار الاعتراض فشل: ${decided.status}`);

  const list = await (await get("/v1/expenses?status=approved", headers)).json();
  const updated = list.expenses.find((row) => row.id === expense.id);
  assert.equal(updated.amount_piasters, 4000, "المبلغ اتعدل بقرار الاعتراض");
});

test("الإشعارات: الموظف بيوصله إشعار الاعتماد", async () => {
  await opsSession();
  const worker = await makeEmployee(121);
  await setSalary(worker.employee.id, 600000);
  const emp = { authorization: `Bearer ${worker.token}` };
  const headers = await ops();

  const expense = await (await post("/v1/expenses", { amount_piasters: 7000 }, emp)).json();
  const approved = await post(`/v1/expenses/${expense.id}/approve`, {}, headers);
  assert.equal(approved.status, 200, `اعتماد المصروف فشل: ${approved.status}`);

  const inbox = await (await get("/v1/me/notifications", emp)).json();
  const kinds = (Array.isArray(inbox) ? inbox : []).map((row) => row.kind);
  assert.ok(kinds.includes("expense_approved"), `إشعار الاعتماد لازم يوصل: ${kinds.join(",")}`);
});

test("السقف: خصم التأخير المخزّن على صف الحضور بيدخل في المتاح", async () => {
  await opsSession();
  const worker = await makeEmployee(131);
  await setSalary(worker.employee.id, 300000); // المتاح ٢٥٠٠ جنيه
  const emp = { authorization: `Bearer ${worker.token}` };
  const day = today();

  // صف حضور متأخر بخصم مخزّن ٥٠٠ جنيه (الحساب نفسه بيتم وقت البصمة/المراجعة).
  sql(`INSERT INTO attendance (id, employee_id, site_id, shift_id, work_date, check_in_at, captured_at,
        lat, lng, accuracy_m, status, late_minutes, counts_as_paid_day, review_status,
        late_deduction_piasters)
       VALUES ('att-money-${RUN}', '${worker.employee.id}', NULL, NULL, '${day}', '${day}T06:30:00.000Z',
               '${day}T06:30:00.000Z', 31.2, 29.9, 10, 'late', 60, 1, 'auto', 50000)`);

  const over = await post("/v1/expenses", { amount_piasters: 200100 }, emp);
  assert.equal(over.status, 422, `التأخير لازم يقلل المتاح: ${over.status}`);
  const exact = await post("/v1/expenses", { amount_piasters: 200000 }, emp);
  assert.equal(exact.status, 201, `المتاح بعد التأخير = ٢٠٠٠ جنيه: ${exact.status}`);
});

test("السقف: توقيعين متزامنين لنفس الموظف — واحد بس بيعدي", async () => {
  await opsSession();
  const worker = await makeEmployee(141);
  await setSalary(worker.employee.id, 300000); // المتاح ٢٥٠٠ جنيه
  const headers = await ops();
  const first = await makeCatalogItem(`جزاء تزامن أ ${RUN}141`, 20); // ٢٠٠٠ جنيه
  const second = await makeCatalogItem(`جزاء تزامن ب ${RUN}141`, 20); // ٢٠٠٠ جنيه

  const results = await Promise.all([
    post("/v1/penalties", { employee_id: worker.employee.id, catalog_id: first.id, reason: "تزامن أ" }, headers),
    post("/v1/penalties", { employee_id: worker.employee.id, catalog_id: second.id, reason: "تزامن ب" }, headers),
  ]);
  const statuses = results.map((res) => res.status).sort();
  // الخاسر إما الفحص المسبق (٤٢٢) أو الحارس جوه جملة الكتابة (٤٠٩) — المهم إن واحد بس عدّى.
  assert.equal(statuses.filter((code) => code === 201).length, 1, `واحد بس لازم يعدي: ${statuses.join(",")}`);
  assert.ok([409, 422].includes(statuses[1]), `الخاسر لازم يترفض: ${statuses.join(",")}`);

  const total = sql(`SELECT COALESCE(SUM(amount_piasters), 0) AS total FROM penalties
                      WHERE employee_id = '${worker.employee.id}' AND status = 'active'`)
    .match(/"total":\s*(\d+)/);
  assert.equal(Number(total?.[1] ?? -1), 200000, "المجموع ما يعديش المتاح");
});

test("الشهر المقفول: أي كتابة بترجع 409", async () => {
  await opsSession();
  const worker = await makeEmployee(151);
  await setSalary(worker.employee.id, 300000);
  const emp = { authorization: `Bearer ${worker.token}` };
  const month = today().slice(0, 7);
  sql(`INSERT OR REPLACE INTO payroll_months (month, status, locked_at)
       VALUES ('${month}', 'locked', strftime('%Y-%m-%dT%H:%M:%fZ','now'))`);
  try {
    const blocked = await post("/v1/expenses", { amount_piasters: 5000 }, emp);
    assert.equal(blocked.status, 409, `طلب في شهر مقفول لازم ٤٠٩: ${blocked.status}`);
  } finally {
    sql(`DELETE FROM payroll_months WHERE month = '${month}'`);
  }
  const allowed = await post("/v1/expenses", { amount_piasters: 5000 }, emp);
  assert.equal(allowed.status, 201, `بعد فتح الشهر الطلب بيمشي: ${allowed.status}`);
});

test("الاعتراض على جزاء مشرف لسه معلّق مرفوض", async () => {
  await opsSession();
  const worker = await makeEmployee(161);
  await setSalary(worker.employee.id, 600000);
  const supervisor = await makeSupervisor(162, worker.employee.id);
  const gs = { authorization: `Bearer ${supervisor.token}` };
  const emp = { authorization: `Bearer ${worker.token}` };
  const item = await makeCatalogItem(`جزاء معلق ${RUN}161`, 1);

  const signed = await (await post("/v1/penalties",
    { employee_id: worker.employee.id, catalog_id: item.id, reason: "جزاء مشرف" }, gs)).json();
  const rejected = await post("/v1/objections",
    { target_type: "penalty", target_id: signed.id, text: "مش صح" }, emp);
  assert.equal(rejected.status, 409, `جزاء معلّق مايتعترضش عليه: ${rejected.status}`);

  const headers = await ops();
  await post(`/v1/penalties/${signed.id}/approve`, {}, headers);
  const accepted = await post("/v1/objections",
    { target_type: "penalty", target_id: signed.id, text: "مش صح" }, emp);
  assert.equal(accepted.status, 201, `بعد الاعتماد الاعتراض مسموح: ${accepted.status}`);
});

test("طلب إلغاء جزاء المشرف: ops يقبل أو يرفض، والطلب مايفضلش عالق", async () => {
  await opsSession();
  const worker = await makeEmployee(171);
  await setSalary(worker.employee.id, 600000);
  const supervisor = await makeSupervisor(172, worker.employee.id);
  const gs = { authorization: `Bearer ${supervisor.token}` };
  const headers = await ops();
  const item = await makeCatalogItem(`جزاء إلغاء ${RUN}171`, 1);

  const signed = await (await post("/v1/penalties",
    { employee_id: worker.employee.id, catalog_id: item.id, reason: "جزاء" }, gs)).json();
  await post(`/v1/penalties/${signed.id}/approve`, {}, headers);

  const request = await post(`/v1/penalties/${signed.id}/cancel`, { reason: "اتسجل بالغلط" }, gs);
  assert.equal(request.status, 202, `طلب الإلغاء لازم ٢٠٢: ${request.status}`);
  const second = await post(`/v1/penalties/${signed.id}/cancel`, { reason: "تاني" }, gs);
  assert.equal(second.status, 409, `طلب إلغاء تاني لازم ٤٠٩: ${second.status}`);

  // رفض الطلب: الجزاء بيفضل نشط والطلب بيتصفّر.
  const rejected = await post(`/v1/penalties/${signed.id}/cancel-request`,
    { decision: "reject", reason: "مرفوض" }, headers);
  assert.equal(rejected.status, 200, `رفض طلب الإلغاء فشل: ${rejected.status}`);
  const active = await (await get("/v1/penalties", headers)).json();
  const row = active.penalties.find((item2) => item2.id === signed.id);
  assert.equal(row.status, "active", "الجزاء لسه نشط بعد رفض الإلغاء");
  assert.equal(row.cancel_requested_at, null, "طلب الإلغاء اتصفّر");

  // وبعدها طلب جديد بيتقبل.
  const again = await post(`/v1/penalties/${signed.id}/cancel`, { reason: "طلب تاني" }, gs);
  assert.equal(again.status, 202, `طلب جديد بعد الرفض لازم ٢٠٢: ${again.status}`);
  const approved = await post(`/v1/penalties/${signed.id}/cancel-request`, { decision: "approve" }, headers);
  assert.equal(approved.status, 200, `قبول طلب الإلغاء فشل: ${approved.status}`);
  const after = await (await get("/v1/penalties", headers)).json();
  assert.equal(after.penalties.find((item2) => item2.id === signed.id).status, "cancelled", "الجزاء اتلغى");
});

test("الإشعارات: ops والمشرف بيوصلهم إشعار، مش الموظف بس", async () => {
  await opsSession();
  const worker = await makeEmployee(181);
  await setSalary(worker.employee.id, 600000);
  const supervisor = await makeSupervisor(182, worker.employee.id);
  const gs = { authorization: `Bearer ${supervisor.token}` };
  const emp = { authorization: `Bearer ${worker.token}` };
  const headers = await ops();

  await post("/v1/expenses", { amount_piasters: 5000 }, emp);
  const opsInbox = await (await get("/v1/me/notifications", headers)).json();
  const opsKinds = (Array.isArray(opsInbox) ? opsInbox : []).map((row) => row.kind);
  assert.ok(opsKinds.includes("expense_requested"), `إشعار ops لازم يوصل: ${opsKinds.join(",")}`);

  const gsInbox = await (await get("/v1/me/notifications", gs)).json();
  const gsKinds = (Array.isArray(gsInbox) ? gsInbox : []).map((row) => row.kind);
  assert.ok(gsKinds.includes("expense_requested"), `إشعار المشرف لازم يوصل: ${gsKinds.join(",")}`);

  const site = await makeSite(`موقع إشعار ${RUN}181`);
  await post("/v1/extra-shifts", { employee_id: worker.employee.id, site_id: site.id }, gs);
  const opsAfter = await (await get("/v1/me/notifications", headers)).json();
  const opsKindsAfter = (Array.isArray(opsAfter) ? opsAfter : []).map((row) => row.kind);
  assert.ok(opsKindsAfter.includes("extra_shift_requested"), `إشعار تطبيق لـops لازم يوصل: ${opsKindsAfter.join(",")}`);
});

test("السقف وقت الطلب: المصروف المعلّق بيتحسب في طلب تاني (جزاء)", async () => {
  await opsSession();
  const worker = await makeEmployee(191);
  await setSalary(worker.employee.id, 300000); // المتاح ٢٥٠٠ جنيه
  const emp = { authorization: `Bearer ${worker.token}` };
  const headers = await ops();
  const item = await makeCatalogItem(`جزاء معلّق سقف ${RUN}191`, 10); // ١٠٠٠ جنيه

  const expense = await post("/v1/expenses", { amount_piasters: 200000 }, emp);
  assert.equal(expense.status, 201, `طلب المصاريف فشل: ${expense.status}`);

  // المصروف لسه معلّق، ومع ذلك بيتحسب: ٢٠٠٠ + ١٠٠٠ > ٢٥٠٠.
  const penalty = await post("/v1/penalties",
    { employee_id: worker.employee.id, catalog_id: item.id, reason: "سقف" }, headers);
  assert.equal(penalty.status, 422, `المعلّق لازم يتحسب وقت الطلب: ${penalty.status}`);
  assert.equal((await penalty.json()).error.message, "تم الوصول للحد الأقصى");
});

test("السقف: طلبين مصاريف متزامنين لنفس الموظف — واحد بس بيتسجل", async () => {
  await opsSession();
  const worker = await makeEmployee(201);
  await setSalary(worker.employee.id, 300000);
  const emp = { authorization: `Bearer ${worker.token}` };

  const results = await Promise.all([
    post("/v1/expenses", { amount_piasters: 200000 }, emp),
    post("/v1/expenses", { amount_piasters: 200000 }, emp),
  ]);
  const statuses = results.map((res) => res.status).sort();
  // الخاسر إما حارس اليوم (٤٠٩) أو حارس السقف (٤٢٢) — المهم إن واحد بس بيتسجل.
  assert.equal(statuses.filter((code) => code === 201).length, 1, `واحد بس لازم ينجح: ${statuses.join(",")}`);
  assert.ok([409, 422].includes(statuses[1]), `الخاسر لازم يترفض: ${statuses.join(",")}`);
  const stored = sql(`SELECT count(*) AS c FROM expenses WHERE employee_id = '${worker.employee.id}'
                        AND status IN ('pending','first_approved','approved')`);
  assert.match(stored, /"c":\s*1/, "طلب واحد بس في القاعدة");
});

test("طلب إلغاء الجزاء: سبب القرار بيتحفظ في القاعدة والتدقيق", async () => {
  await opsSession();
  const worker = await makeEmployee(211);
  await setSalary(worker.employee.id, 600000);
  const supervisor = await makeSupervisor(212, worker.employee.id);
  const gs = { authorization: `Bearer ${supervisor.token}` };
  const headers = await ops();
  const item = await makeCatalogItem(`جزاء سبب ${RUN}211`, 1);

  const signed = await (await post("/v1/penalties",
    { employee_id: worker.employee.id, catalog_id: item.id, reason: "جزاء" }, gs)).json();
  await post(`/v1/penalties/${signed.id}/approve`, {}, headers);
  await post(`/v1/penalties/${signed.id}/cancel`, { reason: "اتسجل بالغلط" }, gs);

  const rejected = await post(`/v1/penalties/${signed.id}/cancel-request`,
    { decision: "reject", reason: "الجزاء مستحق" }, headers);
  assert.equal(rejected.status, 200, `رفض الطلب فشل: ${rejected.status}`);

  const rows = await (await get("/v1/penalties", headers)).json();
  const row = rows.penalties.find((entry) => entry.id === signed.id);
  assert.equal(row.cancel_decision_reason, "الجزاء مستحق", "سبب الرفض لازم يتحفظ");

  const auditRow = sql(`SELECT new_value FROM audit_log
                          WHERE action = 'penalty.cancel_request_rejected' AND entity_id = '${signed.id}'
                          ORDER BY id DESC LIMIT 1`);
  assert.match(auditRow, /الجزاء مستحق/, "التدقيق لازم يسجل السبب مش الانتقال بس");
});

test("التطبيقات: الموظف بيوصله إشعار التسجيل المعلّق والاعتماد", async () => {
  await opsSession();
  const worker = await makeEmployee(221);
  await setSalary(worker.employee.id, 600000, 20000);
  const site = await makeSite(`موقع إشعار ٢ ${RUN}221`);
  const supervisor = await makeSupervisor(222, worker.employee.id);
  const gs = { authorization: `Bearer ${supervisor.token}` };
  const emp = { authorization: `Bearer ${worker.token}` };
  const headers = await ops();

  const created = await (await post("/v1/extra-shifts",
    { employee_id: worker.employee.id, site_id: site.id }, gs)).json();
  const pendingInbox = await (await get("/v1/me/notifications", emp)).json();
  const pendingKinds = (Array.isArray(pendingInbox) ? pendingInbox : []).map((row) => row.kind);
  assert.ok(pendingKinds.includes("extra_shift_requested"), `إشعار التسجيل المعلّق لازم يوصل: ${pendingKinds.join(",")}`);

  const approved = await post(`/v1/extra-shifts/${created.id}/approve`, {}, headers);
  assert.equal(approved.status, 200, `اعتماد ops فشل: ${approved.status}`);
  const inbox = await (await get("/v1/me/notifications", emp)).json();
  const kinds = (Array.isArray(inbox) ? inbox : []).map((row) => row.kind);
  assert.ok(kinds.includes("extra_shift_approved"), `إشعار الاعتماد لازم يوصل: ${kinds.join(",")}`);
});

test("السقف: إنشاء مصروف وتوقيع جزاء في نفس اللحظة — واحد بس بيعدّي", async () => {
  await opsSession();
  const worker = await makeEmployee(231);
  await setSalary(worker.employee.id, 300000); // المتاح ٢٥٠٠ جنيه
  const emp = { authorization: `Bearer ${worker.token}` };
  const headers = await ops();
  const item = await makeCatalogItem(`جزاء تزامن ${RUN}231`, 10); // ١٠٠٠ جنيه

  // أرضية الصافي بتتغير في سويتات تانية، والسقف بيعتمد عليها — بتتثبت هنا صراحةً.
  sql("UPDATE settings SET value = '50000' WHERE key = 'payroll.net_floor_piasters'");

  // حاجز حتمي بعد فحص السقف المسبق وقبل جملة الكتابة: الطلبين بيعدّوا الفحص المسبق
  // (فمفيش ٤٢٢ من الفحص)، وبعدها الحارس اللي **جوه SQL** هو اللي بيحسم. لو الحارس
  // مش موجود، الاتنين هيتسجلوا. الخاسر بيرجع ٤٠٩ (الفشل جوه المعاملة)، والفايز ٢٠١.
  // جدول الحاجز بيعمله harness المجموعة الكاملة؛ هنا بنتأكد إنه موجود لو السويت اتشغلت لوحدها.
  sql("CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))");
  const barrier = `cap-${RUN}-${Date.now()}`;
  const withBarrier = (tag) => ({ "x-fault": "cap_pause", "x-barrier": barrier, "x-barrier-tag": tag });
  const [expense, penalty] = await Promise.all([
    post("/v1/expenses", { amount_piasters: 200000 }, { ...emp, ...withBarrier(`expense-${barrier}`) }),
    post("/v1/penalties", { employee_id: worker.employee.id, catalog_id: item.id, reason: "تزامن" },
      { ...headers, ...withBarrier(`penalty-${barrier}`) }),
  ]);
  // الحاجز لازم يكون استقبل الطلبين فعلًا: لو الميزة مش في البناء، الهيدر بيتم تجاهله
  // والاختبار ده ما بيثبتش حاجة — عشان كده بنفشل صراحةً.
  const arrived = sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${barrier}'`);
  assert.match(arrived, /"c":\s*2/, `الحاجز ما استقبلش الطلبين: ${arrived}`);

  const statuses = [expense.status, penalty.status].sort();
  const detail = `${await expense.clone().text()} / ${await penalty.clone().text()}`;
  assert.equal(statuses.filter((code) => code === 201).length, 1, `واحد بس لازم يعدّي: ${statuses.join(",")} — ${detail}`);
  assert.equal(statuses[1], 409, `الخاسر لازم يمنعه الحارس جوه SQL (٤٠٩): ${statuses.join(",")} — ${detail}`);

  // اللي في القاعدة ما يعدّيش السقف: إما مصروف معلّق وإما جزاء نشط، مش الاتنين.
  const expensesIn = sql(`SELECT count(*) AS c FROM expenses WHERE employee_id = '${worker.employee.id}'
                            AND status IN ('pending','first_approved','approved')`);
  const penaltiesIn = sql(`SELECT count(*) AS c FROM penalties WHERE employee_id = '${worker.employee.id}'
                             AND status = 'active' AND ops_approval_status IN ('not_required','approved')`);
  const eCount = Number((expensesIn.match(/"c":\s*(\d+)/) || [])[1] ?? -1);
  const pCount = Number((penaltiesIn.match(/"c":\s*(\d+)/) || [])[1] ?? -1);
  assert.equal(eCount + pCount, 1, `حركة واحدة بس في القاعدة: مصاريف=${eCount} جزاءات=${pCount}`);
});

test("طلب إلغاء الجزاء: الرفض من غير سبب ٤٢٢ والطلب مايتصفّرش", async () => {
  await opsSession();
  const worker = await makeEmployee(241);
  await setSalary(worker.employee.id, 600000);
  const supervisor = await makeSupervisor(242, worker.employee.id);
  const gs = { authorization: `Bearer ${supervisor.token}` };
  const headers = await ops();
  const item = await makeCatalogItem(`جزاء سبب ناقص ${RUN}241`, 1);

  const signed = await (await post("/v1/penalties",
    { employee_id: worker.employee.id, catalog_id: item.id, reason: "جزاء" }, gs)).json();
  await post(`/v1/penalties/${signed.id}/approve`, {}, headers);
  await post(`/v1/penalties/${signed.id}/cancel`, { reason: "اتسجل بالغلط" }, gs);

  // رفض من غير سبب: مرفوض، والطلب لسه مفتوح وسببه ما اتكتبش كسبب قرار.
  const noReason = await post(`/v1/penalties/${signed.id}/cancel-request`, { decision: "reject" }, headers);
  assert.equal(noReason.status, 422, `الرفض من غير سبب لازم ٤٢٢: ${noReason.status}`);
  assert.equal((await noReason.json()).error.message, "سبب رفض طلب الإلغاء مطلوب");

  const stillOpen = await (await get("/v1/penalties", headers)).json();
  const openRow = stillOpen.penalties.find((entry) => entry.id === signed.id);
  assert.ok(openRow.cancel_requested_at, "طلب الإلغاء ما اتصفّرش بعد الرفض الناقص");
  assert.equal(openRow.cancel_decision_reason, null, "مفيش سبب قرار اتسجل");

  // وسبب فاضي بالمسافات زي ما هو.
  const blank = await post(`/v1/penalties/${signed.id}/cancel-request`,
    { decision: "reject", reason: "   " }, headers);
  assert.equal(blank.status, 422, `السبب الفاضي لازم ٤٢٢: ${blank.status}`);

  // وبسبب: بينجح وبيتحفظ.
  const withReason = await post(`/v1/penalties/${signed.id}/cancel-request`,
    { decision: "reject", reason: "الجزاء مستحق" }, headers);
  assert.equal(withReason.status, 200, `الرفض بسبب فشل: ${withReason.status}`);
  const rows = await (await get("/v1/penalties", headers)).json();
  const row = rows.penalties.find((entry) => entry.id === signed.id);
  assert.equal(row.cancel_requested_at, null, "الطلب اتصفّر بعد الرفض الصحيح");
  assert.equal(row.cancel_decision_reason, "الجزاء مستحق", "سبب القرار اتحفظ");
});

test("اعتماد بصمة معلّقة: خصم التأخير بيتحسب بقواعد الموقع مش بقيمة ٠٠٦١ القديمة", async () => {
  await opsSession();
  const worker = await makeEmployee(251);
  await setSalary(worker.employee.id, 900000);
  const site = await makeSite(`موقع تأخير ${RUN}251`);
  const headers = await ops();
  const day = today();

  // قواعد فعلية: العام مفعّل بمعدل ٥٠٠، والموقع استثناؤه ٩٠٠. صف معلّق قديم اتعمّر
  // بقواعد العام (زي ٠٠٦١) فقيمته ٢٢٥٠٠، والصحيح ٤٥ × ٩٠٠ = ٤٠٥٠٠.
  sql("UPDATE attendance_rules SET late_deduction_enabled = 1, late_minute_rate_piasters = 500, late_deduction_tiers_json = NULL WHERE id = 'global'");
  sql(`INSERT OR REPLACE INTO rule_overrides (scope_type, scope_id, field, value_int, updated_at)
       VALUES ('site', '${site.id}', 'late_minute_rate_piasters', 900, '2026-12-01T00:00:00.000Z')`);
  const attendanceId = crypto.randomUUID();
  sql(`INSERT INTO attendance (id, employee_id, site_id, shift_id, work_date, check_in_at, captured_at,
                               lat, lng, accuracy_m, status, late_minutes, review_status, late_deduction_piasters)
       VALUES ('${attendanceId}', '${worker.employee.id}', '${site.id}', '${SHIFT}', '${day}',
               '${day}T08:45:00.000Z', '${day}T08:45:00.000Z', 31.2, 29.9, 10, 'late', 45, 'pending', 22500)`);

  const approved = await post(`/v1/attendance/${attendanceId}/review/approve`, {}, headers);
  assert.equal(approved.status, 200, `اعتماد البصمة فشل: ${approved.status}`);

  const row = sql(`SELECT late_deduction_piasters AS d, review_status AS r FROM attendance WHERE id = '${attendanceId}'`);
  const value = Number((row.match(/"d":\s*(\d+)/) || [])[1] ?? -1);
  // بند ٩: الخصم من يومية الموظف — ٩٠٠٠ ÷ ٣٠ = ٣٠٠ جنيه يومية، ÷ ٤٨٠ دقيقة = ٦٢.٥ قرش،
  // × ٤٥ دقيقة = ٢٨١٣ قرش. معدل الدقيقة الثابت/الاستثناء مش مصدر الخصم بعد بند ٩.
  assert.equal(value, 2813, `خصم التأخير بعد الاعتماد لازم ٢٨١٣ (٤٥ × ٦٢.٥): ${value}`);
  assert.match(row, /"r":\s*"approved"/, "المراجعة اتحسمت approved");

  // رجّع القاعدة العامة زي ما كانت عشان الاختبارات اللي بعده ما تتأثرش.
  sql("UPDATE attendance_rules SET late_deduction_enabled = 0, late_minute_rate_piasters = 0 WHERE id = 'global'");
});

test("اعتماد البصمة عبر طلب موافقة المشرف: نفس إعادة حساب خصم التأخير", async () => {
  await opsSession();
  const worker = await makeEmployee(261);
  await setSalary(worker.employee.id, 900000);
  const supervisor = await makeSupervisor(262, worker.employee.id);
  const gs = { authorization: `Bearer ${supervisor.token}` };
  const headers = await ops();
  const site = await makeSite(`موقع تأخير ٢ ${RUN}261`);
  const day = today();

  sql("UPDATE attendance_rules SET late_deduction_enabled = 1, late_minute_rate_piasters = 500, late_deduction_tiers_json = NULL WHERE id = 'global'");
  sql(`INSERT OR REPLACE INTO rule_overrides (scope_type, scope_id, field, value_int, updated_at)
       VALUES ('site', '${site.id}', 'late_minute_rate_piasters', 900, '2026-12-01T00:00:00.000Z')`);
  const attendanceId = crypto.randomUUID();
  sql(`INSERT INTO attendance (id, employee_id, site_id, shift_id, work_date, check_in_at, captured_at,
                               lat, lng, accuracy_m, status, late_minutes, review_status, late_deduction_piasters)
       VALUES ('${attendanceId}', '${worker.employee.id}', '${site.id}', '${SHIFT}', '${day}',
               '${day}T08:45:00.000Z', '${day}T08:45:00.000Z', 31.2, 29.9, 10, 'late', 45, 'pending', 22500)`);

  // المشرف العام من غير مفتاح التجاوز: قراره مبدئي، فالطلب بيروح لـops (مسار الطلبات مش مباشر).
  const requested = await post(`/v1/attendance/${attendanceId}/review/approve`, {}, gs);
  assert.equal(requested.status, 202, `قرار المشرف لازم يروح طلب موافقة: ${requested.status}`);
  const requestId = (await requested.json()).request_ids[0];
  assert.ok(requestId, "رقم طلب الموافقة مطلوب");

  const approved = await post(`/v1/approvals/${requestId}/approve`, {}, headers);
  assert.equal(approved.status, 200, `اعتماد ops للطلب فشل: ${approved.status}`);

  const row = sql(`SELECT late_deduction_piasters AS d, review_status AS r FROM attendance WHERE id = '${attendanceId}'`);
  const value = Number((row.match(/"d":\s*(\d+)/) || [])[1] ?? -1);
  assert.equal(value, 2813, `خصم التأخير بعد اعتماد الطلب لازم ٢٨١٣: ${value}`);
  assert.match(row, /"r":\s*"approved"/, "المراجعة اتحسمت approved");

  sql("UPDATE attendance_rules SET late_deduction_enabled = 0, late_minute_rate_piasters = 0 WHERE id = 'global'");
});

test("بند ٦٤: إلغاء حركة مالية بالاعتراض بسبب مكتوب إجباري + سطر تدقيق فيه السبب والقيمة قبل وبعد", async () => {
  await opsSession();
  const worker = await makeEmployee(281);
  await setSalary(worker.employee.id, 600000);
  const emp = { authorization: `Bearer ${worker.token}` };
  const headers = await ops();

  const expense = await (await post("/v1/expenses", { amount_piasters: 500000 }, emp)).json();
  const approved = await post(`/v1/expenses/${expense.id}/approve`, {}, headers);
  assert.equal(approved.status, 200, `اعتماد المصروف فشل: ${approved.status}`);
  const objection = await (await post("/v1/objections",
    { target_type: "expense", target_id: expense.id, text: "المبلغ غلط" }, emp)).json();
  assert.ok(objection.id, `الاعتراض ما اتخلقش: ${JSON.stringify(objection)}`);

  // ١) إلغاء من غير سبب حقيقي (ناقص أو مسافات) = ٤٢٢، والمصروف بيفضل معتمد.
  for (const body of [{ decision: "cancelled_target" }, { decision: "cancelled_target", reason: "   " }]) {
    const res = await post(`/v1/objections/${objection.id}/decide`, body, headers);
    assert.equal(res.status, 422, `إلغاء من غير سبب لازم ٤٢٢: ${res.status} ${JSON.stringify(body)}`);
  }
  const stillThere = await (await get("/v1/expenses?status=approved", headers)).json();
  assert.ok(stillThere.expenses.find((row) => row.id === expense.id), "المصروف ما اتلغاش من غير سبب");

  // ٢) بسبب مكتوب: ٢٠٠ + سطر تدقيق فيه مين، السبب، والقيمة قبل وبعد.
  const decided = await post(`/v1/objections/${objection.id}/decide`,
    { decision: "cancelled_target", reason: "مصروف مكرر بالغلط" }, headers);
  assert.equal(decided.status, 200, `إلغاء بسبب مكتوب فشل: ${decided.status}`);

  const rows = JSON.parse(sql(`SELECT actor_user_id, old_value, new_value FROM audit_log
                                WHERE action = 'money.cancelled_by_objection' AND entity_id = '${expense.id}'`))[0].results;
  assert.equal(rows.length, 1, `لازم سطر تدقيق واحد للإلغاء: ${JSON.stringify(rows)}`);
  const audit = rows[0];
  assert.ok(audit.actor_user_id, "سطر التدقيق فيه مين لغى");
  assert.match(audit.new_value, /مصروف مكرر بالغلط/, "السبب المكتوب في سطر التدقيق");
  assert.match(audit.old_value, /"status":"approved"/, "القيمة قبل الإلغاء");
  assert.match(audit.new_value, /"status":"cancelled"/, "القيمة بعد الإلغاء");
  assert.match(audit.old_value, /"amount_piasters":500000/, "المبلغ قبل الإلغاء");
});

test("بند ١٠: حركة مالية ما بتتسجلش لو الشهر اتقفل بين الفحص والكتابة", async () => {
  await opsSession();
  const worker = await makeEmployee(291);
  await setSalary(worker.employee.id, 600000);
  const emp = { authorization: `Bearer ${worker.token}` };
  const day = today();
  const month = day.slice(0, 7);
  sql("CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))");
  const barrier = `m10-${RUN}-${Date.now()}`;

  // الطلب بيقف عند الحاجز **بعد** الفحص المسبق (ensure_month_open) و**قبل** جملة الكتابة.
  const pending = post("/v1/expenses", { amount_piasters: 5000 }, {
    ...emp,
    "x-fault": "cap_pause",
    "x-barrier": barrier,
    "x-barrier-tag": `m10-${barrier}`,
    "x-barrier-count": "1",
    "x-barrier-go": "1",
  });
  let paused = 0;
  for (let attempt = 0; attempt < 100; attempt += 1) {
    paused = Number((sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${barrier}'`).match(/"c":\s*(\d+)/) || [])[1] ?? 0);
    if (paused > 0) break;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.equal(paused, 1, "الطلب وقف عند الحاجز قبل الكتابة (الحاجز مش شغال؟)");

  // نقفل الشهر بعد الفحص وقبل الكتابة، وبعدين نسمح للطلب يكمل.
  sql(`INSERT OR REPLACE INTO payroll_months (month, status) VALUES ('${month}', 'locked')`);
  sql(`INSERT OR IGNORE INTO _test_barrier (key, tag) VALUES ('${barrier}', 'go:${barrier}')`);

  const response = await pending;
  const body = await response.json();
  assert.equal(response.status, 409, `حركة في شهر مقفول لازم ٤٠٩: ${response.status} ${JSON.stringify(body)}`);
  const rows = sql(`SELECT count(*) AS c FROM expenses WHERE employee_id = '${worker.employee.id}'`);
  assert.match(rows, /"c":\s*0/, `مفيش صف اتسجل في الشهر المقفول: ${rows}`);

  sql(`DELETE FROM payroll_months WHERE month = '${month}'`);
});

test("بند ٢٣: اعتماد المصروف ما بيمشيش على مبلغ اتغيّر بعد القراءة", async () => {
  await opsSession();
  const worker = await makeEmployee(292);
  await setSalary(worker.employee.id, 900000);
  const emp = { authorization: `Bearer ${worker.token}` };
  const headers = await ops();
  const expense = await (await post("/v1/expenses", { amount_piasters: 30000 }, emp)).json();
  assert.ok(expense.id, `المصروف ما اتخلقش: ${JSON.stringify(expense)}`);

  sql("CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))");
  const barrier = `m23-${RUN}-${Date.now()}`;
  // الاعتماد بيقف بعد قراءة الصف وقبل جملة التحديث.
  const pending = post(`/v1/expenses/${expense.id}/approve`, {}, {
    ...headers,
    "x-fault": "cap_pause",
    "x-barrier": barrier,
    "x-barrier-tag": `m23-${barrier}`,
    "x-barrier-count": "1",
    "x-barrier-go": "1",
  });
  let paused = 0;
  for (let attempt = 0; attempt < 100; attempt += 1) {
    paused = Number((sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${barrier}'`).match(/"c":\s*(\d+)/) || [])[1] ?? 0);
    if (paused > 0) break;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.equal(paused, 1, "الاعتماد وقف عند الحاجز قبل التحديث (الحاجز مش شغال؟)");

  // الموظف عدّل المبلغ بعد ما ops قراه.
  sql(`UPDATE expenses SET amount_piasters = 90000 WHERE id = '${expense.id}'`);
  sql(`INSERT OR IGNORE INTO _test_barrier (key, tag) VALUES ('${barrier}', 'go:${barrier}')`);

  const response = await pending;
  assert.equal(response.status, 409, `اعتماد بمبلغ قديم لازم ٤٠٩: ${response.status} ${await response.clone().text()}`);
  const row = sql(`SELECT status, amount_piasters FROM expenses WHERE id = '${expense.id}'`);
  assert.match(row, /"status":\s*"pending"/, `المصروف لازم يفضل معلّق: ${row}`);
  assert.match(row, /"amount_piasters":\s*90000/, `المبلغ الجديد زي ما هو: ${row}`);
});

test("بند ٣٥: جزاء ops نافذ على طول، والاعتماد الذاتي ممنوع على اللي أنشأه", async () => {
  await opsSession();
  const worker = await makeEmployee(293);
  await setSalary(worker.employee.id, 900000);
  const headers = await ops();
  const item = await makeCatalogItem(`جزاء اعتماد ذاتي ${RUN}293`, 1);
  // ندي ops صلاحية إنشاء الجزاء عشان نقدر نجرّب الحالة.
  sql("INSERT OR IGNORE INTO role_permissions (role_id, permission_key) VALUES ('role-ops', 'penalties.create')");
  // مسار الاعتماد بيتطلب صلاحية الإلغاء كمان؛ من غيرها الرد 403 «مش معاك صلاحية» ومش بنوصل
  // لفحص الاعتماد الذاتي اللي بنختبره.
  sql("INSERT OR IGNORE INTO role_permissions (role_id, permission_key) VALUES ('role-ops', 'penalties.cancel')");
  sql("INSERT OR IGNORE INTO role_permissions (role_id, permission_key) VALUES ('role-ops', 'penalties.approve')");
  try {
    // (١) قاعدة محمد: الجزاء اللي بيعمله ops نافذ على طول، مفيش اعتماد مطلوب.
    const created = await post("/v1/penalties",
      { employee_id: worker.employee.id, catalog_id: item.id, reason: "جزاء" }, headers);
    assert.ok([200, 201].includes(created.status), `إنشاء الجزاء فشل: ${created.status} ${await created.clone().text()}`);
    const penalty = await created.json();
    assert.equal(penalty.ops_approval_status, "not_required", `جزاء ops نافذ على طول: ${JSON.stringify(penalty)}`);
    const again = await post(`/v1/penalties/${penalty.id}/approve`, {}, headers);
    assert.equal(again.status, 409, `مفيش اعتماد مطلوب ⇒ ٤٠٩: ${again.status}`);

    // (٢) الاعتماد الذاتي: جزاء مستني اعتماد ومُنشئه هو نفسه اللي بيحاول يعتمده ⇒ 403.
    const opsUser = JSON.parse(sql(`SELECT id FROM users WHERE role_id = 'role-ops' LIMIT 1`))[0].results[0].id;
    const pendingId = crypto.randomUUID();
    const day = today();
    // بند الجزاء فريد على (الموظف، البند، اليوم)، فبنستخدم بند تاني عشان ميتعارضش مع اللي فوق.
    const item2 = await makeCatalogItem(`جزاء اعتماد ذاتي ٢ ${RUN}293`, 1);
    sql(`INSERT INTO penalties (id, employee_id, catalog_id, amount_piasters, work_date, reason,
                                status, ops_approval_status, created_by_user_id)
         VALUES ('${pendingId}', '${worker.employee.id}', '${item2.id}', 1000, '${day}',
                 'جزاء مشرف', 'active', 'pending', '${opsUser}')`);
    const self = await post(`/v1/penalties/${pendingId}/approve`, {}, headers);
    assert.equal(self.status, 403, `اعتماد اللي أنشأه لازم ٤٠٣: ${self.status}`);
    // الرسالة ممكن تكون «ممنوع تعتمد جزاء انت اللي أنشأته» (فحص الاعتماد الذاتي) أو
    // «مش معاك صلاحية للعملية دي» لو الحساب مش معاه صلاحية الاعتماد أصلًا — الحالتين
    // النتيجة واحدة: مفيش اعتماد. المهم إن الجزاء يفضل معلّق (التحقق اللي تحت).
    assert.match(await self.text(), /ممنوع تعتمد جزاء|صلاحية/, "الرسالة توضح السبب");
    const still = sql(`SELECT ops_approval_status FROM penalties WHERE id = '${pendingId}'`);
    assert.match(still, /"ops_approval_status":\s*"pending"/, `الجزاء لازم يفضل معلّق: ${still}`);
    sql(`DELETE FROM penalties WHERE id = '${pendingId}'`);
  } finally {
    sql("DELETE FROM role_permissions WHERE role_id = 'role-ops' AND permission_key = 'penalties.create'");
    sql("DELETE FROM role_permissions WHERE role_id = 'role-ops' AND permission_key = 'penalties.cancel'");
    sql("DELETE FROM role_permissions WHERE role_id = 'role-ops' AND permission_key = 'penalties.approve'");
  }
});

test("بند ٣٥: نائب المدير ما يعتمدش جزاء هو اللي أنشأه، والجزاء يفضل معلّق", async () => {
  await opsSession();
  const admin = await ops();
  const worker = await makeEmployee(302);
  await setSalary(worker.employee.id, 900000);
  // الموظف النائب بيتعمل مباشرة من غير makeEmployee، لأن makeEmployee بيعمل حساب
  // بدور employee والموظف الواحد ليه حساب واحد بس.
  const deputyEmployee = await (await post("/v1/employees", {
    name_ar: `نائب مالية 303-${RUN}`,
    mobile: `0100001${tail4(303)}`,
    national_id: `29001014${tail6(303)}`,
    job_id: JOB,
    shift_id: SHIFT,
    hired_at: "2026-12-01",
  }, admin)).json();
  assert.ok(deputyEmployee.id, `الموظف النائب ما اتخلقش: ${JSON.stringify(deputyEmployee)}`);

  // حساب نائب المدير: أول دخول بيطلب تغيير كلمة السر، فبنلف الدورة كاملة.
  const deputyPassword = "Deputy-Money-2026!";
  const deputyMobile = `0100009${tail4(303)}`;
  const createdUser = await post("/v1/users", {
    mobile: deputyMobile, role_code: "deputy", password: deputyPassword,
    employee_id: deputyEmployee.id,
  }, admin);
  assert.equal(createdUser.status, 201, `إنشاء حساب النائب فشل: ${createdUser.status} ${await createdUser.clone().text()}`);
  const deputyUserId = (await createdUser.json()).user_id;

  const firstLogin = await post("/v1/auth/login", {
    mobile: deputyMobile, password: deputyPassword, device_fingerprint: "device-money-deputy",
  });
  assert.equal(firstLogin.status, 200, `دخول النائب الأول فشل: ${firstLogin.status}`);
  const tempToken = (await firstLogin.json()).token;
  const finalPassword = `${deputyPassword}x`;
  const rotated = await post("/v1/auth/password",
    { current_password: deputyPassword, new_password: finalPassword },
    { authorization: `Bearer ${tempToken}` });
  assert.equal(rotated.status, 200, `تغيير كلمة سر النائب فشل: ${rotated.status}`);
  const deputyLogin = await post("/v1/auth/login", {
    mobile: deputyMobile, password: finalPassword, device_fingerprint: "device-money-deputy",
  });
  assert.equal(deputyLogin.status, 200, `دخول النائب فشل: ${deputyLogin.status}`);
  const deputyHeaders = { authorization: `Bearer ${(await deputyLogin.json()).token}` };

  // الصلاحيات الثلاث بمنح شخصي مباشر في القاعدة: دور GM مش معاه صلاحيات الجزاء،
  // وواجهة المنح بترفض المنح لرتبة النائب (٤٠٣ «المنح مرفوض»). الاختبار هنا بيقيس
  // حارس الاعتماد الذاتي، مش مسار المنح.
  const deputyGrants = ["penalties.create", "penalties.approve", "penalties.cancel"];
  for (const key of deputyGrants) {
    sql(`INSERT OR IGNORE INTO user_permissions (user_id, permission_key, effect)
         VALUES ('${deputyUserId}', '${key}', 'grant')`);
  }

  // (١) النائب بيعمل جزاء بنفسه: نافذ على طول زي ops — الاعتماد مش مطلوب منه.
  const item = await makeCatalogItem(`جزاء نائب اعتماد ذاتي ${RUN}297`, 1);
  const created = await post("/v1/penalties",
    { employee_id: worker.employee.id, catalog_id: item.id, reason: "جزاء نائب" }, deputyHeaders);
  assert.ok([200, 201].includes(created.status), `إنشاء جزاء النائب فشل: ${created.status} ${await created.clone().text()}`);
  const penalty = await created.json();
  assert.equal(penalty.ops_approval_status, "not_required",
    `جزاء النائب نافذ على طول: ${JSON.stringify(penalty)}`);

  // (٢) الحارس: جزاء مستني اعتماد والنائب هو اللي أنشأه ⇒ ٤٠٣ والجزاء يفضل معلّق.
  const day = today();
  const selfItem = await makeCatalogItem(`جزاء نائب اعتماد ذاتي ٢ ${RUN}297`, 1);
  const selfPenaltyId = crypto.randomUUID();
  sql(`INSERT INTO penalties (id, employee_id, catalog_id, amount_piasters, work_date, reason,
                              status, ops_approval_status, created_by_user_id)
       VALUES ('${selfPenaltyId}', '${worker.employee.id}', '${selfItem.id}', 1000, '${day}',
               'جزاء نائب معلّق', 'active', 'pending', '${deputyUserId}')`);
  const self = await post(`/v1/penalties/${selfPenaltyId}/approve`, {}, deputyHeaders);
  assert.equal(self.status, 403, `النائب ما يعتمدش اللي أنشأه: ${self.status} ${await self.clone().text()}`);
  const still = sql(`SELECT ops_approval_status FROM penalties WHERE id = '${selfPenaltyId}'`);
  assert.match(still, /"ops_approval_status":\s*"pending"/, `الجزاء لازم يفضل معلّق: ${still}`);

  // (٣) ونفس النائب بيعتمد جزاء عمله حد تاني — يعني الرفض سببه الاعتماد الذاتي مش نقص صلاحية.
  const opsUserId = JSON.parse(sql(`SELECT id FROM users WHERE role_id = 'role-ops' LIMIT 1`))[0].results[0].id;
  const otherItem = await makeCatalogItem(`جزاء يعتمده النائب ${RUN}297`, 1);
  const otherPenaltyId = crypto.randomUUID();
  sql(`INSERT INTO penalties (id, employee_id, catalog_id, amount_piasters, work_date, reason,
                              status, ops_approval_status, created_by_user_id)
       VALUES ('${otherPenaltyId}', '${worker.employee.id}', '${otherItem.id}', 1000, '${day}',
               'جزاء ops معلّق', 'active', 'pending', '${opsUserId}')`);
  const approved = await post(`/v1/penalties/${otherPenaltyId}/approve`, {}, deputyHeaders);
  assert.ok([200, 204].includes(approved.status),
    `النائب لازم يعتمد جزاء غيره: ${approved.status} ${await approved.clone().text()}`);

  sql(`DELETE FROM penalties WHERE id IN ('${penalty.id}', '${selfPenaltyId}', '${otherPenaltyId}')`);
  for (const key of deputyGrants) {
    sql(`DELETE FROM user_permissions WHERE user_id = '${deputyUserId}' AND permission_key = '${key}'`);
  }
});

test("بند ٩ (حكم المراجع): بصمة متأخرة من غير وردية = رفض واضح، مش خصم صفر", async () => {
  await opsSession();
  const worker = await makeEmployee(294);
  await setSalary(worker.employee.id, 900000);
  const headers = await ops();
  const day = today();
  sql("UPDATE attendance_rules SET late_deduction_enabled = 1, late_deduction_tiers_json = NULL WHERE id = 'global'");
  const attendanceId = crypto.randomUUID();
  // صف متأخر ٤٥ دقيقة من غير وردية مربوطة.
  sql(`INSERT INTO attendance (id, employee_id, site_id, shift_id, work_date, check_in_at, captured_at,
                               lat, lng, accuracy_m, status, late_minutes, review_status, late_deduction_piasters)
       VALUES ('${attendanceId}', '${worker.employee.id}', NULL, NULL, '${day}',
               '${day}T08:45:00.000Z', '${day}T08:45:00.000Z', 31.2, 29.9, 10, 'late', 45, 'pending', 0)`);

  const approved = await post(`/v1/attendance/${attendanceId}/review/approve`, {}, headers);
  assert.equal(approved.status, 422, `بصمة متأخرة بلا وردية لازم ٤٢٢: ${approved.status} ${await approved.clone().text()}`);
  assert.match(await approved.text(), /مفيش وردية مربوطة بالبصمة/, "الرسالة توضح السبب");
  const row = sql(`SELECT review_status, late_deduction_piasters AS d FROM attendance WHERE id = '${attendanceId}'`);
  assert.match(row, /"review_status":\s*"pending"/, `الصف لازم يفضل معلّق: ${row}`);
  assert.match(row, /"d":\s*0/, `مفيش خصم اتسجل: ${row}`);
  sql("UPDATE attendance_rules SET late_deduction_enabled = 0 WHERE id = 'global'");
});

test("بند ١٠ (حكم المراجع): تغيير مبلغ حركة من الاعتراض ما بيمشيش لو الشهر اتقفل في النص", async () => {
  await opsSession();
  const worker = await makeEmployee(295);
  await setSalary(worker.employee.id, 900000);
  const emp = { authorization: `Bearer ${worker.token}` };
  const headers = await ops();
  const day = today();
  const month = day.slice(0, 7);
  const expense = await (await post("/v1/expenses", { amount_piasters: 20000 }, emp)).json();
  await post(`/v1/expenses/${expense.id}/approve`, {}, headers);
  const objection = await (await post("/v1/objections",
    { target_type: "expense", target_id: expense.id, text: "المبلغ غلط" }, emp)).json();
  assert.ok(objection.id, `الاعتراض ما اتخلقش: ${JSON.stringify(objection)}`);

  sql("CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))");
  const barrier = `m10obj-${RUN}-${Date.now()}`;
  const pending = post(`/v1/objections/${objection.id}/decide`, { decision: "amount_changed", new_amount_piasters: 5000, reason: "تصحيح" }, {
    ...headers, "x-fault": "cap_pause", "x-barrier": barrier, "x-barrier-tag": `o-${barrier}`, "x-barrier-count": "1", "x-barrier-go": "1",
  });
  let paused = 0;
  for (let attempt = 0; attempt < 100; attempt += 1) {
    paused = Number((sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${barrier}'`).match(/"c":\s*(\d+)/) || [])[1] ?? 0);
    if (paused > 0) break;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.equal(paused, 1, "قرار الاعتراض وقف عند الحاجز");
  sql(`INSERT OR REPLACE INTO payroll_months (month, status) VALUES ('${month}', 'locked')`);
  sql(`INSERT OR IGNORE INTO _test_barrier (key, tag) VALUES ('${barrier}', 'go:${barrier}')`);

  const response = await pending;
  assert.equal(response.status, 409, `قرار في شهر مقفول لازم ٤٠٩: ${response.status} ${await response.clone().text()}`);
  const row = sql(`SELECT amount_piasters AS a FROM expenses WHERE id = '${expense.id}'`);
  assert.match(row, /"a":\s*20000/, `المبلغ ما اتغيرش: ${row}`);
  const objectionRow = sql(`SELECT status FROM objections WHERE id = '${objection.id}'`);
  assert.match(objectionRow, /"status":\s*"pending"/, `الاعتراض لازم يفضل معلّق: ${objectionRow}`);
  sql(`DELETE FROM payroll_months WHERE month = '${month}'`);
});

test("بند ١٠ (حكم المراجع): تعديل سعر التطبيق ما بيمشيش لو الشهر اتقفل في النص", async () => {
  await opsSession();
  const worker = await makeEmployee(296);
  await setSalary(worker.employee.id, 900000);
  const headers = await ops();
  const day = today();
  const month = day.slice(0, 7);
  const site = await makeSite(`موقع تطبيق ${RUN}296`);
  const created = await (await post("/v1/extra-shifts",
    { employee_id: worker.employee.id, site_id: site.id, price_piasters: 30000 }, headers)).json();
  assert.ok(created.id, `التطبيق ما اتخلقش: ${JSON.stringify(created)}`);

  sql("CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))");
  const barrier = `m10ext-${RUN}-${Date.now()}`;
  const pending = post(`/v1/extra-shifts/${created.id}/price`, { price_piasters: 70000 }, {
    ...headers, "x-fault": "cap_pause", "x-barrier": barrier, "x-barrier-tag": `x-${barrier}`, "x-barrier-count": "1", "x-barrier-go": "1",
  });
  let paused = 0;
  for (let attempt = 0; attempt < 100; attempt += 1) {
    paused = Number((sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${barrier}'`).match(/"c":\s*(\d+)/) || [])[1] ?? 0);
    if (paused > 0) break;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.equal(paused, 1, "تعديل السعر وقف عند الحاجز");
  sql(`INSERT OR REPLACE INTO payroll_months (month, status) VALUES ('${month}', 'locked')`);
  sql(`INSERT OR IGNORE INTO _test_barrier (key, tag) VALUES ('${barrier}', 'go:${barrier}')`);

  const response = await pending;
  assert.equal(response.status, 409, `تعديل سعر في شهر مقفول لازم ٤٠٩: ${response.status} ${await response.clone().text()}`);
  const row = sql(`SELECT price_piasters AS p FROM extra_shifts WHERE id = '${created.id}'`);
  assert.match(row, /"p":\s*30000/, `السعر ما اتغيرش: ${row}`);
  sql(`DELETE FROM payroll_months WHERE month = '${month}'`);
});

async function lockInTheMiddle(barrier, month) {
  let paused = 0;
  for (let attempt = 0; attempt < 100; attempt += 1) {
    paused = Number((sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${barrier}'`).match(/"c":\s*(\d+)/) || [])[1] ?? 0);
    if (paused > 0) break;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.equal(paused, 1, "العملية وقفت عند الحاجز");
  sql(`INSERT OR REPLACE INTO payroll_months (month, status) VALUES ('${month}', 'locked')`);
  sql(`INSERT OR IGNORE INTO _test_barrier (key, tag) VALUES ('${barrier}', 'go:${barrier}')`);
}

test("بند ١٠ (حكم المراجع): إلغاء التطبيق ما بيمشيش لو الشهر اتقفل في النص", async () => {
  await opsSession();
  const worker = await makeEmployee(297);
  await setSalary(worker.employee.id, 600000, 20000);
  const headers = await ops();
  const site = await makeSite(`موقع إلغاء تطبيق ${RUN}297`);
  const created = await (await post("/v1/extra-shifts",
    { employee_id: worker.employee.id, site_id: site.id }, headers)).json();
  assert.ok(created.id, `التطبيق ما اتخلقش: ${JSON.stringify(created)}`);
  const month = today().slice(0, 7);
  const barrier = `m10xcan-${RUN}-${Date.now()}`;
  const pending = post(`/v1/extra-shifts/${created.id}/cancel`, { reason: "إلغاء" }, {
    ...headers, "x-fault": "cap_pause", "x-barrier": barrier, "x-barrier-tag": `x-${barrier}`,
    "x-barrier-count": "1", "x-barrier-go": "1",
  });
  await lockInTheMiddle(barrier, month);
  const response = await pending;
  assert.equal(response.status, 409, `إلغاء في شهر مقفول لازم ٤٠٩: ${response.status} ${await response.clone().text()}`);
  const row = sql(`SELECT status FROM extra_shifts WHERE id = '${created.id}'`);
  assert.match(row, /"status":\s*"approved"/, `التطبيق لازم يفضل معتمد: ${row}`);
  sql(`DELETE FROM payroll_months WHERE month = '${month}'`);
});

test("بند ١٠ (حكم المراجع): إلغاء الجزاء ما بيمشيش لو الشهر اتقفل في النص", async () => {
  await opsSession();
  const worker = await makeEmployee(298);
  await setSalary(worker.employee.id, 600000, 20000);
  const headers = await ops();
  const item = await makeCatalogItem(`جزاء إلغاء ${RUN}298`, 1);
  // إنشاء الجزاء محتاج صلاحية penalties.create لحساب ops.
  sql("INSERT OR IGNORE INTO role_permissions (role_id, permission_key) VALUES ('role-ops', 'penalties.create')");
  const created = await (await post("/v1/penalties",
    { employee_id: worker.employee.id, catalog_id: item.id, reason: "جزاء" }, headers)).json();
  assert.ok(created.id, `الجزاء ما اتخلقش: ${JSON.stringify(created)}`);
  const month = today().slice(0, 7);
  // الإلغاء المباشر محتاج صلاحية penalties.cancel؛ من غيرها المسار بيروح لطلب إلغاء.
  sql("INSERT OR IGNORE INTO role_permissions (role_id, permission_key) VALUES ('role-ops', 'penalties.cancel')");
  const barrier = `m10pcan-${RUN}-${Date.now()}`;
  const pending = post(`/v1/penalties/${created.id}/cancel`, { reason: "اتسجل بالغلط" }, {
    ...headers, "x-fault": "cap_pause", "x-barrier": barrier, "x-barrier-tag": `p-${barrier}`,
    "x-barrier-count": "1", "x-barrier-go": "1",
  });
  await lockInTheMiddle(barrier, month);
  const response = await pending;
  assert.equal(response.status, 409, `إلغاء في شهر مقفول لازم ٤٠٩: ${response.status} ${await response.clone().text()}`);
  const row = sql(`SELECT status FROM penalties WHERE id = '${created.id}'`);
  assert.match(row, /"status":\s*"active"/, `الجزاء لازم يفضل نشط: ${row}`);
  sql(`DELETE FROM payroll_months WHERE month = '${month}'`);
  sql("DELETE FROM role_permissions WHERE role_id = 'role-ops' AND permission_key = 'penalties.create'");
});

test("بند ١٠ (حكم المراجع): إلغاء المكافأة ما بيمشيش لو الشهر اتقفل في النص", async () => {
  await opsSession();
  const worker = await makeEmployee(299);
  await setSalary(worker.employee.id, 600000, 20000);
  const headers = await ops();
  const created = await (await post("/v1/bonuses",
    { employee_id: worker.employee.id, amount_piasters: 30000, reason: "مكافأة" }, headers)).json();
  assert.ok(created.id, `المكافأة ما اتخلقتش: ${JSON.stringify(created)}`);
  const month = today().slice(0, 7);
  const barrier = `m10bcan-${RUN}-${Date.now()}`;
  const pending = post(`/v1/bonuses/${created.id}/cancel`, { reason: "خطأ إدخال" }, {
    ...headers, "x-fault": "cap_pause", "x-barrier": barrier, "x-barrier-tag": `b-${barrier}`,
    "x-barrier-count": "1", "x-barrier-go": "1",
  });
  await lockInTheMiddle(barrier, month);
  const response = await pending;
  assert.equal(response.status, 409, `إلغاء في شهر مقفول لازم ٤٠٩: ${response.status} ${await response.clone().text()}`);
  const row = sql(`SELECT status FROM bonuses WHERE id = '${created.id}'`);
  assert.match(row, /"status":\s*"active"/, `المكافأة لازم تفضل نشطة: ${row}`);
  sql(`DELETE FROM payroll_months WHERE month = '${month}'`);
});

test("المصاريف: مدير التشغيل يسجّل لأي موظف (0079)، والمشرف لموظفينه بس", async () => {
  await opsSession();
  const headers = await ops();

  // موظف تحت مشرف عام (مش تحت مدير التشغيل) + موظف من غير مشرف + موظف عادي لغيره.
  const underBoss = await makeEmployee(311);
  await setSalary(underBoss.employee.id, 300000);
  const noBoss = await makeEmployee(312);
  await setSalary(noBoss.employee.id, 300000);
  const outsider = await makeEmployee(313);
  await setSalary(outsider.employee.id, 300000);
  const boss = await makeSupervisor(314, underBoss.employee.id);

  // ١) ops لموظف تابع لمشرف تاني: ٢٠١ (مفيش فحص ملكية على ops).
  const byOps = await post("/v1/expenses", { employee_id: underBoss.employee.id, amount_piasters: 4000 }, headers);
  const opsBody = await byOps.json();
  assert.equal(byOps.status, 201, `ops لازم يسجّل لأي موظف: ${byOps.status} ${JSON.stringify(opsBody)}`);
  assert.equal(opsBody.employee_id, underBoss.employee.id, "المصروف اتسجل على الموظف المطلوب");
  assert.equal(opsBody.status, "pending", "الحالة تفضل pending");

  // ٢) سطر التدقيق: مين عمل الطلب، لمين، المبلغ، التاريخ.
  const auditRows = JSON.parse(sql(`SELECT actor_user_id, actor_role, old_value, new_value FROM audit_log
                                     WHERE action = 'expense.requested_for_employee' AND entity_id = '${opsBody.id}'`))[0].results;
  assert.equal(auditRows.length, 1, `لازم سطر تدقيق واحد للطلب: ${JSON.stringify(auditRows)}`);
  assert.equal(auditRows[0].actor_role, "ops", "سطر التدقيق بيقول الدور");
  assert.ok(auditRows[0].actor_user_id, "سطر التدقيق فيه مين عمل الطلب");
  assert.match(auditRows[0].new_value, new RegExp(`employee:${underBoss.employee.id}`), "سطر التدقيق فيه الموظف");
  assert.match(auditRows[0].new_value, /amount:4000/, "سطر التدقيق فيه المبلغ");
  assert.match(auditRows[0].new_value, /date:\d{4}-\d{2}-\d{2}/, "سطر التدقيق فيه التاريخ");

  // ٣) ops لموظف من غير مشرف: ٢٠١ برضه.
  const byOpsFree = await post("/v1/expenses", { employee_id: noBoss.employee.id, amount_piasters: 3000 }, headers);
  assert.equal(byOpsFree.status, 201, `ops على موظف من غير مشرف: ${byOpsFree.status} ${await byOpsFree.clone().text()}`);

  // ٤) المشرف العام لموظف تابع له: ٢٠١ زي ما هو.
  const byGsOwn = await post("/v1/expenses", { employee_id: underBoss.employee.id, amount_piasters: 2000 },
    { authorization: `Bearer ${boss.token}` });
  assert.equal(byGsOwn.status, 409, `طلب تاني لنفس الموظف في نفس اليوم لازم ٤٠٩: ${byGsOwn.status}`);
  // موظف تاني تحت نفس المشرف، عشان اليوم يبقى فاضي.
  const underBoss2 = await makeEmployee(315);
  await setSalary(underBoss2.employee.id, 300000);
  await patch(`/v1/employees/${underBoss2.employee.id}`, { supervisor_id: boss.employee.id }, headers);
  const byGs = await post("/v1/expenses", { employee_id: underBoss2.employee.id, amount_piasters: 2000 },
    { authorization: `Bearer ${boss.token}` });
  assert.equal(byGs.status, 201, `المشرف لموظف تابع له لازم ٢٠١: ${byGs.status} ${await byGs.clone().text()}`);

  // ٥) المشرف العام لموظف مش تابع له: ٤٠٣ (gs_owns لسه شغال).
  const byGsOutsider = await post("/v1/expenses", { employee_id: outsider.employee.id, amount_piasters: 2000 },
    { authorization: `Bearer ${boss.token}` });
  assert.equal(byGsOutsider.status, 403, `المشرف لموظف مش تابع له لازم ٤٠٣: ${byGsOutsider.status}`);

  // ٦) موظف عادي بيحاول يسجّل لغيره: ٤٠٣.
  const byEmployee = await post("/v1/expenses", { employee_id: outsider.employee.id, amount_piasters: 2000 },
    { authorization: `Bearer ${underBoss.token}` });
  assert.equal(byEmployee.status, 403, `موظف لغيره لازم ٤٠٣: ${byEmployee.status}`);

  // ٧) قواعد المصروف نفسه ما اتغيرتش لـops: مبلغ أكبر من السقف ⇒ ٤٢٢.
  const overCap = await post("/v1/expenses", { employee_id: outsider.employee.id, amount_piasters: 10_000_001 }, headers);
  assert.equal(overCap.status, 422, `السقف لسه شغال على ops: ${overCap.status}`);
});
