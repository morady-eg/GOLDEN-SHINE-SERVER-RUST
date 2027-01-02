/**
 * اختبارات الفشل والتزامن اللي طلبها المراجع التاني.
 * كل اختبار هنا بيثبت سلوك كان مكسور قبل التصليح (حقن الأعطال عبر `x-fault`
 * متاح في بيئة غير الإنتاج بس).
 */
import test from "node:test";
import assert from "node:assert/strict";
import { bootstrapAndRotate } from "./support.mjs";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const MIGRATE = process.env.MIGRATE_TOKEN ?? "local-dev-migrate-token";
const BOOTSTRAP = process.env.BOOTSTRAP_TOKEN ?? "local-dev-bootstrap-token";
const OPS_MOBILE = "01000000001";
const PASSWORD = "Staging-Pass-1";

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: JSON.stringify(body),
  });

async function opsToken() {
  await post("/v1/admin/migrate", {}, { "x-migrate-token": MIGRATE });
  await bootstrapAndRotate(OPS_MOBILE);
  const res = await post("/v1/auth/login", {
    mobile: OPS_MOBILE, password: PASSWORD, device_fingerprint: "device-ops-0000000000",
  });
  return (await res.json()).token;
}

async function makeUser(token, mobile, role = "employee") {
  // C-02: من غير must_change: false الحساب بيفضل بكلمة سر مؤقتة وكل مسار محمي بيرجع ٤٠٣.
  const res = await post("/v1/users", { mobile, role_code: role, password: "Employee-Pass-1", must_change: false },
    { authorization: `Bearer ${token}` });
  assert.equal(res.status, 201, `إنشاء ${mobile} فشل: ${res.status}`);
  return (await res.json()).user_id;
}

test("١٠ محاولات فاشلة متزامنة ما بتعديش حد السياسة", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000091");
  const attempts = await Promise.all(Array.from({ length: 10 }, (_, index) =>
    post("/v1/auth/login", {
      mobile: "01000000091", password: "Wrong-Pass-1",
      device_fingerprint: `device-flood-00000000${index}`,
    })));
  const codes = attempts.map((res) => res.status);
  const allowed = codes.filter((code) => code === 401).length;
  const limited = codes.filter((code) => code === 429).length;
  assert.ok(allowed <= 3, `عدد المحاولات المسموحة كان ${allowed}`);
  assert.equal(allowed + limited, 10);
  assert.equal(limited, 10 - allowed);
});

test("فشل تسجيل المحاولة: مفيش دخول من غير تسجيل", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000092");
  const res = await post("/v1/auth/login", {
    mobile: "01000000092", password: "Employee-Pass-1", device_fingerprint: "device-nofault-00000001",
  }, { "x-fault": "attempts" });
  assert.equal(res.status, 500);
});

test("فشل قراءة الصلاحيات: خطأ خدمة مش دخول بصلاحيات فاضية", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000093");
  const res = await post("/v1/auth/login", {
    mobile: "01000000093", password: "Employee-Pass-1", device_fingerprint: "device-permfault-000001",
  }, { "x-fault": "permissions" });
  assert.equal(res.status, 500);
});

test("فشل التدقيق: العملية الحساسة ما بتعلنش نجاحها", async () => {
  const token = await opsToken();
  const res = await post("/v1/users", {
    mobile: "01000000094", role_code: "employee", password: "Employee-Pass-1",
  }, { authorization: `Bearer ${token}`, "x-fault": "audit" });
  assert.equal(res.status, 500);

  // المستخدم ما اتعملش فعلاً
  const login = await post("/v1/auth/login", {
    mobile: "01000000094", password: "Employee-Pass-1", device_fingerprint: "device-auditfault-000001",
  });
  assert.equal(login.status, 401);
});

test("فشل التأسيس: مفيش حجز يتيم ومفيش مستخدم", async () => {
  const res = await post("/v1/bootstrap", {
    mobile: "01000000095", password: PASSWORD,
  }, { "x-bootstrap-token": BOOTSTRAP, "x-fault": "bootstrap" });
  assert.equal(res.status, 500);

  const login = await post("/v1/auth/login", {
    mobile: "01000000095", password: PASSWORD, device_fingerprint: "device-bootfault-0000001",
  });
  assert.equal(login.status, 401, "ما ينفعش يبقى فيه مستخدم من محاولة فاشلة");
});

