/**
 * بند ٦٦ (تكملة): كل مسارات الكتابة جوه التطبيق لازم ترفع عدّاد الكتابة.
 *
 * المراجع لاحظ إن مسارين بيفلتوا من الزيادة المركزية:
 *  - استيراد الموظفين (`run_batch_raw` في 02_people/routes.rs).
 *  - سجل الأخطاء (`error_log::record` في monitoring/errors.rs) — كل ٥٠٠ بيتكتب.
 *
 * الاختبار بيوقف نسخة احتياطية عند نقطة التحقق، بيكتب من المسارين، وبعدين يفكّ الحاجز:
 * النسخة لازم تبقى `done` مش `verified`.
 */
import test from "node:test";
import assert from "node:assert/strict";
import { bootstrapAndRotate } from "./support.mjs";

import { sql } from "./local-sql.mjs";
const one = (out, key = "c") => Number((out.match(new RegExp(`"${key}":\\s*(-?\\d+)`)) || [])[1] ?? -1);

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const MIGRATE = process.env.MIGRATE_TOKEN ?? "local-dev-migrate-token";
const PASSWORD = "Staging-Pass-1";
const RUN = String(10 + Math.floor(Math.random() * 90));
const SEED = String(Date.now()).slice(-6);

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const put = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "PUT",
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });

// مفيش كاش للتوكن: الجلسة النشطة واحدة لكل حساب، وأي اختبار تاني في نفس المرحلة بيدخل
// بـops فيلغي التوكن ده. بنجيب توكن جديد قبل أي كتابة محتاجاه.
async function opsToken() {
  await bootstrapAndRotate("01000000001");
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: `device-counter-${RUN}`,
  });
  assert.equal(res.status, 200, `دخول ops فشل: ${res.status}`);
  return (await res.json()).token;
}

