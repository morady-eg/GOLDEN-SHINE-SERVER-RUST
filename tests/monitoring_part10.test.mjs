/**
 * الجزء ١٠ — المراقبة: سجل الأخطاء وتقريره.
 *
 * القرار (٣١ ديسمبر ٢٠٢٦): تقرير الأخطاء لمدير التشغيل بس. كل خطأ ٥٠٠ بيتكتب في `error_log`
 * (موجود من `0001`)، والكتابة أفضل جهد — الرد ما بيتغيّرش لو الكتابة نفسها فشلت.
 */
import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { bootstrapAndRotate } from "./support.mjs";

import { sql } from "./local-sql.mjs";
const one = (out, key = "c") => Number((out.match(new RegExp(`"${key}":\\s*(-?\\d+)`)) || [])[1] ?? -1);

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const RUN = String(10 + Math.floor(Math.random() * 90));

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
    // بادئة الرقم القومي خاصة بالجزء ١٠ (`29001019970`) — جزء ٩ بيستخدم `29001019990`،
    // ولو الاتنين وقعوا على نفس RUN في نفس القاعدة بيحصل تعارض ٤٠٩ على الرقم القومي.
    national_id: `29001019970${RUN}1`,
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

// إعداد لسه مسار الحساب بيقراه (month_days بقى ثابت في الكود، فمسحه مش بيعمل ٥٠٠).
const SETTING = "payroll.paid_days_cap";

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
  // الشكل الصح مش كفاية: التاريخ لازم يكون موجود فعلًا.
  for (const value of [
    "2026-99-99", "2026-13-01", "2026-00-10", "2026-12-32",
    "2026-02-31", "2026-02-29", "2026-04-31", // تقويم: ٢٠٢٦ مش سنة كبيسة
    "2026-12-31T99:99:00Z", "2026-12-31T10:00:00+9", "2026-12-31T10:00:00+24:00",
    "2026-12-31T12.5:30Z", "2026-12-31T10:30.5:00Z", // الكسر في الثواني بس
    "2026-12-31T10:60:00Z", "2026-12-31T10:00:00+05:70",
  ]) {
    const invalid = await get(`/v1/admin/error-report?from=${encodeURIComponent(value)}`, headers);
    assert.equal(invalid.status, 422, `تاريخ غير موجود = ٤٢٢ (${value}): ${invalid.status}`);
  }
  const valid = await get(
    `/v1/admin/error-report?from=${encodeURIComponent("2026-12-01T00:00:00+02:00")}&to=2026-12-31T23:59:59Z`,
    headers,
  );
  assert.equal(valid.status, 200, `ISO بصيغة كاملة مقبول: ${valid.status}`);
  // ٢٠٢٨ سنة كبيسة: ٢٩ فبراير مقبول، والمنطقة السالبة مقبولة.
  for (const value of ["2028-02-29", "2026-12-31T10:00:00-05:00", "2026-12-31T23:59:59.500Z"]) {
    const accepted = await get(`/v1/admin/error-report?from=${encodeURIComponent(value)}`, headers);
    assert.equal(accepted.status, 200, `تاريخ صحيح مقبول (${value}): ${accepted.status}`);
  }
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

test("النسخ الاحتياطي: تصدير كامل، manifest بالبصمات، تحقق، وسجل التشغيلات", async () => {
  const headers = await ops();
  const run = await post("/v1/admin/backup-run?force=1", {}, { "x-migrate-token": MIGRATE });
  assert.equal(run.status, 200, `التصدير فشل: ${run.status} ${await run.clone().text()}`);
  const body = await run.json();
  assert.equal(body.status, "verified", `الحالة لازم verified: ${JSON.stringify(body)}`);
  assert.equal(body.verified, true, "التحقق عدّى");
  assert.ok(body.tables >= 10, `عدد الجداول المصدّرة: ${body.tables}`);
  assert.ok(body.rows > 0, `عدد الصفوف: ${body.rows}`);

  const day = body.day;
  const runRow = sql(`SELECT id, file_key FROM backup_runs ORDER BY at DESC, id DESC LIMIT 1`);
  const runId = JSON.parse(runRow)[0].results[0].id;
  const prefix = `backup/${day}/run-${runId}`; // التشغيل المفروض ليه مسار مستقل
  const manifestRow = sql(`SELECT body FROM _test_backup_objects WHERE key = '${prefix}/manifest.json'`);
  const manifest = JSON.parse(JSON.parse(manifestRow)[0].results[0].body);
  assert.equal(manifest.env, "local", "الـmanifest فيه البيئة");
  assert.equal(manifest.version, 2, "نسخة الـmanifest");
  assert.ok(manifest.tables.length >= 10, "الـmanifest فيه الجداول");

  // كل chunk مسجّل بمفتاحه وحجمه وعدد صفوفه وبصمته.
  const settingsTable = manifest.tables.find((table) => table.name === "settings");
  assert.ok(settingsTable, "جدول settings جوه الـmanifest");
  assert.ok(settingsTable.chunks.length >= 1, "settings له chunk");
  const chunk = settingsTable.chunks[0];
  for (const field of ["key", "rows", "bytes", "sha256"]) {
    assert.ok(chunk[field] !== undefined, `الـchunk فيه ${field}`);
  }
  assert.match(chunk.sha256, /^[0-9a-f]{64}$/, "بصمة sha256 صحيحة");
  const stored = sql(`SELECT bytes, length(body) AS chars FROM _test_backup_objects WHERE key = '${chunk.key}'`);
  assert.equal(one(stored, "bytes"), chunk.bytes, "حجم الملف في التخزين = المسجّل");

  // صف التشغيل: verified + وقت تحقق + مفروض.
  const runs = sql(`SELECT status, verified_at, bytes, file_key, forced FROM backup_runs WHERE id = '${runId}'`);
  assert.match(runs, /"status":\s*"verified"/, `صف التشغيل: ${runs}`);
  assert.match(runs, new RegExp(`"file_key":\\s*"${prefix}/manifest.json"`), "مفتاح الـmanifest");
  assert.match(runs, /"forced":\s*1/, "التشغيل الفوري مسجّل مفروض");

  // التشغيل اليومي (غير المفروض) مرة واحدة في اليوم: الأول بيمشي، والتاني skipped.
  // (التشغيل المفروض ليه مسار مستقل، فما بيمنعش النسخة اليومية.)
  await post("/v1/admin/backup-run?force=0", {}, { "x-migrate-token": MIGRATE });
  const again = await post("/v1/admin/backup-run?force=0", {}, { "x-migrate-token": MIGRATE });
  assert.equal(again.status, 200, `التشغيل التاني فشل: ${again.status}`);
  assert.equal((await again.json()).status, "skipped", "التشغيل اليومي مرة واحدة");

  // سجل التشغيلات لمدير التشغيل بس.
  const list = await get("/v1/admin/backup-runs", headers);
  assert.equal(list.status, 200, `سجل التشغيلات فشل: ${list.status}`);
  const listed = await list.json();
  assert.ok(Array.isArray(listed.runs) && listed.runs.length >= 1, "السجل فيه تشغيل");

  const gm = await supervisorToken();
  const forbidden = await get("/v1/admin/backup-runs", { authorization: `Bearer ${gm}` });
  assert.equal(forbidden.status, 403, `المشرف العام مالوش سجل نسخ: ${forbidden.status}`);

  const noToken = await post("/v1/admin/backup-run", {}, {});
  assert.equal(noToken.status, 403, `من غير توكن ترحيل = ٤٠٣: ${noToken.status}`);
});