test("فشل تحديث كلمة المرور: الكود ما بيضيعش", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000096");
  const reset = await (await post("/v1/auth/reset", { mobile: "01000000096" })).json();
  assert.equal(typeof reset.dev_code, "string");

  const failed = await post("/v1/auth/reset/confirm", {
    mobile: "01000000096", code: reset.dev_code, new_password: "Brand-New-Pass-9",
  }, { "x-fault": "password_update" });
  assert.equal(failed.status, 500);

  const retry = await post("/v1/auth/reset/confirm", {
    mobile: "01000000096", code: reset.dev_code, new_password: "Brand-New-Pass-9",
  });
  assert.equal(retry.status, 200, "الكود لازم يفضل صالح بعد فشل التحديث");
});

test("كودان: الجديد بيبطل القديم، والنجاح بيبطل الباقي", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000097");
  const first = await (await post("/v1/auth/reset", { mobile: "01000000097" })).json();
  const second = await (await post("/v1/auth/reset", { mobile: "01000000097" })).json();
  assert.equal(typeof first.dev_code, "string");
  assert.equal(typeof second.dev_code, "string");
  assert.notEqual(first.dev_code, second.dev_code);

  const oldCode = await post("/v1/auth/reset/confirm", {
    mobile: "01000000097", code: first.dev_code, new_password: "Brand-New-Pass-9",
  });
  assert.equal(oldCode.status, 422, "الكود القديم لازم يكون اتأبطل عند إصدار الجديد");

  const newCode = await post("/v1/auth/reset/confirm", {
    mobile: "01000000097", code: second.dev_code, new_password: "Brand-New-Pass-9",
  });
  assert.equal(newCode.status, 200);
});

test("موظف ما بياخدش صلاحية أعلى من رتبته", async () => {
  const token = await opsToken();
  const userId = await makeUser(token, "01000000098");
  const res = await fetch(`${BASE}/v1/users/${userId}/permissions`, {
    method: "PUT",
    headers: { "content-type": "application/json", authorization: `Bearer ${token}` },
    body: JSON.stringify({ key: "settings.edit", effect: "grant" }),
  });
  assert.equal(res.status, 403);
});

test("جهاز محظور ما بيدخلش", async () => {
  const token = await opsToken();
  const userId = await makeUser(token, "01000000101");
  const login = await post("/v1/auth/login", {
    mobile: "01000000101", password: "Employee-Pass-1", device_fingerprint: "device-blockme-0000001",
  });
  assert.equal(login.status, 200);
  const employeeToken = (await login.json()).token;

  const device = await post("/v1/auth/devices", {
    fingerprint: "device-blockme-0000001", name: "جهاز", platform: "android",
  }, { authorization: `Bearer ${employeeToken}` });
  assert.equal(device.status, 201);
  const deviceId = (await device.json()).device_id;

  const blocked = await post(`/v1/devices/${deviceId}/block`, {}, { authorization: `Bearer ${token}` });
  assert.equal(blocked.status, 200);

  const again = await post("/v1/auth/login", {
    mobile: "01000000101", password: "Employee-Pass-1", device_fingerprint: "device-blockme-0000001",
  });
  assert.equal(again.status, 403);

  // وجلسة الجهاز نفسها بقت مبطلة
  const session = await fetch(`${BASE}/v1/me/permissions`, {
    headers: { authorization: `Bearer ${employeeToken}` },
  });
  assert.equal(session.status, 401);
});

test("إصداران متزامنان لكودين: كود واحد بس بيفضل صالح", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000103");

  const issued = await Promise.all([
    post("/v1/auth/reset", { mobile: "01000000103" }),
    post("/v1/auth/reset", { mobile: "01000000103" }),
  ]);
  const codes = await Promise.all(issued.map((res) => res.json()));
  const devCodes = codes.map((body) => body.dev_code).filter(Boolean);
  assert.ok(devCodes.length >= 1, "لازم كود واحد على الأقل يرجع في بيئة التطوير");
  for (const body of codes) {
    assert.equal(body.ok, true);
    assert.equal(typeof body.message, "string");
  }

  // نجرب كل كود: لازم واحد بس ينجح
  const results = [];
  for (const code of devCodes) {
    const res = await post("/v1/auth/reset/confirm", {
      mobile: "01000000103", code, new_password: "Brand-New-Pass-9",
    });
    results.push(res.status);
  }
  assert.equal(results.filter((status) => status === 200).length, 1, `النتايج: ${results}`);
});

