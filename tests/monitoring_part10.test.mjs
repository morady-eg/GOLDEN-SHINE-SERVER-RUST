/**
 * الجزء ١٠ — المراقبة: سجل الأخطاء وتقريره.
 *
 * القرار (٣١ ديسمبر ٢٠٢٦): تقرير الأخطاء لمدير التشغيل بس. كل خطأ ٥٠٠ بيتكتب في `error_log`
 * (موجود من `0001`)، والكتابة أفضل جهد — الرد ما بيتغيّرش لو الكتابة نفسها فشلت.
 */
import test from "node:test";
import assert from "node:assert/strict";
import { bootstrapAndRotate } from "./support.mjs";

import { sql } from "./local-sql.mjs";
const one = (out, key = "c") => Number((out.match(new RegExp(`"${key}":\\s*(-?\\d+)`)) || [])[1] ?? -1);

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const RUN = String(10 + Math.floor(Math.random() * 90));

const call = (method, path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method,
    headers: { "content-type": "application/json", ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
const post = (path, body, headers = {}) => call("POST", path, body, headers);
const get = (path, headers = {}) => call("GET", path, undefined, headers);

let opsCached = null;
async function opsToken() {
  if (opsCached) return opsCached;
  await bootstrapAndRotate("01000000001");
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-monitor-p10-ops",
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status}`);
  opsCached = (await res.json()).token;
  return opsCached;
}
const ops = async () => ({ authorization: `Bearer ${await opsToken()}` });

/** مشرف عام (دور `gs`) — تقرير الأخطاء مش ليه. بيتعمل مرة واحدة لكل تشغيل. */
let gmCached = null;
async function supervisorToken() {
  if (gmCached) return gmCached;
  const headers = await ops();
  const mobile = `01000091${RUN}1`;
  const jobName = `وظيفة مراقبة ${RUN}`;
  const job = await post("/v1/job-titles", { name_ar: jobName, department: "التنفيذ" }, headers);
  // ٤٠٩ = موجودة من اختبار سابق في نفس الملف — بنقرا الـid من القاعدة.
  const jobId = job.status === 201
    ? (await job.json()).id
    : sql(`SELECT id FROM job_titles WHERE name_ar = '${jobName}'`).match(/"id":\s*"([^"]+)"/)?.[1];
  assert.ok(jobId, `الوظيفة ما اتعملتش: ${job.status}`);
  const shiftName = `وردية مراقبة ${RUN}`;
  const shift = await post("/v1/shifts",
    { name_ar: shiftName, start_time: "08:00", duration_min: 480 }, headers);
  const shiftId = shift.status === 201
    ? (await shift.json()).id
    : sql(`SELECT id FROM shifts WHERE name_ar = '${shiftName}'`).match(/"id":\s*"([^"]+)"/)?.[1];
  assert.ok(shiftId, `الوردية ما اتعملتش: ${shift.status}`);
  const created = await post("/v1/employees", {
    name_ar: `مشرف مراقبة ${RUN}`,
    mobile,
    national_id: `29001019990${RUN}1`,
    job_id: jobId,
    shift_id: shiftId,
    hired_at: "2026-12-01",
  }, headers);
  assert.equal(created.status, 201, `الموظف ما اتخلقش: ${created.status} ${await created.clone().text()}`);
  await post("/v1/users", { mobile, role_code: "gs", password: PASSWORD, employee_id: (await created.json()).id }, headers);
  const fingerprint = `device-monitor-gs-${RUN}`;
  let login = await post("/v1/auth/login", { mobile, password: "Monitor-Pass-2026!", device_fingerprint: fingerprint });
  if (login.status !== 200) {
    const first = await post("/v1/auth/login", { mobile, password: PASSWORD, device_fingerprint: fingerprint });
    assert.equal(first.status, 200, `دخول المشرف فشل: ${first.status}`);
    const rotated = await post("/v1/auth/password",
      { current_password: PASSWORD, new_password: "Monitor-Pass-2026!" },
      { authorization: `Bearer ${(await first.json()).token}` });
    assert.equal(rotated.status, 200, `تغيير كلمة المشرف فشل: ${rotated.status}`);
    login = await post("/v1/auth/login", { mobile, password: "Monitor-Pass-2026!", device_fingerprint: fingerprint });
  }
  assert.equal(login.status, 200, `دخول المشرف فشل: ${login.status}`);
  gmCached = (await login.json()).token;
  return gmCached;
}

const SETTING = "payroll.month_days";

function readSetting() {
  const row = sql(`SELECT value, value_type, section, label_ar, editable_by, min_value, max_value,
                          default_value, deprecated
                     FROM settings WHERE key = '${SETTING}'`);
  return JSON.parse(row)[0].results[0];
}

function restoreSetting(row) {
  const text = (value) => (value === null ? "NULL" : `'${String(value).replace(/'/g, "''")}'`);
  sql(`INSERT OR REPLACE INTO settings
         (key, value, value_type, section, label_ar, editable_by, min_value, max_value,
          default_value, deprecated)
       VALUES ('${SETTING}', ${text(row.value)}, ${text(row.value_type)}, ${text(row.section)},
               ${text(row.label_ar)}, ${text(row.editable_by)}, ${text(row.min_value)},
               ${text(row.max_value)}, ${text(row.default_value)}, ${Number(row.deprecated ?? 0)})`);
}

