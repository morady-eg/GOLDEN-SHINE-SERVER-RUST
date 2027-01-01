/**
 * الجزء ٤ — اختبارات الموانع اللي طلعت في مراجعة الإغلاق (٣٠ ديسمبر ٢٠٢٦).
 * كل اختبار هنا كان بيفشل على الكود القديم:
 * - تعادل ورديتين مفتوحتين (المقارنة كانت بين مسافة وتوقيت بداية).
 * - بصمة في يوم راحة وهي في المراجعة (الراحة والرصيد كانوا بيتحركوا قبل الاعتماد).
 * - تعديل وقت البصمة (التأخير كان بيفضل قديم).
 * - اعتماد المشرف ثم ops (كان مسار تاني مش بينفذ نفس المراجعة).
 * - يوم الراحة الثابت (كان إعداد ممكن يلغي القاعدة).
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const JOB = "11111111-1111-4111-8111-111111111111";
// كود السويت الثابت (42): بيحل محل آخر رقمين من الوقت اللي كان بيتغير كل تشغيل.
// اللاحقة في الموبايل والرقم القومي = كود السويت + رقم الحالة، فالسويتات ما بتتصادمش مع
// بعض في نفس القاعدة (كانت بتتصادم لأن كلها كانت بتاخد نفس رقم الوقت)، والتشغيل بقى حتمي.
const RUN = String(10 + Math.floor(Math.random() * 90));
// بند ٤٥/استقلال الاختبارات: موبايل ورقم قومي فريدين لكل تشغيل **ولكل تمريرة**.
// السكربت بيشغّل المجموعة مرتين على نفس القاعدة، فأي رقم ثابت بيتصادم في التمريرة التانية.
const TOKEN = String(Date.now()).slice(-4);
let uniqueSeq = 0;
const uniqueMobile = () => {
  uniqueSeq += 1;
  return `01${TOKEN}${String(uniqueSeq).padStart(5, "0")}`;
};
const uniqueNationalId = () => `29${TOKEN}${String(uniqueSeq).padStart(8, "0")}`;

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const call = (method, path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method,
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
const post = (path, body, headers = {}) => call("POST", path, body, headers);
const get = (path, headers = {}) => call("GET", path, undefined, headers);
const put = (path, body, headers = {}) => call("PUT", path, body, headers);

let opSeq = 0;
async function ops() {
  opSeq += 1;
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: `device-blockers-ops-${opSeq}`,
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status}`);
  return { authorization: `Bearer ${(await res.json()).token}` };
}

function cairoNow() {
  return new Date(Date.now() + 2 * 3600 * 1000);
}
const pad = (n) => String(n).padStart(2, "0");
function hhmm(date) {
  return `${pad(date.getUTCHours())}:${pad(date.getUTCMinutes())}`;
}
function hhmmOffset(minutes) {
  return hhmm(new Date(cairoNow().getTime() + minutes * 60 * 1000));
}
const isoUtc = () => new Date().toISOString().replace(/\.\d+Z$/, "Z");
// يوم بداية الوردية (الوردية بتبدأ قبل ٢٠ دقيقة): البصمة بتتحسب على اليوم ده، ولو الوردية
// بدأت قبل نص الليل يبقى اليوم اللي فات — الاختبارات حتمية في أي ساعة.
const today = () => new Date(cairoNow().getTime() - 20 * 60 * 1000).toISOString().slice(0, 10);

let caseSeq = 0;

async function makeShift(headers, label, start) {
  const res = await post("/v1/shifts", { name_ar: `وردية ${label}`, start_time: start, duration_min: 480 }, headers);
  assert.equal(res.status, 201, `إنشاء الوردية فشل: ${res.status} ${await res.clone().text()}`);
  return res.json();
}

/** موقع + وردية (أو أكتر) + موظف + مستخدم. نفس نمط اختبارات البصمة المجرّبة. */
async function makeWorker(rawSuffix, options = {}) {
  // بادئة فريدة لكل تمريرة: أسماء المواقع والورديات والموظفين ما تتصادمش بين التمريرتين.
  const suffix = `${TOKEN.slice(-2)}${rawSuffix}`;
  const headers = await ops();
  const start = options.start ?? hhmmOffset(-20);
  const shift = await makeShift(headers, suffix, start);
  const extra = options.secondShiftStart
    ? await makeShift(headers, `${suffix}b`, options.secondShiftStart)
    : null;
  caseSeq += 1;
  // إزاحة حسب رقم التشغيل: موقع من تشغيل سابق على نفس الإحداثيات كان بيغلب الموقع الجديد.
  const runOffset = Number(RUN) * 0.0009;
  const lat = 31.05 + runOffset + caseSeq * 0.05;
  const lng = 29.75 + runOffset + caseSeq * 0.05;
  const siteRes = await post("/v1/sites", { name_ar: `موقع ${suffix}`, lat, lng }, headers);
  assert.equal(siteRes.status, 201, `إنشاء الموقع فشل: ${siteRes.status} ${await siteRes.clone().text()}`);
  const site = await siteRes.json();
  const attached = await put(`/v1/sites/${site.id}/shifts`, {
    shift_ids: extra ? [shift.id, extra.id] : [shift.id],
  }, headers);
  assert.equal(attached.status, 200, `ربط الورديات فشل: ${attached.status}`);
  const employee = await (await post("/v1/employees", {
    name_ar: `موظف ${suffix}`,
    mobile: uniqueMobile(),
    national_id: uniqueNationalId(),
    job_id: JOB,
    shift_id: shift.id,
    site_id: site.id,
    hired_at: "2026-12-01",
    ...(options.weeklyOffDay ? { weekly_off_day: options.weeklyOffDay } : {}),
    ...(options.supervisorId ? { supervisor_id: options.supervisorId } : {}),
  }, headers)).json();
  assert.ok(employee.id, `الموظف ما اتخلقش: ${JSON.stringify(employee)}`);
  const shifts = extra ? [shift, extra] : [shift];
  // بند ٣٨: موظف واحد = حساب واحد. بعض الاختبارات بتحتاج **موظف من غير حساب**
  // عشان تفتح عليه حساب مشرف — الخيار ده بيسيب الموظف من غير مستخدم.
  if (options.skipUser) {
    return { token: null, employee, site, shifts, lat, lng, start };
  }
  const userMobile = uniqueMobile();
  const userRes = await post("/v1/users", {
    mobile: userMobile, role_code: "employee", password: PASSWORD, employee_id: employee.id,
  }, headers);
  assert.equal(userRes.status, 201, `إنشاء مستخدم الموظف فشل: ${userRes.status} ${await userRes.clone().text()}`);
  const first = await post("/v1/auth/login", {
    mobile: userMobile, password: PASSWORD, device_fingerprint: `device-emp-blockers-${suffix}`,
  });
  const temp = (await first.json()).token;
  const final = `Emp-Block-${suffix}!`;
  await post("/v1/auth/password", { current_password: PASSWORD, new_password: final }, { authorization: `Bearer ${temp}` });
  const login = await post("/v1/auth/login", {
    mobile: userMobile, password: final, device_fingerprint: `device-emp-blockers-${suffix}`,
  });
  assert.equal(login.status, 200, `دخول الموظف فشل: ${login.status}`);
  return { token: (await login.json()).token, employee, site, shifts, lat, lng, start };
}

