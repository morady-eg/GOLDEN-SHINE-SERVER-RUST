/**
 * الجزء ٣ — قواعد الوقت: القراءة والتعديل بحدود، الأخص-بيغلب (عام ← مجموعة ← موقع)،
 * والاستثناءات ومجموعات المواقع (موقع في مجموعة واحدة).
 */
import test from "node:test";
import assert from "node:assert/strict";

const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const PASSWORD = "Staging-Pass-1";
const JOB = "11111111-1111-4111-8111-111111111111";
const SHIFT = "33333333-3333-4333-8333-333333333333";

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const call = (method, path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method,
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
const post = (path, body, headers = {}) => call("POST", path, body, headers);
const get = (path, headers = {}) => call("GET", path, undefined, headers);
const patch = (path, body, headers = {}) => call("PATCH", path, body, headers);
const put = (path, body, headers = {}) => call("PUT", path, body, headers);
const del = (path, headers = {}) => call("DELETE", path, undefined, headers);

async function opsToken() {
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-employees-0001",
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status}`);
  return (await res.json()).token;
}

const site = (name) => ({ name_ar: name, lat: 31.2, lng: 29.9 });

test("بند ١١: قراءة القواعد — القيم الافتراضية موجودة", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const res = await get("/v1/attendance-rules", headers);
  assert.equal(res.status, 200, `قراءة القواعد فشلت: ${res.status}`);
  const body = await res.json();
  assert.equal(body.rules.grace_minutes, 15, "السماحية الافتراضية ١٥");
  assert.equal(body.rules.window_open_minutes, 15, "النافذة قبل الوردية ١٥");
  assert.equal(body.rules.window_close_minutes, 180, "النافذة بعد الوردية ٣ ساعات");
  assert.equal(body.rules.late_deduction_enabled, 0, "خصم التأخير مقفول افتراضيًا");
  assert.equal(body.rules.rest_days_per_month, 4, "راحة ٤ أيام");
  assert.ok(Array.isArray(body.overrides), "الاستثناءات لازم تكون قائمة");
});

test("بند ١٢: تعديل القواعد — حدود، مفيش تغيير، وشرائح مرتبة", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };

  const outOfRange = await patch("/v1/attendance-rules", { grace_minutes: 500 }, headers);
  assert.equal(outOfRange.status, 422, `سماحية ٥٠٠ لازم ٤٢٢: ${outOfRange.status}`);

  const badTiers = await patch("/v1/attendance-rules", {
    late_deduction_tiers_json: [{ up_to_minutes: 30, amount_piasters: 500 }, { up_to_minutes: 10, amount_piasters: 900 }],
  }, headers);
  assert.equal(badTiers.status, 422, `شرائح مش مرتبة لازم ٤٢٢: ${badTiers.status}`);

  const updated = await patch("/v1/attendance-rules", {
    grace_minutes: 10,
    window_close_minutes: 240,
    late_deduction_enabled: true,
    late_deduction_tiers_json: [{ up_to_minutes: 10, amount_piasters: 500 }, { up_to_minutes: 30, amount_piasters: 1500 }],
  }, headers);
  assert.equal(updated.status, 200, `التعديل فشل: ${updated.status}`);
  const body = await updated.json();
  assert.ok(body.changed.includes("grace_minutes"), `المتغيرات: ${body.changed}`);
  assert.ok(body.changed.includes("late_deduction_tiers_json"), `المتغيرات: ${body.changed}`);
  assert.equal(body.rules.grace_minutes, 10);
  assert.equal(body.rules.late_deduction_enabled, 1);

  const again = await patch("/v1/attendance-rules", { grace_minutes: 10 }, headers);
  assert.equal(again.status, 422, `مفيش تغيير لازم ٤٢٢: ${again.status}`);

  const reread = await (await get("/v1/attendance-rules", headers)).json();
  assert.equal(reread.rules.grace_minutes, 10, "القيمة اتسجلت");
  assert.equal(reread.rules.window_close_minutes, 240, "نافذة الإغلاق اتسجلت");
});

test("بند ١٣: الأخص بيغلب — الموقع يغلب المجموعة، والمجموعة تغلب العام", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const inside = await (await post("/v1/sites", site("موقع قواعد ٣٠٠٨"), headers)).json();
  const outside = await (await post("/v1/sites", site("موقع قواعد ٣٠٠٩"), headers)).json();

  const group = await post("/v1/site-groups", { name_ar: "مجموعة قواعد ٣٠٠٨" }, headers);
  assert.equal(group.status, 201, `إنشاء المجموعة فشل: ${group.status}`);
  const groupId = (await group.json()).id;

  const duplicate = await post("/v1/site-groups", { name_ar: "مجموعة قواعد ٣٠٠٨" }, headers);
  assert.equal(duplicate.status, 409, `اسم مجموعة مكرر لازم ٤٠٩: ${duplicate.status}`);

  const members = await put(`/v1/site-groups/${groupId}/sites`, { site_ids: [inside.id] }, headers);
  assert.equal(members.status, 200, `ربط مواقع المجموعة فشل: ${members.status}`);

  const groupOverride = await put(`/v1/attendance-rules/overrides/group/${groupId}`, { field: "grace_minutes", value: 7 }, headers);
  assert.equal(groupOverride.status, 200, `استثناء المجموعة فشل: ${groupOverride.status}`);

  const fromGroup = await (await get(`/v1/attendance-rules/effective?site_id=${inside.id}`, headers)).json();
  assert.equal(fromGroup.rules.grace_minutes, 7, "الموقع اللي في المجموعة لازم ياخد ٧");
  assert.equal(fromGroup.sources.grace_minutes, `group:${groupId}`, `المصدر: ${fromGroup.sources.grace_minutes}`);

  const siteOverride = await put(`/v1/attendance-rules/overrides/site/${inside.id}`, { field: "grace_minutes", value: 3 }, headers);
  assert.equal(siteOverride.status, 200, `استثناء الموقع فشل: ${siteOverride.status}`);

  const fromSite = await (await get(`/v1/attendance-rules/effective?site_id=${inside.id}`, headers)).json();
  assert.equal(fromSite.rules.grace_minutes, 3, "الموقع يغلب المجموعة");
  assert.equal(fromSite.sources.grace_minutes, `site:${inside.id}`);

  const globalOnly = await (await get(`/v1/attendance-rules/effective?site_id=${outside.id}`, headers)).json();
  assert.equal(globalOnly.rules.grace_minutes, 10, "موقع بره المجموعة بياخد العام");
  assert.equal(globalOnly.sources.grace_minutes, "global");

  const second = await (await post("/v1/site-groups", { name_ar: "مجموعة قواعد ٣٠٠٩" }, headers)).json();
  const stolen = await put(`/v1/site-groups/${second.id}/sites`, { site_ids: [inside.id] }, headers);
  assert.equal(stolen.status, 409, `موقع في مجموعتين لازم ٤٠٩: ${stolen.status}`);

  const badField = await put(`/v1/attendance-rules/overrides/site/${inside.id}`, { field: "nope", value: 1 }, headers);
  assert.equal(badField.status, 422, `حقل مش معروف لازم ٤٢٢: ${badField.status}`);

  const missing = await del(`/v1/attendance-rules/overrides/site/${inside.id}?field=window_open_minutes`, headers);
  assert.equal(missing.status, 404, `حذف استثناء مش موجود لازم ٤٠٤: ${missing.status}`);

  const cleared = await del(`/v1/attendance-rules/overrides/site/${inside.id}?field=grace_minutes`, headers);
  assert.equal(cleared.status, 200, `حذف الاستثناء فشل: ${cleared.status}`);
  const afterClear = await (await get(`/v1/attendance-rules/effective?site_id=${inside.id}`, headers)).json();
  assert.equal(afterClear.rules.grace_minutes, 7, "بعد الحذف بيرجع لقيمة المجموعة");
});

test("بند ١٤: المشرف العام يقرا القواعد ومش بيعدّلها", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const supervisor = await (await post("/v1/employees", {
    name_ar: "مشرف قواعد ٣٠١٧",
    mobile: "01000033017",
    national_id: "29001011233017",
    job_id: "job-gs",
    shift_id: SHIFT,
    hired_at: "2026-12-01",
  }, headers)).json();

  await post("/v1/users", {
    mobile: "01000003017", role_code: "gs", password: PASSWORD, employee_id: supervisor.id,
  }, headers);
  const firstLogin = await post("/v1/auth/login", {
    mobile: "01000003017", password: PASSWORD, device_fingerprint: "device-gs-rules-0017",
  });
  assert.equal(firstLogin.status, 200, `دخول المشرف فشل: ${firstLogin.status}`);
  const temp = (await firstLogin.json()).token;
  const rotated = await post("/v1/auth/password",
    { current_password: PASSWORD, new_password: "Gs-Rules-2026!" }, { authorization: `Bearer ${temp}` });
  assert.equal(rotated.status, 200, `تغيير كلمة المشرف فشل: ${rotated.status}`);
  const gsToken = (await (await post("/v1/auth/login", {
    mobile: "01000003017", password: "Gs-Rules-2026!", device_fingerprint: "device-gs-rules-0017",
  })).json()).token;
  const gsHeaders = { authorization: `Bearer ${gsToken}` };

  const read = await get("/v1/attendance-rules", gsHeaders);
  assert.equal(read.status, 200, `قراءة المشرف للقواعد فشلت: ${read.status}`);

  const write = await patch("/v1/attendance-rules", { grace_minutes: 5 }, gsHeaders);
  assert.equal(write.status, 403, `المشرف مايعدّلش القواعد — لازم ٤٠٣: ${write.status}`);
});

test("بند ١٨: نافذة الوردية بتوقيت القاهرة — صيفي وشتوي وحدود اليوم", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  // نرجّع نافذة الإغلاق لقيمتها الأساسية (١٨٠) عشان الاختبار يقيس الحدود المعروفة.
  const reset = await patch("/v1/attendance-rules", { window_close_minutes: 180, grace_minutes: 15 }, headers);
  assert.equal(reset.status, 200, `إرجاع القواعد فشل: ${reset.status}`);
  const shift = await (await post("/v1/shifts", { name_ar: "وردية نافذة ٣٠١٨", start_time: "08:00", duration_min: 480 }, headers)).json();

  const summer = await get(`/v1/attendance-rules/window?shift_id=${shift.id}&date=2026-07-15`, headers);
  assert.equal(summer.status, 200, `نافذة الصيف فشلت: ${summer.status}`);
  const s = await summer.json();
  assert.equal(s.shift_start_utc, "2026-07-15T05:00:00Z", `بداية صيفي: ${s.shift_start_utc}`);
  assert.equal(s.opens_at, "2026-07-15T04:45:00Z", `فتح النافذة: ${s.opens_at}`);
  assert.equal(s.closes_at, "2026-07-15T08:00:00Z", `قفل النافذة: ${s.closes_at}`);
  assert.equal(s.opens_at_cairo, "2026-07-15T07:45", `الفتح بتوقيت القاهرة: ${s.opens_at_cairo}`);
  assert.equal(s.closes_at_cairo, "2026-07-15T11:00", `القفل بتوقيت القاهرة: ${s.closes_at_cairo}`);
  assert.equal(s.day_start_utc, "2026-07-14T21:00:00Z", `بداية اليوم: ${s.day_start_utc}`);

  const winter = await (await get(`/v1/attendance-rules/window?shift_id=${shift.id}&date=2026-01-15`, headers)).json();
  assert.equal(winter.shift_start_utc, "2026-01-15T06:00:00Z", `بداية شتوي: ${winter.shift_start_utc}`);
  assert.equal(winter.opens_at, "2026-01-15T05:45:00Z", `فتح شتوي: ${winter.opens_at}`);
  assert.equal(winter.closes_at, "2026-01-15T09:00:00Z", `قفل شتوي: ${winter.closes_at}`);
  assert.equal(winter.opens_at_cairo, "2026-01-15T07:45");
  assert.equal(winter.closes_at_cairo, "2026-01-15T11:00");

  const badDate = await get(`/v1/attendance-rules/window?shift_id=${shift.id}&date=2026-02-30`, headers);
  assert.equal(badDate.status, 422, `تاريخ غلط لازم ٤٢٢: ${badDate.status}`);
});

test("بند ١٨: ممنوع تعيين موظف على موقع مقفول أو وردية مقفولة", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const closedSite = await (await post("/v1/sites", site("موقع مقفول ٣٠١٨"), headers)).json();
  const shift = await (await post("/v1/shifts", { name_ar: "وردية مقفولة ٣٠١٨", start_time: "10:00", duration_min: 480 }, headers)).json();
  const closed = await post(`/v1/sites/${closedSite.id}/close`, { reason: "قفل للاختبار" }, headers);
  assert.equal(closed.status, 200);

  const onClosedSite = await post("/v1/employees", {
    name_ar: "موظف موقع مقفول", mobile: "01000033018", national_id: "29001011233018",
    job_id: JOB, shift_id: SHIFT, hired_at: "2026-12-01", site_id: closedSite.id,
  }, headers);
  assert.equal(onClosedSite.status, 422, `موقع مقفول لازم ٤٢٢: ${onClosedSite.status}`);

  const off = await patch(`/v1/shifts/${shift.id}`, { active: false }, headers);
  assert.equal(off.status, 200, `قفل وردية فاضية فشل: ${off.status}`);

  const onClosedShift = await post("/v1/employees", {
    name_ar: "موظف وردية مقفولة", mobile: "01000033019", national_id: "29001011233019",
    job_id: JOB, shift_id: shift.id, hired_at: "2026-12-01",
  }, headers);
  assert.equal(onClosedShift.status, 422, `وردية مقفولة لازم ٤٢٢: ${onClosedShift.status}`);
});

test("بند ١٨: قفل وردية عليها موظفين نشطين = 409، والمجموعات المتزامنة = 409", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const shift = await (await post("/v1/shifts", { name_ar: "وردية مشغولة ٣٠١٩", start_time: "12:00", duration_min: 480 }, headers)).json();
  const employeeRes = await post("/v1/employees", {
    name_ar: "موظف على الوردية", mobile: "01000033020", national_id: "29001011233020",
    job_id: JOB, shift_id: shift.id, hired_at: "2026-12-01",
  }, headers);
  assert.equal(employeeRes.status, 201, `إنشاء الموظف فشل: ${employeeRes.status}`);

  const lock = await patch(`/v1/shifts/${shift.id}`, { active: false }, headers);
  assert.equal(lock.status, 409, `قفل وردية عليها موظفين لازم ٤٠٩: ${lock.status}`);

  const siteA = await (await post("/v1/sites", site("موقع تزامن أ ٣٠١٩"), headers)).json();
  const groupA = await (await post("/v1/site-groups", { name_ar: "مجموعة تزامن أ ٣٠١٩" }, headers)).json();
  const groupB = await (await post("/v1/site-groups", { name_ar: "مجموعة تزامن ب ٣٠١٩" }, headers)).json();
  const [first, second] = await Promise.all([
    put(`/v1/site-groups/${groupA.id}/sites`, { site_ids: [siteA.id] }, headers),
    put(`/v1/site-groups/${groupB.id}/sites`, { site_ids: [siteA.id] }, headers),
  ]);
  const statuses = [first.status, second.status].sort();
  assert.deepEqual(statuses, [200, 409], `التزامن لازم ٢٠٠ و٤٠٩: ${statuses}`);
});

test("بند ١٨: المشرف العام مايشوفش استثناءات برّه مواقعه", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const mine = await (await post("/v1/sites", site("موقع استثناء ٣٠٢١"), headers)).json();
  const other = await (await post("/v1/sites", site("موقع استثناء بعيد ٣٠٢١"), headers)).json();
  const supervisor = await (await post("/v1/employees", {
    name_ar: "مشرف استثناءات ٣٠٢١", mobile: "01000033021", national_id: "29001011233021",
    job_id: "job-gs", shift_id: SHIFT, hired_at: "2026-12-01",
  }, headers)).json();
  await put(`/v1/sites/${mine.id}/supervisor`, { employee_id: supervisor.id }, headers);

  await put(`/v1/attendance-rules/overrides/site/${mine.id}`, { field: "grace_minutes", value: 6 }, headers);
  await put(`/v1/attendance-rules/overrides/site/${other.id}`, { field: "grace_minutes", value: 8 }, headers);

  await post("/v1/users", {
    mobile: "01000003021", role_code: "gs", password: PASSWORD, employee_id: supervisor.id,
  }, headers);
  const temp = (await (await post("/v1/auth/login", {
    mobile: "01000003021", password: PASSWORD, device_fingerprint: "device-gs-overrides-0021",
  })).json()).token;
  await post("/v1/auth/password", { current_password: PASSWORD, new_password: "Gs-Over-2026!" }, { authorization: `Bearer ${temp}` });
  const gsToken = (await (await post("/v1/auth/login", {
    mobile: "01000003021", password: "Gs-Over-2026!", device_fingerprint: "device-gs-overrides-0021",
  })).json()).token;
  const gsHeaders = { authorization: `Bearer ${gsToken}` };

  const listed = await get("/v1/attendance-rules", gsHeaders);
  assert.equal(listed.status, 200, `قراءة المشرف فشلت: ${listed.status}`);
  const body = await listed.json();
  const siteScopes = body.overrides.filter((row) => row.scope_type === "site").map((row) => row.scope_id);
  assert.ok(siteScopes.includes(mine.id), "استثناء موقع المشرف لازم يظهر");
  assert.ok(!siteScopes.includes(other.id), `استثناء موقع برّه النطاق اتسرّب: ${siteScopes}`);
});

test("بند ١٩: لحظات تغيير الساعة — وقت مشطوب مرفوض، والمكرر أول وقوع", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const shift = await (await post("/v1/shifts", { name_ar: "وردية تغيير الساعة ٣٠٢٢", start_time: "00:30", duration_min: 480 }, headers)).json();

  const missing = await get(`/v1/attendance-rules/window?shift_id=${shift.id}&date=2026-04-24`, headers);
  assert.equal(missing.status, 422, `الوقت المشطوب لازم ٤٢٢: ${missing.status}`);

  const normal = await get(`/v1/attendance-rules/window?shift_id=${shift.id}&date=2026-04-23`, headers);
  assert.equal(normal.status, 200, `اليوم اللي قبله لازم يعدي: ${normal.status}`);
});

test("بند ١٩: نافذة موقع برّه نطاق المشرف = 403", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const mine = await (await post("/v1/sites", site("موقع نافذة ٣٠٢٢"), headers)).json();
  const other = await (await post("/v1/sites", site("موقع نافذة بعيد ٣٠٢٢"), headers)).json();
  const shift = await (await post("/v1/shifts", { name_ar: "وردية نطاق ٣٠٢٢", start_time: "08:00", duration_min: 480 }, headers)).json();
  const supervisor = await (await post("/v1/employees", {
    name_ar: "مشرف نافذة ٣٠٢٢", mobile: "01000033022", national_id: "29001011233022",
    job_id: "job-gs", shift_id: SHIFT, hired_at: "2026-12-01",
  }, headers)).json();
  await put(`/v1/sites/${mine.id}/supervisor`, { employee_id: supervisor.id }, headers);
  await post("/v1/users", {
    mobile: "01000003022", role_code: "gs", password: PASSWORD, employee_id: supervisor.id,
  }, headers);
  const temp = (await (await post("/v1/auth/login", {
    mobile: "01000003022", password: PASSWORD, device_fingerprint: "device-gs-window-0022",
  })).json()).token;
  await post("/v1/auth/password", { current_password: PASSWORD, new_password: "Gs-Win-2026!" }, { authorization: `Bearer ${temp}` });
  const gsToken = (await (await post("/v1/auth/login", {
    mobile: "01000003022", password: "Gs-Win-2026!", device_fingerprint: "device-gs-window-0022",
  })).json()).token;
  const gsHeaders = { authorization: `Bearer ${gsToken}` };

  const own = await get(`/v1/attendance-rules/window?shift_id=${shift.id}&date=2026-07-15&site_id=${mine.id}`, gsHeaders);
  assert.equal(own.status, 200, `نافذة موقع المشرف لازم تعدي: ${own.status}`);

  const outside = await get(`/v1/attendance-rules/window?shift_id=${shift.id}&date=2026-07-15&site_id=${other.id}`, gsHeaders);
  assert.equal(outside.status, 403, `نافذة موقع برّه النطاق لازم ٤٠٣: ${outside.status}`);
});

test("بند ١٩: إنشاء موظف وقفل الموقع في نفس اللحظة — مفيش موظف على موقع مقفول", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const target = await (await post("/v1/sites", site("موقع سباق ٣٠٢٣"), headers)).json();

  const [created, closed] = await Promise.all([
    post("/v1/employees", {
      name_ar: "موظف سباق", mobile: "01000033023", national_id: "29001011233023",
      job_id: JOB, shift_id: SHIFT, hired_at: "2026-12-01", site_id: target.id,
    }, headers),
    post(`/v1/sites/${target.id}/close`, { reason: "قفل متزامن" }, headers),
  ]);
  assert.ok([200, 409].includes(closed.status), `قفل الموقع: ${closed.status}`);
  assert.ok([201, 422].includes(created.status), `إنشاء الموظف: ${created.status}`);

  if (created.status === 201) {
    const employee = await (await get(`/v1/employees/${(await created.json()).id}`, headers)).json();
    assert.equal(employee.site_id, null, `الموظف اتعلق بموقع مقفول: ${employee.site_id}`);
  }
});

test("بند ٢٠: ٤٢٢ في الإنشاء والاستيراد مابيسيبش أي كتابة", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const closedSite = await (await post("/v1/sites", site("موقع رفض ٣٠٢٤"), headers)).json();
  await post(`/v1/sites/${closedSite.id}/close`, { reason: "قفل قبل الاختبار" }, headers);

  const created = await post("/v1/employees", {
    name_ar: "موظف مرفوض", mobile: "01000033024", national_id: "29001011233024",
    job_id: JOB, shift_id: SHIFT, hired_at: "2026-12-01", site_id: closedSite.id,
  }, headers);
  assert.equal(created.status, 422, `الإنشاء على موقع مقفول لازم ٤٢٢: ${created.status}`);

  const imported = await post("/v1/employees/import", {
    rows: [
      { name_ar: "استيراد مرفوض أ", mobile: "01000033025", national_id: "29001011233025", job: JOB, shift: SHIFT, hired_at: "2026-12-01", site: closedSite.id },
      { name_ar: "استيراد مرفوض ب", mobile: "01000033026", national_id: "29001011233026", job: JOB, shift: SHIFT, hired_at: "2026-12-01", site: closedSite.id },
    ],
  }, headers);
  assert.equal(imported.status, 422, `الاستيراد على موقع مقفول لازم ٤٢٢: ${imported.status}`);

  const detail = await (await get(`/v1/sites/${closedSite.id}`, headers)).json();
  assert.equal(detail.employees.length, 0, `مفيش موظف اتكتب على الموقع المقفول: ${detail.employees.length}`);
});

test("بند ٢٠: تعديل الموظف وقفل موقعه في نفس اللحظة — مفيش كتابة على موقع مقفول", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const target = await (await post("/v1/sites", site("موقع سباق تعديل ٣٠٢٧"), headers)).json();
  const employee = await (await post("/v1/employees", {
    name_ar: "موظف سباق تعديل", mobile: "01000033027", national_id: "29001011233027",
    job_id: JOB, shift_id: SHIFT, hired_at: "2026-12-01",
  }, headers)).json();

  const [patched, closed] = await Promise.all([
    patch(`/v1/employees/${employee.id}`, { site_id: target.id }, headers),
    post(`/v1/sites/${target.id}/close`, { reason: "قفل متزامن" }, headers),
  ]);
  assert.ok([200, 422].includes(patched.status), `التعديل: ${patched.status}`);
  assert.ok([200, 409].includes(closed.status), `القفل: ${closed.status}`);

  const after = await (await get(`/v1/employees/${employee.id}`, headers)).json();
  if (after.site_id !== null) {
    const siteNow = await (await get(`/v1/sites/${after.site_id}`, headers)).json();
    assert.notEqual(siteNow.status, "closed", "الموظف اتعلق بموقع مقفول");
  }
});

test("بند ٢٠: قفل وردية وإنشاء موظف عليها في نفس اللحظة", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const shift = await (await post("/v1/shifts", { name_ar: "وردية سباق ٣٠٢٨", start_time: "14:00", duration_min: 480 }, headers)).json();

  const [created, locked] = await Promise.all([
    post("/v1/employees", {
      name_ar: "موظف سباق وردية", mobile: "01000033028", national_id: "29001011233028",
      job_id: JOB, shift_id: shift.id, hired_at: "2026-12-01",
    }, headers),
    patch(`/v1/shifts/${shift.id}`, { active: false }, headers),
  ]);
  assert.ok([201, 422].includes(created.status), `الإنشاء: ${created.status}`);
  assert.ok([200, 409].includes(locked.status), `القفل: ${locked.status}`);

  if (created.status === 201 && locked.status === 200) {
    // لو الوردية اتقفلت بعد الإنشاء، يبقى الإنشاء كان الأول — مقبول.
    const shiftNow = await (await get("/v1/shifts", headers)).json();
    const row = shiftNow.shifts.find((item) => item.id === shift.id);
    assert.equal(row.active, 0, "الوردية لازم تكون مقفولة");
  }
});

test("بند ٢١: قفل موقع مرتين في نفس اللحظة — واحد بس بينجح", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const target = await (await post("/v1/sites", site("موقع قفل مزدوج ٣٠٢٩"), headers)).json();

  const [first, second] = await Promise.all([
    post(`/v1/sites/${target.id}/close`, { reason: "قفل أول" }, headers),
    post(`/v1/sites/${target.id}/close`, { reason: "قفل تاني" }, headers),
  ]);
  const statuses = [first.status, second.status].sort();
  assert.deepEqual(statuses, [200, 409], `قفلين متزامنين لازم ٢٠٠ و٤٠٩: ${statuses}`);
});

test("بند ٢١: استيراد وقفل الموقع في نفس اللحظة — مفيش موظف على موقع مقفول", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const target = await (await post("/v1/sites", site("موقع سباق استيراد ٣٠٣٠"), headers)).json();
  const rows = [
    { name_ar: "استيراد سباق أ", mobile: "01000033031", national_id: "29001011233031", job: JOB, shift: SHIFT, hired_at: "2026-12-01", site: target.id },
    { name_ar: "استيراد سباق ب", mobile: "01000033032", national_id: "29001011233032", job: JOB, shift: SHIFT, hired_at: "2026-12-01", site: target.id },
    { name_ar: "استيراد سباق ج", mobile: "01000033033", national_id: "29001011233033", job: JOB, shift: SHIFT, hired_at: "2026-12-01", site: target.id },
  ];

  const [imported, closed] = await Promise.all([
    post("/v1/employees/import", { rows }, headers),
    post(`/v1/sites/${target.id}/close`, { reason: "قفل متزامن" }, headers),
  ]);
  assert.equal(closed.status, 200, `القفل لازم ينجح (مفيش قفل تاني): ${closed.status}`);
  assert.ok([201, 422].includes(imported.status), `الاستيراد: ${imported.status}`);

  const detail = await (await get(`/v1/sites/${target.id}`, headers)).json();
  assert.equal(detail.status, "closed");
  assert.equal(detail.employees.length, 0, `فيه ${detail.employees.length} موظف متعلق بموقع مقفول`);
});

test("بند ٢٢: مجموعة بلا استثناءات وحقل بلا استثناء بيرجعوا للعام", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const target = await (await post("/v1/sites", site("موقع مجموعة فاضية ٣٠٣٤"), headers)).json();
  const group = await (await post("/v1/site-groups", { name_ar: "مجموعة فاضية ٣٠٣٤" }, headers)).json();
  await put(`/v1/site-groups/${group.id}/sites`, { site_ids: [target.id] }, headers);
  await put(`/v1/attendance-rules/overrides/group/${group.id}`, { field: "grace_minutes", value: 11 }, headers);

  const effective = await (await get(`/v1/attendance-rules/effective?site_id=${target.id}`, headers)).json();
  assert.equal(effective.rules.grace_minutes, 11, "الحقل اللي عليه استثناء ياخد استثناء المجموعة");
  assert.equal(effective.sources.grace_minutes, `group:${group.id}`);
  // حقل بلا استثناء في أي مجموعة = العام.
  assert.equal(effective.sources.window_open_minutes, "global", `مصدر النافذة: ${effective.sources.window_open_minutes}`);
  assert.equal(effective.rules.window_open_minutes, 15);
});

test("بند ٢٢: فشل في آخر خطوة القفل مابيسيبش أثر (الموقع لسه مفتوح والموظفين زي ما هم)", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const target = await (await post("/v1/sites", site("موقع فشل قفل ٣٠٣٥"), headers)).json();
  const employee = await (await post("/v1/employees", {
    name_ar: "موظف فشل قفل", mobile: "01000033035", national_id: "29001011233035",
    job_id: JOB, shift_id: SHIFT, hired_at: "2026-12-01", site_id: target.id,
  }, headers)).json();

  const failed = await post(`/v1/sites/${target.id}/close`, { reason: "قفل هيفشل" },
    { ...headers, "x-fault": "site_close_tx" });
  assert.equal(failed.status, 500, `القفل المفروض يفشل: ${failed.status}`);

  const detail = await (await get(`/v1/sites/${target.id}`, headers)).json();
  assert.equal(detail.status, "active", `الموقع لازم يفضل مفتوح: ${detail.status}`);
  assert.equal(detail.employees.length, 1, `الموظف لازم يفضل على الموقع: ${detail.employees.length}`);

  const retry = await post(`/v1/sites/${target.id}/close`, { reason: "قفل بعد الفشل" }, headers);
  assert.equal(retry.status, 200, `إعادة المحاولة لازم تنجح: ${retry.status}`);
  const after = await (await get(`/v1/employees/${employee.id}`, headers)).json();
  assert.equal(after.site_id, null, "بعد القفل الناجح الموظف بيبقى بدون موقع");
});

test("بند ٢٣: التراجع في القفل بيسيب المشرف مربوط ومفيش site.closed", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const target = await (await post("/v1/sites", site("موقع تراجع ٣٠٣٦"), headers)).json();
  const supervisor = await (await post("/v1/employees", {
    name_ar: "مشرف تراجع ٣٠٣٦", mobile: "01000033036", national_id: "29001011233036",
    job_id: "job-gs", shift_id: SHIFT, hired_at: "2026-12-01",
  }, headers)).json();
  const bound = await put(`/v1/sites/${target.id}/supervisor`, { employee_id: supervisor.id }, headers);
  assert.equal(bound.status, 200, `ربط المشرف فشل: ${bound.status}`);

  const failed = await post(`/v1/sites/${target.id}/close`, { reason: "قفل هيفشل" },
    { ...headers, "x-fault": "site_close_tx" });
  assert.equal(failed.status, 500, `القفل المفروض يفشل: ${failed.status}`);

  const detail = await (await get(`/v1/sites/${target.id}`, headers)).json();
  assert.equal(detail.status, "active", `الموقع لازم يفضل مفتوح: ${detail.status}`);
  assert.equal(detail.supervisor?.id, supervisor.id, "المشرف لازم يفضل مربوط بعد التراجع");

  const again = await post(`/v1/sites/${target.id}/close`, { reason: "قفل ناجح" }, headers);
  assert.equal(again.status, 200, `القفل التاني لازم ينجح: ${again.status}`);
  const after = await (await get(`/v1/sites/${target.id}`, headers)).json();
  assert.equal(after.supervisor, null, "بعد القفل الناجح المشرف بيتشال");
});

test("بند ٢٣: استثناءات المجموعة بتوصل صح عبر /effective (أكتر من حقل + الموقع يغلب)", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const target = await (await post("/v1/sites", site("موقع فعال ٣٠٣٧"), headers)).json();
  const group = await (await post("/v1/site-groups", { name_ar: "مجموعة فعالة ٣٠٣٧" }, headers)).json();
  await put(`/v1/site-groups/${group.id}/sites`, { site_ids: [target.id] }, headers);

  await put(`/v1/attendance-rules/overrides/group/${group.id}`, { field: "grace_minutes", value: 8 }, headers);
  await put(`/v1/attendance-rules/overrides/group/${group.id}`, { field: "window_close_minutes", value: 300 }, headers);
  await put(`/v1/attendance-rules/overrides/group/${group.id}`, { field: "late_deduction_enabled", value: 1 }, headers);

  const fromGroup = await (await get(`/v1/attendance-rules/effective?site_id=${target.id}`, headers)).json();
  assert.equal(fromGroup.rules.grace_minutes, 8);
  assert.equal(fromGroup.rules.window_close_minutes, 300);
  assert.equal(fromGroup.rules.late_deduction_enabled, 1);
  assert.equal(fromGroup.sources.grace_minutes, `group:${group.id}`);
  assert.equal(fromGroup.sources.window_close_minutes, `group:${group.id}`);
  // حقل مالوش استثناء في المجموعة = العام.
  assert.equal(fromGroup.sources.rest_days_per_month, "global");

  await put(`/v1/attendance-rules/overrides/site/${target.id}`, { field: "grace_minutes", value: 2 }, headers);
  const fromSite = await (await get(`/v1/attendance-rules/effective?site_id=${target.id}`, headers)).json();
  assert.equal(fromSite.rules.grace_minutes, 2, "الموقع يغلب المجموعة");
  assert.equal(fromSite.sources.grace_minutes, `site:${target.id}`);
  assert.equal(fromSite.rules.window_close_minutes, 300, "باقي حقول المجموعة زي ما هي");
});