/** بيوقف نسخة احتياطية عند نقطة التحقق وبيرجّع مقبض التشغيل. */
async function pausedBackup(tag) {
  sql("CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))");
  const barrier = `${tag}-${RUN}-${Date.now()}`;
  const pending = post("/v1/admin/backup-run?force=1", {}, {
    "x-migrate-token": MIGRATE,
    "x-fault": "backup_verify_pause",
    "x-barrier": barrier,
    "x-barrier-tag": `${tag}-${barrier}`,
    "x-barrier-count": "1",
    "x-barrier-go": "1",
  });
  let paused = 0;
  for (let attempt = 0; attempt < 100; attempt += 1) {
    paused = one(sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${barrier}'`));
    if (paused > 0) break;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.equal(paused, 1, "النسخة وقفت عند نقطة التحقق");
  const id = JSON.parse(
    sql(`SELECT id FROM backup_runs WHERE status = 'pending' ORDER BY at DESC LIMIT 1`),
  )[0].results[0].id;
  assert.ok(id, "فيه صف pending للتشغيل");
  return { pending, barrier, id };
}

const release = (barrier) =>
  sql(`INSERT OR IGNORE INTO _test_barrier (key, tag) VALUES ('${barrier}', 'go:${barrier}')`);

let uniqueSeq = 0;
const uniqueMobile = () => {
  uniqueSeq += 1;
  return `01${SEED.slice(0, 4)}${String(uniqueSeq).padStart(5, "0")}`;
};
const uniqueNationalId = () => `29${SEED.slice(0, 4)}${String(uniqueSeq).padStart(8, "0")}`;

/** وظيفة ووردية وموقع بيتعملوا في الاختبار نفسه — الاستيراد ما يعتمدش على بيانات مرحلة تانية. */
async function seedRefs(headers) {
  const tag = `${RUN}-${Date.now()}`;
  const job = await (await post("/v1/job-titles", { name_ar: `وظيفة عدّاد ${tag}`, department: "التنفيذ" }, headers)).json();
  const shift = await (await post("/v1/shifts", { name_ar: `وردية عدّاد ${tag}`, start_time: "08:00", duration_min: 480 }, headers)).json();
  const site = await (await post("/v1/sites", {
    name_ar: `موقع عدّاد ${tag}`,
    lat: 31.2 + Math.random() * 0.3,
    lng: 29.9 + Math.random() * 0.3,
  }, headers)).json();
  assert.ok(job.id, `الوظيفة ما اتخلقتش: ${JSON.stringify(job)}`);
  assert.ok(shift.id, `الوردية ما اتخلقتش: ${JSON.stringify(shift)}`);
  assert.ok(site.id, `الموقع ما اتخلقش: ${JSON.stringify(site)}`);
  const attached = await put(`/v1/sites/${site.id}/shifts`, { shift_ids: [shift.id] }, headers);
  assert.equal(attached.status, 200, `ربط الوردية: ${attached.status}`);
  return { job: job.id, shift: shift.id, site: site.id };
}

/** صف استيراد صالح بأرقام فريدة ومراجع من نفس التشغيل. */
const importPayload = (index, refs) => ({
  rows: [{
    name_ar: `موظف عدّاد ${index}`,
    mobile: uniqueMobile(),
    national_id: uniqueNationalId(),
    job: refs.job,
    shift: refs.shift,
    site: refs.site,
    hired_at: "2026-12-01",
  }],
});

test("بند ٦٦: استيراد موظفين أثناء تشغيل نسخة = النسخة done مش verified", async () => {
  const { pending, barrier, id } = await pausedBackup("cntimport");
  const token = await opsToken();
  const refs = await seedRefs({ authorization: `Bearer ${token}` });
  const payload = importPayload(1, refs);
  const res = await post("/v1/employees/import", payload, { authorization: `Bearer ${token}` });
  const resBody = await res.clone().text();
  assert.equal(res.status, 201, `الاستيراد فشل: ${res.status} — ${resBody} — الصف: ${JSON.stringify(payload.rows[0])}`);

  release(barrier);
  const response = await pending;
  const raw = await response.clone().text();
  assert.equal(response.status, 200, `التشغيل رجع: ${response.status} ${raw}`);
  const body = await response.json();
  assert.equal(body.verified, false, `الكتابة عبر الاستيراد لازم تمنع verified: ${raw}`);
  assert.equal(body.status, "done", `الحالة: ${raw}`);
  const row = sql(`SELECT status FROM backup_runs WHERE id = '${id}'`);
  assert.match(row, /"status":\s*"done"/, `صف التشغيل: ${row}`);
});

test("بند ٦٦: كتابة سجل الأخطاء (٥٠٠) أثناء تشغيل نسخة = النسخة done مش verified", async () => {
  const before = one(sql("SELECT count(*) AS c FROM error_log"));
  const { pending, barrier, id } = await pausedBackup("cntlog");
  const token = await opsToken();
  const refs = await seedRefs({ authorization: `Bearer ${token}` });
  const payload = importPayload(2, refs);
  const res = await post("/v1/employees/import", payload, {
    authorization: `Bearer ${token}`,
    "x-fault": "employee_tx",
  });
  const resBody = await res.clone().text();
  assert.equal(res.status, 500, `العطل لازم يرجّع ٥٠٠: ${res.status} — ${resBody} — الصف: ${JSON.stringify(payload.rows[0])}`);
  const after = one(sql("SELECT count(*) AS c FROM error_log"));
  assert.equal(after, before + 1, `سجل الأخطاء اتكتب: ${before} → ${after}`);

  release(barrier);
  const response = await pending;
  const raw = await response.clone().text();
  assert.equal(response.status, 200, `التشغيل رجع: ${response.status} ${raw}`);
  const body = await response.json();
  assert.equal(body.verified, false, `كتابة سجل الأخطاء لازم تمنع verified: ${raw}`);
  assert.equal(body.status, "done", `الحالة: ${raw}`);
  const row = sql(`SELECT status FROM backup_runs WHERE id = '${id}'`);
  assert.match(row, /"status":\s*"done"/, `صف التشغيل: ${row}`);
});
