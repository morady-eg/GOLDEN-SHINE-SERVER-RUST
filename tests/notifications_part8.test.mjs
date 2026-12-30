/**
 * الجزء ٨ — الإشعارات والمهام المجدولة.
 * كل قاعدة ليها اختبار: التوكنات، عدم التكرار بمفتاح فريد، إعادة المحاولة، المهمتين المجدولتين،
 * القراءة والاختفاء، والإعدادات اللي بتحكم السلوك.
 */
import test from "node:test";
import assert from "node:assert/strict";
import { bootstrapAndRotate } from "./support.mjs";
import { sql } from "./local-sql.mjs";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const MIGRATE = process.env.MIGRATE_TOKEN ?? "local-dev-migrate-token";
const PASSWORD = "Staging-Pass-1";

const one = (out, key = "c") => Number((out.match(new RegExp(`"${key}":\\s*(-?\\d+)`)) || [])[1] ?? -1);
const rows = (out) => JSON.parse(out)[0].results;

const call = (method, path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method,
    headers: { "content-type": "application/json", ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
const post = (path, body, headers = {}) => call("POST", path, body, headers);
const get = (path, headers = {}) => call("GET", path, undefined, headers);
const del = (path, body, headers = {}) => call("DELETE", path, body, headers);

const RUN = String(10 + Math.floor(Math.random() * 90));
const today = () => new Date().toLocaleDateString("en-CA", { timeZone: "Africa/Cairo" });

let opsCached = null;
let SHIFT = null;

async function opsToken() {
  if (opsCached) return opsCached;
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-p8-ops-0000001",
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status} ${await res.clone().text()}`);
  opsCached = (await res.json()).token;
  return opsCached;
}
const ops = async () => ({ authorization: `Bearer ${await opsToken()}` });

async function opsSession() {
  opsCached = null;
  await bootstrapAndRotate("01000000001");
  return ops();
}

/** وردية تبدأ ٠٠:٠٠ — يعني بدايتها دايمًا فاتت، فالاختبار مش بيعتمد على الساعة. */
async function shift(headers) {
  if (SHIFT) return SHIFT;
  const created = await post("/v1/shifts", { name_ar: `وردية إشعار ${RUN}`, start_time: "00:00", duration_min: 480 }, headers);
  SHIFT = created.status === 409
    ? sql(`SELECT id FROM shifts WHERE name_ar = 'وردية إشعار ${RUN}'`).match(/"id":\s*"([^"]+)"/)?.[1]
    : (await created.json()).id;
  assert.ok(SHIFT, `الوردية ما اتخلقتش: ${created.status}`);
  return SHIFT;
}

async function makeEmployee(headers, index) {
  const job = await post("/v1/job-titles", { name_ar: `فني إشعار ${RUN}`, department: "التنفيذ" }, headers);
  const jobId = job.status === 409
    ? sql(`SELECT id FROM job_titles WHERE name_ar = 'فني إشعار ${RUN}'`).match(/"id":\s*"([^"]+)"/)?.[1]
    : (await job.json()).id;
  const created = await post("/v1/employees", {
    name_ar: `موظف إشعار ${index}-${RUN}`,
    mobile: `0100${RUN}${String(82000 + index)}`,
    national_id: `290010${RUN}${String(820000 + index)}`,
    job_id: jobId,
    shift_id: await shift(headers),
    hired_at: "2026-12-01",
  }, headers);
  assert.equal(created.status, 201, `الموظف ما اتخلقش: ${created.status} ${await created.clone().text()}`);
  return created.json();
}

async function makeEmployeeUser(headers, employeeId, suffix) {
  const mobile = `0100009${RUN}${suffix}`;
  const created = await post("/v1/users", {
    mobile, role_code: "employee", password: "Temp-Pass-9!", employee_id: employeeId,
  }, headers);
  assert.equal(created.status, 201, `إنشاء مستخدم الموظف فشل: ${created.status} ${await created.clone().text()}`);
  const first = await post("/v1/auth/login", { mobile, password: "Temp-Pass-9!", device_fingerprint: `device-p8-${RUN}-${suffix}-0001` });
  assert.equal(first.status, 200, `دخول الموظف فشل: ${first.status}`);
  const temp = (await first.json()).token;
  const rotated = await post("/v1/auth/password",
    { current_password: "Temp-Pass-9!", new_password: PASSWORD }, { authorization: `Bearer ${temp}` });
  assert.equal(rotated.status, 200, `تغيير كلمة الموظف فشل: ${rotated.status}`);
  const login = await post("/v1/auth/login", { mobile, password: PASSWORD, device_fingerprint: `device-p8-${RUN}-${suffix}-0001` });
  assert.equal(login.status, 200, `دخول الموظف التاني فشل: ${login.status}`);
  return { token: (await login.json()).token, id: (await created.json()).user_id };
}

const runJobs = (headers = {}) =>
  post("/v1/admin/run-jobs", undefined, { "x-migrate-token": MIGRATE, ...headers });

test("التوكن: الرد بيوري أول ٨ حروف بس، والتوكن الكامل ما بيطلعش", async () => {
  const headers = await opsSession();
  const token = `fcm-${RUN}-abcdefghijklmnopqrstuvwxyz012345`;
  const res = await post("/v1/me/push-tokens", { token, platform: "android" }, headers);
  assert.equal(res.status, 201, `تسجيل التوكن فشل: ${res.status}`);
  const text = await res.clone().text();
  const body = await res.json();
  assert.equal(body.token_prefix, token.slice(0, 8), `البادئة غلط: ${JSON.stringify(body)}`);
  assert.ok(!text.includes(token), `التوكن الكامل ظهر في الرد: ${text}`);
  const refresh = await post("/v1/me/push-tokens", { token }, headers);
  assert.equal(refresh.status, 201, `تحديث نفس التوكن فشل: ${refresh.status}`);
  assert.equal(one(sql(`SELECT count(*) AS c FROM push_tokens WHERE token = '${token}'`)), 1, "التوكن اتسجل مرتين");
});

test("التوكن المسجل لحساب تاني = ٤٠٩ (مفيش استيلاء على توكن)", async () => {
  const headers = await opsSession();
  const token = `fcm-other-${RUN}-abcdefghijklmnop`;
  assert.equal((await post("/v1/me/push-tokens", { token }, headers)).status, 201);
  const employee = await makeEmployee(headers, 11);
  const user = await makeEmployeeUser(headers, employee.id, "11");
  const res = await post("/v1/me/push-tokens", { token }, { authorization: `Bearer ${user.token}` });
  assert.equal(res.status, 409, `لازم ٤٠٩: ${res.status}`);
});

test("إيقاف التوكن: ٢٠٠، وبعده مفيش توكن نشط", async () => {
  const headers = await opsSession();
  const token = `fcm-stop-${RUN}-abcdefghijklmnopq`;
  assert.equal((await post("/v1/me/push-tokens", { token }, headers)).status, 201);
  const stopped = await del("/v1/me/push-tokens", { token }, headers);
  assert.equal(stopped.status, 200, `الإيقاف فشل: ${stopped.status}`);
  assert.equal(one(sql(`SELECT count(*) AS c FROM push_tokens WHERE token = '${token}' AND active = 1`)), 0, "التوكن لسه نشط");
});

test("تذكير البصم: مرة واحدة لكل (موظف + تاريخ + وردية) ولو اتشغّل مرتين", async () => {
  const headers = await opsSession();
  const employee = await makeEmployee(headers, 21);
  const user = await makeEmployeeUser(headers, employee.id, "21");
  sql(`DELETE FROM attendance WHERE employee_id = '${employee.id}' AND work_date = '${today()}'`);
  assert.equal((await runJobs()).status, 200, "تشغيل المهام فشل");
  assert.equal((await runJobs()).status, 200, "تشغيل المهام التاني فشل");
  const count = one(sql(`SELECT count(*) AS c FROM notifications
                          WHERE user_id = '${user.id}' AND kind = 'checkin_reminder'`));
  assert.equal(count, 1, `لازم إشعار تذكير واحد: ${count}`);
});

test("موظف بصم النهاردة = مفيش تذكير", async () => {
  const headers = await opsSession();
  const employee = await makeEmployee(headers, 22);
  const user = await makeEmployeeUser(headers, employee.id, "22");
  const date = today();
  sql(`INSERT INTO attendance (id, employee_id, work_date, check_in_at, captured_at, lat, lng, accuracy_m,
                               status, late_minutes, review_status, late_deduction_piasters)
       VALUES ('att-p8-${employee.id.slice(0, 8)}', '${employee.id}', '${date}', '${date}T05:00:00.000Z',
               '${date}T05:00:00.000Z', 31.2, 29.9, 10, 'present', 0, 'auto', 0)`);
  await runJobs();
  const count = one(sql(`SELECT count(*) AS c FROM notifications
                          WHERE user_id = '${user.id}' AND kind = 'checkin_reminder'`));
  assert.equal(count, 0, `ما ينفعش يوصله تذكير وهو بصم: ${count}`);
});

test("تنبيه «الشهر جاهز للقفل»: مرة واحدة في اليوم لنفس المستخدم", async () => {
  const headers = await opsSession();
  await runJobs();
  await runJobs();
  const count = one(sql(`SELECT count(*) AS c FROM notifications
                          WHERE kind = 'month_ready_to_close'`));
  assert.equal(count, 1, `لازم تنبيه واحد في اليوم: ${count}`);
});

test("دورتان متزامنتان بحاجز: كل إشعار بيتسجل مرة واحدة", async () => {
  const headers = await opsSession();
  sql(`CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))`);
  const key = `jobs-${RUN}-${Date.now()}`;
  const paused = (tag) => ({
    "x-migrate-token": MIGRATE, "x-fault": "jobs_pause", "x-barrier": key, "x-barrier-tag": tag,
    "x-barrier-count": "2",
  });
  const [first, second] = await Promise.all([
    post("/v1/admin/run-jobs", undefined, paused(`a-${key}`)),
    post("/v1/admin/run-jobs", undefined, paused(`b-${key}`)),
  ]);
  assert.equal(first.status, 200, `الدورة الأولى فشلت: ${first.status}`);
  assert.equal(second.status, 200, `الدورة التانية فشلت: ${second.status}`);
  assert.equal(one(sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${key}'`)), 2,
    "الدورتين ما وصلوش الحاجز");
  const month = one(sql(`SELECT count(*) AS c FROM notifications WHERE kind = 'month_ready_to_close'`));
  assert.equal(month, 1, `تنبيه الشهر اتكرر مع دورتين متزامنتين: ${month}`);
});