async function restDayState(employeeId, date) {
  const list = await (await get(`/v1/leaves?employee_id=${employeeId}&month=${date.slice(0, 7)}`, await ops())).json();
  const day = (list.rest_days ?? []).find((row) => row.work_date === date);
  const substitutes = (list.substitutes ?? []).filter((row) => row.work_date === date);
  return { day, substitutes, raw: list };
}

test("مانع ١: تعادل ورديتين مفتوحتين = مراجعة مش حضور", async () => {
  // وردية الملف بدأت قبل البصمة بـ٣٠ دقيقة، ووردية تانية على نفس الموقع بدأت قبلها بـ١٠:
  // المسافتين قريبين من بعض جوه هامش التعادل والنافذتين مفتوحتين، فالسيرفر لازم يحوّل للمراجعة.
  // التعادل حتمي في أي وقت من اليوم: الورديتين **بدأوا الاتنين قبل** لحظة البصمة (٣٠ و١٠ دقايق)،
  // و`captured_at` هي نفس اللحظة اللي المسافتين اتحسبوا بيها. فرق المسافتين ٢٠ دقيقة ≤ هامش
  // التعادل (٣٠)، ومفيش أي وردية بتبدأ بعد اللحظة فالاختبار مش بيتأثر بنص الليل.
  const base = new Date();
  const cairoBase = base.getTime() + 2 * 3600 * 1000;
  const worker = await makeWorker(`${RUN}71`, {
    start: hhmm(new Date(cairoBase - 30 * 60 * 1000)),
    secondShiftStart: hhmm(new Date(cairoBase - 10 * 60 * 1000)),
  });
  // هامش التعادل من الإعدادات: ٣٠ دقيقة (فرق الثواني بين الورديتين جوه الهامش).
  // الاختبار مستقل عن ترتيب التشغيل: لو إعداد سابق خلاه ٣٠ بالفعل، السيرفر بيرجّع ٤٢٢
  // «القيمة زي ما هي» — وده مقبول، المهم نتأكد من القيمة الفعلية قبل البصمة.
  const headers = await ops();
  const tuned = await put("/v1/settings/attendance.nearest_shift_tie_minutes", { value: 30 }, headers);
  assert.ok([200, 422].includes(tuned.status),
    `ضبط هامش التعادل: ${tuned.status} ${await tuned.clone().text()}`);
  const listed = await (await get("/v1/settings", await ops())).json();
  const tie = (listed.settings ?? []).find((row) => row.key === "attendance.nearest_shift_tie_minutes");
  assert.equal(Number(tie?.value), 30, `هامش التعادل لازم يكون ٣٠: ${JSON.stringify(tie)}`);

  const res = await post("/v1/attendance/check-in", {
    lat: worker.lat, lng: worker.lng, accuracy_m: 15,
    captured_at: base.toISOString().replace(/\.\d+Z$/, "Z"),
  }, { authorization: `Bearer ${worker.token}` });
  assert.equal(res.status, 201, `البصمة فشلت: ${res.status} ${JSON.stringify(await res.clone().json().catch(() => null))}`);
  const body = await res.json();
  assert.equal(body.needs_review, true, `تعادل ورديتين لازم مراجعة: ${JSON.stringify(body)}`);
  assert.match(body.review_reason ?? "", /مش قادر يحسم/, `سبب المراجعة: ${body.review_reason}`);
  assert.equal(body.counts_as_paid_day, false, "يوم المراجعة مش مدفوع");
});