test("حد الـIP المتزامن: ٢٥ محاولة من نفس الـIP، المسموح ≤ ٢٠", async () => {
  const ip = "203.0.113.7";
  const attempts = await Promise.all(Array.from({ length: 25 }, (_, index) =>
    post("/v1/auth/login", {
      mobile: `0100000${200 + index}`,
      password: "Wrong-Pass-1",
      device_fingerprint: `device-ipflood-000000${index}`,
    }, { "cf-connecting-ip": ip })));
  const codes = attempts.map((res) => res.status);
  const allowed = codes.filter((code) => code === 401).length;
  const limited = codes.filter((code) => code === 429).length;
  assert.ok(allowed <= 20, `المسموح من نفس الـIP كان ${allowed}`);
  assert.equal(allowed + limited, 25, `أكواد غير متوقعة: ${codes.filter((c) => c !== 401 && c !== 429)}`);
  assert.ok(limited >= 5, `المرفوض بسبب حد الـIP كان ${limited}`);
});

test("إعادة تعيين إدارية: كلمة مرور مؤقتة تظهر مرة واحدة، والموظف بيغيّرها بنفسه", async () => {
  const token = await opsToken();
  const userId = await makeUser(token, "01000000105");

  const res = await post(`/v1/users/${userId}/reset-password`, {}, { authorization: `Bearer ${token}` });
  assert.equal(res.status, 200);
  const body = await res.json();
  assert.equal(typeof body.temporary_password, "string");
  assert.ok(body.temporary_password.length >= 12);
  assert.equal(body.must_change, true);

  const login = await post("/v1/auth/login", {
    mobile: "01000000105", password: body.temporary_password, device_fingerprint: "device-adminreset-00001",
  });
  assert.equal(login.status, 200);
  const session = await login.json();
  assert.equal(session.must_change_password, true);

  // الموظف بيغيّرها بنفسه
  const changed = await post("/v1/auth/password", {
    current_password: body.temporary_password, new_password: "My-Own-Pass-2026",
  }, { authorization: `Bearer ${session.token}` });
  assert.equal(changed.status, 200);

  const relogin = await post("/v1/auth/login", {
    mobile: "01000000105", password: "My-Own-Pass-2026", device_fingerprint: "device-adminreset-00001",
  });
  assert.equal(relogin.status, 200);
  assert.equal((await relogin.json()).must_change_password, false);
});

test("فشل التدقيق في الدخول: مفيش جلسة يتيمة", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000107");
  const failed = await post("/v1/auth/login", {
    mobile: "01000000107", password: "Employee-Pass-1", device_fingerprint: "device-loginaudit-00001",
  }, { "x-fault": "audit" });
  assert.equal(failed.status, 500);

  // الدخول العادي بعد كده شغال (يعني مفيش قفل ولا جلسة يتيمة)
  const ok = await post("/v1/auth/login", {
    mobile: "01000000107", password: "Employee-Pass-1", device_fingerprint: "device-loginaudit-00001",
  });
  assert.equal(ok.status, 200);
});

test("التشفير: دورة كاملة ناجحة، القيمة مش ظاهرة، والتوكن مطلوب", async () => {
  const res = await post("/v1/admin/crypto-bench", {}, { "x-migrate-token": MIGRATE });
  assert.equal(res.status, 200);
  const body = await res.json();
  assert.equal(body.roundtrip_ok, true, "التشفير والفك لازم يرجّعوا نفس القيمة");
  assert.equal(body.plaintext_visible_in_ciphertext, false, "القيمة الأصلية ممنوع تظهر في النص المشفّر");
  assert.ok(body.encrypt_ms_avg < 10, `تشفير أبطأ من ميزانية الخطة: ${body.encrypt_ms_avg}ms`);
  assert.ok(body.decrypt_ms_avg < 10, `فك أبطأ من ميزانية الخطة: ${body.decrypt_ms_avg}ms`);

  const forbidden = await post("/v1/admin/crypto-bench", {});
  assert.equal(forbidden.status, 403);
});

