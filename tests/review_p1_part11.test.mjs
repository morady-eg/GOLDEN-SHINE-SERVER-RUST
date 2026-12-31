/**
 * الدفعة الأولى من المراجعة الشاملة (P1) — البنود اللي مش بتغيّر فلوس ولا صلاحيات ظاهرة:
 * حد محاولات الـIP في إعادة التعيين (١)، وملكية حجز النسخة (٣).
 */
import test from "node:test";
import assert from "node:assert/strict";
import { bootstrapAndRotate } from "./support.mjs";

import { sql } from "./local-sql.mjs";
const one = (out, key = "c") => Number((out.match(new RegExp(`"${key}":\\s*(-?\\d+)`)) || [])[1] ?? -1);

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const MIGRATE = process.env.MIGRATE_TOKEN ?? "local-dev-migrate-token";
const RUN = String(10 + Math.floor(Math.random() * 90));

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });

test("إعادة التعيين: حد محاولات الـIP بيتطبق، وغياب العنوان مش بيتخطاه", async () => {
  const mobile = (index) => `0100${RUN}${String(index).padStart(5, "0")}`;
  const attempt = (index, ip) =>
    post(
      "/v1/auth/reset/confirm",
      { mobile: mobile(index), code: "00000000", new_password: "Staging-Pass-1" },
      ip ? { "cf-connecting-ip": ip } : {},
    );

  // ١) عنوان واحد، ٢٥ محاولة متوازية على أرقام مختلفة: الحد ٢٠.
  const ip = `198.51.100.${10 + Math.floor(Math.random() * 200)}`;
  const results = await Promise.all(Array.from({ length: 25 }, (_, index) => attempt(index, ip)));
  const statuses = await Promise.all(results.map((response) => response.status));
  const limited = statuses.filter((status) => status === 429).length;
  assert.equal(limited, 5, `الحد ٢٠ من ٢٥ محاولة متوازية: ${statuses.join(",")}`);

  // ٢) من غير عنوان طلب: الحد لسه بيتطبق (دلو مشترك) — مفيش تجاوز.
  // طلب من غير هيدر العنوان خالص (الـhelper بيحط عنوان عشوائي دايمًا، فبنستخدم fetch مباشرة).
  const anonymous = await Promise.all(Array.from({ length: 25 }, (_, index) => fetch(`${BASE}/v1/auth/reset/confirm`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ mobile: mobile(100 + index), code: "00000000", new_password: "Staging-Pass-1" }),
  })));
  const anonymousStatuses = await Promise.all(anonymous.map((response) => response.status));
  const anonymousLimited = anonymousStatuses.filter((status) => status === 429).length;
  assert.ok(
    anonymousLimited >= 5,
    `غياب العنوان ما بيتخطاش الحد: ${anonymousStatuses.join(",")}`,
  );
});

test("النسخة: تشغيل فقد حجزه ما يقدرش يغيّر حالة النسخة ولا يكتب في مسار تشغيل تاني", async () => {
  sql("CREATE TABLE IF NOT EXISTS _test_barrier (key TEXT NOT NULL, tag TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')))");
  const barrier = `lease-${RUN}-${Date.now()}`;
  const headers = {
    "x-migrate-token": MIGRATE,
    "x-fault": "backup_pause",
    "x-barrier": barrier,
    "x-barrier-tag": `l-${barrier}`,
    "x-barrier-count": "1",
    "x-barrier-go": "1",
  };
  // التشغيل الأول بيقف بعد الحجز وقبل التصدير.
  const first = post("/v1/admin/backup-run?force=1", {}, headers);
  let paused = 0;
  for (let attempt = 0; attempt < 100; attempt += 1) {
    paused = one(sql(`SELECT count(*) AS c FROM _test_barrier WHERE key = '${barrier}'`));
    if (paused > 0) break;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.equal(paused, 1, "التشغيل الأول وقف عند نقطة الوقفة");

  const firstId = JSON.parse(
    sql(`SELECT id FROM backup_runs WHERE status = 'pending' ORDER BY at DESC LIMIT 1`),
  )[0].results[0].id;
  assert.ok(firstId, "فيه صف pending للتشغيل الأول");

  // الحجز بينتهي (زي ما بيحصل لما التشغيل يطول).
  sql(`UPDATE backup_runs SET locked_until = '2000-01-01T00:00:00.000Z' WHERE id = '${firstId}'`);

  // تشغيل تاني بياخد الملكية ويخلص.
  const second = await post("/v1/admin/backup-run?force=1", {}, { "x-migrate-token": MIGRATE });
  assert.equal(second.status, 200, `التشغيل التاني فشل: ${second.status} ${await second.clone().text()}`);
  const secondBody = await second.json();
  assert.equal(secondBody.verified, true, `التشغيل التاني لازم يتحقق: ${JSON.stringify(secondBody)}`);
  const secondId = JSON.parse(
    sql(`SELECT id FROM backup_runs WHERE status = 'verified' ORDER BY at DESC LIMIT 1`),
  )[0].results[0].id;
  assert.notEqual(secondId, firstId, "تشغيلين مختلفين");

  // الأول بيكمّل بعد ما فقد الحجز: ما يقدرش يغيّر حالة النسخة.
  sql(`INSERT OR IGNORE INTO _test_barrier (key, tag) VALUES ('${barrier}', 'go:${barrier}')`);
  const firstResponse = await first;
  assert.notEqual(firstResponse.status, 200, `التشغيل اللي فقد حجزه ما ينفعش ينجح: ${firstResponse.status}`);

  const firstRow = JSON.parse(sql(`SELECT status, note, lease FROM backup_runs WHERE id = '${firstId}'`))[0].results[0];
  assert.equal(firstRow.status, "failed", `حالة التشغيل الأول: ${JSON.stringify(firstRow)}`);
  assert.match(firstRow.lease ?? "", /^stale:/, `الحجز اتسحب: ${JSON.stringify(firstRow)}`);
  const secondRow = JSON.parse(sql(`SELECT status, file_key FROM backup_runs WHERE id = '${secondId}'`))[0].results[0];
  assert.equal(secondRow.status, "verified", `التشغيل التاني زي ما هو: ${JSON.stringify(secondRow)}`);
  assert.match(secondRow.file_key ?? "", new RegExp(`run-${secondId}/manifest.json$`), "الـmanifest بتاع التشغيل التاني");
});
