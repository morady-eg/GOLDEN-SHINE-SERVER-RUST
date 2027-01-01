/**
 * بند ٥٦: مشرف عام انتهت خدمته (أو وظيفته ما بقتش تسمح بالإشراف) ما يفضلش يشوف المواقع.
 *
 * قبل كده `scope_site_ids` كان بيقرا `site_supervisors` بس، و`set_employee_status` ما كانش
 * بيلمس صفوف الإشراف — فمشرف اتحول لـ`suspended` كان لسه شايف مواقعه.
 */
import test from "node:test";
import assert from "node:assert/strict";
import { bootstrapAndRotate } from "./support.mjs";

import { sql } from "./local-sql.mjs";
const one = (out, key = "c") => Number((out.match(new RegExp(`"${key}":\\s*(-?\\d+)`)) || [])[1] ?? -1);

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const RUN = String(10 + Math.floor(Math.random() * 90));
const TOKEN = String(Date.now()).slice(-4);
let seq = 0;
const uniqueMobile = () => {
  seq += 1;
  return `01${TOKEN}${String(seq).padStart(5, "0")}`;
};

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const call = (method, path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method,
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
const post = (path, body, headers = {}) => call("POST", path, body, headers);
const get = (path, headers = {}) => call("GET", path, undefined, headers);

let opsCached = null;
async function ops() {
  if (opsCached) return opsCached;
  await bootstrapAndRotate("01000000001");
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: `device-sup-ops-${RUN}`,
  });
  assert.equal(res.status, 200, `دخول ops فشل: ${res.status}`);
  opsCached = { authorization: `Bearer ${(await res.json()).token}` };
  return opsCached;
}

/** موقع + وردية + موظف «مشرف عام» (job-gs) + حساب ودخول. بيرجّع التوكن والموظف والموقع. */
async function makeSupervisor(suffix) {
  const headers = await ops();
  const shift = await (await post("/v1/shifts", {
    name_ar: `وردية إشراف ${suffix}`, start_time: "08:00", duration_min: 480,
  }, headers)).json();
  const site = await (await post("/v1/sites", {
    name_ar: `موقع إشراف ${suffix}`,
    lat: 30.9 + Math.random() * 0.5,
    lng: 29.6 + Math.random() * 0.5,
  }, headers)).json();
  assert.ok(site.id, `الموقع ما اتخلقش: ${JSON.stringify(site)}`);
  const employee = await (await post("/v1/employees", {
    name_ar: `مشرف ${suffix}`,
    mobile: uniqueMobile(),
    national_id: `29${TOKEN}${String(seq).padStart(8, "0")}`,
    job_id: "job-gs",
    shift_id: shift.id,
    site_id: site.id,
    hired_at: "2026-12-01",
  }, headers)).json();
  assert.ok(employee.id, `الموظف ما اتخلقش: ${JSON.stringify(employee)}`);

  const mobile = uniqueMobile();
  const created = await post("/v1/users", {
    mobile, role_code: "gs", password: PASSWORD, employee_id: employee.id,
  }, headers);
  assert.equal(created.status, 201, `إنشاء حساب المشرف فشل: ${created.status} ${await created.clone().text()}`);
  const final = `Gs-Sup-${suffix}!`;
  const first = await post("/v1/auth/login", {
    mobile, password: PASSWORD, device_fingerprint: `device-supervisor-${suffix}-0001`,
  });
  assert.equal(first.status, 200, `دخول المشرف الأول: ${first.status} ${await first.clone().text()}`);
  await post("/v1/auth/password",
    { current_password: PASSWORD, new_password: final },
    { authorization: `Bearer ${(await first.json()).token}` });
  const login = await post("/v1/auth/login", {
    mobile, password: final, device_fingerprint: `device-supervisor-${suffix}-0001`,
  });
  assert.equal(login.status, 200, `دخول المشرف: ${login.status}`);
  const gs = { authorization: `Bearer ${(await login.json()).token}` };

  // ربط الإشراف على الموقع (الـAPI بيرفض ربط موظف مش نشط، فبنكتب الصف مباشرة هنا).
  sql(`INSERT INTO site_supervisors (site_id, employee_id) VALUES ('${site.id}', '${employee.id}')
       ON CONFLICT(site_id) DO UPDATE SET employee_id = excluded.employee_id`);
  return { gs, employee, site };
}

test("بند ٥٦: تعليق الموظف بيسحب إشرافه على المواقع فورًا", async () => {
  const { gs, employee, site } = await makeSupervisor(`${RUN}61`);
  const before = await get("/v1/sites", gs);
  assert.equal(before.status, 200, `قائمة المواقع: ${before.status}`);
  const beforeIds = (await before.json()).sites.map((row) => row.id);
  assert.ok(beforeIds.includes(site.id), `المشرف لازم يشوف موقعه قبل التعليق: ${beforeIds}`);

  const headers = await ops();
  const suspended = await post(`/v1/employees/${employee.id}/status`,
    { status: "suspended", reason: "اختبار سحب الإشراف", op_id: `op-sup-${RUN}-0001` }, headers);
  assert.equal(suspended.status, 200, `التعليق فشل: ${suspended.status} ${await suspended.clone().text()}`);

  const after = await get("/v1/sites", gs);
  assert.equal(after.status, 200, `قائمة المواقع بعد التعليق: ${after.status}`);
  const afterIds = (await after.json()).sites.map((row) => row.id);
  assert.ok(!afterIds.includes(site.id), `المشرف المعطّل مايشوفش مواقعه: ${afterIds}`);
  assert.equal(one(sql(`SELECT count(*) AS c FROM site_supervisors WHERE employee_id = '${employee.id}'`)), 0,
    "صفوف الإشراف اتشالت مع التعليق");
});