test("مانع ٢: بصمة يوم الراحة في المراجعة مالهاش أثر لحد الاعتماد", async () => {
  const worker = await makeWorker(`${RUN}72`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const day = today();

  const created = await post("/v1/leaves", { date: day }, emp);
  assert.equal(created.status, 201, `طلب الراحة فشل: ${created.status}`);
  const leave = await created.json();
  const approvedLeave = await post(`/v1/leaves/${leave.id}/approve`, {}, await ops());
  assert.equal(approvedLeave.status, 200, `اعتماد الراحة فشل: ${approvedLeave.status}`);

  const before = await restDayState(worker.employee.id, day);
  assert.equal(before.day?.status, "approved", `الراحة قبل البصمة: ${before.day?.status}`);
  assert.equal(before.substitutes.length, 0, "مفيش رصيد بديل قبل البصمة");

  // أوفلاين = مراجعة، على يوم الراحة بالظبط.
  const checkIn = await post("/v1/attendance/check-in", {
    lat: worker.lat, lng: worker.lng, accuracy_m: 15, captured_at: isoUtc(), offline: true,
  }, emp);
  assert.equal(checkIn.status, 201, `البصمة فشلت: ${checkIn.status}`);
  const attendance = await checkIn.json();
  assert.equal(attendance.needs_review, true, "أوفلاين = مراجعة");

  const during = await restDayState(worker.employee.id, day);
  assert.equal(during.day?.status, "approved", `الراحة اتغيرت قبل الاعتماد: ${during.day?.status}`);
  assert.equal(during.substitutes.length, 0, "مفيش رصيد بديل قبل الاعتماد");

  const approved = await post(`/v1/attendance/${attendance.id}/review/approve`, {}, await ops());
  assert.equal(approved.status, 200, `اعتماد المراجعة فشل: ${approved.status}`);
  const after = await restDayState(worker.employee.id, day);
  assert.equal(after.day?.status, "attended", `بعد الاعتماد: ${after.day?.status}`);
  assert.equal(after.substitutes.length, 1, `الرصيد البديل بعد الاعتماد: ${after.substitutes.length}`);
});

test("مانع ٢: رفض بصمة يوم الراحة بيرجّع الراحة ويمنع الرصيد البديل", async () => {
  const worker = await makeWorker(`${RUN}73`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const day = today();

  const leave = await (await post("/v1/leaves", { date: day }, emp)).json();
  await post(`/v1/leaves/${leave.id}/approve`, {}, await ops());

  const attendance = await (await post("/v1/attendance/check-in", {
    lat: worker.lat, lng: worker.lng, accuracy_m: 15, captured_at: isoUtc(), offline: true,
  }, emp)).json();

  const rejected = await post(`/v1/attendance/${attendance.id}/review/reject`, { reason: "بصمة أوفلاين" }, await ops());
  assert.equal(rejected.status, 200, `الرفض فشل: ${rejected.status}`);

  const state = await restDayState(worker.employee.id, day);
  assert.equal(state.day?.status, "approved", `الراحة بعد الرفض: ${state.day?.status}`);
  assert.equal(state.substitutes.length, 0, `رصيد بديل اتعمل بعد الرفض: ${state.substitutes.length}`);
});

test("مانع ٤: تعديل وقت البصمة بيعيد حساب التأخير", async () => {
  const worker = await makeWorker(`${RUN}74`, { start: hhmmOffset(-20) });
  const emp = { authorization: `Bearer ${worker.token}` };
  const day = today();

  const attendance = await (await post("/v1/attendance/check-in", {
    lat: worker.lat, lng: worker.lng, accuracy_m: 15, captured_at: isoUtc(), offline: true,
  }, emp)).json();
  assert.equal(attendance.needs_review, true, "أوفلاين = مراجعة");
  const beforeDay = await (await get(`/v1/attendance/day?employee_id=${worker.employee.id}&date=${day}`, await ops())).json();
  assert.ok(beforeDay.late_minutes > 0, `التأخير قبل التعديل: ${beforeDay.late_minutes}`);

  // ops بيعدّل الوقت ليكون في موعد الوردية بالظبط.
  const onTime = new Date(`${day}T${worker.shifts[0].start_time}:00+02:00`).toISOString().replace(/\.\d+Z$/, "Z");
  const edited = await post(`/v1/attendance/${attendance.id}/review/edit`, { check_in_at: onTime, reason: "تعديل الوقت" }, await ops());
  assert.equal(edited.status, 200, `التعديل فشل: ${edited.status} ${await edited.clone().text()}`);

  const afterDay = await (await get(`/v1/attendance/day?employee_id=${worker.employee.id}&date=${day}`, await ops())).json();
  assert.equal(afterDay.late_minutes, 0, `التأخير بعد التعديل: ${afterDay.late_minutes}`);
  assert.equal(afterDay.status, "present", `حالة اليوم بعد التعديل: ${afterDay.status}`);
  assert.equal(afterDay.review_status, "edited", `حالة المراجعة: ${afterDay.review_status}`);
  assert.ok(afterDay.original, "القيمة الأصلية لازم تكون محفوظة");
});

test("مانع ٥: اعتماد المشرف ثم ops بينفّذ نفس المراجعة المباشرة (تعديل + أصل محفوظ)", async () => {
  // مشرف عام على موظف، من غير مفتاح تجاوز → قراره بيروح طلب.
  const supervisorWorker = await makeWorker(`${RUN}75`, { skipUser: true });
  const target = await makeWorker(`${RUN}76`, { supervisorId: supervisorWorker.employee.id });
  // الجلسة النشطة واحدة لكل حساب: توكن ops اللي فوق اتلغى بدخول تاني، فبنجيب واحد جديد.
  const admin = await ops();
  const userRes = await post("/v1/users", {
    mobile: `01${TOKEN}0${RUN}75`, role_code: "gs", password: PASSWORD, employee_id: supervisorWorker.employee.id,
  }, admin);
  assert.equal(userRes.status, 201, `إنشاء مشرف فشل: ${userRes.status}`);
  const firstRes = await post("/v1/auth/login", {
    mobile: `01${TOKEN}0${RUN}75`, password: PASSWORD, device_fingerprint: `device-gs-blockers-${RUN}75`,
  });
  assert.equal(firstRes.status, 200, `دخول المشرف الأول فشل: ${firstRes.status} ${await firstRes.clone().text()}`);
  const first = await firstRes.json();
  const rotated = await post("/v1/auth/password", { current_password: PASSWORD, new_password: "Gs-Block-2026!" },
    { authorization: `Bearer ${first.token}` });
  assert.equal(rotated.status, 200, `تغيير كلمة المشرف فشل: ${rotated.status} ${await rotated.clone().text()}`);
  const gsLogin = await (await post("/v1/auth/login", {
    mobile: `01${TOKEN}0${RUN}75`, password: "Gs-Block-2026!", device_fingerprint: `device-gs-blockers-${RUN}75`,
  })).json();
  assert.ok(gsLogin.token, `دخول المشرف فشل: ${JSON.stringify(gsLogin)}`);
  const gs = { authorization: `Bearer ${gsLogin.token}` };
  const gsMe = await get("/v1/me/permissions", gs);
  assert.equal(gsMe.status, 200, `توكن المشرف مش شغال: ${gsMe.status}`);

  const day = today();
  const attendance = await (await post("/v1/attendance/check-in", {
    lat: target.lat, lng: target.lng, accuracy_m: 15, captured_at: isoUtc(), offline: true,
  }, { authorization: `Bearer ${target.token}` })).json();
  assert.equal(attendance.needs_review, true, "أوفلاين = مراجعة");

  const onTime = new Date(`${day}T${target.shifts[0].start_time}:00+02:00`).toISOString().replace(/\.\d+Z$/, "Z");
  const gsEdit = await post(`/v1/attendance/${attendance.id}/review/edit`, { check_in_at: onTime, reason: "تعديل المشرف" }, gs);
  assert.equal(gsEdit.status, 202, `قرار المشرف لازم ٢٠٢: ${gsEdit.status} ${await gsEdit.clone().text()}`);
  const pending = await gsEdit.json();
  assert.equal(pending.status, "pending_approval", `حالة قرار المشرف: ${pending.status}`);

  // قبل الاعتماد: البصمة لسه في المراجعة.
  const beforeDay = await (await get(`/v1/attendance/day?employee_id=${target.employee.id}&date=${day}`, await ops())).json();
  assert.equal(beforeDay.review_status, "pending", `قبل الاعتماد: ${beforeDay.review_status}`);

  const approved = await post(`/v1/approvals/${pending.request_ids[0]}/approve`, {}, await ops());
  assert.equal(approved.status, 200, `اعتماد ops فشل: ${approved.status} ${await approved.clone().text()}`);

  const afterDay = await (await get(`/v1/attendance/day?employee_id=${target.employee.id}&date=${day}`, await ops())).json();
  assert.equal(afterDay.review_status, "edited", `بعد الاعتماد: ${afterDay.review_status}`);
  assert.equal(afterDay.late_minutes, 0, `التأخير بعد اعتماد التعديل: ${afterDay.late_minutes}`);
  assert.equal(afterDay.status, "present", `حالة اليوم بعد الاعتماد: ${afterDay.status}`);
  assert.ok(afterDay.original, "الأصل محفوظ في مسار الموافقة زي المسار المباشر");
  assert.equal(afterDay.original.check_in_at, beforeDay.check_in_at, "الأصل هو وقت البصمة قبل التعديل");
});

test("مانع ٨: اليوم الثابت في الملف يمنع الطلب حتى لو الإعداد اتغيّر", async () => {
  const worker = await makeWorker(`${RUN}77`, { weeklyOffDay: 5 });
  const emp = { authorization: `Bearer ${worker.token}` };
  const headers = await ops();

  const flipped = await put("/v1/settings/leave.require_request_when_fixed", { value: true }, headers);
  assert.ok([200, 422].includes(flipped.status), `تغيير الإعداد: ${flipped.status} ${await flipped.clone().text()}`);
  const listed = await (await get("/v1/settings", await ops())).json();
  const fixedSetting = (listed.settings ?? []).find((row) => row.key === "leave.require_request_when_fixed");
  assert.equal(fixedSetting?.value, true, `الإعداد لازم يكون مفتوح عشان الاختبار يثبت القاعدة: ${JSON.stringify(fixedSetting)}`);

  const blocked = await post("/v1/leaves", { date: today() }, emp);
  assert.equal(blocked.status, 409, `صاحب اليوم الثابت لازم ٤٠٩: ${blocked.status}`);
});

test("مانع ٣: طلب الراحة اللي عليه موافقة معلّقة مايتعدلش، ومفيش موافقة مكررة", async () => {
  const supervisorWorker = await makeWorker(`${RUN}81`, { skipUser: true });
  const target = await makeWorker(`${RUN}82`, { supervisorId: supervisorWorker.employee.id });
  const admin = await ops();
  const userRes = await post("/v1/users", {
    mobile: `01${TOKEN}0${RUN}81`, role_code: "gs", password: PASSWORD, employee_id: supervisorWorker.employee.id,
  }, admin);
  assert.equal(userRes.status, 201, `إنشاء مشرف فشل: ${userRes.status} ${await userRes.clone().text()}`);
  const firstRes = await post("/v1/auth/login", {
    mobile: `01${TOKEN}0${RUN}81`, password: PASSWORD, device_fingerprint: `device-gs-blockers-${RUN}81`,
  });
  assert.equal(firstRes.status, 200, `دخول المشرف فشل: ${firstRes.status}`);
  const first = await firstRes.json();
  await post("/v1/auth/password", { current_password: PASSWORD, new_password: "Gs-Snap-2026!" },
    { authorization: `Bearer ${first.token}` });
  const gsLogin = await (await post("/v1/auth/login", {
    mobile: `01${TOKEN}0${RUN}81`, password: "Gs-Snap-2026!", device_fingerprint: `device-gs-blockers-${RUN}81`,
  })).json();
  const gs = { authorization: `Bearer ${gsLogin.token}` };

  const day = today();
  const leave = await (await post("/v1/leaves", { date: day }, { authorization: `Bearer ${target.token}` })).json();
  assert.ok(leave.id, `طلب الراحة ما اتعملش: ${JSON.stringify(leave)}`);

  const provisional = await post(`/v1/leaves/${leave.id}/approve`, {}, gs);
  assert.equal(provisional.status, 202, `اعتماد المشرف لازم ٢٠٢: ${provisional.status} ${await provisional.clone().text()}`);
  const pendingBody = await provisional.json();

  // ١) مفيش تعديل على تاريخ الطلب بعد ما بقى عليه موافقة معلّقة.
  const tomorrow = new Date(cairoNow().getTime() + 24 * 3600 * 1000).toISOString().slice(0, 10);
  const changed = await call("PATCH", `/v1/leaves/${leave.id}`, { date: tomorrow }, gs);
  assert.equal(changed.status, 409, `تعديل طلب عليه موافقة معلّقة لازم ٤٠٩: ${changed.status}`);

  // ٢) مفيش موافقة تانية معلّقة لنفس الطلب.
  const duplicate = await post(`/v1/leaves/${leave.id}/approve`, {}, gs);
  assert.equal(duplicate.status, 409, `موافقة مكررة لازم ٤٠٩: ${duplicate.status} ${await duplicate.clone().text()}`);

  // ٣) اعتماد ops بيقفل الطلب ويعمل يوم الراحة على التاريخ المتفق عليه.
  const approved = await post(`/v1/approvals/${pendingBody.request_ids[0]}/approve`, {}, await ops());
  assert.equal(approved.status, 200, `اعتماد ops فشل: ${approved.status} ${await approved.clone().text()}`);
  const state = await restDayState(target.employee.id, day);
  assert.equal(state.day?.status, "approved", `يوم الراحة بعد الاعتماد: ${JSON.stringify(state.day)}`);
});

test("مانع ٧: طلبين راحة متزامنين ما يعدّوش الحد الأسبوعي", async () => {
  const worker = await makeWorker(`${RUN}91`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const headers = await ops();

  // نخلّي بداية الأسبوع النهارده، فالشهر/الأسبوع الحالي فيه يومين متاحين على الأقل.
  const dow = cairoNow().getUTCDay();
  const tuned = await put("/v1/settings/leave.week_start_day", { value: dow }, headers);
  assert.ok([200, 422].includes(tuned.status), `ضبط بداية الأسبوع: ${tuned.status} ${await tuned.clone().text()}`);
  const listedSettings = await (await get("/v1/settings", await ops())).json();
  const weekSetting = (listedSettings.settings ?? []).find((row) => row.key === "leave.week_start_day");
  assert.equal(Number(weekSetting?.value), dow, `بداية الأسبوع لازم تكون ${dow}: ${JSON.stringify(weekSetting)}`);
  const dayOne = today();
  const dayTwo = new Date(cairoNow().getTime() + 24 * 3600 * 1000).toISOString().slice(0, 10);

  const [first, second] = await Promise.all([
    post("/v1/leaves", { date: dayOne }, emp),
    post("/v1/leaves", { date: dayTwo }, emp),
  ]);
  const codes = [first.status, second.status].sort();
  assert.deepEqual(codes, [201, 409], `طلبين متزامنين: ${codes} — ${await first.clone().text()} / ${await second.clone().text()}`);
});

test("مانع ٢: فشل محقون في معاملة الاعتماد مابيسيبش أثر جزئي", async () => {
  const supervisorWorker = await makeWorker(`${RUN}95`, { skipUser: true });
  const target = await makeWorker(`${RUN}96`, { supervisorId: supervisorWorker.employee.id });
  const admin = await ops();
  const userRes = await post("/v1/users", {
    mobile: `01${TOKEN}0${RUN}95`, role_code: "gs", password: PASSWORD, employee_id: supervisorWorker.employee.id,
  }, admin);
  assert.equal(userRes.status, 201, `إنشاء مشرف فشل: ${userRes.status}`);
  const firstRes = await post("/v1/auth/login", {
    mobile: `01${TOKEN}0${RUN}95`, password: PASSWORD, device_fingerprint: `device-gs-blockers-${RUN}95`,
  });
  const first = await firstRes.json();
  await post("/v1/auth/password", { current_password: PASSWORD, new_password: "Gs-Fault-2026!" },
    { authorization: `Bearer ${first.token}` });
  const gs = { authorization: `Bearer ${(await (await post("/v1/auth/login", {
    mobile: `01${TOKEN}0${RUN}95`, password: "Gs-Fault-2026!", device_fingerprint: `device-gs-blockers-${RUN}95`,
  })).json()).token}` };

  const day = today();
  const leave = await (await post("/v1/leaves", { date: day }, { authorization: `Bearer ${target.token}` })).json();
  await post(`/v1/leaves/${leave.id}/approve`, {}, await ops());

  const attendance = await (await post("/v1/attendance/check-in", {
    lat: target.lat, lng: target.lng, accuracy_m: 15, captured_at: isoUtc(), offline: true,
  }, { authorization: `Bearer ${target.token}` })).json();
  assert.equal(attendance.needs_review, true, "أوفلاين = مراجعة");

  const gsApprove = await post(`/v1/attendance/${attendance.id}/review/approve`, {}, gs);
  assert.equal(gsApprove.status, 202, `قرار المشرف لازم ٢٠٢: ${gsApprove.status}`);
  const requestId = (await gsApprove.json()).request_ids[0];

  const before = await restDayState(target.employee.id, day);
  assert.equal(before.day?.status, "approved", `الراحة قبل الاعتماد: ${before.day?.status}`);

  // اعتماد ops بعطل محقون جوه المعاملة.
  const failed = await call("POST", `/v1/approvals/${requestId}/approve`, {}, {
    ...(await ops()),
    "x-fault": "approval_tx",
  });
  assert.notEqual(failed.status, 200, `الاعتماد المفروض يفشل: ${failed.status}`);

  const afterDay = await (await get(`/v1/attendance/day?employee_id=${target.employee.id}&date=${day}`, await ops())).json();
  assert.equal(afterDay.review_status, "pending", `البصمة لسه مراجعة بعد الفشل: ${afterDay.review_status}`);
  const after = await restDayState(target.employee.id, day);
  assert.equal(after.day?.status, "approved", `الراحة ما اتغيرتش بعد الفشل: ${after.day?.status}`);
  assert.equal(after.substitutes.length, 0, `مفيش رصيد بديل بعد الفشل: ${after.substitutes.length}`);

  // وبعد كده الاعتماد العادي بينجح (الطلب لسه معلّق).
  const ok = await post(`/v1/approvals/${requestId}/approve`, {}, await ops());
  assert.equal(ok.status, 200, `الاعتماد العادي بعد الفشل: ${ok.status} ${await ok.clone().text()}`);
  const finalDay = await (await get(`/v1/attendance/day?employee_id=${target.employee.id}&date=${day}`, await ops())).json();
  assert.equal(finalDay.review_status, "approved", `بعد الاعتماد: ${finalDay.review_status}`);
  const finalRest = await restDayState(target.employee.id, day);
  assert.equal(finalRest.day?.status, "attended", `الراحة بعد الاعتماد: ${finalRest.day?.status}`);
  assert.equal(finalRest.substitutes.length, 1, `الرصيد البديل بعد الاعتماد: ${finalRest.substitutes.length}`);
});

test("سباق غير حتمي (توثيقي — مش دليل الحسم): اعتماد ورفض متزامنين على نفس البصمة", async () => {
  const worker = await makeWorker(`${RUN}97`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const day = today();

  const leave = await (await post("/v1/leaves", { date: day }, emp)).json();
  await post(`/v1/leaves/${leave.id}/approve`, {}, await ops());

  const attendance = await (await post("/v1/attendance/check-in", {
    lat: worker.lat, lng: worker.lng, accuracy_m: 15, captured_at: isoUtc(), offline: true,
  }, emp)).json();
  assert.equal(attendance.needs_review, true, "أوفلاين = مراجعة");

  // ملاحظة: الاختبار ده بيثبت إن النتيجة النهائية متسقة، بس **مش** بيثبت إن الطلبين
  // قروا `pending` قبل أي تنفيذ. الدليل الحتمي على الحسم في اختبار
  // «مراجعة الإغلاق ٣ — قرار تاني من نفس المستخدم على بصمة محسومة».
  const headers = await ops();
  const [approveRes, rejectRes] = await Promise.all([
    post(`/v1/attendance/${attendance.id}/review/approve`, {}, headers),
    post(`/v1/attendance/${attendance.id}/review/reject`, { reason: "قرار متعارض" }, headers),
  ]);
  const codes = [approveRes.status, rejectRes.status].sort();
  assert.deepEqual(codes, [200, 409], `قرارين متعارضين: ${codes}`);

  const finalDay = await (await get(`/v1/attendance/day?employee_id=${worker.employee.id}&date=${day}`, await ops())).json();
  const rest = await restDayState(worker.employee.id, day);
  if (finalDay.review_status === "approved") {
    assert.equal(rest.day?.status, "attended", "الاعتماد كسب: الراحة attended");
    assert.equal(rest.substitutes.length, 1, "الاعتماد كسب: رصيد بديل واحد");
  } else {
    assert.equal(finalDay.review_status, "rejected", `حالة غير متوقعة: ${finalDay.review_status}`);
    assert.equal(rest.day?.status, "approved", "الرفض كسب: الراحة زي ما كانت");
    assert.equal(rest.substitutes.length, 0, "الرفض كسب: مفيش رصيد بديل");
  }
});

test("مراجعة الإغلاق ٢ — مانع ٢: اعتماد نقل موقع مقفول = ٤٠٩ والملف مايتغيّرش", async () => {
  const supervisorWorker = await makeWorker(`${RUN}98`, { skipUser: true });
  const target = await makeWorker(`${RUN}99`, { supervisorId: supervisorWorker.employee.id });
  const admin = await ops();
  const userRes = await post("/v1/users", {
    mobile: `01${TOKEN}0${RUN}98`, role_code: "gs", password: PASSWORD, employee_id: supervisorWorker.employee.id,
  }, admin);
  assert.equal(userRes.status, 201, `إنشاء مشرف فشل: ${userRes.status}`);
  const gsUserId = (await userRes.json()).user_id;
  // المشرف محتاج employees.edit عشان طلب نقل الموقع يتحول لطلب موافقة.
  const grant = await put(`/v1/users/${gsUserId}/permissions`, { key: "employees.edit", effect: "grant" }, await ops());
  assert.equal(grant.status, 200, `منح employees.edit فشل: ${grant.status} ${await grant.clone().text()}`);
  const firstRes = await post("/v1/auth/login", {
    mobile: `01${TOKEN}0${RUN}98`, password: PASSWORD, device_fingerprint: `device-gs-blockers-${RUN}98`,
  });
  const first = await firstRes.json();
  await post("/v1/auth/password", { current_password: PASSWORD, new_password: "Gs-Close-2026!" },
    { authorization: `Bearer ${first.token}` });
  const gs = { authorization: `Bearer ${(await (await post("/v1/auth/login", {
    mobile: `01${TOKEN}0${RUN}98`, password: "Gs-Close-2026!", device_fingerprint: `device-gs-blockers-${RUN}98`,
  })).json()).token}` };

  const headers = await ops();
  const destination = await (await post("/v1/sites", {
    name_ar: `موقع مقفول ${RUN}98`, lat: 30.9, lng: 29.5,
  }, headers)).json();

  const request = await call("PATCH", `/v1/employees/${target.employee.id}`, { site_id: destination.id }, gs);
  assert.equal(request.status, 202, `طلب نقل الموقع لازم ٢٠٢: ${request.status} ${await request.clone().text()}`);
  const requestId = (await request.json()).request_ids[0];

  // الموقع يتقفل والطلب لسه معلّق.
  const closed = await post(`/v1/sites/${destination.id}/close`, { reason: "الموقع اتقفل بعد الطلب" }, await ops());
  assert.ok([200, 204].includes(closed.status), `قفل الموقع فشل: ${closed.status} ${await closed.clone().text()}`);

  const approved = await post(`/v1/approvals/${requestId}/approve`, {}, await ops());
  assert.equal(approved.status, 409, `اعتماد نقل لموقع مقفول لازم ٤٠٩: ${approved.status} ${await approved.clone().text()}`);

  const profile = await (await get(`/v1/employees/${target.employee.id}`, await ops())).json();
  assert.equal(profile.site_id, target.site.id, `موقع الموظف اتغيّر لموقع مقفول: ${profile.site_id}`);
});

test("مراجعة الإغلاق ٣ — قرار تاني من نفس المستخدم على بصمة محسومة: ٤٠٩ ومفيش أثر جزئي", async () => {
  const worker = await makeWorker(`${RUN}61`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const day = today();

  const leave = await (await post("/v1/leaves", { date: day }, emp)).json();
  await post(`/v1/leaves/${leave.id}/approve`, {}, await ops());

  const attendance = await (await post("/v1/attendance/check-in", {
    lat: worker.lat, lng: worker.lng, accuracy_m: 15, captured_at: isoUtc(), offline: true,
  }, emp)).json();
  assert.equal(attendance.needs_review, true, "أوفلاين = مراجعة");

  const headers = await ops();
  const approved = await post(`/v1/attendance/${attendance.id}/review/approve`, {}, headers);
  assert.equal(approved.status, 200, `الاعتماد الأول: ${approved.status}`);

  const before = await restDayState(worker.employee.id, day);
  assert.equal(before.day?.status, "attended", `بعد الاعتماد: ${before.day?.status}`);
  assert.equal(before.substitutes.length, 1, `بعد الاعتماد: ${before.substitutes.length}`);

  // نفس المستخدم (ops) بيحاول قرار تاني على نفس البصمة — الصف مش pending، فالتحديث بيعدّل صفر صفوف.
  const second = await post(`/v1/attendance/${attendance.id}/review/reject`, { reason: "قرار تاني" }, await ops());
  assert.equal(second.status, 409, `قرار تاني لازم ٤٠٩: ${second.status} ${await second.clone().text()}`);

  const after = await restDayState(worker.employee.id, day);
  assert.equal(after.day?.status, "attended", `الراحة ما اتغيرتش: ${after.day?.status}`);
  assert.equal(after.substitutes.length, 1, `الرصيد ما اتغيرش: ${after.substitutes.length}`);
  const finalDay = await (await get(`/v1/attendance/day?employee_id=${worker.employee.id}&date=${day}`, await ops())).json();
  assert.equal(finalDay.review_status, "approved", `حالة البصمة: ${finalDay.review_status}`);
});

test("مراجعة الإغلاق ٥ — سباق حتمي: الطلبان بيقروا pending قبل أي كتابة، والحارس هو اللي بيحسم", async () => {
  const worker = await makeWorker(`${RUN}51`);
  const emp = { authorization: `Bearer ${worker.token}` };
  const day = today();

  const leave = await (await post("/v1/leaves", { date: day }, emp)).json();
  await post(`/v1/leaves/${leave.id}/approve`, {}, await ops());

  const attendance = await (await post("/v1/attendance/check-in", {
    lat: worker.lat, lng: worker.lng, accuracy_m: 15, captured_at: isoUtc(), offline: true,
  }, emp)).json();
  assert.equal(attendance.needs_review, true, "أوفلاين = مراجعة");

  // حاجز تزامن حقيقي: كل طلب بيسجّل وصوله في `_test_barrier` (جدول بيعمله harness الاختبار)
  // وبيستنى لحد ما الطلبين يوصلوا — فمفيش طلب بيعدي قبل ما الاتنين يقروا `pending`.
  // ونفس توكن ops للطلبين (مش تسجيل دخول لكل طلب).
  const headers = await ops();
  const barrier = `review-${RUN}-${Date.now()}`;
  const withBarrier = (tag) => ({
    ...headers,
    "x-fault": "review_pause",
    "x-barrier": barrier,
    "x-barrier-tag": tag,
  });
  const [approveRes, rejectRes] = await Promise.all([
    post(`/v1/attendance/${attendance.id}/review/approve`, {}, withBarrier(`approve-${barrier}`)),
    post(`/v1/attendance/${attendance.id}/review/reject`, { reason: "سباق حتمي" }, withBarrier(`reject-${barrier}`)),
  ]);
  const codes = [approveRes.status, rejectRes.status].sort();
  assert.deepEqual(codes, [200, 409], `سباق حتمي: ${codes} — ${await approveRes.clone().text()} / ${await rejectRes.clone().text()}`);

  // الحالة النهائية متسقة مع الفائز، ومفيش أثر جزئي من الخاسر.
  const finalDay = await (await get(`/v1/attendance/day?employee_id=${worker.employee.id}&date=${day}`, await ops())).json();
  const rest = await restDayState(worker.employee.id, day);
  if (finalDay.review_status === "approved") {
    assert.equal(rest.day?.status, "attended", "الفائز اعتماد: الراحة attended");
    assert.equal(rest.substitutes.length, 1, "الفائز اعتماد: رصيد بديل واحد");
  } else {
    assert.equal(finalDay.review_status, "rejected", `حالة غير متوقعة: ${finalDay.review_status}`);
    assert.equal(rest.day?.status, "approved", "الفائز رفض: الراحة زي ما كانت");
    assert.equal(rest.substitutes.length, 0, "الفائز رفض: مفيش رصيد بديل");
  }
});