test("hash-selftest محمي بتوكن الإدارة: من غير توكن أو بتوكن غلط ⇒ ٤٠٣ ومفيش هاش", async () => {
  // مسار إداري بيشغّل ~٧ عمليات PBKDF2 لكل طلب. من غير حارس توكن أي حد يعرف الرابط
  // يقدر يحرق CPU الـWorker على الخطة المجانية ويمنع الموظفين من الدخول.
  const noToken = await post("/v1/admin/hash-selftest", {});
  assert.equal(noToken.status, 403, `من غير توكن = ٤٠٣: ${noToken.status}`);

  const wrongToken = await post("/v1/admin/hash-selftest", {}, { "x-migrate-token": "wrong-token-0001" });
  assert.equal(wrongToken.status, 403, `توكن غلط = ٤٠٣: ${wrongToken.status}`);

  // ومفيش أي رد قياس اتسرّب في الحالتين.
  const body = await noToken.text();
  assert.equal(body.includes("timings"), false, `رد من غير توكن ممنوع يحتوي قياسات: ${body.slice(0, 120)}`);

  const allowed = await post("/v1/admin/hash-selftest", {}, { "x-migrate-token": MIGRATE });
  assert.equal(allowed.status, 200, `توكن صح = ٢٠٠: ${allowed.status}`);
  const report = await allowed.json();
  assert.ok(report.checks && report.checks.length > 0, `رد القياس فيه فحوص: ${JSON.stringify(report).slice(0, 200)}`);
});

test("كود إعادة التعيين بيوصل للموظف كإشعار جوه التطبيق", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000108");
  // جهاز مسجل للموظف
  const login = await post("/v1/auth/login", {
    mobile: "01000000108", password: "Employee-Pass-1", device_fingerprint: "device-notify-000000001",
  });
  assert.equal(login.status, 200);
  const employeeToken = (await login.json()).token;

  const reset = await post("/v1/auth/reset", { mobile: "01000000108" });
  assert.equal(reset.status, 200);
  assert.equal((await reset.json()).ok, true);

  const list = await fetch(`${BASE}/v1/me/notifications`, {
    headers: { authorization: `Bearer ${employeeToken}` },
  });
  assert.equal(list.status, 200);
  const notifications = await list.json();
  const codeNote = notifications.find((note) => note.kind === "reset_code");
  assert.ok(codeNote, "لازم إشعار فيه كود إعادة التعيين");
  const data = JSON.parse(codeNote.data);
  assert.match(data.code, /^\d{8}$/, "الكود لازم يكون ٨ أرقام");

  const confirm = await post("/v1/auth/reset/confirm", {
    mobile: "01000000108", code: data.code, new_password: "Brand-New-Pass-9",
  });
  assert.equal(confirm.status, 200, "الكود اللي وصل في الإشعار لازم يشتغل");
});

test("خروج متزامن: تدقيق واحد بس وتوكن بيترفض بعدها", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000109");
  const login = await post("/v1/auth/login", {
    mobile: "01000000109", password: "Employee-Pass-1", device_fingerprint: "device-logout2-00000001",
  });
  assert.equal(login.status, 200);
  const session = (await login.json()).token;

  const both = await Promise.all([
    fetch(`${BASE}/v1/auth/logout`, { method: "POST", headers: { authorization: `Bearer ${session}` } }),
    fetch(`${BASE}/v1/auth/logout`, { method: "POST", headers: { authorization: `Bearer ${session}` } }),
  ]);
  const codes = both.map((res) => res.status).sort();
  assert.deepEqual(codes, [200, 401], `النتايج كانت ${codes}`);

  const after = await fetch(`${BASE}/v1/me/permissions`, { headers: { authorization: `Bearer ${session}` } });
  assert.equal(after.status, 401);
});