test("تقرير الأخطاء: مدير التشغيل بس، والشكل المتفق عليه", async () => {
  const ok = await get("/v1/admin/error-report", await ops());
  assert.equal(ok.status, 200, `تقرير الأخطاء فشل: ${ok.status} ${await ok.clone().text()}`);
  const body = await ok.json();
  assert.equal(typeof body.total, "number", "الرد فيه عدّ كلي");
  assert.ok(Array.isArray(body.by_path), "الرد فيه تجميع بالمسار");
  assert.ok(Array.isArray(body.recent), "الرد فيه آخر الصفوف");

  const gm = await supervisorToken();
  const forbidden = await get("/v1/admin/error-report", { authorization: `Bearer ${gm}` });
  assert.equal(forbidden.status, 403, `المشرف العام مالوش تقرير أخطاء: ${forbidden.status}`);

  const anonymous = await get("/v1/admin/error-report");
  assert.equal(anonymous.status, 401, `من غير توكن = ٤٠١: ${anonymous.status}`);
});

test("كل خطأ ٥٠٠ بيتكتب في error_log ويظهر في التقرير", async () => {
  const headers = await ops();
  const saved = readSetting();
  const before = one(sql("SELECT count(*) AS c FROM error_log")) ;
  try {
    // إعداد مطلوب ناقص = ٥٠٠ حقيقي من مسار الحساب.
    sql(`DELETE FROM settings WHERE key = '${SETTING}'`);
    const failed = await post("/v1/payroll/months/2026-12/compute", {}, headers);
    assert.equal(failed.status, 500, `إعداد ناقص = ٥٠٠: ${failed.status}`);
  } finally {
    restoreSetting(saved);
  }

  const after = one(sql("SELECT count(*) AS c FROM error_log"));
  assert.equal(after, before + 1, `صف واحد لكل خطأ ٥٠٠: ${before} → ${after}`);

  const row = sql(`SELECT environment, path, method, message FROM error_log ORDER BY id DESC LIMIT 1`);
  assert.match(row, /\/v1\/payroll\/months\/2026-12\/compute/, `السجل فيه المسار: ${row}`);
  assert.match(row, /"method":\s*"POST"/, `السجل فيه الطريقة: ${row}`);
  assert.match(row, /setting is missing/, `السجل فيه سبب الخطأ الداخلي: ${row}`);

  const report = await (await get("/v1/admin/error-report", headers)).json();
  assert.ok(report.total >= 1, `التقرير شايف الخطأ: ${report.total}`);
  assert.ok(
    report.by_path.some((entry) => entry.path === "/v1/payroll/months/2026-12/compute"),
    "التقرير بيجمّع بالمسار",
  );
  assert.ok(
    report.recent.some((entry) => entry.path === "/v1/payroll/months/2026-12/compute"),
    "التقرير بيعرض آخر الصفوف",
  );
});

test("تقرير الأخطاء: فلترة بالفترة ورفض التاريخ الغلط", async () => {
  const headers = await ops();
  const past = await get("/v1/admin/error-report?from=2000-01-01&to=2000-01-02", headers);
  assert.equal(past.status, 200, `فلترة قديمة فشلت: ${past.status}`);
  assert.equal((await past.json()).total, 0, "مفيش أخطاء في ٢٠٠٠");

  const bad = await get("/v1/admin/error-report?from=امبارح", headers);
  assert.equal(bad.status, 422, `تاريخ مش مفهوم = ٤٢٢: ${bad.status}`);
  const badLimit = await get("/v1/admin/error-report?limit=abc", headers);
  assert.equal(badLimit.status, 422, `limit مش رقم = ٤٢٢: ${badLimit.status}`);

  const iso = await get("/v1/admin/error-report?from=2026-01-01T00:00:00Z&to=2030-01-01T00:00:00Z&limit=5", headers);
  assert.equal(iso.status, 200, `ISO مقبول: ${iso.status}`);
  assert.ok((await iso.json()).recent.length <= 5, "الحد الأقصى للصفوف بيتحترم");
});