test("بند ٥٦: وظيفة المشرف لما تبقى مش بتسمح بالإشراف = مفيش مواقع", async () => {
  const { gs, employee, site } = await makeSupervisor(`${RUN}62`);
  const before = await get("/v1/sites", gs);
  const beforeIds = (await before.json()).sites.map((row) => row.id);
  assert.ok(beforeIds.includes(site.id), `قبل التغيير: ${beforeIds}`);

  // نفس الوظيفة (job-gs) بتتشال منها صلاحية الإشراف — الحارس لازم يمسكها.
  const original = one(sql("SELECT can_supervise AS c FROM job_title_flags WHERE job_id = 'job-gs'"));
  sql("UPDATE job_title_flags SET can_supervise = 0 WHERE job_id = 'job-gs'");
  try {
    const after = await get("/v1/sites", gs);
    const afterIds = (await after.json()).sites.map((row) => row.id);
    assert.ok(!afterIds.includes(site.id), `وظيفة مش بتسمح بالإشراف = مفيش مواقع: ${afterIds}`);
    assert.equal(
      one(sql(`SELECT count(*) AS c FROM site_supervisors WHERE employee_id = '${employee.id}'`)),
      1,
      "صف الإشراف لسه موجود — الحارس في الكود هو اللي منع، مش حذف الصف",
    );
  } finally {
    sql(`UPDATE job_title_flags SET can_supervise = ${original} WHERE job_id = 'job-gs'`);
  }
});

test("بند ٥٦: مشرف GS موقوف ما يقدرش يقرا ملف موظف من موظفينه", async () => {
  const { gs, employee, site } = await makeSupervisor(`${RUN}67`);
  const headers = await ops();
  // موظف تاني تحت إشرافه.
  const shift = await (await post("/v1/shifts", {
    name_ar: `وردية مرؤوس ${RUN}-${Date.now()}`, start_time: "09:00", duration_min: 480,
  }, headers)).json();
  const subordinate = await (await post("/v1/employees", {
    name_ar: `مرؤوس ${RUN}`,
    mobile: uniqueMobile(),
    national_id: `29${TOKEN}${String(seq).padStart(8, "0")}`,
    job_id: "job-gs",
    shift_id: shift.id,
    site_id: site.id,
    hired_at: "2026-12-01",
    supervisor_id: employee.id,
  }, headers)).json();
  assert.ok(subordinate.id, `المرؤوس ما اتخلقش: ${JSON.stringify(subordinate)}`);

  const before = await get(`/v1/employees/${subordinate.id}`, gs);
  assert.equal(before.status, 200, `المشرف النشط يقرا ملف مرؤوسه: ${before.status} ${await before.clone().text()}`);

  const suspended = await post(`/v1/employees/${employee.id}/status`,
    { status: "suspended", reason: "اختبار قراءة الملفات", op_id: `op-sup-read-${RUN}` }, headers);
  assert.equal(suspended.status, 200, `التعليق: ${suspended.status}`);

  const after = await get(`/v1/employees/${subordinate.id}`, gs);
  assert.equal(after.status, 403, `المشرف الموقوف ما يقراش ملفات موظفينه: ${after.status} ${await after.clone().text()}`);
});

test("بند ٥٦: مشرف GS موقوف ما يقدرش يقرا حضور تابعه، وOps بيفضل شغال", async () => {
  const { gs, employee, site } = await makeSupervisor(`${RUN}63`);
  const headers = await ops();
  const shift = await (await post("/v1/shifts", {
    name_ar: `وردية تابع ${RUN}67`, start_time: "08:00", duration_min: 480,
  }, headers)).json();
  const subordinate = await (await post("/v1/employees", {
    name_ar: `تابع حضور ${RUN}67`,
    mobile: uniqueMobile(),
    national_id: `29${TOKEN}${String(seq).padStart(8, "0")}`,
    job_id: "job-marble",
    shift_id: shift.id,
    site_id: site.id,
    supervisor_id: employee.id,
    hired_at: "2026-12-01",
  }, headers)).json();
  assert.ok(subordinate.id, `التابع ما اتخلقش: ${JSON.stringify(subordinate)}`);
  const day = new Date(Date.now() + 2 * 60 * 60 * 1000).toISOString().slice(0, 10);
  const read = (h) => get(`/v1/attendance/day?employee_id=${subordinate.id}&date=${day}`, h);

  // المشرف نشط: بيقرا حضور تابعه.
  const before = await read(gs);
  assert.equal(before.status, 200, `المشرف النشط لازم يقرا حضور تابعه: ${before.status} ${await before.clone().text()}`);

  // نفس التوكن بعد تعليق المشرف: ٤٠٣.
  sql(`UPDATE employees SET status = 'suspended' WHERE id = '${employee.id}'`);
  const after = await read(gs);
  assert.equal(after.status, 403, `المشرف الموقوف لازم ٤٠٣ على الحضور: ${after.status} ${await after.clone().text()}`);

  // ومدير التشغيل بيفضل شغال على نفس الموظف.
  const opsRead = await read(headers);
  assert.equal(opsRead.status, 200, `Ops لازم يفضل شغال: ${opsRead.status} ${await opsRead.clone().text()}`);

  sql(`UPDATE employees SET status = 'active' WHERE id = '${employee.id}'`);
});