test("مهمة تذكير الاستلام: بتتشغّل مرة واحدة، وحالة الطلب ما بتتغيّرش", async () => {
  const headers = await opsSession();
  const employee = await makeEmployee(headers, 31);
  const user = await makeEmployeeUser(headers, employee.id, "31");
  sql(`INSERT INTO expenses (id, employee_id, amount_piasters, description, work_date, status, reference)
       VALUES ('exp-p8-${RUN}', '${employee.id}', 20000, 'مصاريف', '2026-11-03', 'approved', 'EXP-P8-${RUN}')`);
  sql(`INSERT INTO jobs (id, kind, payload_json, dedupe_key, status, run_after)
       VALUES ('job-p8-${RUN}', 'expense_receipt_reminder',
               '{"user_id":"${user.id}","employee_id":"${employee.id}","expense_id":"exp-p8-${RUN}"}',
               'expense_receipt_reminder:exp-p8-${RUN}', 'pending',
               strftime('%Y-%m-%dT%H:%M:%fZ','now','-1 minute'))`);
  assert.equal((await runJobs()).status, 200);
  assert.equal((await runJobs()).status, 200);
  const count = one(sql(`SELECT count(*) AS c FROM notifications
                          WHERE user_id = '${user.id}' AND kind = 'expense_receipt_reminder'`));
  assert.equal(count, 1, `لازم تذكير استلام واحد: ${count}`);
  const status = rows(sql(`SELECT status FROM expenses WHERE id = 'exp-p8-${RUN}'`))[0].status;
  assert.equal(status, "approved", `التذكير غيّر حالة الطلب: ${status}`);
  const job = rows(sql(`SELECT status, attempts FROM jobs WHERE id = 'job-p8-${RUN}'`))[0];
  assert.equal(job.status, "done", `المهمة ما خلصتش: ${JSON.stringify(job)}`);
});

