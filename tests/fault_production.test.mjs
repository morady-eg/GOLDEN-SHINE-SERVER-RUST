/**
 * إثبات إن حقن الأعطال ما بيشتغلش في وضع الإنتاج.
 * بيشتغل على سيرفر تاني مرفوع بـ ENVIRONMENT=production وبناء **من غير** ميزة
 * `fault-injection` (نفس بناء النشر).
 */
import test from "node:test";
import assert from "node:assert/strict";

import { sql } from "./local-sql.mjs";

const BASE = process.env.PROD_BASE_URL ?? "http://127.0.0.1:8788";
const MIGRATE = process.env.MIGRATE_TOKEN ?? "local-dev-migrate-token";
const BOOTSTRAP = process.env.BOOTSTRAP_TOKEN ?? "local-dev-bootstrap-token";
const PASSWORD = "Staging-Pass-1";
const TEMP_PASSWORD = "Temp-Pass-2026!";

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: JSON.stringify(body),
  });

test("في الإنتاج: هيدر x-fault بيتجاهل تمامًا", async () => {
  await post("/v1/admin/migrate", {}, { "x-migrate-token": MIGRATE });

  // عطل التأسيس: لازم يتجاهل ويعمل التأسيس عادي
  const bootstrap = await post("/v1/bootstrap", { mobile: "01000000201", password: TEMP_PASSWORD },
    { "x-bootstrap-token": BOOTSTRAP, "x-fault": "bootstrap" });
  assert.equal(bootstrap.status, 201);

  // الكلمة المؤقتة بتتغير قبل أي شغل (السيرفر بيفرض ده).
  const tempLogin = await post("/v1/auth/login", {
    mobile: "01000000201", password: TEMP_PASSWORD, device_fingerprint: "device-prod-0000000001",
  });
  assert.equal(tempLogin.status, 200);
  const rotate = await post("/v1/auth/password",
    { current_password: TEMP_PASSWORD, new_password: PASSWORD },
    { authorization: `Bearer ${(await tempLogin.json()).token}` });
  assert.equal(rotate.status, 200);

  const login = await post("/v1/auth/login", {
    mobile: "01000000201", password: PASSWORD, device_fingerprint: "device-prod-0000000001",
  }, { "x-fault": "attempts" });
  assert.equal(login.status, 200, "عطل العدّاد لازم يتجاهل في الإنتاج");
  const token = (await login.json()).token;

  // عطل التدقيق: لازم يتجاهل ويتعمل المستخدم
  const created = await post("/v1/users", {
    mobile: "01000000202", role_code: "employee", password: "Employee-Pass-1",
  }, { authorization: `Bearer ${token}`, "x-fault": "audit" });
  assert.equal(created.status, 201);

  const userLogin = await post("/v1/auth/login", {
    mobile: "01000000202", password: "Employee-Pass-1", device_fingerprint: "device-prod-0000000002",
  }, { "x-fault": "permissions" });
  assert.equal(userLogin.status, 200);
});

test("في الإنتاج: إعادة التعيين ما بترجّعش كود في الاستجابة", async () => {
  const res = await post("/v1/auth/reset", { mobile: "01000000202" });
  assert.equal(res.status, 200);
  const body = await res.json();
  assert.equal(body.ok, true);
  assert.equal(body.dev_code, undefined, "ممنوع أي كود يرجع في الاستجابة في الإنتاج");

  // ومحاولة تأكيد بكود مخمّن بترفض
  const confirm = await post("/v1/auth/reset/confirm", {
    mobile: "01000000202", code: "12345678", new_password: "Brand-New-Pass-9",
  });
  assert.notEqual(confirm.status, 200);
});