test("جداول D1 الداخلية مش في النسخة، وجدول WITHOUT ROWID بيتصدّر كامل", async () => {
  // نفس شكل قاعدة D1 الحقيقية: جداول داخلية بأسماء `_…` و`d1_…`. `_cf_KV` نفسه ممنوع
  // إنشاؤه محليًا (`SQLITE_AUTH`)، فالحالة دي مثبتة في اختبار وحدة Rust على `is_data_table`،
  // وهنا بنثبت القاعدة نفسها على أرض الواقع بجدولين بنفس الشكل.
  sql("CREATE TABLE IF NOT EXISTS _internal_fake (key TEXT PRIMARY KEY, value BLOB) WITHOUT ROWID");
  sql("INSERT OR REPLACE INTO _internal_fake (key, value) VALUES ('k1', NULL)");
  sql("CREATE TABLE IF NOT EXISTS d1_check_scratch (id INTEGER PRIMARY KEY, v TEXT)");
  sql("INSERT OR REPLACE INTO d1_check_scratch (id, v) VALUES (1, 'x')");
  sql("CREATE TABLE IF NOT EXISTS hotfix_norowid (id TEXT PRIMARY KEY, v TEXT) WITHOUT ROWID");
  sql("DELETE FROM hotfix_norowid");
  sql("INSERT INTO hotfix_norowid (id, v) VALUES ('a','1'),('b','2'),('c','3'),('d','4'),('e','5'),('f','6'),('g','7')");

  const run = await post("/v1/admin/backup-run?force=1", {}, { "x-migrate-token": MIGRATE });
  assert.equal(run.status, 200, `النسخة فشلت على قاعدة فيها _cf_KV: ${run.status} ${await run.clone().text()}`);
  const body = await run.json();
  assert.equal(body.status, "verified", `الحالة لازم verified: ${JSON.stringify(body)}`);
  assert.equal(body.verified, true, "التحقق عدّى");

  const runRow = sql(`SELECT id FROM backup_runs WHERE id = (SELECT id FROM backup_runs ORDER BY at DESC, id DESC LIMIT 1)`);
  const runId = JSON.parse(runRow)[0].results[0].id;
  const prefix = `backup/${body.day}/run-${runId}`;
  const manifestRow = sql(`SELECT body FROM _test_backup_objects WHERE key = '${prefix}/manifest.json'`);
  const manifest = JSON.parse(JSON.parse(manifestRow)[0].results[0].body);
  const names = manifest.tables.map((table) => table.name);
  assert.ok(!names.includes("_internal_fake"), `_internal_fake مش بيانات عمل: ${names.join(",")}`);
  assert.ok(!names.includes("d1_check_scratch"), `d1_check_scratch مش بيانات عمل: ${names.join(",")}`);

  const norowid = manifest.tables.find((table) => table.name === "hotfix_norowid");
  assert.ok(norowid, "جدول WITHOUT ROWID جوه الـmanifest");
  assert.equal(norowid.rows, 7, `صفوف WITHOUT ROWID كلها: ${norowid.rows}`);

  // الصفوف نفسها في الـchunks — مش عدّاد بس.
  const seen = [];
  for (const chunk of norowid.chunks) {
    const stored = sql(`SELECT body FROM _test_backup_objects WHERE key = '${chunk.key}'`);
    const text = JSON.parse(stored)[0].results[0].body;
    for (const line of text.split("\n")) {
      if (line.trim()) {
        seen.push(JSON.parse(line).id);
      }
    }
  }
  assert.deepEqual(seen.sort(), ["a", "b", "c", "d", "e", "f", "g"], `الصفوف المستخرجة: ${seen.join(",")}`);

  // تنظيف: الجداول المؤقتة ما تفضلش في القاعدة، عشان اختبارات التحقق بعدها تبقى على
  // نفس شكل القاعدة الأصلي.
  sql("DROP TABLE IF EXISTS hotfix_norowid");
  sql("DROP TABLE IF EXISTS _internal_fake");
  sql("DROP TABLE IF EXISTS d1_check_scratch");
});

test("backup-object: قراءة كائن من مساحة النسخ بتوكن الإدارة بس، ومحصور في backup/", async () => {
  // نسخة كاملة الأول عشان يبقى فيه كائن حقيقي في التخزين (وضع الاختبار).
  const run = await post("/v1/admin/backup-run?force=1", {}, { "x-migrate-token": MIGRATE });
  assert.equal(run.status, 200, `التصدير فشل: ${run.status} ${await run.clone().text()}`);
  const body = await run.json();
  const runRow = sql("SELECT id FROM backup_runs ORDER BY at DESC, id DESC LIMIT 1");
  const runId = JSON.parse(runRow)[0].results[0].id;
  const manifestKey = `backup/${body.day}/run-${runId}/manifest.json`;

  // من غير توكن ⇒ ٤٠٣، ومفيش أي بايت بيرجع.
  const noToken = await get(`/v1/admin/backup-object?key=${encodeURIComponent(manifestKey)}`);
  assert.equal(noToken.status, 403, `من غير توكن = ٤٠٣: ${noToken.status}`);
  // توكن غلط ⇒ ٤٠٣.
  const wrongToken = await get(`/v1/admin/backup-object?key=${encodeURIComponent(manifestKey)}`,
    { "x-migrate-token": "wrong-token-0001" });
  assert.equal(wrongToken.status, 403, `توكن غلط = ٤٠٣: ${wrongToken.status}`);

  // مفتاح موجود ⇒ البايتات زي ما هي في التخزين.
  const allowed = await get(`/v1/admin/backup-object?key=${encodeURIComponent(manifestKey)}`,
    { "x-migrate-token": MIGRATE });
  assert.equal(allowed.status, 200, `مفتاح موجود = ٢٠٠: ${allowed.status}`);
  assert.equal(allowed.headers.get("content-type"), "application/octet-stream", "نوع المحتوى ثنائي");
  const bytes = Buffer.from(await allowed.arrayBuffer());
  const stored = JSON.parse(sql(`SELECT body FROM _test_backup_objects WHERE key = '${manifestKey}'`))[0].results[0].body;
  assert.equal(bytes.toString("utf8"), stored, "البايتات المرجعة = اللي في التخزين بالظبط");
  const parsed = JSON.parse(bytes.toString("utf8"));
  assert.equal(parsed.version, 2, "المحتوى المرجّع هو الـmanifest فعلًا");

  // بره مساحة النسخ ⇒ ٤٢٢ (مش ٤٠٤، ومش قراءة).
  for (const key of ["users.csv", "backup/../secrets", "/backup/x", "backup//x", "backup/..%2Fetc"]) {
    const rejected = await get(`/v1/admin/backup-object?key=${encodeURIComponent(key)}`,
      { "x-migrate-token": MIGRATE });
    assert.equal(rejected.status, 422, `مفتاح مرفوض (${key}) = ٤٢٢: ${rejected.status}`);
  }

  // مفتاح جوه backup/ ومش موجود ⇒ ٤٠٤.
  const missing = await get(`/v1/admin/backup-object?key=${encodeURIComponent("backup/2020-01-01/run-none/manifest.json")}`,
    { "x-migrate-token": MIGRATE });
  assert.equal(missing.status, 404, `كائن مش موجود = ٤٠٤: ${missing.status}`);

  // مفيش أي كتابة: عدد الكائنات ما اتغيرش بعد كل النداءات.
  const before = one(sql("SELECT count(*) AS c FROM _test_backup_objects"));
  await get(`/v1/admin/backup-object?key=${encodeURIComponent(manifestKey)}`, { "x-migrate-token": MIGRATE });
  assert.equal(one(sql("SELECT count(*) AS c FROM _test_backup_objects")), before, "القراءة ما بتكتبش أي كائن");
});