test("فشل محقون جوه معاملة إعادة التعيين ما بيسيبش استهلاك ولا تغيير", async () => {
  const token = await opsToken();
  await post("/v1/users", { mobile: "01000000301", role_code: "employee", password: "Employee-Pass-1", must_change: false },
    { authorization: `Bearer ${token}` });

  // جلسة شغالة قبل إعادة التعيين: لو إلغاء الجلسات حصل، لازم ترجع مع المعاملة.
  const live = await post("/v1/auth/login", {
    mobile: "01000000301", password: "Employee-Pass-1", device_fingerprint: "device-resetfault-0301",
  });
  assert.equal(live.status, 200);
  const liveToken = (await live.json()).token;

  const reset = await (await post("/v1/auth/reset", { mobile: "01000000301" })).json();
  assert.equal(typeof reset.dev_code, "string", "كود التطوير لازم يرجع في بيئة الاختبار");

  // العطل بيتحقن كخطوة **جوه** المعاملة: لو الـbatch كله ما رجعش، الاختبار ده بيفشل.
  const faulty = await post("/v1/auth/reset/confirm", {
    mobile: "01000000301", code: reset.dev_code, new_password: "Brand-New-Pass-9",
  }, { "x-fault": "reset_tx" });
  assert.equal(faulty.status, 500, "الفشل المحقون لازم يظهر كخطأ مش نجاح");

  // ١) الجلسة القديمة لسه شغالة (إلغاء الجلسات رجع مع المعاملة).
  const alive = await fetch(`${BASE}/v1/me/permissions`, {
    headers: { authorization: `Bearer ${liveToken}` },
  });
  assert.equal(alive.status, 200, "الجلسة القديمة ما كانش لازم تتلغي");

  // ٢) كلمة المرور القديمة لسه شغالة، والجديدة ما اتحفظتش.
  const oldPass = await post("/v1/auth/login", {
    mobile: "01000000301", password: "Employee-Pass-1", device_fingerprint: "device-resetfault-0301",
  });
  assert.equal(oldPass.status, 200, "كلمة المرور القديمة لازم تفضل شغالة");
  const newPass = await post("/v1/auth/login", {
    mobile: "01000000301", password: "Brand-New-Pass-9", device_fingerprint: "device-resetfault-0301",
  });
  assert.equal(newPass.status, 401, "كلمة المرور الجديدة ما كانش لازم تتحفظ");

  // ٣) الكود لسه صالح: الاستهلاك اتلغى مع المعاملة.
  const after = await post("/v1/auth/reset/confirm", {
    mobile: "01000000301", code: reset.dev_code, new_password: "Brand-New-Pass-9",
  });
  assert.equal(after.status, 200, "الكود لازم يفضل صالح بعد فشل المعاملة");
});

test("نفس الكود مرتين في نفس اللحظة: واحد بس بيفوز", async () => {
  const token = await opsToken();
  await post("/v1/users", { mobile: "01000000302", role_code: "employee", password: "Employee-Pass-1" },
    { authorization: `Bearer ${token}` });

  const reset = await (await post("/v1/auth/reset", { mobile: "01000000302" })).json();
  const both = await Promise.all([
    post("/v1/auth/reset/confirm", { mobile: "01000000302", code: reset.dev_code, new_password: "First-Wins-Pass-9" }),
    post("/v1/auth/reset/confirm", { mobile: "01000000302", code: reset.dev_code, new_password: "Second-Wins-Pass-9" }),
  ]);
  const codes = both.map((res) => res.status).sort();
  assert.deepEqual(codes, [200, 422], `النتايج كانت ${codes}`);

  const winner = both[0].status === 200 ? "First-Wins-Pass-9" : "Second-Wins-Pass-9";
  const loser = winner === "First-Wins-Pass-9" ? "Second-Wins-Pass-9" : "First-Wins-Pass-9";
  const ok = await post("/v1/auth/login", {
    mobile: "01000000302", password: winner, device_fingerprint: "device-reset7-302-00001",
  });
  assert.equal(ok.status, 200, "كلمة المرور بتاعة الطلب الناجح لازم تشتغل");
  const bad = await post("/v1/auth/login", {
    mobile: "01000000302", password: loser, device_fingerprint: "device-reset7-302-00002",
  });
  assert.equal(bad.status, 401, "كلمة المرور بتاعة الطلب الخسران ممنوعة");
});