test("في الإنتاج: الجهاز الجديد محتاج موافقة مدير التشغيل", async () => {
  // أول جهاز للحساب اتعمل في الاختبار الأول (device-prod-0000000002 للموظف 01000000202)
  const first = await post("/v1/auth/login", {
    mobile: "01000000202", password: "Employee-Pass-1", device_fingerprint: "device-prod-0000000002",
  });
  assert.equal(first.status, 200, "نفس الجهاز الأول بيدخل عادي");

  // لقطة قبل محاولة الجهاز الجديد: آخر دخول، عدد تدقيق الدخول، وآخر محاولة.
  const deviceUser = sql(`SELECT user_id FROM devices WHERE fingerprint = 'device-prod-0000000002'`);
  const userId = (deviceUser.match(/"user_id":\s*"([^"]+)"/) || [])[1];
  assert.ok(userId, `معرّف المستخدم مش موجود: ${deviceUser}`);
  const snapshot = () => ({
    lastLogin: sql(`SELECT COALESCE(last_login_at, '') AS v FROM users WHERE id = '${userId}'`).match(/"v":\s*"([^"]*)"/)?.[1] ?? "",
    logins: Number(sql(`SELECT count(*) AS c FROM audit_log WHERE action = 'auth.login' AND actor_user_id = '${userId}'`).match(/"c":\s*(\d+)/)?.[1] ?? -1),
    lastAttempt: Number(sql(`SELECT success AS c FROM login_attempts ORDER BY rowid DESC LIMIT 1`).match(/"c":\s*(\d+)/)?.[1] ?? -1),
  });
  const before = snapshot();

  // جهاز جديد للحساب نفسه: لازم يترفض ويطلب اعتماد
  const second = await post("/v1/auth/login", {
    mobile: "01000000202", password: "Employee-Pass-1", device_fingerprint: "device-prod-second-000001",
  });
  assert.equal(second.status, 403);
  const body = await second.json();
  assert.equal(body.error.code, "device_needs_approval");
  assert.ok(body.error.device_id, "الرد لازم فيه معرّف الجهاز المطلوب اعتماده");

  // بند ٢: الرد ٤٠٣ ما بيسجّلش دخول ناجح — الدليل من القاعدة نفسها.
  const after = snapshot();
  assert.equal(after.lastLogin, before.lastLogin, `آخر دخول ما اتغيّرش بعد ٤٠٣: ${JSON.stringify({ before, after })}`);
  assert.equal(after.logins, before.logins, `مفيش سطر auth.login جديد بعد ٤٠٣: ${JSON.stringify({ before, after })}`);
  assert.equal(after.lastAttempt, 0, `محاولة الجهاز المعلّق لازم success = 0: ${JSON.stringify(after)}`);

  // مدير التشغيل يعتمده
  const opsLogin = await post("/v1/auth/login", {
    mobile: "01000000201", password: PASSWORD, device_fingerprint: "device-prod-0000000001",
  });
  assert.equal(opsLogin.status, 200);
  const opsToken = (await opsLogin.json()).token;

  // سباق حقيقي على جهاز pending: طلبا اعتماد في نفس اللحظة.
  const both = await Promise.all([
    post(`/v1/devices/${body.error.device_id}/approve`, {}, { authorization: `Bearer ${opsToken}` }),
    post(`/v1/devices/${body.error.device_id}/approve`, {}, { authorization: `Bearer ${opsToken}` }),
  ]);
  const codes = both.map((res) => res.status).sort();
  assert.deepEqual(codes, [200, 409], `نتايج الاعتماد المتزامن كانت ${codes}`);

  const retry = await post("/v1/auth/login", {
    mobile: "01000000202", password: "Employee-Pass-1", device_fingerprint: "device-prod-second-000001",
  });
  assert.equal(retry.status, 200, "بعد الاعتماد الدخول بيمشي");

  // إشعار طلب الاعتماد نوعه device_new_login كمان، فالمميز هنا العنوان:
  // المطلوب «دخول من جهاز جديد» بعد الاعتماد، مش «طلب اعتماد جهاز جديد».
  const list = await fetch(`${BASE}/v1/me/notifications`, {
    headers: { authorization: `Bearer ${opsToken}` },
  });
  assert.equal(list.status, 200);
  const notes = await list.json();
  // نص الإشعار مبقى فيه رقم موبايل (مفيش PII)، والمعرّف في الحقل data.
  const arrived = notes.find((note) =>
    note.title === "دخول من جهاز جديد" && String(note.data).includes(body.error.device_id));
  assert.ok(arrived, "بعد الاعتماد لازم يوصل إشعار أول دخول ناجح للجهاز ده");
});

test("مراجعة P1-٢: أول جهاز للحساب بيتحسم ذريًا — جهاز واحد بس بياخد الاعتماد", async () => {
  // حساب جديد بلا أي جهاز، وبعدين طلبَي دخول **متزامنين** بجهازين مختلفين.
  // القراءة المسبقة لوحدها كانت بتخلي الاتنين يشوفوا «مفيش أجهزة» ويتعمدوا.
  const opsLogin = await post("/v1/auth/login", {
    mobile: "01000000201", password: PASSWORD, device_fingerprint: "device-prod-0000000001",
  });
  assert.equal(opsLogin.status, 200);
  const opsToken = (await opsLogin.json()).token;
  const headers = { authorization: `Bearer ${opsToken}` };

  // كل جولة على حساب جديد بلا أجهزة: قاعدة «أول جهاز» بتخص الحساب، فإعادة
  // استخدام نفس الحساب بعد اعتماد جهاز بتخلي كل الأجهزة الجديدة معلّقة (سلوك صحيح
  // لكنه مش موضوع الاختبار). الموبايل ١١ رقم وفريد لكل تشغيل ولكل جولة.
  const runDigits = String(Math.floor(Math.random() * 1000000)).padStart(6, "0");
  for (let round = 0; round < 5; round += 1) {
    const mobile = `0100${runDigits}${round}`;
    const created = await post("/v1/users", {
      mobile, role_code: "employee", password: "Employee-Pass-1",
    }, headers);
    assert.equal(created.status, 201, `إنشاء الحساب في الجولة ${round}: ${created.status}`);

    const attempt = (fingerprint) =>
      post("/v1/auth/login", {
        mobile, password: "Employee-Pass-1", device_fingerprint: fingerprint,
      });
    const results = await Promise.all([
      attempt(`device-race-${round}-a-0001`),
      attempt(`device-race-${round}-b-0001`),
    ]);
    const statuses = results.map((response) => response.status).sort();
    assert.deepEqual(
      statuses,
      [200, 403],
      `جولة ${round}: لازم جهاز واحد يدخل والتاني يطلب اعتماد — كانت ${statuses}`,
    );
    const rejected = results.find((response) => response.status === 403);
    const body = await rejected.json();
    assert.equal(body.error.code, "device_needs_approval", `سبب الرفض في الجولة ${round}`);

    const approved = await post(`/v1/devices/${body.error.device_id}/approve`, {}, headers);
    assert.ok([200, 409].includes(approved.status), `اعتماد الجهاز: ${approved.status}`);
  }
});