test("حد حجم الـchunk بيفتح chunk جديد بدل ما يقطع الجدول", async () => {
  sql("CREATE TABLE IF NOT EXISTS hotfix_big (id TEXT PRIMARY KEY, v TEXT)");
  sql("DELETE FROM hotfix_big");
  // ٣ صفوف × ٥٠٠ ألف حرف: الـchunk الأول بيتوقف على حد الميجا بعد صفين، والباقي
  // لازم يكمّل في chunk تاني — قبل الإصلاح كان بيقطع الجدول ويضيّع الصف التالت.
  sql("INSERT INTO hotfix_big (id, v) VALUES ('r1', hex(zeroblob(250000)))");
  sql("INSERT INTO hotfix_big (id, v) VALUES ('r2', hex(zeroblob(250000)))");
  sql("INSERT INTO hotfix_big (id, v) VALUES ('r3', hex(zeroblob(250000)))");

  const run = await post("/v1/admin/backup-run?force=1", {}, { "x-migrate-token": MIGRATE });
  assert.equal(run.status, 200, `النسخة فشلت: ${run.status} ${await run.clone().text()}`);
  const body = await run.json();
  assert.equal(body.verified, true, `التحقق لازم يعدّي: ${JSON.stringify(body)}`);

  const runRow = sql(`SELECT id FROM backup_runs WHERE id = (SELECT id FROM backup_runs ORDER BY at DESC, id DESC LIMIT 1)`);
  const runId = JSON.parse(runRow)[0].results[0].id;
  const manifestRow = sql(`SELECT body FROM _test_backup_objects WHERE key = 'backup/${body.day}/run-${runId}/manifest.json'`);
  const manifest = JSON.parse(JSON.parse(manifestRow)[0].results[0].body);
  const big = manifest.tables.find((table) => table.name === "hotfix_big");
  assert.ok(big, "جدول الصفوف الكبيرة جوه الـmanifest");
  assert.equal(big.rows, 3, `كل الصفوف اتصدّرت: ${big.rows}`);
  assert.ok(big.chunks.length >= 2, `الجدول اتقسم على أكتر من chunk: ${big.chunks.length}`);
  const chunkRows = big.chunks.reduce((sum, chunk) => sum + chunk.rows, 0);
  assert.equal(chunkRows, 3, `مجموع صفوف الـchunks = ٣: ${chunkRows}`);

  sql("DROP TABLE IF EXISTS hotfix_big");
});

test("عمود __rid الحقيقي بيتحفظ، ومفتاح أساسي اسمه __rid بيتصفح كامل", async () => {
  // العمود `__rid` كان اسم المؤشر الداخلي في المصدّر، فكان بيتمسح أو بيتستبدل برقم.
  sql("CREATE TABLE IF NOT EXISTS hotfix_rid_col (id TEXT PRIMARY KEY, __rid TEXT) WITHOUT ROWID");
  sql("DELETE FROM hotfix_rid_col");
  sql("INSERT INTO hotfix_rid_col (id, __rid) VALUES ('a','keep-a'),('b','keep-b')");
  // مفتاح أساسي اسمه `__rid`: التصفح لازم يمشي على قيمه الحقيقية ويكمّل كل الصفوف.
  sql("CREATE TABLE IF NOT EXISTS hotfix_rid_key (__rid TEXT PRIMARY KEY, v TEXT) WITHOUT ROWID");
  sql("DELETE FROM hotfix_rid_key");
  sql("INSERT INTO hotfix_rid_key (__rid, v) VALUES ('k1','1'),('k2','2'),('k3','3'),('k4','4'),('k5','5'),('k6','6'),('k7','7')");
  // ونفس الحالة على جدول عادي (مسار rowid).
  sql("CREATE TABLE IF NOT EXISTS hotfix_rid_rowid (id TEXT PRIMARY KEY, __rid TEXT)");
  sql("DELETE FROM hotfix_rid_rowid");
  sql("INSERT INTO hotfix_rid_rowid (id, __rid) VALUES ('a','row-a'),('b','row-b')");

  const run = await post("/v1/admin/backup-run?force=1", {}, { "x-migrate-token": MIGRATE });
  assert.equal(run.status, 200, `النسخة فشلت: ${run.status} ${await run.clone().text()}`);
  const body = await run.json();
  assert.equal(body.verified, true, `التحقق لازم يعدّي: ${JSON.stringify(body)}`);

  const runRow = sql(`SELECT id FROM backup_runs WHERE id = (SELECT id FROM backup_runs ORDER BY at DESC, id DESC LIMIT 1)`);
  const runId = JSON.parse(runRow)[0].results[0].id;
  const manifestRow = sql(`SELECT body FROM _test_backup_objects WHERE key = 'backup/${body.day}/run-${runId}/manifest.json'`);
  const manifest = JSON.parse(JSON.parse(manifestRow)[0].results[0].body);
  const rowsOf = (name) => {
    const table = manifest.tables.find((entry) => entry.name === name);
    assert.ok(table, `الجدول ${name} جوه الـmanifest`);
    const rows = [];
    for (const chunk of table.chunks) {
      const stored = sql(`SELECT body FROM _test_backup_objects WHERE key = '${chunk.key}'`);
      const text = JSON.parse(stored)[0].results[0].body;
      for (const line of text.split("\n")) {
        if (line.trim()) {
          rows.push(JSON.parse(line));
        }
      }
    }
    return { table, rows };
  };

  // ١) عمود `__rid` حقيقي في جدول WITHOUT ROWID: القيم الأصلية موجودة زي ما هي.
  const ridCol = rowsOf("hotfix_rid_col");
  assert.equal(ridCol.table.rows, 2, `صفوف hotfix_rid_col: ${ridCol.table.rows}`);
  assert.deepEqual(
    ridCol.rows.map((row) => row.__rid).sort(),
    ["keep-a", "keep-b"],
    `قيم __rid الحقيقية: ${JSON.stringify(ridCol.rows)}`,
  );

  // ٢) مفتاح أساسي اسمه `__rid`: كل الصفوف السبعة، والمفاتيح أصلية مش أرقام اصطناعية.
  const ridKey = rowsOf("hotfix_rid_key");
  assert.equal(ridKey.table.rows, 7, `صفوف hotfix_rid_key: ${ridKey.table.rows}`);
  assert.deepEqual(
    ridKey.rows.map((row) => row.__rid).sort(),
    ["k1", "k2", "k3", "k4", "k5", "k6", "k7"],
    `مفاتيح __rid: ${JSON.stringify(ridKey.rows)}`,
  );
  assert.ok(ridKey.table.chunks.length >= 2, `التصفح كمل على أكتر من صفحة: ${ridKey.table.chunks.length}`);

  // ٣) نفس الحالة على مسار rowid.
  const ridRowid = rowsOf("hotfix_rid_rowid");
  assert.equal(ridRowid.table.rows, 2, `صفوف hotfix_rid_rowid: ${ridRowid.table.rows}`);
  assert.deepEqual(
    ridRowid.rows.map((row) => row.__rid).sort(),
    ["row-a", "row-b"],
    `قيم __rid في مسار rowid: ${JSON.stringify(ridRowid.rows)}`,
  );

  sql("DROP TABLE IF EXISTS hotfix_rid_col");
  sql("DROP TABLE IF EXISTS hotfix_rid_key");
  sql("DROP TABLE IF EXISTS hotfix_rid_rowid");
});