test("الفشل المتكرر: ٣ محاولات وبعدها dead", async () => {
  await opsSession();
  sql(`INSERT INTO jobs (id, kind, payload_json, dedupe_key, status, run_after, max_attempts)
       VALUES ('job-p8-dead-${RUN}', 'kind_not_handled', '{}', 'dead-${RUN}', 'pending',
               strftime('%Y-%m-%dT%H:%M:%fZ','now','-1 minute'), 3)`);
  for (let attempt = 1; attempt <= 3; attempt += 1) {
    await runJobs();
    sql(`UPDATE jobs SET run_after = strftime('%Y-%m-%dT%H:%M:%fZ','now','-1 minute')
         WHERE id = 'job-p8-dead-${RUN}'`);
  }
  const job = rows(sql(`SELECT status, attempts FROM jobs WHERE id = 'job-p8-dead-${RUN}'`))[0];
  assert.equal(job.attempts, 3, `عدد المحاولات غلط: ${JSON.stringify(job)}`);
  assert.equal(job.status, "dead", `لازم dead بعد ٣ محاولات: ${JSON.stringify(job)}`);
});

test("القراءة والاختفاء: read_at بيتسجل، والإعداد بيحكم الظهور", async () => {
  const headers = await opsSession();
  await runJobs();
  const items = await (await get("/v1/me/notifications", headers)).json();
  assert.ok(items.length > 0, "مفيش إشعارات بعد تشغيل المهام");
  const id = items[0].id;
  const marked = await post(`/v1/me/notifications/${id}/read`, {}, headers);
  assert.equal(marked.status, 200, `تعليم مقروء فشل: ${marked.status}`);
  assert.ok(one(sql(`SELECT count(*) AS c FROM notifications WHERE id = '${id}' AND read_at IS NOT NULL`)) === 1,
    "read_at ما اتسجلش");
  // hide = 0: المقروء يختفي فورًا من القايمة.
  const after = await (await get("/v1/me/notifications", headers)).json();
  assert.ok(!after.some((item) => item.id === id), "المقروء لسه ظاهر مع hide = 0");
  // hide = 60: يفضل ظاهر.
  sql(`UPDATE settings SET value = '60' WHERE key = 'notifications.hide_after_read_minutes'`);
  const visible = await (await get("/v1/me/notifications", headers)).json();
  assert.ok(visible.some((item) => item.id === id), "المقروء اختفى مع hide = 60");
  const summary = await (await get("/v1/me/notifications/summary", headers)).json();
  assert.ok(typeof summary.unread_count === "number", `ملخص غير المقروء ناقص: ${JSON.stringify(summary)}`);
  sql(`UPDATE settings SET value = '0' WHERE key = 'notifications.hide_after_read_minutes'`);
});