test("جدول backup_runs موجود بالأعمدة المتفق عليها", async () => {
  const info = sql("PRAGMA table_info(backup_runs)");
  const names = [...info.matchAll(/"name":\s*"([^"]+)"/g)].map((match) => match[1]);
  for (const column of ["id", "at", "env", "file_key", "bytes", "verified_at", "restore_tested_at"]) {
    assert.ok(names.includes(column), `عمود ناقص: ${column} (الموجود: ${names.join(", ")})`);
  }
});

const MIGRATE = process.env.MIGRATE_TOKEN ?? "local-dev-migrate-token";

test("النسخ الاحتياطي: تصدير كامل، manifest، تحقق، وسجل التشغيلات", async () => {
  const headers = await ops();
  const run = await post("/v1/admin/backup-run", {}, { "x-migrate-token": MIGRATE });
  assert.equal(run.status, 200, `التصدير فشل: ${run.status} ${await run.clone().text()}`);
  const body = await run.json();
  assert.equal(body.status, "verified", `الحالة لازم verified: ${JSON.stringify(body)}`);
  assert.equal(body.verified, true, "التحقق عدّى");
  assert.ok(body.tables >= 10, `عدد الجداول المصدّرة: ${body.tables}`);
  assert.ok(body.rows > 0, `عدد الصفوف: ${body.rows}`);
  assert.ok(body.bytes > 0, `الحجم: ${body.bytes}`);

  const day = body.day;
  const manifestRow = sql(`SELECT body FROM _test_backup_objects WHERE key = 'backup/${day}/manifest.json'`);
  const manifest = JSON.parse(JSON.parse(manifestRow)[0].results[0].body);
  assert.equal(manifest.env, "local", "الـmanifest فيه البيئة");
  assert.ok(Array.isArray(manifest.tables) && manifest.tables.length >= 10, "الـmanifest فيه الجداول");
  const settingsEntry = manifest.tables.find((table) => table.name === "settings");
  assert.ok(settingsEntry, "جدول settings جوه الـmanifest");
  assert.equal(
    settingsEntry.rows,
    one(sql("SELECT count(*) AS c FROM settings")),
    "عدد صفوف settings في الـmanifest = القاعدة",
  );

  // chunks فعلية في التخزين لكل جدول فيه صفوف.
  const chunks = one(sql(`SELECT count(*) AS c FROM _test_backup_objects
                           WHERE key LIKE 'backup/${day}/%/%.jsonl'`));
  assert.ok(chunks >= manifest.tables.filter((table) => table.rows > 0).length, `chunks: ${chunks}`);

  // صف واحد في backup_runs بحالة verified ووقت تحقق.
  const runs = sql(`SELECT status, verified_at, bytes, file_key FROM backup_runs
                     WHERE id = (SELECT id FROM backup_runs ORDER BY at DESC, id DESC LIMIT 1)`);
  assert.match(runs, /"status":\s*"verified"/, `صف التشغيل: ${runs}`);
  assert.match(runs, new RegExp(`"file_key":\\s*"backup/${day}/manifest.json"`), "مفتاح الـmanifest");

  // تشغيل تاني بدون إجبار = skipped (مرة واحدة في اليوم).
  const again = await post("/v1/admin/backup-run?force=0", {}, { "x-migrate-token": MIGRATE });
  assert.equal(again.status, 200, `التشغيل التاني فشل: ${again.status}`);
  assert.equal((await again.json()).status, "skipped", "التشغيل اليومي مرة واحدة");

  // سجل التشغيلات لمدير التشغيل بس.
  const list = await get("/v1/admin/backup-runs", headers);
  assert.equal(list.status, 200, `سجل التشغيلات فشل: ${list.status}`);
  const listed = await list.json();
  assert.ok(Array.isArray(listed.runs) && listed.runs.length >= 1, "السجل فيه تشغيل");
  assert.equal(listed.runs[0].status, "verified", "آخر تشغيل متحقق");

  const gm = await supervisorToken();
  const forbidden = await get("/v1/admin/backup-runs", { authorization: `Bearer ${gm}` });
  assert.equal(forbidden.status, 403, `المشرف العام مالوش سجل نسخ: ${forbidden.status}`);

  const noToken = await post("/v1/admin/backup-run", {}, {});
  assert.equal(noToken.status, 403, `من غير توكن ترحيل = ٤٠٣: ${noToken.status}`);
});