test("rowid: صفوف سالبة وصفر، عمود rowid محجوب، وقيمة فوق 2^53", async () => {
  // ١) rowid سالب وصفر: `rowid > 0` كان بيتخطاهم.
  sql("CREATE TABLE IF NOT EXISTS hotfix_neg (id TEXT PRIMARY KEY, v TEXT)");
  sql("DELETE FROM hotfix_neg");
  sql("INSERT INTO hotfix_neg (rowid, id, v) VALUES (-5,'n1','neg'),(0,'z1','zero'),(4,'p1','pos')");

  // ٢) عمود حقيقي اسمه `rowid` بقيم مكررة: بيحجب الـrowid الداخلي، فلازم نستخدم `_rowid_`.
  sql("CREATE TABLE IF NOT EXISTS hotfix_shadow (rowid TEXT, v TEXT)");
  sql("DELETE FROM hotfix_shadow");
  sql("INSERT INTO hotfix_shadow (rowid, v) VALUES ('dup','a'),('dup','b'),('dup','c')");

  // ٣) rowid أكبر من دقة f64 (2^53 = 9007199254740992).
  sql("CREATE TABLE IF NOT EXISTS hotfix_huge (id TEXT PRIMARY KEY, v TEXT)");
  sql("DELETE FROM hotfix_huge");
  sql("INSERT INTO hotfix_huge (rowid, id, v) VALUES (9007199254740993,'h1','x'),(9007199254740994,'h2','y')");

  // ٤) مفتاح BLOB في جدول WITHOUT ROWID.
  sql("CREATE TABLE IF NOT EXISTS hotfix_blob (k BLOB PRIMARY KEY, v TEXT) WITHOUT ROWID");
  sql("DELETE FROM hotfix_blob");
  sql("INSERT INTO hotfix_blob (k, v) VALUES (x'0102','a'),(x'0103','b'),(x'0104','c'),(x'0105','d')");

  const run = await post("/v1/admin/backup-run?force=1", {}, { "x-migrate-token": MIGRATE });
  assert.equal(run.status, 200, `النسخة فشلت: ${run.status} ${await run.clone().text()}`);
  const body = await run.json();
  assert.equal(body.verified, true, `التحقق لازم يعدّي: ${JSON.stringify(body)}`);

  const runRow = sql(`SELECT id FROM backup_runs WHERE id = (SELECT id FROM backup_runs ORDER BY at DESC, id DESC LIMIT 1)`);
  const runId = JSON.parse(runRow)[0].results[0].id;
  const manifestRow = sql(`SELECT body FROM _test_backup_objects WHERE key = 'backup/${body.day}/run-${runId}/manifest.json'`);
  const manifest = JSON.parse(JSON.parse(manifestRow)[0].results[0].body);
  const rowsOf = (name) => {
    const table = manifest.tables.find((entry) => entry.name === name);
    assert.ok(table, `الجدول ${name} جوه الـmanifest`);
    const rows = [];
    for (const chunk of table.chunks) {
      const stored = sql(`SELECT body FROM _test_backup_objects WHERE key = '${chunk.key}'`);
      const text = JSON.parse(stored)[0].results[0].body;
      for (const line of text.split("\n")) {
        if (line.trim()) {
          rows.push(JSON.parse(line));
        }
      }
    }
    return { table, rows };
  };

  const neg = rowsOf("hotfix_neg");
  assert.equal(neg.table.rows, 3, `صفوف hotfix_neg (سالـب وصفر وموجب): ${neg.table.rows}`);
  assert.deepEqual(neg.rows.map((row) => row.id).sort(), ["n1", "p1", "z1"], `الصفوف: ${JSON.stringify(neg.rows)}`);

  const shadow = rowsOf("hotfix_shadow");
  assert.equal(shadow.table.rows, 3, `صفوف hotfix_shadow (قيم rowid مكررة): ${shadow.table.rows}`);
  assert.deepEqual(shadow.rows.map((row) => row.v).sort(), ["a", "b", "c"], `الصفوف: ${JSON.stringify(shadow.rows)}`);
  assert.ok(
    shadow.rows.every((row) => row.rowid === "dup"),
    `العمود الحقيقي rowid بيتحفظ بقيمته: ${JSON.stringify(shadow.rows)}`,
  );

  const huge = rowsOf("hotfix_huge");
  assert.equal(huge.table.rows, 2, `صفوف hotfix_huge (فوق 2^53): ${huge.table.rows}`);
  assert.deepEqual(huge.rows.map((row) => row.id).sort(), ["h1", "h2"], `الصفوف: ${JSON.stringify(huge.rows)}`);

  const blob = rowsOf("hotfix_blob");
  assert.equal(blob.table.rows, 4, `صفوف hotfix_blob (مفتاح BLOB): ${blob.table.rows}`);
  assert.ok(blob.table.chunks.length >= 2, `تصفح مفتاح BLOB كمل: ${blob.table.chunks.length}`);

  for (const name of ["hotfix_neg", "hotfix_shadow", "hotfix_huge", "hotfix_blob"]) {
    sql(`DROP TABLE IF EXISTS ${name}`);
  }
});

test("أسماء rowid محجوبة كلها + مفتاح NULL + اقتباس في النص، وقيم مفتاح BLOB", async () => {
  // ١) `rowid` و`_rowid_` و`oid` كلهم أعمدة حقيقية ⇒ مفيش وصول للـrowid الداخلي،
  //    والمفتاح النصي بيقبل NULL، والصفوف أكتر من صفحة (٣).
  sql("CREATE TABLE IF NOT EXISTS hotfix_shadow_all (rowid TEXT, _rowid_ TEXT, oid TEXT, id TEXT PRIMARY KEY, v TEXT)");
  sql("DELETE FROM hotfix_shadow_all");
  sql("INSERT INTO hotfix_shadow_all (rowid, _rowid_, oid, id, v) VALUES ('r1','u1','o1','k1','a')");
  sql("INSERT INTO hotfix_shadow_all (rowid, _rowid_, oid, id, v) VALUES ('r2','u2','o2',NULL,'b')");
  sql("INSERT INTO hotfix_shadow_all (rowid, _rowid_, oid, id, v) VALUES ('r3','u3','o3','k3','c')");
  sql("INSERT INTO hotfix_shadow_all (rowid, _rowid_, oid, id, v) VALUES ('r4','u4','o4','k4','d')");
  sql("INSERT INTO hotfix_shadow_all (rowid, _rowid_, oid, id, v) VALUES ('r5','u5','o5','k5','e')");

  // ٢) اقتباس مفرد في مفتاح نصي (جدول WITHOUT ROWID ⇒ keyset).
  sql("CREATE TABLE IF NOT EXISTS hotfix_quote (id TEXT PRIMARY KEY, v TEXT) WITHOUT ROWID");
  sql("DELETE FROM hotfix_quote");
  sql("INSERT INTO hotfix_quote (id, v) VALUES ('O''Brien','a'),('d''Angelo','b'),('plain','c'),('z''z','d')");

  const run = await post("/v1/admin/backup-run?force=1", {}, { "x-migrate-token": MIGRATE });
  assert.equal(run.status, 200, `النسخة فشلت: ${run.status} ${await run.clone().text()}`);
  const body = await run.json();
  assert.equal(body.verified, true, `التحقق لازم يعدّي: ${JSON.stringify(body)}`);

  const runRow = sql(`SELECT id FROM backup_runs WHERE id = (SELECT id FROM backup_runs ORDER BY at DESC, id DESC LIMIT 1)`);
  const runId = JSON.parse(runRow)[0].results[0].id;
  const manifestRow = sql(`SELECT body FROM _test_backup_objects WHERE key = 'backup/${body.day}/run-${runId}/manifest.json'`);
  const manifest = JSON.parse(JSON.parse(manifestRow)[0].results[0].body);
  const rowsOf = (name) => {
    const table = manifest.tables.find((entry) => entry.name === name);
    assert.ok(table, `الجدول ${name} جوه الـmanifest`);
    const rows = [];
    for (const chunk of table.chunks) {
      const stored = sql(`SELECT body FROM _test_backup_objects WHERE key = '${chunk.key}'`);
      const text = JSON.parse(stored)[0].results[0].body;
      for (const line of text.split("\n")) {
        if (line.trim()) {
          rows.push(JSON.parse(line));
        }
      }
    }
    return { table, rows };
  };

  const shadowAll = rowsOf("hotfix_shadow_all");
  assert.equal(shadowAll.table.rows, 5, `كل الصفوف اتصدّرت (فيهم NULL): ${shadowAll.table.rows}`);
  assert.deepEqual(shadowAll.rows.map((row) => row.v).sort(), ["a", "b", "c", "d", "e"], `الصفوف: ${JSON.stringify(shadowAll.rows)}`);
  assert.ok(shadowAll.rows.some((row) => row.id === null), "الصف اللي مفتاحه NULL موجود زي ما هو");

  const quote = rowsOf("hotfix_quote");
  assert.equal(quote.table.rows, 4, `صفوف hotfix_quote: ${quote.table.rows}`);
  assert.deepEqual(
    quote.rows.map((row) => row.id).sort(),
    ["O'Brien", "d'Angelo", "plain", "z'z"],
    `المفاتيح بالاقتباس سليمة: ${JSON.stringify(quote.rows)}`,
  );

  // ٣) قيم مفتاح BLOB نفسها (مش العدد بس).
  sql("CREATE TABLE IF NOT EXISTS hotfix_blob (k BLOB PRIMARY KEY, v TEXT) WITHOUT ROWID");
  sql("DELETE FROM hotfix_blob");
  sql("INSERT INTO hotfix_blob (k, v) VALUES (x'0102','a'),(x'0103','b'),(x'0104','c'),(x'0105','d')");
  const again = await post("/v1/admin/backup-run?force=1", {}, { "x-migrate-token": MIGRATE });
  assert.equal(again.status, 200, `نسخة مفاتيح BLOB فشلت: ${again.status} ${await again.clone().text()}`);
  assert.equal((await again.json()).verified, true, "تحقق مفاتيح BLOB");
  const lastRun = sql(`SELECT id FROM backup_runs WHERE id = (SELECT id FROM backup_runs ORDER BY at DESC, id DESC LIMIT 1)`);
  const lastId = JSON.parse(lastRun)[0].results[0].id;
  const lastManifest = JSON.parse(
    JSON.parse(sql(`SELECT body FROM _test_backup_objects WHERE key = 'backup/${body.day}/run-${lastId}/manifest.json'`))[0].results[0].body,
  );
  const blobTable = lastManifest.tables.find((entry) => entry.name === "hotfix_blob");
  assert.ok(blobTable, "جدول BLOB جوه الـmanifest");
  assert.equal(blobTable.rows, 4, `صفوف hotfix_blob: ${blobTable.rows}`);
  const keys = [];
  for (const chunk of blobTable.chunks) {
    const stored = sql(`SELECT body FROM _test_backup_objects WHERE key = '${chunk.key}'`);
    const text = JSON.parse(stored)[0].results[0].body;
    for (const line of text.split("\n")) {
      if (line.trim()) {
        keys.push(JSON.parse(line).k);
      }
    }
  }
  assert.deepEqual(
    keys.sort((left, right) => (left[1] ?? 0) - (right[1] ?? 0)),
    [[1, 2], [1, 3], [1, 4], [1, 5]],
    `قيم مفاتيح BLOB نفسها: ${JSON.stringify(keys)}`,
  );

  for (const name of ["hotfix_shadow_all", "hotfix_quote", "hotfix_blob"]) {
    sql(`DROP TABLE IF EXISTS ${name}`);
  }
});