test("مفيش توكن للجهاز: الإشعار بيتسجل no_device ويفضل في القايمة", async () => {
  const headers = await opsSession();
  sql(`DELETE FROM push_tokens`);
  sql(`DELETE FROM notifications WHERE kind = 'month_ready_to_close'`);
  // نشيل أي حركة مالية سابها اختبار قبلي على موظف من غير أساسي (دي معلّق بيمنع التنبيه).
  sql(`DELETE FROM expenses WHERE id = 'exp-p8-${RUN}'`);
  const tick = await runJobs();
  assert.equal(tick.status, 200, `تشغيل المهام فشل: ${tick.status} ${await tick.clone().text()}`);
  const item = rows(sql(`SELECT status FROM notifications WHERE kind = 'month_ready_to_close' LIMIT 1`))[0];
  assert.ok(item, `مفيش تنبيه شهر اتسجل: ${sql(`SELECT count(*) AS c FROM notifications`)}`);
  assert.equal(item.status, "no_device", `لازم no_device: ${JSON.stringify(item)}`);
  const list = await (await get("/v1/me/notifications", headers)).json();
  assert.ok(list.some((row) => row.kind === "month_ready_to_close"), "الإشعار مش في القايمة");
});

test("إعداد ناقص = ٥٠٠ (مفيش قيمة مخبّية في الكود)", async () => {
  await opsSession();
  sql(`DELETE FROM settings WHERE key = 'jobs.checkin_grace_minutes'`);
  const res = await runJobs();
  assert.equal(res.status, 500, `لازم ٥٠٠ لما الإعداد ناقص: ${res.status}`);
});

test("تعديل الإعداد من الأدمن بيغيّر السلوك من غير نشر", async () => {
  const headers = await opsSession();
  const employee = await makeEmployee(headers, 41);
  const user = await makeEmployeeUser(headers, employee.id, "41");
  sql(`INSERT OR IGNORE INTO settings(key, value, value_type, section, label_ar, editable_by, min_value, max_value)
       VALUES ('jobs.checkin_grace_minutes','15','int','jobs','سماح تذكير البصم بعد بداية الوردية (دقيقة)','ops','0','1440')`);
  // سماح ضخم = مفيش تذكير.
  const big = await call("PUT", "/v1/settings/jobs.checkin_grace_minutes", { value: "100000" }, headers);
  assert.ok([200, 422].includes(big.status), `تعديل الإعداد رد غير متوقع: ${big.status}`);
  if (big.status === 200) {
    await runJobs();
    assert.equal(one(sql(`SELECT count(*) AS c FROM notifications WHERE user_id = '${user.id}' AND kind = 'checkin_reminder'`)), 0,
      "تذكير ظهر مع سماح ضخم");
    const small = await call("PUT", "/v1/settings/jobs.checkin_grace_minutes", { value: "0" }, headers);
    assert.equal(small.status, 200, `إرجاع الإعداد فشل: ${small.status}`);
  } else {
    sql(`UPDATE settings SET value = '0' WHERE key = 'jobs.checkin_grace_minutes'`);
  }
  await runJobs();
  assert.equal(one(sql(`SELECT count(*) AS c FROM notifications WHERE user_id = '${user.id}' AND kind = 'checkin_reminder'`)), 1,
    "مفيش تذكير مع سماح صفر");
});