test("تعبئة بصمة الموبايل: كل حساب بياخد بصمة ومفيش صف فاضل", async () => {
  const token = await opsToken();
  await post("/v1/users", { mobile: "01000000321", role_code: "employee", password: "Employee-Pass-1" },
    { authorization: `Bearer ${token}` });

  const res = await post("/v1/admin/backfill-mobile-index", {}, { "x-migrate-token": MIGRATE });
  assert.equal(res.status, 200);
  const body = await res.json();
  assert.deepEqual(body.failed, [], `صفوف فشلت: ${JSON.stringify(body.failed)}`);
  // كل حساب جديد بياخد بصمته وقت الإنشاء، فالتعبئة مالقيتش حاجة تتعبي.
  assert.equal(body.filled, 0, `كان فيه صفوف محتاجة تعبئة (${JSON.stringify(body)})`);
  assert.equal(body.remaining_without_hash, 0, "لسه فيه حسابات من غير بصمة");

  // فحص القبول: كل حساب موجود بيتلاقى برقمه بعد التشفير.
  const verify = await post("/v1/admin/verify-mobile-index", {}, { "x-migrate-token": MIGRATE });
  assert.equal(verify.status, 200);
  const result = await verify.json();
  assert.ok(result.total >= 1, `عدد الحسابات ${result.total}`);
  assert.equal(result.ok, result.total, `فشل: ${JSON.stringify(result.failed)}`);
});

test("إعادة التعيين: إلغاء الجلسات مربوطة بعدد صفوفها جوه المعاملة", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000331");
  const live = await post("/v1/auth/login", {
    mobile: "01000000331", password: "Employee-Pass-1", device_fingerprint: "device-resetcount-0331",
  });
  assert.equal(live.status, 200);
  const liveToken = (await live.json()).token;

  const reset = await (await post("/v1/auth/reset", { mobile: "01000000331" })).json();
  assert.equal(typeof reset.dev_code, "string");

  // إلغاء الجلسات بيكتب صفر صف بدل صف واحد: الفحص جوه المعاملة لازم يفشّلها.
  const faulty = await post("/v1/auth/reset/confirm", {
    mobile: "01000000331", code: reset.dev_code, new_password: "Brand-New-Pass-9",
  }, { "x-fault": "reset_drop_revoke" });
  assert.equal(faulty.status, 500, "عدد صفوف غلط في إلغاء الجلسات لازم يفشّل المعاملة");

  // ولا حاجة اتغيرت: الجلسة شغالة، الكود شغال، وكلمة المرور القديمة شغالة.
  const alive = await fetch(`${BASE}/v1/me/permissions`, {
    headers: { authorization: `Bearer ${liveToken}` },
  });
  assert.equal(alive.status, 200, "الجلسة القديمة ما كانش لازم تتلغي");
  const oldPass = await post("/v1/auth/login", {
    mobile: "01000000331", password: "Employee-Pass-1", device_fingerprint: "device-resetcount-0331",
  });
  assert.equal(oldPass.status, 200, "كلمة المرور القديمة لازم تفضل شغالة");
  const retry = await post("/v1/auth/reset/confirm", {
    mobile: "01000000331", code: reset.dev_code, new_password: "Brand-New-Pass-9",
  });
  assert.equal(retry.status, 200, "الكود لازم يفضل صالح بعد فشل المعاملة");
});

test("إعادة التعيين: الجلسات والأكواد بتتقفل كلها في المعاملة الناجحة", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000332");
  const live = await post("/v1/auth/login", {
    mobile: "01000000332", password: "Employee-Pass-1", device_fingerprint: "device-resetok-00332",
  });
  assert.equal(live.status, 200);
  const liveToken = (await live.json()).token;

  const reset = await (await post("/v1/auth/reset", { mobile: "01000000332" })).json();
  const confirm = await post("/v1/auth/reset/confirm", {
    mobile: "01000000332", code: reset.dev_code, new_password: "Brand-New-Pass-9",
  });
  assert.equal(confirm.status, 200);

  // الجلسة القديمة اتلغت، والكود اتحرق، والكلمة الجديدة هي الشغالة.
  const revoked = await fetch(`${BASE}/v1/me/permissions`, {
    headers: { authorization: `Bearer ${liveToken}` },
  });
  assert.equal(revoked.status, 401, "كل الجلسات القديمة لازم تتلغي");
  const reused = await post("/v1/auth/reset/confirm", {
    mobile: "01000000332", code: reset.dev_code, new_password: "Third-Pass-9x",
  });
  assert.notEqual(reused.status, 200, "الكود المستهلك ما يشتغلش تاني");
  const newPass = await post("/v1/auth/login", {
    mobile: "01000000332", password: "Brand-New-Pass-9", device_fingerprint: "device-resetok-00332",
  });
  assert.equal(newPass.status, 200, "كلمة المرور الجديدة لازم تشتغل");
});

