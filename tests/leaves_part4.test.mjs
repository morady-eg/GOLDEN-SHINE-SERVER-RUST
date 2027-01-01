/**
 * الجزء ٤ بند ٢ — طلبات الراحة الأسبوعية.
 * القواعد: يوم ثابت في الملف = مفيش طلب؛ طلب من الموظف لنفسه؛ حد أسبوعي ١ وشهري ٤ من الإعدادات؛
 * اعتماد المشرف مبدئي (٢٠٢ «جاري المراجعة») وops نهائي؛ اليوم المعتمد يظهر في التقويم؛
 * وops بس يلغي راحة معتمدة بسبب.
 */
import test from "node:test";
import assert from "node:assert/strict";

import { sql } from "./local-sql.mjs";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const JOB = "11111111-1111-4111-8111-111111111111";
const SHIFT = "33333333-3333-4333-8333-333333333333";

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

let opSeq = 0;
async function opsToken() {
  opSeq += 1;
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: `device-leaves-ops-${opSeq}`,
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status}`);
  return (await res.json()).token;
}
const ops = async () => ({ authorization: `Bearer ${await opsToken()}` });

/** لاحقة فريدة لكل تشغيل: نفس القاعدة بتتستخدم أكتر من مرة. */
// كود السويت الثابت (44): بيحل محل آخر رقمين من الوقت اللي كان بيتغير كل تشغيل.
// اللاحقة في الموبايل والرقم القومي = كود السويت + رقم الحالة، فالسويتات ما بتتصادمش مع
// بعض في نفس القاعدة (كانت بتتصادم لأن كلها كانت بتاخد نفس رقم الوقت)، والتشغيل بقى حتمي.
const RUN = String(10 + Math.floor(Math.random() * 90));

/** موظف + حساب بدور employee، بيرجّع التوكن ومعرّف الموظف. */
async function makeEmployee(suffix, extra = {}) {
  const headers = await ops();
  const employee = await (await post("/v1/employees", {
    name_ar: `موظف راحة ${suffix}`,
    mobile: `0100006${suffix}`,
    national_id: `2900101666${suffix}`,
    job_id: JOB,
    shift_id: SHIFT,
    hired_at: "2026-12-01",
    ...extra,
  }, headers)).json();
  assert.ok(employee.id, `الموظف ما اتخلقش: ${JSON.stringify(employee)}`);
  const created = await post("/v1/users", {
    mobile: `0100005${suffix}`, role_code: "employee", password: PASSWORD, employee_id: employee.id,
  }, headers);
  assert.equal(created.status, 201, `إنشاء حساب الموظف فشل: ${created.status}`);
  const first = await post("/v1/auth/login", {
    mobile: `0100005${suffix}`, password: PASSWORD, device_fingerprint: `device-emp-leaves-${suffix}`,
  });
  assert.equal(first.status, 200, `دخول الموظف فشل: ${first.status}`);
  const temp = (await first.json()).token;
  const final = `Emp-Leaves-${suffix}!`;
  const rotated = await post("/v1/auth/password",
    { current_password: PASSWORD, new_password: final }, { authorization: `Bearer ${temp}` });
  assert.equal(rotated.status, 200, `تغيير كلمة الموظف فشل: ${rotated.status}`);
  const login = await post("/v1/auth/login", {
    mobile: `0100005${suffix}`, password: final, device_fingerprint: `device-emp-leaves-${suffix}`,
  });
  return { token: (await login.json()).token, employee };
}

/** مشرف عام مربوط بموظف معيّن (supervisor_id). */
async function makeSupervisor(suffix, employeeId) {
  const headers = await ops();
  const supervisor = await (await post("/v1/employees", {
    name_ar: `مشرف راحة ${suffix}`,
    mobile: `0100004${suffix}`,
    national_id: `2900101444${suffix}`,
    job_id: "job-gs",
    shift_id: SHIFT,
    hired_at: "2026-12-01",
  }, headers)).json();
  await patch(`/v1/employees/${employeeId}`, { supervisor_id: supervisor.id }, headers);
  await post("/v1/users", {
    mobile: `0100003${suffix}`, role_code: "gs", password: PASSWORD, employee_id: supervisor.id,
  }, headers);
  const first = await post("/v1/auth/login", {
    mobile: `0100003${suffix}`, password: PASSWORD, device_fingerprint: `device-gs-leaves-${suffix}`,
  });
  const temp = (await first.json()).token;
  const final = `Gs-Leaves-${suffix}!`;
  await post("/v1/auth/password", { current_password: PASSWORD, new_password: final }, { authorization: `Bearer ${temp}` });
  const login = await post("/v1/auth/login", {
    mobile: `0100003${suffix}`, password: final, device_fingerprint: `device-gs-leaves-${suffix}`,
  });
  return { token: (await login.json()).token, employee: supervisor };
}

/** تاريخ جوّه الأسبوع الحالي: بكرة لو لسه في نفس الأسبوع، وإلا النهارده.
 *  القاعدة بتقبل طلب الراحة للأسبوع الحالي بس، وبداية الأسبوع من الإعدادات
 *  (`leave.week_start_day`)، فبكرة يوم الجمعة بيطلع بره الأسبوع لما الأسبوع يبدأ السبت. */
function tomorrow() {
  const rows = JSON.parse(sql("SELECT value FROM settings WHERE key = 'leave.week_start_day'"));
  const startDay = Number(rows[0]?.results?.[0]?.value ?? 6);
  const base = new Date(Date.now() + 2 * 60 * 60 * 1000); // القاهرة +٢ شتوي
  const next = new Date(base);
  next.setUTCDate(next.getUTCDate() + 1);
  const offsetNext = (next.getUTCDay() - startDay + 7) % 7;
  const chosen = offsetNext === 0 ? base : next;
  return chosen.toISOString().slice(0, 10);
}

test("بند ٢: طلب الراحة — من الموظف لنفسه، والحدود من الإعدادات", async () => {
  const worker = await makeEmployee(`${RUN}11`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const date = tomorrow();

  const created = await post("/v1/leaves", { date }, emp);
  assert.equal(created.status, 201, `الطلب فشل: ${created.status} `);
  const request = await created.json();
  assert.equal(request.status, "pending", "الطلب بيبدأ معلّق");

  // حد أسبوعي ١: طلب تاني في نفس الأسبوع = ٤٠٩.
  const second = await post("/v1/leaves", { date: tomorrow() }, emp);
  assert.ok([409, 422].includes(second.status), `طلب تاني في نفس الأسبوع لازم يترفض: ${second.status}`);

  // موظف ملفه فيه يوم راحة ثابت: مفيش طلب.
  const fixed = await makeEmployee(`${RUN}12`, { weekly_off_day: 5 });
  const fixedEmp = { authorization: `Bearer ${fixed.token}` };
  const fixedTry = await post("/v1/leaves", { date }, fixedEmp);
  assert.equal(fixedTry.status, 409, `يوم ثابت = مفيش طلب — لازم ٤٠٩: ${fixedTry.status}`);

  // موظف تاني ميقدرش يعتمد طلب غيره.
  const other = { authorization: `Bearer ${fixed.token}` };
  const foreign = await post(`/v1/leaves/${request.id}/approve`, {}, other);
  assert.ok([403, 404].includes(foreign.status), `اعتماد طلب موظف تاني لازم ٤٠٣: ${foreign.status}`);
});

test("بند ٢: اعتماد المشرف مبدئي، وops نهائي، واليوم يظهر في التقويم", async () => {
  const worker = await makeEmployee(`${RUN}21`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const supervisor = await makeSupervisor(`${RUN}22`, worker.employee.id);
  const gs = { authorization: `Bearer ${supervisor.token}` };
  const date = tomorrow();

  const created = await (await post("/v1/leaves", { date }, emp)).json();

  // المشرف العام: اعتماد مبدئي → ٢٠٢ «جاري المراجعة».
  const provisional = await post(`/v1/leaves/${created.id}/approve`, {}, gs);
  assert.equal(provisional.status, 202, `اعتماد المشرف لازم ٢٠٢: ${provisional.status} `);
  const pendingBody = await provisional.json();
  assert.equal(pendingBody.status, "pending_approval", "الحالة «جاري المراجعة»");
  assert.ok(Array.isArray(pendingBody.request_ids) && pendingBody.request_ids.length === 1, "معرّف طلب الموافقة");

  // ops يعتمد الطلب → اليوم يبقى معتمد.
  const opsHeaders = await ops();
  const decided = await post(`/v1/approvals/${pendingBody.request_ids[0]}/approve`, {}, opsHeaders);
  assert.equal(decided.status, 200, `اعتماد ops فشل: ${decided.status} `);
  const decision = await decided.json();
  assert.equal(decision.applied, true, "التغيير اتنفّذ");

  // التقويم: اليوم ظاهر معتمد.
  const month = date.slice(0, 7);
  const calendar = await (await get(`/v1/leaves?employee_id=${worker.employee.id}&month=${month}`, opsHeaders)).json();
  const restDay = calendar.rest_days.find((row) => row.work_date === date);
  assert.ok(restDay, `اليوم مش في التقويم: ${JSON.stringify(calendar.rest_days)}`);
  assert.equal(restDay.status, "approved", "اليوم معتمد");

  // إلغاء راحة معتمدة: ops بس، بسبب.
  const gsCancel = await post(`/v1/rest-days/${restDay.id}/cancel`, { reason: "خطأ في التسجيل" }, gs);
  assert.equal(gsCancel.status, 403, `المشرف مايلغيش راحة معتمدة: ${gsCancel.status}`);
  const opsCancel = await post(`/v1/rest-days/${restDay.id}/cancel`, { reason: "خطأ في التسجيل" }, opsHeaders);
  assert.equal(opsCancel.status, 200, `إلغاء ops فشل: ${opsCancel.status}`);
  const after = await (await get(`/v1/leaves?employee_id=${worker.employee.id}&month=${month}`, opsHeaders)).json();
  assert.equal(after.rest_days.find((row) => row.id === restDay.id).status, "cancelled", "اليوم بقى ملغي");
});

test("بند ١٨: إلغاء راحة معتمدة ممنوع بعد قفل الشهر", async () => {
  // الترتيب مهم: makeEmployee بيعمل دخول ops جديد، والدخول بيلغي الجلسة القديمة
  // (جلسة واحدة للحساب)، فالتوكن لازم يتاخد **بعد** إنشاء الموظف.
  const worker = await makeEmployee(`${RUN}31`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const headers = await ops();
  const date = tomorrow();
  const month = date.slice(0, 7);
  const created = await (await post("/v1/leaves", { date }, emp)).json();
  assert.ok(created.id, `طلب الراحة ما اتخلقش: ${JSON.stringify(created)}`);

  // نعتمد اليوم مباشرة في القاعدة (مسار الاعتماد متغطي في اختبار تاني) ونقفل الشهر.
  const restId = `rd-18-${worker.employee.id.slice(0, 8)}`;
  sql(`INSERT INTO rest_days (id, employee_id, work_date, status, source)
       VALUES ('${restId}', '${worker.employee.id}', '${date}', 'approved', 'request')`);
  sql(`INSERT OR REPLACE INTO payroll_months (month, status) VALUES ('${month}', 'locked')`);

  const blocked = await post(`/v1/rest-days/${restId}/cancel`, { reason: "خطأ في التسجيل" }, headers);
  assert.equal(blocked.status, 409, `إلغاء في شهر مقفول لازم ٤٠٩: ${blocked.status}`);
  const still = sql(`SELECT status FROM rest_days WHERE id = '${restId}'`);
  assert.match(still, /"status": ?"approved"/, `اليوم لازم يفضل معتمد: ${still}`);
  const noAudit = sql(`SELECT count(*) AS c FROM audit_log WHERE action = 'rest_day.cancelled' AND entity_id = '${restId}'`);
  assert.match(noAudit, /"c": ?0/, `مفيش سطر تدقيق لإلغاء مرفوض: ${noAudit}`);

  // بعد فتح الشهر الإلغاء بيمشي عادي.
  sql(`DELETE FROM payroll_months WHERE month = '${month}'`);
  const ok = await post(`/v1/rest-days/${restId}/cancel`, { reason: "خطأ في التسجيل" }, headers);
  assert.equal(ok.status, 200, `إلغاء في شهر مفتوح لازم ٢٠٠: ${ok.status}`);
  const after = sql(`SELECT status FROM rest_days WHERE id = '${restId}'`);
  assert.match(after, /"status": ?"cancelled"/, `اليوم بقى ملغي: ${after}`);
});