test("النسخة مش لقطة متسقة: صف اتغير أثناء التصدير ⇒ done مش verified", async () => {
  sql("CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))");
  const barrier = `consistency-${RUN}-${Date.now()}`;
  const headers = {
    "x-migrate-token": MIGRATE,
    "x-fault": "backup_verify_pause",
    "x-barrier": barrier,
    "x-barrier-tag": `c-${barrier}`,
    "x-barrier-count": "1",
    "x-barrier-go": "1",
  };
  const labelBefore = JSON.parse(
    sql(`SELECT label_ar FROM settings WHERE key = 'payroll.month_days'`),
  )[0].results[0].label_ar;

  const pending = post("/v1/admin/backup-run?force=1", {}, headers);
  let paused = 0;
  for (let attempt = 0; attempt < 100; attempt += 1) {
    paused = one(sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${barrier}'`));
    if (paused > 0) break;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.equal(paused, 1, "التشغيل وقف قبل التحقق");

  // تعديل صف **من غير** ما عدد الصفوف يتغير: ده اللي مقارنة الأعداد لوحدها مش هتمسكه.
  sql(`UPDATE settings SET label_ar = label_ar || '!' WHERE key = 'payroll.month_days'`);

  sql(`INSERT OR IGNORE INTO _test_barrier (key, tag) VALUES ('${barrier}', 'go:${barrier}')`);
  const response = await pending;
  const rawBody = await response.clone().text();
  assert.equal(response.status, 200, `التشغيل رجع: ${response.status} ${rawBody}`);
  const body = await response.json();
  assert.equal(body.verified, false, "النسخة مش متسقة ⇒ مش verified");
  assert.equal(body.status, "done", `الحالة: ${body.status}`);

  const row = JSON.parse(
    sql(`SELECT status, note FROM backup_runs WHERE id = (SELECT id FROM backup_runs ORDER BY at DESC, id DESC LIMIT 1)`),
  )[0].results[0];
  assert.equal(row.status, "done", `صف التشغيل: ${JSON.stringify(row)}`);
  assert.match(row.note ?? "", /متسقة|اتغيرت/, `السبب مكتوب: ${JSON.stringify(row)}`);

  // نرجّع القيمة زي ما كانت.
  sql(`UPDATE settings SET label_ar = '${labelBefore.replace(/'/g, "''")}' WHERE key = 'payroll.month_days'`);
});

test("جدول بلا مفتاح وأسماء rowid محجوبة: ترتيب حتمي — مفيش صف بيتكرر ولا بيتفقد", async () => {
  // جدول من غير PRIMARY KEY، وكل أسماء الـrowid محجوبة بأعمدة حقيقية ⇒ مسار LIMIT/OFFSET.
  // فيه NULLs متكررة وقيم مكررة على حدود الصفحة (٣ صفوف للصفحة).
  sql("CREATE TABLE IF NOT EXISTS hotfix_nopk (rowid TEXT, _rowid_ TEXT, oid TEXT, a TEXT, b TEXT)");
  sql("DELETE FROM hotfix_nopk");
  const rows = [
    [null, null, null, "x", "1"],
    [null, null, null, "x", "2"],
    [null, null, null, "x", "3"],
    [null, null, null, "x", "4"],
    ["r", "u", "o", null, null],
    ["r", "u", "o", null, null],
    ["r", "u", "o", "y", "5"],
    ["r", "u", "o", "y", "6"],
  ];
  for (const [r, u, o, a, b] of rows) {
    const text = (value) => (value === null ? "NULL" : `'${value}'`);
    sql(`INSERT INTO hotfix_nopk (rowid, _rowid_, oid, a, b) VALUES (${text(r)}, ${text(u)}, ${text(o)}, ${text(a)}, ${text(b)})`);
  }
  const total = one(sql("SELECT count(*) AS c FROM hotfix_nopk"));
  assert.equal(total, 8, `صفوف الجدول: ${total}`);

  const run = await post("/v1/admin/backup-run?force=1", {}, { "x-migrate-token": MIGRATE });
  assert.equal(run.status, 200, `النسخة فشلت: ${run.status} ${await run.clone().text()}`);
  const body = await run.json();
  assert.equal(body.verified, true, `التحقق لازم يعدّي: ${JSON.stringify(body)}`);

  const runRow = sql(`SELECT id FROM backup_runs WHERE id = (SELECT id FROM backup_runs ORDER BY at DESC, id DESC LIMIT 1)`);
  const runId = JSON.parse(runRow)[0].results[0].id;
  const manifest = JSON.parse(
    JSON.parse(sql(`SELECT body FROM _test_backup_objects WHERE key = 'backup/${body.day}/run-${runId}/manifest.json'`))[0].results[0].body,
  );
  const table = manifest.tables.find((entry) => entry.name === "hotfix_nopk");
  assert.ok(table, "الجدول جوه الـmanifest");
  assert.equal(table.rows, 8, `كل الصفوف اتصدّرت: ${table.rows}`);
  assert.ok(table.chunks.length >= 3, `الجدول اتقسم على أكتر من صفحة: ${table.chunks.length}`);

  // كل صف مرة واحدة بالظبط: نجمع الصفوف من الـchunks ونقارنها بالجدول.
  const exported = [];
  for (const chunk of table.chunks) {
    const text = JSON.parse(sql(`SELECT body FROM _test_backup_objects WHERE key = '${chunk.key}'`))[0].results[0].body;
    for (const line of text.split("\n")) {
      if (line.trim()) exported.push(JSON.parse(line));
    }
  }
  assert.equal(exported.length, 8, `عدد الصفوف المستخرجة: ${exported.length}`);
  const signature = (row) => [row.rowid, row._rowid_, row.oid, row.a, row.b].map((v) => (v === null ? "∅" : v)).join("|");
  const expected = rows.map(([r, u, o, a, b]) => signature({ rowid: r, _rowid_: u, oid: o, a, b })).sort();
  const actual = exported.map(signature).sort();
  assert.deepEqual(actual, expected, `الصفوف المستخرجة مختلفة: ${JSON.stringify(actual)}`);

  sql("DROP TABLE IF EXISTS hotfix_nopk");
});

test("التحقق بيكشف ملف ناقص: التشغيل يتسجل done مش verified", async () => {
  sql("CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))");
  const barrier = `backupv-${RUN}-${Date.now()}`;
  // الطلب بيقف **قبل** التحقق لحد ما نكتب `go:<barrier>`.
  const headers = {
    "x-migrate-token": MIGRATE,
    "x-fault": "backup_verify_pause",
    "x-barrier": barrier,
    "x-barrier-tag": `v-${barrier}`,
    "x-barrier-count": "1",
    "x-barrier-go": "1",
  };
  // force=1: الاختبار محتاج تشغيل خاص بيه، مش يعتمد على إن نسخة اليوم لسه ما اتعملتش.
  const pending = post("/v1/admin/backup-run?force=1", {}, headers);

  // نستنى لحد ما الطلب يوصل نقطة الوقفة.
  let paused = 0;
  for (let attempt = 0; attempt < 100; attempt += 1) {
    paused = one(sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${barrier}'`));
    if (paused > 0) break;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.equal(paused, 1, "الطلب وقف عند نقطة الوقفة");

  // نجيب معرّف التشغيل الشغال ونمسح chunk من جدول settings.
  const id = sql(`SELECT id FROM backup_runs WHERE status = 'pending' ORDER BY at DESC LIMIT 1`)
    .match(/"id":\s*"([^"]+)"/)?.[1];
  assert.ok(id, `فيه صف pending للتشغيل الشغال — صفوف التشغيل: ${sql("SELECT id, status, forced FROM backup_runs ORDER BY at DESC LIMIT 5")}`);
  const day = new Date().toISOString().slice(0, 10);
  const removed = sql(`DELETE FROM _test_backup_objects WHERE key LIKE 'backup/${day}/run-${id}/settings/%'`);
  assert.ok(removed !== undefined);

  // نفكّ الحاجز.
  sql(`INSERT OR IGNORE INTO _test_barrier (key, tag) VALUES ('${barrier}', 'go:${barrier}')`);
  const response = await pending;
  const raw = await response.clone().text();
  assert.equal(response.status, 200, `التشغيل رجع: ${response.status} ${raw}`);
  const body = await response.json();
  assert.equal(body.verified, false, `التحقق فشل بسبب الملف الناقص: ${raw}`);
  assert.equal(body.status, "done", `الحالة done مش verified: ${raw}`);

  const row = sql(`SELECT status, note FROM backup_runs WHERE id = '${id}'`);
  assert.match(row, /"status":\s*"done"/, `صف التشغيل: ${row}`);
  assert.match(row, /التحقق ما تمش/, `السبب مكتوب: ${row}`);
});

test("تزامن: خمس تشغيلات يومية في نفس اللحظة = نسخة واحدة بس", async () => {
  // نمسح صفوف اليوم غير المفروضة عشان نبدأ من حالة نضيفة للاختبار ده.
  sql("DELETE FROM backup_runs WHERE forced = 0");
  const responses = await Promise.all(
    [1, 2, 3, 4, 5].map(() => post("/v1/admin/backup-run?force=0", {}, { "x-migrate-token": MIGRATE })),
  );
  const statuses = await Promise.all(responses.map(async (response) => (await response.json()).status));
  const ran = statuses.filter((status) => status !== "skipped").length;
  assert.equal(ran, 1, `نسخة واحدة بس اللي اشتغلت: ${JSON.stringify(statuses)}`);
  const dailyRows = one(sql("SELECT count(*) AS c FROM backup_runs WHERE forced = 0"));
  assert.equal(dailyRows, 1, `صف يومي واحد: ${dailyRows}`);
});

test("التحقق بيرفض manifest مش مطابق لمجموع الـchunks (والملفات موجودة)", async () => {
  sql("CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))");
  const barrier = `backupm-${RUN}-${Date.now()}`;
  const headers = {
    "x-migrate-token": MIGRATE,
    "x-fault": "backup_verify_pause",
    "x-barrier": barrier,
    "x-barrier-tag": `m-${barrier}`,
    "x-barrier-count": "1",
    "x-barrier-go": "1",
  };
  const pending = post("/v1/admin/backup-run?force=1", {}, headers);

  let paused = 0;
  for (let attempt = 0; attempt < 100; attempt += 1) {
    paused = one(sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${barrier}'`));
    if (paused > 0) break;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.equal(paused, 1, "الطلب وقف قبل التحقق");

  const id = sql(`SELECT id FROM backup_runs WHERE status = 'pending' ORDER BY at DESC LIMIT 1`)
    .match(/"id":\s*"([^"]+)"/)?.[1];
  assert.ok(id, "صف pending موجود");
  const day = new Date().toISOString().slice(0, 10);
  const prefix = `backup/${day}/run-${id}`;
  const manifestKey = `${prefix}/manifest.json`;
  const manifest = JSON.parse(
    JSON.parse(sql(`SELECT body FROM _test_backup_objects WHERE key = '${manifestKey}'`))[0].results[0].body,
  );
  // جدول متعدد الـchunks (حجم الـchunk في الاختبار = ٣ صفوف).
  const multi = manifest.tables.find((table) => table.chunks.length >= 2);
  assert.ok(multi, `لازم يكون فيه جدول بأكتر من chunk: ${manifest.tables.map((t) => t.chunks.length).join(",")}`);
  const removed = multi.chunks.pop(); // نشيل chunk من الـmanifest بس — الملف نفسه يفضل موجود

  // نكتب الـmanifest المعدّل مكانه، ونتأكد إن ملف الـchunk لسه في التخزين.
  const body = JSON.stringify(manifest).replace(/'/g, "''");
  sql(`UPDATE _test_backup_objects SET body = '${body}' WHERE key = '${manifestKey}'`);
  const stillThere = one(sql(`SELECT count(*) AS c FROM _test_backup_objects WHERE key = '${removed.key}'`));
  assert.equal(stillThere, 1, "ملف الـchunk لسه موجود — الفشل مش بسبب ملف ناقص");

  sql(`INSERT OR IGNORE INTO _test_barrier (key, tag) VALUES ('${barrier}', 'go:${barrier}')`);
  const response = await pending;
  assert.equal(response.status, 200, `التشغيل رجع: ${response.status}`);
  const result = await response.json();
  assert.equal(result.verified, false, "التحقق فشل: مجموع الـchunks ما بقاش مطابق");
  assert.equal(result.status, "done", `الحالة done: ${result.status}`);

  const row = sql(`SELECT status, note FROM backup_runs WHERE id = '${id}'`);
  assert.match(row, /"status":\s*"done"/, `صف التشغيل: ${row}`);
});

test("التحقق بيرفض manifest فيه مفتاح chunk مكرر", async () => {
  sql("CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))");
  const barrier = `backupd-${RUN}-${Date.now()}`;
  const headers = {
    "x-migrate-token": MIGRATE,
    "x-fault": "backup_verify_pause",
    "x-barrier": barrier,
    "x-barrier-tag": `d-${barrier}`,
    "x-barrier-count": "1",
    "x-barrier-go": "1",
  };
  const pending = post("/v1/admin/backup-run?force=1", {}, headers);
  let paused = 0;
  for (let attempt = 0; attempt < 100; attempt += 1) {
    paused = one(sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${barrier}'`));
    if (paused > 0) break;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.equal(paused, 1, "الطلب وقف قبل التحقق");

  const id = sql(`SELECT id FROM backup_runs WHERE status = 'pending' ORDER BY at DESC LIMIT 1`)
    .match(/"id":\s*"([^"]+)"/)?.[1];
  const day = new Date().toISOString().slice(0, 10);
  const manifestKey = `backup/${day}/run-${id}/manifest.json`;
  const manifest = JSON.parse(
    JSON.parse(sql(`SELECT body FROM _test_backup_objects WHERE key = '${manifestKey}'`))[0].results[0].body,
  );
  const multi = manifest.tables.find((table) => table.chunks.length >= 2);
  assert.ok(multi, "لازم جدول بأكتر من chunk");
  // نكرر مفتاح أول chunk مكان التاني: المجموع والأحجام والبصمات زي ما هي.
  multi.chunks[1] = { ...multi.chunks[0] };
  const body = JSON.stringify(manifest).replace(/'/g, "''");
  sql(`UPDATE _test_backup_objects SET body = '${body}' WHERE key = '${manifestKey}'`);

  sql(`INSERT OR IGNORE INTO _test_barrier (key, tag) VALUES ('${barrier}', 'go:${barrier}')`);
  const result = await (await pending).json();
  assert.equal(result.verified, false, "التحقق فشل: مفتاح مكرر");
  assert.equal(result.status, "done", `الحالة done: ${result.status}`);
});

test("بند ٦٦ (حكم المراجع): تغيير صف بعد ما مروره خلص في المرور الأول ⇒ done مش verified", async () => {
  sql("CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))");
  const barrier = `finalpass-${RUN}-${Date.now()}`;
  // الحاجز ده بعد ما **كل** الجداول اتمرت مرة، وقبل المرور النهائي.
  const headers = {
    "x-migrate-token": MIGRATE,
    "x-fault": "backup_final_pass_pause",
    "x-barrier": barrier,
    "x-barrier-tag": `f-${barrier}`,
    "x-barrier-count": "1",
    "x-barrier-go": "1",
  };
  const labelBefore = JSON.parse(
    sql(`SELECT label_ar FROM settings WHERE key = 'payroll.paid_days_cap'`),
  )[0].results[0].label_ar;

  const pending = post("/v1/admin/backup-run?force=1", {}, headers);
  let paused = 0;
  for (let attempt = 0; attempt < 100; attempt += 1) {
    paused = one(sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${barrier}'`));
    if (paused > 0) break;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.equal(paused, 1, "التشغيل وقف بعد المرور الأول وقبل المرور النهائي");

  // تعديل صف من غير تغيير عدد الصفوف، بعد ما مرّ الجدول في المرور الأول.
  sql(`UPDATE settings SET label_ar = label_ar || '~' WHERE key = 'payroll.paid_days_cap'`);
  sql(`INSERT OR IGNORE INTO _test_barrier (key, tag) VALUES ('${barrier}', 'go:${barrier}')`);

  const response = await pending;
  assert.equal(response.status, 200, `التشغيل رجع: ${response.status} ${await response.clone().text()}`);
  const body = await response.json();
  assert.equal(body.verified, false, "المرور النهائي لازم يمسك التغيير ⇒ مش verified");
  assert.equal(body.status, "done", `الحالة: ${body.status}`);
  const row = JSON.parse(
    sql(`SELECT status, note FROM backup_runs WHERE id = (SELECT id FROM backup_runs ORDER BY at DESC, id DESC LIMIT 1)`),
  )[0].results[0];
  assert.equal(row.status, "done", `صف التشغيل: ${JSON.stringify(row)}`);
  assert.match(row.note ?? "", /متسقة|اتغيرت/, `السبب مكتوب: ${JSON.stringify(row)}`);

  sql(`UPDATE settings SET label_ar = '${labelBefore.replace(/'/g, "''")}' WHERE key = 'payroll.paid_days_cap'`);
});

test("بند ٦٦ (حكم المراجع): تغيير صف بعد بصمة البداية وقبل التصدير ⇒ done مش verified", async () => {
  sql("CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))");
  const barrier = `startfp-${RUN}-${Date.now()}`;
  // الحاجز ده قبل التصدير خالص — يعني بعد ما بصمة البداية اتاخدت وقبل ما الجداول تتصدّر.
  const headers = {
    "x-migrate-token": MIGRATE,
    "x-fault": "backup_pause",
    "x-barrier": barrier,
    "x-barrier-tag": `s-${barrier}`,
    "x-barrier-count": "1",
    "x-barrier-go": "1",
  };
  const labelBefore = JSON.parse(
    sql(`SELECT label_ar FROM settings WHERE key = 'payroll.month_days'`),
  )[0].results[0].label_ar;

  const pending = post("/v1/admin/backup-run?force=1", {}, headers);
  let paused = 0;
  for (let attempt = 0; attempt < 100; attempt += 1) {
    paused = one(sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${barrier}'`));
    if (paused > 0) break;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.equal(paused, 1, "التشغيل وقف قبل التصدير");
  // تغيير صف قبل ما الجدول يتصدّر: اللقطة هتشيل القيمة الجديدة، لكن حالة الجدول في الآخر
  // مختلفة عن بصمة البداية ⇒ النسخة `done` مش `verified`.
  sql(`UPDATE settings SET label_ar = label_ar || '#' WHERE key = 'payroll.month_days'`);
  sql(`INSERT OR IGNORE INTO _test_barrier (key, tag) VALUES ('${barrier}', 'go:${barrier}')`);

  const response = await pending;
  assert.equal(response.status, 200, `التشغيل رجع: ${response.status} ${await response.clone().text()}`);
  const body = await response.json();
  assert.equal(body.verified, false, "التغيير جوّه نافذة التشغيل ⇒ مش verified");
  assert.equal(body.status, "done", `الحالة: ${body.status}`);

  sql(`UPDATE settings SET label_ar = '${labelBefore.replace(/'/g, "''")}' WHERE key = 'payroll.month_days'`);
});

test("بند ٢٦: بصمة محتوى الاستعادة بتمسك تغيير صف بنفس العدد", async () => {
  // الفحص الذاتي جوّه سكربت الاستعادة: بيبني قاعدتين بنفس عدد الصفوف، يغيّر قيمة صف،
  // ويتأكد إن البصمة ثابتة على نفس القاعدة ومختلفة على القاعدة المتغيرة.
  const output = execFileSync("python3", ["scripts/restore_drill.py", "--self-check"], {
    encoding: "utf8",
  });
  assert.match(output, /self-check: ok/, `الفحص الذاتي فشل: ${output}`);
});

test("بند ٦٦: بعد فشل، النسخة ما بتحاولش تاني قبل ساعة — ومفيش صف فشل كل ٥ دقايق", async () => {
  // الـcron بيضرب كل ٥ دقايق. قبل الحارس كان كل فشل بيسجّل صف جديد (٢٨٨ صف في اليوم).
  sql("DELETE FROM backup_runs WHERE forced = 0");
  const env = (JSON.parse(sql("SELECT env FROM backup_runs LIMIT 1")).flatMap((block) => block.results)[0] ?? {})
    .env ?? "test";
  const id = `backup-throttle-${Date.now()}`;
  sql(`INSERT INTO backup_runs (id, at, env, status, forced, note)
       VALUES ('${id}', strftime('%Y-%m-%dT%H:%M:%fZ','now'), '${env}', 'failed', 0, 'اختبار الحارس')`);

  // ١٠ نداءات متتالية بنفس شكل الـcron (كل ٥ دقايق) — صف واحد بس مسموح.
  for (let tick = 1; tick <= 10; tick += 1) {
    const skipped = await post("/v1/admin/backup-run?force=0", {}, { "x-migrate-token": MIGRATE });
    assert.equal(skipped.status, 200, `نداء النسخة رقم ${tick}: ${skipped.status}`);
    const skippedBody = await skipped.json();
    assert.equal(skippedBody.status, "skipped", `بعد فشل حديث لازم skipped (رقم ${tick}): ${JSON.stringify(skippedBody)}`);
    assert.equal(
      skippedBody.verified,
      false,
      `التخطي مش تحقق — verified لازم false (رقم ${tick}): ${JSON.stringify(skippedBody)}`,
    );
    assert.equal(
      one(sql("SELECT count(*) AS c FROM backup_runs WHERE forced = 0")),
      1,
      `مفيش صف جديد بعد ${tick} نداء`,
    );
  }

  // بعد ساعتين: المحاولة بتحصل تاني (الحارس بيمنع التكرار السريع بس، مش الإصلاح).
  sql(`UPDATE backup_runs SET at = strftime('%Y-%m-%dT%H:%M:%fZ','now','-2 hours') WHERE id = '${id}'`);
  const again = await post("/v1/admin/backup-run?force=0", {}, { "x-migrate-token": MIGRATE });
  const againBody = await again.json();
  assert.notEqual(againBody.status, "skipped", `بعد ساعتين لازم يحاول تاني: ${JSON.stringify(againBody)}`);
});

test("بند ٦٦: نسختان متداخلتان — التانية تبدأ جوه نافذة الأولى ⇒ الأولى مش verified", async () => {
  sql("CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))");
  sql("DELETE FROM backup_runs WHERE forced = 0");
  const barrier = `nest-${RUN}-${Date.now()}`;
  const headers = {
    "x-migrate-token": MIGRATE,
    "x-fault": "backup_verify_pause",
    "x-barrier": barrier,
    "x-barrier-tag": `n-${barrier}`,
    "x-barrier-count": "1",
    "x-barrier-go": "1",
  };
  const first = post("/v1/admin/backup-run?force=1", {}, headers);
  let paused = 0;
  for (let attempt = 0; attempt < 100; attempt += 1) {
    paused = one(sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${barrier}'`));
    if (paused > 0) break;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.equal(paused, 1, "النسخة الأولى وقفت عند التحقق");
  const firstId = JSON.parse(
    sql("SELECT id FROM backup_runs WHERE status = 'pending' ORDER BY at DESC LIMIT 1"),
  )[0].results[0].id;
  assert.ok(firstId, "صف النسخة الأولى موجود");

  // نسخة تانية بتشتغل كاملة جوه نافذة الأولى (قسري عشان يتخطى حارس التكرار).
  const second = await post("/v1/admin/backup-run?force=1", {}, { "x-migrate-token": MIGRATE });
  assert.equal(second.status, 200, `النسخة التانية: ${second.status} ${await second.clone().text()}`);
  const secondBody = await second.json();
  assert.ok(["done", "verified"].includes(secondBody.status), `حالة التانية: ${JSON.stringify(secondBody)}`);

  sql(`INSERT OR IGNORE INTO _test_barrier (key, tag) VALUES ('${barrier}', 'go:${barrier}')`);
  const firstResponse = await first;
  const firstBody = await firstResponse.json();
  assert.equal(
    firstBody.verified,
    false,
    `نسخة بدأت جوه نافذة الأولى ⇒ الأولى مش verified: ${JSON.stringify(firstBody)}`,
  );
  assert.equal(firstBody.status, "done", `حالة الأولى: ${firstBody.status}`);
  const row = sql(`SELECT status, verified_at FROM backup_runs WHERE id = '${firstId}'`);
  assert.match(row, /"status":\s*"done"/, `صف الأولى: ${row}`);
});

test("بند ٦٦: db-check للقراءة فقط — GET مابيكتبش أي حاجة وبيرجّع تكامل القاعدة", async () => {
  const before = one(sql("SELECT count(*) AS c FROM sqlite_master WHERE type = 'table'"));
  const res = await get("/v1/admin/db-check", { "x-migrate-token": MIGRATE });
  assert.equal(res.status, 200, `فحص القراءة فقط: ${res.status} ${await res.clone().text()}`);
  const body = await res.json();
  assert.equal(body.readonly, true, `الرد لازم يعلن إنه قراءة فقط: ${JSON.stringify(body)}`);
  assert.equal(body.failed, 0, `مفيش فحص فاشل: ${JSON.stringify(body)}`);
  const names = body.checks.map((check) => check.name);
  assert.ok(names.includes("quick_check"), `فحص السلامة: ${names}`);
  assert.ok(names.includes("foreign_keys"), `فحص الـFK: ${names}`);
  const after = one(sql("SELECT count(*) AS c FROM sqlite_master WHERE type = 'table'"));
  assert.equal(after, before, "وضع القراءة فقط ما بيعملش أي جدول");
  assert.equal(one(sql("SELECT count(*) AS c FROM sqlite_master WHERE name = 'd1_check_scratch'")), 0, "مفيش جدول مؤقت");
});

test("بند ٦٦: force لازم 0 أو 1 بالظبط — أي قيمة تانية ٤٢٢", async () => {
  for (const bad of ["abc", "2", ""]) {
    const res = await post(`/v1/admin/backup-run?force=${bad}`, {}, { "x-migrate-token": MIGRATE });
    assert.equal(res.status, 422, `force=${bad} لازم ٤٢٢: ${res.status} ${await res.clone().text()}`);
    const body = await res.json();
    assert.equal(body.error.code, "validation", `كود الرد لـforce=${bad}: ${JSON.stringify(body)}`);
  }
  // 0 و1 مقبولين (0 = عادي، 1 = قسري) — من غير ما ننفّذ تشغيل كامل هنا.
  const ok = await post("/v1/admin/backup-run?force=0", {}, { "x-migrate-token": MIGRATE });
  assert.ok([200].includes(ok.status), `force=0 لازم يعدي: ${ok.status}`);
});

test("بند ٦٦: تخطي بسبب وجود تشغيل سابق = status skipped وverified false", async () => {
  sql("DELETE FROM backup_runs WHERE forced = 0");
  // تشغيل ناجح واحد لليوم، وبعده محاولة عادية تانية ⇒ تخطي بلا تحقق.
  const first = await post("/v1/admin/backup-run?force=1", {}, { "x-migrate-token": MIGRATE });
  assert.equal(first.status, 200, `التشغيل الأول: ${first.status}`);
  const firstBody = await first.json();
  assert.ok(["done", "verified"].includes(firstBody.status), `حالة الأول: ${JSON.stringify(firstBody)}`);

  // صف «مكتمل» لليوم بيمنع التكرار العادي.
  sql("DELETE FROM backup_runs WHERE forced = 0");
  const id = `skip-existing-${Date.now()}`;
  const env = (JSON.parse(sql("SELECT env FROM backup_runs LIMIT 1")).flatMap((block) => block.results)[0] ?? {}).env ?? "test";
  sql(`INSERT INTO backup_runs (id, at, env, status, forced, note)
       VALUES ('${id}', strftime('%Y-%m-%dT%H:%M:%fZ','now'), '${env}', 'done', 0, 'اختبار تخطي')`);

  const skipped = await post("/v1/admin/backup-run?force=0", {}, { "x-migrate-token": MIGRATE });
  assert.equal(skipped.status, 200, `نداء النسخة: ${skipped.status}`);
  const body = await skipped.json();
  assert.equal(body.status, "skipped", `لازم skipped: ${JSON.stringify(body)}`);
  assert.equal(body.verified, false, `التخطي مش تحقق — verified لازم false: ${JSON.stringify(body)}`);
  assert.equal(body.tables, 0, `مفيش جداول في التخطي: ${JSON.stringify(body)}`);
});