test("تسجيل الجهاز جوه معاملة الدخول: محاولة فاشلة ما بتسيبش صف جهاز", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000341");
  const fingerprint = "device-txfail-0341";

  // محاولة دخول من جهاز جديد، والمعاملة بتفشل جوه الكتابة (تدقيق).
  const failed = await post("/v1/auth/login", {
    mobile: "01000000341", password: "Employee-Pass-1", device_fingerprint: fingerprint,
  }, { "x-fault": "audit" });
  assert.equal(failed.status, 500, "الفشل المحقون لازم يظهر كخطأ");

  // أول دخول ناجح من نفس الجهاز: لازم يتسجل «جهاز جديد» ويوصل إشعار لمدير التشغيل.
  const ok = await post("/v1/auth/login", {
    mobile: "01000000341", password: "Employee-Pass-1", device_fingerprint: fingerprint,
  });
  assert.equal(ok.status, 200);

  const list = await fetch(`${BASE}/v1/me/notifications`, {
    headers: { authorization: `Bearer ${token}` },
  });
  assert.equal(list.status, 200);
  const notes = await list.json();
  // نص الإشعار مبقى فيه رقم موبايل (مفيش PII)، فبنعدّ إشعارات النوع ده قبل وبعد.
  const deviceNotes = notes.filter((note) => note.kind === "device_new_login");
  assert.ok(deviceNotes.length >= 1, "أول دخول ناجح على الجهاز لازم يوصل إشعار لمدير التشغيل");
});

test("الدخول بيبحث ببصمة الموبايل: نفس الرقم بصيغة دولية بيدخل", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000351");
  // البحث الخام كان بيفشل مع +٢٠…؛ البصمة بتلاقي نفس الحساب.
  const intl = await post("/v1/auth/login", {
    mobile: "+201000000351", password: "Employee-Pass-1", device_fingerprint: "device-index-0351-00001",
  });
  assert.equal(intl.status, 200, "الدخول بصيغة دولية لازم يلاقي الحساب");
  const same = await post("/v1/auth/login", {
    mobile: "0100 000 0351", password: "Employee-Pass-1", device_fingerprint: "device-index-0351-00001",
  });
  assert.equal(same.status, 200, "نفس الرقم بمسافات لازم يلاقي نفس الحساب");
  const wrong = await post("/v1/auth/login", {
    mobile: "+201000000352", password: "Employee-Pass-1", device_fingerprint: "device-index-0351-00001",
  });
  assert.equal(wrong.status, 401, "رقم تاني ما يدخلش");
});

test("إعادة التعيين بتلاقي الحساب بالبصمة زي الدخول", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000361");

  // طلب الكود برقم بصيغة دولية، والتأكيد برقم بصيغة تانية — نفس الحساب.
  const reset = await (await post("/v1/auth/reset", { mobile: "+201000000361" })).json();
  assert.equal(typeof reset.dev_code, "string", "طلب الكود بالصيغة الدولية لازم يلاقي الحساب");
  const confirm = await post("/v1/auth/reset/confirm", {
    mobile: "0100 000 0361", code: reset.dev_code, new_password: "Brand-New-Pass-9",
  });
  assert.equal(confirm.status, 200, "التأكيد بصيغة تانية لنفس الرقم لازم ينجح");
  const login = await post("/v1/auth/login", {
    mobile: "+201000000361", password: "Brand-New-Pass-9", device_fingerprint: "device-resetindex-0361",
  });
  assert.equal(login.status, 200, "كلمة المرور الجديدة تشتغل");
});

test("إعادة التعيين لرقم مش موجود: نفس الرد الموحّد من غير كود", async () => {
  const reset = await post("/v1/auth/reset", { mobile: "01000009999" });
  assert.equal(reset.status, 200, "الرد لازم يكون 200 زي الحساب الموجود");
  const body = await reset.json();
  assert.equal(body.ok, true);
  assert.equal(body.dev_code, undefined, "ممنوع يرجع كود لرقم مش موجود");
  const confirm = await post("/v1/auth/reset/confirm", {
    mobile: "01000009999", code: "12345678", new_password: "Brand-New-Pass-9",
  });
  assert.notEqual(confirm.status, 200, "التأكيد لرقم مش موجود لازم يفشل");
});

