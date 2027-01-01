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

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const call = (method, path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method,
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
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

test("أول دورة على قاعدة جديدة بتشتغل من غير أي تدخل يدوي", async () => {
  await opsSession();
  // قاعدة فاضية: cron_state لسه من غير صف (أو الصف المزروع بـ1970).
  const before = rows(sql(`SELECT last_run_at FROM cron_state WHERE name = 'jobs'`))[0]?.last_run_at ?? "1970-01-01T00:00:00.000Z";
  const res = await post("/v1/admin/tick", undefined, { "x-migrate-token": MIGRATE });
  assert.equal(res.status, 200, `الدورة المجدولة فشلت: ${res.status} ${await res.clone().text()}`);
  const after = (await res.json()).last_run_at;
  assert.ok(after && after > before, `الدورة ما اشتغلتش على قاعدة جديدة: قبل=${before} بعد=${after}`);
  assert.equal(one(sql(`SELECT count(*) AS c FROM cron_state WHERE name = 'jobs'`)), 1, "صف الـcron اتكرر");
});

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
  // فترة السماح = ٠ عشان التذكير يبقى مستحق في أي ساعة: وردية ٠٠:٠٠ بدأت خلاص، ولو السيولة
  // ١٥ دقيقة كان الاختبار بيفشل في أول ربع ساعة بعد نص الليل.
  sql(`UPDATE settings SET value = '0' WHERE key = 'jobs.checkin_grace_minutes'`);
  const employee = await makeEmployee(headers, 21);
  const user = await makeEmployeeUser(headers, employee.id, "21");
  sql(`DELETE FROM attendance WHERE employee_id = '${employee.id}' AND work_date = '${today()}'`);
  assert.equal((await runJobs()).status, 200, "تشغيل المهام فشل");
  assert.equal((await runJobs()).status, 200, "تشغيل المهام التاني فشل");
  const count = one(sql(`SELECT count(*) AS c FROM notifications
                          WHERE user_id = '${user.id}' AND kind = 'checkin_reminder'`));
  assert.equal(count, 1, `لازم إشعار تذكير واحد: ${count}`);
  sql(`UPDATE settings SET value = '15' WHERE key = 'jobs.checkin_grace_minutes'`);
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

test("اعتماد مصروف حقيقي بينشئ مهمة تذكير الاستلام، والتذكير بيشتغل مرة واحدة", async () => {
  const headers = await opsSession();
  const employee = await makeEmployee(headers, 31);
  const user = await makeEmployeeUser(headers, employee.id, "31");
  sql(`INSERT INTO employee_salaries (id, employee_id, basic_piasters, extra_shift_price_piasters, effective_from)
       VALUES ('sal-p8-${RUN}', '${employee.id}', 300000, 15000, '2026-11-01')`);
  sql(`INSERT INTO expenses (id, employee_id, amount_piasters, description, work_date, status, reference)
       VALUES ('exp-p8-${RUN}', '${employee.id}', 20000, 'مصاريف', '2026-11-03', 'pending', 'EXP-P8-${RUN}')`);

  const approved = await post(`/v1/expenses/exp-p8-${RUN}/approve`, {}, headers);
  assert.equal(approved.status, 200, `الاعتماد فشل: ${approved.status} ${await approved.clone().text()}`);

  // المهمة اتجدولت من المسار الحقيقي، مش صف مزروع.
  const job = rows(sql(`SELECT kind, status, run_after FROM jobs WHERE dedupe_key = 'expense_receipt_reminder:exp-p8-${RUN}'`))[0];
  assert.ok(job, "مفيش مهمة تذكير اتجدولت من الاعتماد");
  assert.equal(job.kind, "expense_receipt_reminder", `نوع المهمة غلط: ${JSON.stringify(job)}`);
  const hours = rows(sql(`SELECT CAST((julianday('${job.run_after}') - julianday('now')) * 24 AS INTEGER) AS h`))[0].h;
  assert.ok(hours >= 29 && hours <= 31, `وقت التذكير مش بعد ٣٠ ساعة: ${hours}`);

  // نخليها مستحقة، ونشغّل مرتين: تذكير واحد بس، وحالة الطلب ما تتغيّرش.
  sql(`UPDATE jobs SET run_after = strftime('%Y-%m-%dT%H:%M:%fZ','now','-1 minute')
       WHERE dedupe_key = 'expense_receipt_reminder:exp-p8-${RUN}'`);
  await runJobs();
  await runJobs();
  const count = one(sql(`SELECT count(*) AS c FROM notifications
                          WHERE user_id = '${user.id}' AND kind = 'expense_receipt_reminder'`));
  assert.equal(count, 1, `لازم تذكير استلام واحد: ${count}`);
  const status = rows(sql(`SELECT status FROM expenses WHERE id = 'exp-p8-${RUN}'`))[0].status;
  assert.equal(status, "approved", `التذكير غيّر حالة الطلب: ${status}`);
  const done = rows(sql(`SELECT status FROM jobs WHERE dedupe_key = 'expense_receipt_reminder:exp-p8-${RUN}'`))[0];
  assert.equal(done.status, "done", `المهمة ما خلصتش: ${JSON.stringify(done)}`);
});

test("فشل جدولة التذكير ما بيضيّعش الاعتماد ولا المهمة بصمت", async () => {
  const headers = await opsSession();
  const employee = await makeEmployee(headers, 32);
  await makeEmployeeUser(headers, employee.id, "32");
  sql(`INSERT INTO employee_salaries (id, employee_id, basic_piasters, extra_shift_price_piasters, effective_from)
       VALUES ('sal-p8b-${RUN}', '${employee.id}', 300000, 15000, '2026-11-01')`);
  sql(`INSERT INTO expenses (id, employee_id, amount_piasters, description, work_date, status, reference)
       VALUES ('exp-p8b-${RUN}', '${employee.id}', 15000, 'مصاريف', '2026-11-04', 'pending', 'EXP-P8B-${RUN}')`);
  const saved = rows(sql(`SELECT value FROM settings WHERE key = 'jobs.receipt_reminder_hours'`))[0]?.value;
  sql(`DELETE FROM settings WHERE key = 'jobs.receipt_reminder_hours'`);

  const res = await post(`/v1/expenses/exp-p8b-${RUN}/approve`, {}, headers);
  assert.equal(res.status, 500, `لازم ٥٠٠ لما الإعداد ناقص: ${res.status}`);
  const status = rows(sql(`SELECT status FROM expenses WHERE id = 'exp-p8b-${RUN}'`))[0].status;
  assert.equal(status, "pending", `الاعتماد مرّ من غير مهمة تذكير: ${status}`);
  assert.equal(one(sql(`SELECT count(*) AS c FROM jobs WHERE dedupe_key = 'expense_receipt_reminder:exp-p8b-${RUN}'`)), 0,
    "فيه مهمة اتسجلت رغم فشل الاعتماد");

  sql(`INSERT OR IGNORE INTO settings(key, value, value_type, section, label_ar, editable_by, min_value, max_value)
       VALUES ('jobs.receipt_reminder_hours','${saved ?? 30}','int','jobs','ساعات بعد الاعتماد قبل تذكير الاستلام','ops','1','720')`);
});

test("مهمة فضلت running بعد انتهاء قفلها بتترجع للطابور", async () => {
  await opsSession();
  sql(`INSERT INTO jobs (id, kind, payload_json, dedupe_key, status, run_after, locked_until)
       VALUES ('job-p8-stuck-${RUN}', 'kind_not_handled', '{}', 'stuck-${RUN}', 'running',
               strftime('%Y-%m-%dT%H:%M:%fZ','now','-10 minutes'),
               strftime('%Y-%m-%dT%H:%M:%fZ','now','-5 minutes'))`);
  await runJobs();
  const job = rows(sql(`SELECT status, attempts FROM jobs WHERE id = 'job-p8-stuck-${RUN}'`))[0];
  assert.ok(job.attempts >= 1, `المهمة العالقة ما اتعالجتش: ${JSON.stringify(job)}`);
});

test("فترة التشغيل إعداد مؤثر: الدورة المجدولة بتحترم jobs.run_interval_minutes", async () => {
  await opsSession();
  const tick = () => post("/v1/admin/tick", undefined, { "x-migrate-token": MIGRATE });
  sql(`UPDATE settings SET value = '60' WHERE key = 'jobs.run_interval_minutes'`);
  const first = await tick();
  assert.equal(first.status, 200, `الدورة الأولى فشلت: ${first.status}`);
  const firstAt = (await first.json()).last_run_at;
  assert.ok(firstAt, "مفيش وقت تشغيل اتسجل");
  const second = await tick();
  assert.equal(second.status, 200, `الدورة التانية فشلت: ${second.status}`);
  assert.equal((await second.json()).last_run_at, firstAt, "الدورة التانية اشتغلت قبل ميعادها");
  // نرجّع آخر تشغيل ساعتين لورا: بقت مستحقة، ولازم تشتغل تاني.
  sql(`UPDATE cron_state SET last_run_at = strftime('%Y-%m-%dT%H:%M:%fZ','now','-2 hours') WHERE name = 'jobs'`);
  const third = await tick();
  assert.equal(third.status, 200);
  assert.notEqual((await third.json()).last_run_at, firstAt, "الدورة ما اشتغلتش بعد ما بقت مستحقة");
  sql(`UPDATE settings SET value = '5' WHERE key = 'jobs.run_interval_minutes'`);
});

test("إشعار queued بيتحوّل sent بعد توفير مفتاح الإرسال (ماسح الإعادة)", async () => {
  const headers = await opsSession();
  const employee = await makeEmployee(headers, 51);
  const user = await makeEmployeeUser(headers, employee.id, "51");
  sql(`INSERT INTO push_tokens (id, user_id, token, platform, active)
       VALUES ('tok-p8-${RUN}', '${user.id}', 'fcm-queued-${RUN}-abcdefghijklmnop', 'android', 1)`);
  sql(`INSERT INTO notifications (id, user_id, employee_id, kind, title_ar, body_ar, data_json, dedupe_key, status)
       VALUES ('note-p8-queued-${RUN}', '${user.id}', '${employee.id}', 'checkin_reminder',
               'تذكير', 'نص', '{}', 'queued-seed-${RUN}', 'queued')`);
  await runJobs();
  const row = rows(sql(`SELECT status FROM notifications WHERE id = 'note-p8-queued-${RUN}'`))[0];
  assert.equal(row.status, "sent", `الإشعار ما اتبعتش بعد الماسح: ${JSON.stringify(row)}`);
});

test("دورتان متزامنتان مع قفل منتهٍ: المهمة بتتنفذ مرة واحدة", async () => {
  await opsSession();
  sql(`CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))`);
  sql(`INSERT INTO jobs (id, kind, payload_json, dedupe_key, status, run_after, locked_until, max_attempts)
       VALUES ('job-p8-race-${RUN}', 'kind_not_handled', '{}', 'race-${RUN}', 'running',
               strftime('%Y-%m-%dT%H:%M:%fZ','now','-10 minutes'),
               strftime('%Y-%m-%dT%H:%M:%fZ','now','-5 minutes'), 5)`);
  const key = `race-${RUN}-${Date.now()}`;
  const paused = (tag) => ({
    "x-migrate-token": MIGRATE, "x-fault": "jobs_pause", "x-barrier": key, "x-barrier-tag": tag,
    "x-barrier-count": "2",
  });
  const [a, b] = await Promise.all([
    post("/v1/admin/run-jobs", undefined, paused(`a-${key}`)),
    post("/v1/admin/run-jobs", undefined, paused(`b-${key}`)),
  ]);
  assert.equal(a.status, 200, `الدورة الأولى فشلت: ${a.status}`);
  assert.equal(b.status, 200, `الدورة التانية فشلت: ${b.status}`);
  const job = rows(sql(`SELECT attempts FROM jobs WHERE id = 'job-p8-race-${RUN}'`))[0];
  assert.equal(job.attempts, 1, `المهمة اتنفذت أكتر من مرة: ${JSON.stringify(job)}`);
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
  // نشيل أي معلّق سابه اختبار قبلي (معلّقات الشهر بتمنع تنبيه «جاهز للقفل»).
  sql(`DELETE FROM expenses WHERE id IN ('exp-p8-${RUN}', 'exp-p8b-${RUN}')`);
  sql(`DELETE FROM expenses WHERE status IN ('pending','first_approved')`);
  sql(`DELETE FROM penalties WHERE status = 'active' AND ops_approval_status = 'pending'`);
  sql(`DELETE FROM extra_shifts WHERE status IN ('pending','first_approved')`);
  sql(`DELETE FROM approval_requests WHERE status = 'pending'`);
  sql(`UPDATE attendance SET review_status = 'auto' WHERE review_status = 'pending'`);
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

test("عامل قديم بعد إعادة الحجز ما بيقدرش يغيّر حالة المهمة (fence)", async () => {
  await opsSession();
  sql(`CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))`);
  sql(`INSERT INTO jobs (id, kind, payload_json, dedupe_key, status, run_after, locked_until, lease, max_attempts)
       VALUES ('job-p8-fence-${RUN}', 'kind_not_handled', '{}', 'fence-${RUN}', 'running',
               strftime('%Y-%m-%dT%H:%M:%fZ','now','-10 minutes'),
               strftime('%Y-%m-%dT%H:%M:%fZ','now','-5 minutes'), 'old-worker', 5)`);
  const key = `fence-${RUN}-${Date.now()}`;
  // العامل القديم: بيحجز ويوقف بعد الحجز وقبل التنفيذ.
  const oldWorker = post("/v1/admin/run-jobs", undefined, {
    "x-migrate-token": MIGRATE, "x-fault": "jobs_after_claim", "x-barrier": key,
    "x-barrier-tag": `old-${key}`, "x-barrier-count": "1", "x-barrier-go": "1",
  });
  for (let i = 0; i < 100 && one(sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${key}'`)) < 1; i += 1) {
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.equal(one(sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${key}'`)), 1, "العامل القديم ما وصلش الحاجز");
  // قفله انتهى، وعامل تاني بياخد المهمة وينفذها.
  sql(`UPDATE jobs SET locked_until = strftime('%Y-%m-%dT%H:%M:%fZ','now','-1 minute')
       WHERE id = 'job-p8-fence-${RUN}'`);
  const newWorker = await runJobs();
  assert.equal(newWorker.status, 200, `العامل الجديد فشل: ${newWorker.status}`);
  const afterNew = rows(sql(`SELECT status, lease, attempts FROM jobs WHERE id = 'job-p8-fence-${RUN}'`))[0];
  assert.equal(afterNew.status, "failed", `العامل الجديد ما سجّلش النتيجة: ${JSON.stringify(afterNew)}`);
  assert.notEqual(afterNew.lease, "old-worker", "القفل ما اتغيّرش بعد إعادة الحجز");
  // العامل القديم بيرجع: كتابته لازم تترفض لأن قفله مش قفله.
  sql(`INSERT INTO _test_barrier (key, tag) VALUES ('${key}', 'go:${key}')`);
  const oldResult = await oldWorker;
  assert.equal(oldResult.status, 200, `العامل القديم رجع بخطأ: ${oldResult.status}`);
  const afterOld = rows(sql(`SELECT status, lease, attempts FROM jobs WHERE id = 'job-p8-fence-${RUN}'`))[0];
  assert.equal(afterOld.attempts, afterNew.attempts, `العامل القديم عدّل المهمة: ${JSON.stringify(afterOld)}`);
  assert.equal(afterOld.status, "failed", `حالة المهمة اتغيّرت من العامل القديم: ${JSON.stringify(afterOld)}`);
});

test("إعادة دفع queued بحجز ذري: طلبان متزامنان ما يبعتوش نفس الإشعار مرتين", async () => {
  const headers = await opsSession();
  const employee = await makeEmployee(headers, 52);
  const user = await makeEmployeeUser(headers, employee.id, "52");
  sql(`INSERT INTO push_tokens (id, user_id, token, platform, active)
       VALUES ('tok-p8b-${RUN}', '${user.id}', 'fcm-race-${RUN}-abcdefghijklmnop', 'android', 1)`);
  sql(`INSERT INTO notifications (id, user_id, employee_id, kind, title_ar, body_ar, data_json, dedupe_key, status)
       VALUES ('note-p8-race-${RUN}', '${user.id}', '${employee.id}', 'checkin_reminder',
               'تذكير', 'نص', '{}', 'race-seed-${RUN}', 'queued')`);
  sql(`CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))`);
  const key = `queued-${RUN}-${Date.now()}`;
  const paused = (tag) => ({
    "x-migrate-token": MIGRATE, "x-fault": "jobs_pause", "x-barrier": key, "x-barrier-tag": tag,
    "x-barrier-count": "2",
  });
  const [a, b] = await Promise.all([
    post("/v1/admin/run-jobs", undefined, paused(`a-${key}`)),
    post("/v1/admin/run-jobs", undefined, paused(`b-${key}`)),
  ]);
  assert.equal(a.status, 200, `الدورة الأولى فشلت: ${a.status}`);
  assert.equal(b.status, 200, `الدورة التانية فشلت: ${b.status}`);
  const row = rows(sql(`SELECT status, attempts FROM notifications WHERE id = 'note-p8-race-${RUN}'`))[0];
  assert.equal(row.attempts, 1, `الإشعار اتبعت أكتر من مرة: ${JSON.stringify(row)}`);
  assert.equal(row.status, "sent", `الإشعار ما اتبعتش: ${JSON.stringify(row)}`);
});

test("إشعار failed بيتعاد في الدورة اللي بعدها", async () => {
  const headers = await opsSession();
  const employee = await makeEmployee(headers, 53);
  const user = await makeEmployeeUser(headers, employee.id, "53");
  sql(`INSERT INTO push_tokens (id, user_id, token, platform, active)
       VALUES ('tok-p8c-${RUN}', '${user.id}', 'fcm-failed-${RUN}-abcdefghijkl', 'android', 1)`);
  sql(`INSERT INTO notifications (id, user_id, employee_id, kind, title_ar, body_ar, data_json, dedupe_key, status, attempts)
       VALUES ('note-p8-failed-${RUN}', '${user.id}', '${employee.id}', 'checkin_reminder',
               'تذكير', 'نص', '{}', 'failed-seed-${RUN}', 'failed', 1)`);
  await runJobs();
  const row = rows(sql(`SELECT status FROM notifications WHERE id = 'note-p8-failed-${RUN}'`))[0];
  assert.equal(row.status, "sent", `الإشعار الفاشل ما اتعادش: ${JSON.stringify(row)}`);
});

test("اعتماد مصروف بالتزامن مع دورة cron ⇒ إرسال واحد", async () => {
  const headers = await opsSession();
  sql(`DELETE FROM notifications`);
  const employee = await makeEmployee(headers, 61);
  const user = await makeEmployeeUser(headers, employee.id, "61");
  sql(`INSERT INTO push_tokens (id, user_id, token, platform, active)
       VALUES ('tok-p8d-${RUN}', '${user.id}', 'fcm-conc-${RUN}-abcdefghijklmn', 'android', 1)`);
  sql(`INSERT INTO employee_salaries (id, employee_id, basic_piasters, extra_shift_price_piasters, effective_from)
       VALUES ('sal-p8d-${RUN}', '${employee.id}', 300000, 15000, '2026-11-01')`);
  sql(`INSERT INTO expenses (id, employee_id, amount_piasters, description, work_date, status, reference)
       VALUES ('exp-p8d-${RUN}', '${employee.id}', 12000, 'مصاريف', '2026-11-05', 'pending', 'EXP-P8D-${RUN}')`);
  sql(`CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))`);

  const key = `conc-${RUN}-${Date.now()}`;
  const paused = (tag) => ({
    "x-fault": "push_before_claim", "x-barrier": key, "x-barrier-tag": tag, "x-barrier-count": "2",
  });
  // اعتماد المصروف ودورة cron في نفس اللحظة، والاتنين بيوقفوا قبل الحجز.
  const [approve, cron] = await Promise.all([
    post(`/v1/expenses/exp-p8d-${RUN}/approve`, {}, { ...headers, ...paused(`a-${key}`) }),
    post("/v1/admin/run-jobs", undefined, { "x-migrate-token": MIGRATE, ...paused(`b-${key}`) }),
  ]);
  assert.equal(approve.status, 200, `الاعتماد فشل: ${approve.status} ${await approve.clone().text()}`);
  assert.equal(cron.status, 200, `الدورة فشلت: ${cron.status} ${await cron.clone().text()}`);
  assert.equal(one(sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${key}'`)), 2,
    "الطلبين ما وصلوش الحاجز");
  const row = rows(sql(`SELECT status, attempts FROM notifications
                        WHERE dedupe_key = 'expense_approved:exp-p8d-${RUN}'`))[0];
  assert.equal(row.attempts, 1, `الإشعار اتبعت أكتر من مرة: ${JSON.stringify(row)}`);
  assert.equal(row.status, "sent", `الإشعار ما اتبعتش: ${JSON.stringify(row)}`);
});

test("عامل إرسال قديم بعد إعادة الحجز ما بيغيّرش الحالة ولا بيمسح حجز عامل تاني", async () => {
  const headers = await opsSession();
  const employee = await makeEmployee(headers, 62);
  const user = await makeEmployeeUser(headers, employee.id, "62");
  sql(`INSERT INTO push_tokens (id, user_id, token, platform, active)
       VALUES ('tok-p8e-${RUN}', '${user.id}', 'fcm-stale-${RUN}-abcdefghijkl', 'android', 1)`);
  sql(`INSERT INTO notifications (id, user_id, employee_id, kind, title_ar, body_ar, data_json, dedupe_key, status)
       VALUES ('note-p8-stale-${RUN}', '${user.id}', '${employee.id}', 'checkin_reminder',
               'تذكير', 'نص', '{}', 'stale-seed-${RUN}', 'queued')`);
  sql(`CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))`);

  const key = `stale-${RUN}-${Date.now()}`;
  // العامل القديم: بيحجز ويوقف بعد الحجز وقبل الإرسال.
  const oldWorker = post("/v1/admin/run-jobs", undefined, {
    "x-migrate-token": MIGRATE, "x-fault": "push_after_claim", "x-barrier": key,
    "x-barrier-tag": `old-${key}`, "x-barrier-count": "1", "x-barrier-go": "1",
  });
  for (let i = 0; i < 120 && one(sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${key}'`)) < 1; i += 1) {
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.equal(one(sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${key}'`)), 1, "العامل القديم ما حجزش");
  // حجزه انتهى، وعامل تاني بياخد الإشعار ويبعته.
  sql(`UPDATE notifications SET sending_until = strftime('%Y-%m-%dT%H:%M:%fZ','now','-1 minute')
       WHERE id = 'note-p8-stale-${RUN}'`);
  const newWorker = await runJobs();
  assert.equal(newWorker.status, 200, `العامل الجديد فشل: ${newWorker.status}`);
  const afterNew = rows(sql(`SELECT status, attempts, sending_lease FROM notifications WHERE id = 'note-p8-stale-${RUN}'`))[0];
  assert.equal(afterNew.status, "sent", `العامل الجديد ما بعتش: ${JSON.stringify(afterNew)}`);
  assert.equal(afterNew.attempts, 1, `الإرسال اتكرر: ${JSON.stringify(afterNew)}`);
  // العامل القديم بيرجع: كتابته لازم تترفض لأن الحجز مش حجزه.
  sql(`INSERT INTO _test_barrier (key, tag) VALUES ('${key}', 'go:${key}')`);
  const oldResult = await oldWorker;
  assert.equal(oldResult.status, 200, `العامل القديم رجع بخطأ: ${oldResult.status}`);
  const afterOld = rows(sql(`SELECT status, attempts, sending_lease FROM notifications WHERE id = 'note-p8-stale-${RUN}'`))[0];
  assert.equal(afterOld.attempts, 1, `العامل القديم عدّل المحاولات: ${JSON.stringify(afterOld)}`);
  assert.equal(afterOld.status, "sent", `العامل القديم غيّر الحالة: ${JSON.stringify(afterOld)}`);
  assert.equal(afterOld.sending_lease, afterNew.sending_lease, `العامل القديم غيّر ملكية الحجز: ${JSON.stringify(afterOld)}`);
});

test("مراجعة P1-١٣: توكن الجهاز المحظور ما بيستقبلش، والحساب المعطّل ما بيتبعتش له", async () => {
  const headers = await opsSession();
  const employee = await makeEmployee(headers, 91);
  const user = await makeEmployeeUser(headers, employee.id, "91");

  // جهازين لنفس المستخدم + توكن لكل جهاز. الجلسة واحدة نشطة لكل حساب، فبناخد
  // توكن كل جهاز في وقته: نسجل توكن الجهاز الأول، وبعدين ندخل من التاني ونسجل توكنه.
  const tokenA = `fcm-${RUN}-a-abcdefghijklmnopqrstuvwxyz0123456`;
  const tokenB = `fcm-${RUN}-b-abcdefghijklmnopqrstuvwxyz0123456`;
  assert.equal((await post("/v1/me/push-tokens", { token: tokenA }, { authorization: `Bearer ${user.token}` })).status, 201);
  const second = await post("/v1/auth/login", {
    mobile: `0100009${RUN}91`, password: PASSWORD, device_fingerprint: `device-p8-${RUN}-91-0002`,
  });
  assert.equal(second.status, 200, `دخول الجهاز التاني فشل: ${second.status}`);
  const secondToken = (await second.json()).token;
  assert.equal((await post("/v1/me/push-tokens", { token: tokenB }, { authorization: `Bearer ${secondToken}` })).status, 201);

  // كل توكن اتقيد بجهازه، والجهازين مختلفين.
  const devices = rows(sql(
    `SELECT token, device_id FROM push_tokens WHERE token IN ('${tokenA}', '${tokenB}') ORDER BY token`,
  ));
  assert.equal(devices.length, 2, `توكنين: ${JSON.stringify(devices)}`);
  assert.ok(devices[0].device_id && devices[1].device_id, `التوكن مقيد بجهاز: ${JSON.stringify(devices)}`);
  assert.notEqual(devices[0].device_id, devices[1].device_id, "كل توكن على جهاز مختلف");

  // حظر جهاز A ⇒ توكنه بيتوقف، وتوكن B بيفضل شغال.
  const deviceA = devices[0].device_id;
  const blocked = await post(`/v1/devices/${deviceA}/block`, {}, headers);
  assert.ok([200, 201].includes(blocked.status), `حظر الجهاز: ${blocked.status} ${await blocked.clone().text()}`);
  const afterBlock = rows(sql(`SELECT token, active FROM push_tokens WHERE token IN ('${tokenA}', '${tokenB}') ORDER BY token`));
  const activeOf = (token) => Number(afterBlock.find((row) => row.token === token)?.active ?? -1);
  assert.equal(activeOf(tokenA), 0, `توكن الجهاز المحظور: ${JSON.stringify(afterBlock)}`);
  assert.equal(activeOf(tokenB), 1, `توكن الجهاز التاني لسه شغال: ${JSON.stringify(afterBlock)}`);

  // إشعار بعد الحظر ⇒ sent (بيوصل للجهاز المعتمد).
  const noteId = `note-${RUN}-13a`;
  sql(`INSERT INTO notifications (id, user_id, kind, title_ar, body_ar, data_json, status, dedupe_key)
       VALUES ('${noteId}', '${user.id}', 'checkin_reminder', 'اختبار', 'اختبار', '{}', 'queued', 'dedupe-${RUN}-13a')`);
  await runJobs();
  assert.equal(
    rows(sql(`SELECT status FROM notifications WHERE id = '${noteId}'`))[0].status,
    "sent",
    "الإشعار بيوصل للجهاز المعتمد",
  );

  // توكن قديم بلا جهاز (من قبل الترحيل): لسه بيشتغل لو الحساب نشط وفيه جهاز معتمد.
  const legacy = `fcm-${RUN}-legacy-abcdefghijklmnopqrstuvwxyz01`;
  sql(`INSERT INTO push_tokens (id, user_id, token, platform, active, device_id)
       VALUES ('legacy-${RUN}', '${user.id}', '${legacy}', 'android', 1, NULL)`);
  const legacyNote = `note-${RUN}-13b`;
  sql(`INSERT INTO notifications (id, user_id, kind, title_ar, body_ar, data_json, status, dedupe_key)
       VALUES ('${legacyNote}', '${user.id}', 'checkin_reminder', 'اختبار', 'اختبار', '{}', 'queued', 'dedupe-${RUN}-13b')`);
  await runJobs();
  assert.equal(
    rows(sql(`SELECT status FROM notifications WHERE id = '${legacyNote}'`))[0].status,
    "sent",
    "التوكن القديم لسه بيشتغل",
  );

  // الحساب معطّل ⇒ مفيش إرسال لأي توكن، مهما كان الجهاز معتمد.
  sql(`UPDATE users SET status = 'disabled' WHERE id = '${user.id}'`);
  const offNote = `note-${RUN}-13c`;
  sql(`INSERT INTO notifications (id, user_id, kind, title_ar, body_ar, data_json, status, dedupe_key)
       VALUES ('${offNote}', '${user.id}', 'checkin_reminder', 'اختبار', 'اختبار', '{}', 'queued', 'dedupe-${RUN}-13c')`);
  await runJobs();
  assert.equal(
    rows(sql(`SELECT status FROM notifications WHERE id = '${offNote}'`))[0].status,
    "no_device",
    "الحساب المعطّل ما بيتبعتش له",
  );
  sql(`UPDATE users SET status = 'active' WHERE id = '${user.id}'`);
});

test("بند ٤٦: رد FCM دائم (UNREGISTERED) بيعطّل التوكن تلقائيًا ومفيش محاولة تانية عليه", async () => {
  const headers = await opsSession();
  const token = `fcm-unreg-${RUN}-abcdefghijklmnopqrstu`;
  const registered = await post("/v1/me/push-tokens", { token, platform: "android" }, headers);
  assert.equal(registered.status, 201, `تسجيل التوكن: ${registered.status}`);
  assert.equal(one(sql(`SELECT count(*) AS c FROM push_tokens WHERE token = '${token}' AND active = 1`)), 1, "التوكن نشط قبل الإرسال");

  // محاكاة رد FCM الدائم من غير شبكة (إعداد اختباري — مرفوض في الإنتاج من الأصل).
  sql(`INSERT INTO settings (key, value, value_type, section, label_ar)
       VALUES ('notifications.fcm_test_mode', 'unregistered', 'text', 'notifications', 'وضع محاكاة FCM')
       ON CONFLICT(key) DO UPDATE SET value = 'unregistered'`);
  try {
    // صاحب التوكن اللي سجلناه فوق (الموبايل مخزّن بصمة/تشفير، مش نص).
    const userId = rows(sql(`SELECT user_id FROM push_tokens WHERE token = '${token}'`))[0].user_id;
    const noteId = `note-unreg-${RUN}`;
    sql(`INSERT INTO notifications (id, user_id, kind, title_ar, body_ar, data_json, status, dedupe_key)
         VALUES ('${noteId}', '${userId}', 'checkin_reminder', 'اختبار', 'اختبار', '{}', 'queued', 'dedupe-unreg-${RUN}')`);
    await runJobs();

    assert.equal(
      one(sql(`SELECT count(*) AS c FROM push_tokens WHERE token = '${token}' AND active = 1`)),
      0,
      "التوكن لازم يتعطّل بعد رد FCM الدائم",
    );

    // إشعار تاني: مفيش محاولة على التوكن ده (الإرسال بيفشل من غير توكن نشط).
    const second = `note-unreg2-${RUN}`;
    sql(`INSERT INTO notifications (id, user_id, kind, title_ar, body_ar, data_json, status, dedupe_key)
         VALUES ('${second}', '${userId}', 'checkin_reminder', 'اختبار', 'اختبار', '{}', 'queued', 'dedupe-unreg2-${RUN}')`);
    await runJobs();
    // مفيش توكن نشط ⇒ الحالة `no_device` (أو `failed`) — المهم إنها مش `sent`،
    // وإن مفيش محاولة إرسال على التوكن المعطّل.
    const secondStatus = rows(sql(`SELECT status FROM notifications WHERE id = '${second}'`))[0].status;
    assert.ok(
      ["no_device", "failed"].includes(secondStatus),
      `بعد تعطيل التوكن الإشعار ما بيتبعتش: ${secondStatus}`,
    );
  } finally {
    sql("DELETE FROM settings WHERE key = 'notifications.fcm_test_mode'");
    sql(`UPDATE push_tokens SET active = 0 WHERE token = '${token}'`);
  }
});

test("بند ٤٦: INVALID_ARGUMENT من حمولة غلط ما بيعطّلش التوكن السليم", async () => {
  const headers = await opsSession();
  const token = `fcm-payload-${RUN}-abcdefghijklmnop`;
  assert.equal((await post("/v1/me/push-tokens", { token, platform: "android" }, headers)).status, 201);
  sql(`INSERT INTO settings (key, value, value_type, section, label_ar)
       VALUES ('notifications.fcm_test_mode', 'invalid_payload', 'text', 'notifications', 'وضع محاكاة FCM')
       ON CONFLICT(key) DO UPDATE SET value = 'invalid_payload'`);
  try {
    const userId = rows(sql(`SELECT user_id FROM push_tokens WHERE token = '${token}'`))[0].user_id;
    const noteId = `note-payload-${RUN}`;
    sql(`INSERT INTO notifications (id, user_id, kind, title_ar, body_ar, data_json, status, dedupe_key)
         VALUES ('${noteId}', '${userId}', 'checkin_reminder', 'اختبار', 'اختبار', '{}', 'queued', 'dedupe-payload-${RUN}')`);
    await runJobs();
    assert.equal(
      one(sql(`SELECT count(*) AS c FROM push_tokens WHERE token = '${token}' AND active = 1`)),
      1,
      "خطأ في الحمولة ما يعطّلش توكن سليم",
    );
  } finally {
    sql("DELETE FROM settings WHERE key = 'notifications.fcm_test_mode'");
    sql(`UPDATE push_tokens SET active = 0 WHERE token = '${token}'`);
  }
});