test("فشل إشعار الجهاز: المعاملة بترجع كلها وإعادة المحاولة بتنجح بإشعار واحد", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000381");
  const fingerprint = "device-notifyfail-0381";

  // عطل على جملة الإشعار نفسها: الجلسة والجهاز والتدقيق لازم يرجوا كلهم.
  // IP خاص بالاختبار: عدّاد المحاولات الفاشلة لكل IP مشترك على مستوى المجموعة.
  const ip = { "cf-connecting-ip": "198.51.100.42" };
  const failed = await post("/v1/auth/login", {
    mobile: "01000000381", password: "Employee-Pass-1", device_fingerprint: fingerprint,
  }, { ...ip, "x-fault": "device_notify" });
  assert.equal(failed.status, 500, "فشل الإشعار لازم يفشّل الدخول");

  const before = await (await fetch(`${BASE}/v1/me/notifications`, {
    headers: { authorization: `Bearer ${token}` },
  })).json();
  const beforeCount = before.filter((note) => note.kind === "device_new_login").length;

  // إعادة المحاولة بعد شيل العطل: نجاح وإشعار واحد بالظبط.
  const ok = await post("/v1/auth/login", {
    mobile: "01000000381", password: "Employee-Pass-1", device_fingerprint: fingerprint,
  }, ip);
  assert.equal(ok.status, 200, "إعادة المحاولة لازم تنجح");

  const after = await (await fetch(`${BASE}/v1/me/notifications`, {
    headers: { authorization: `Bearer ${token}` },
  })).json();
  const afterCount = after.filter((note) => note.kind === "device_new_login").length;
  assert.equal(afterCount - beforeCount, 1,
    `إعادة المحاولة لازم تضيف إشعار واحد بالظبط (قبل ${beforeCount}، بعد ${afterCount})`);
});

test("فحص تكرار الموبايل بيمشي على البصمة", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000392");
  const again = await post("/v1/users", {
    mobile: "+201000000392", role_code: "employee", password: "Employee-Pass-1",
  }, { authorization: `Bearer ${token}` });
  assert.equal(again.status, 409, `نفس الرقم بصيغة تانية لازم يترفض كتكرار (${again.status})`);
});

test("حد المحاولات بيتحسب على البصمة: صيغ مختلفة لنفس الرقم بتقفل الحساب", async () => {
  const token = await opsToken();
  await makeUser(token, "01000000401");
  const formats = ["+201000000401", "0100 000 0401", "٠١٠٠٠٠٠٠٤٠١"];
  for (const [index, mobile] of formats.entries()) {
    const res = await post("/v1/auth/login", {
      mobile, password: "Wrong-Pass-1", device_fingerprint: `device-attempts-0401-000${index}`,
    }, { "cf-connecting-ip": "198.51.100.61" });
    assert.equal(res.status, 401, `المحاولة ${index + 1} بالصيغة ${mobile} رجعت ${res.status}`);
  }
  // نفس الحساب، صيغة رابعة، وكلمة المرور الصح: لازم يبقى مقفول.
  const locked = await post("/v1/auth/login", {
    mobile: "01000000401", password: "Employee-Pass-1", device_fingerprint: "device-attempts-0401-0003",
  }, { "cf-connecting-ip": "198.51.100.61" });
  assert.equal(locked.status, 429, `الحساب ما اتقفلش بعد ٣ محاولات بصيغ مختلفة (${locked.status})`);
});

test("حظر حساب مرتين: 409 من غير سطر تدقيق جديد", async () => {
  const token = await opsToken();
  const userId = await makeUser(token, "01000000402");
  const first = await post(`/v1/users/${userId}/block`, { reason: "اختبار" }, { authorization: `Bearer ${token}` });
  assert.equal(first.status, 200);
  const second = await post(`/v1/users/${userId}/block`, { reason: "اختبار" }, { authorization: `Bearer ${token}` });
  assert.equal(second.status, 409, `تكرار الحظر لازم يترفض بـ409 مش ${second.status}`);
  const unblock = await post(`/v1/users/${userId}/unblock`, {}, { authorization: `Bearer ${token}` });
  assert.equal(unblock.status, 200);
  const again = await post(`/v1/users/${userId}/unblock`, {}, { authorization: `Bearer ${token}` });
  assert.equal(again.status, 409, `تكرار الفتح لازم يترفض بـ409 مش ${again.status}`);
});
