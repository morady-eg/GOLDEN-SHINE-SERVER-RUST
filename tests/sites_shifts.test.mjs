/**
 * الجزء ٣ — المواقع والورديات: قفل مش حذف، ورديتين كحد أقصى، مشرف واحد لكل موقع،
 * والصلاحيات بمفاتيح المرجع (`sites.*` / `shifts.*`) مش `employees.edit`.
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

async function opsToken() {
  const res = await post("/v1/auth/login", {
    mobile: "01000000001", password: PASSWORD, device_fingerprint: "device-employees-0001",
  });
  assert.equal(res.status, 200, `دخول مدير التشغيل فشل: ${res.status}`);
  return (await res.json()).token;
}

const site = (name, extra = {}) => ({ name_ar: name, lat: 31.2, lng: 29.9, ...extra });
const employee = (suffix, extra = {}) => ({
  name_ar: `موظف مواقع ${suffix}`,
  mobile: `0100003${suffix}`,
  national_id: `2900101123${suffix}`,
  job_id: JOB,
  shift_id: SHIFT,
  hired_at: "2026-12-01",
  ...extra,
});

test("بند ٣: إنشاء موقع — التحقق والنطاق وتكرار الاسم", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const created = await post("/v1/sites", site("موقع التحقق ٣٠٠١"), headers);
  assert.equal(created.status, 201, `إنشاء الموقع فشل: ${created.status}`);
  const body = await created.json();
  assert.equal(body.radius_m, 150, "النطاق الافتراضي ١٥٠ متر");

  const duplicate = await post("/v1/sites", site("موقع التحقق ٣٠٠١"), headers);
  assert.equal(duplicate.status, 409, `الاسم المكرر لازم ٤٠٩: ${duplicate.status}`);

  const badRadius = await post("/v1/sites", site("موقع نطاق غلط", { radius_m: 40 }), headers);
  assert.equal(badRadius.status, 422, `نطاق ٤٠ متر لازم ٤٢٢: ${badRadius.status}`);

  const halfPoint = await post("/v1/sites", site("موقع نقطة ناقصة", { second_lat: 31.21 }), headers);
  assert.equal(halfPoint.status, 422, `نقطة تانية لوحدها لازم ٤٢٢: ${halfPoint.status}`);

  const farPoint = await post("/v1/sites", site("موقع نقطة بعيدة", { second_lat: 31.30, second_lng: 29.9 }), headers);
  assert.equal(farPoint.status, 422, `نقطتين أبعد من ٥٠٠ متر لازم ٤٢٢: ${farPoint.status}`);
});

test("بند ٣: القائمة والقراءة — الموقع بيرجّع وردياته وموظفينه ومشرفه", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const created = await (await post("/v1/sites", site("موقع القراءة ٣٠٠٢"), headers)).json();

  const list = await get("/v1/sites", headers);
  assert.equal(list.status, 200, `قائمة المواقع فشلت: ${list.status}`);
  const listed = (await list.json()).sites.find((row) => row.id === created.id);
  assert.ok(listed, "الموقع الجديد لازم يظهر في القائمة");
  assert.equal(typeof listed.active_employees, "number", "عدد الموظفين النشطين مطلوب");

  const one = await get(`/v1/sites/${created.id}`, headers);
  assert.equal(one.status, 200, `قراءة الموقع فشلت: ${one.status}`);
  const detail = await one.json();
  assert.deepEqual(detail.shifts, [], "موقع جديد من غير ورديات");
  assert.equal(detail.supervisor, null, "موقع جديد من غير مشرف");
});

test("بند ٣: تعديل الموقع — الاسم بيتغير والقفل بيمنع التعديل", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const created = await (await post("/v1/sites", site("موقع التعديل ٣٠٠٣"), headers)).json();

  const renamed = await patch(`/v1/sites/${created.id}`, { name_ar: "موقع التعديل ٣٠٠٣ بعد" }, headers);
  assert.equal(renamed.status, 200, `تعديل الاسم فشل: ${renamed.status}`);
  assert.equal((await renamed.json()).name_ar, "موقع التعديل ٣٠٠٣ بعد");

  const noReason = await post(`/v1/sites/${created.id}/close`, {}, headers);
  assert.equal(noReason.status, 422, `قفل بدون سبب لازم ٤٢٢: ${noReason.status}`);

  const closed = await post(`/v1/sites/${created.id}/close`, { reason: "اتقفل للاختبار" }, headers);
  assert.equal(closed.status, 200, `قفل الموقع فشل: ${closed.status}`);
  const closedBody = await closed.json();
  assert.equal(closedBody.status, "closed");

  const afterClose = await patch(`/v1/sites/${created.id}`, { name_ar: "اسم بعد القفل" }, headers);
  assert.equal(afterClose.status, 409, `تعديل موقع مقفول لازم ٤٠٩: ${afterClose.status}`);
});

test("بند ٦: ورديات الموقع — الاتنين كحد أقصى، والأولى أساسية، والوردية المستخدمة ما تتشالش", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const created = await (await post("/v1/sites", site("موقع الورديات ٣٠٠٤"), headers)).json();
  const shiftA = await (await post("/v1/shifts", { name_ar: "وردية أ ٣٠٠٤", start_time: "08:00", duration_min: 480 }, headers)).json();
  const shiftB = await (await post("/v1/shifts", { name_ar: "وردية ب ٣٠٠٤", start_time: "16:00", duration_min: 480 }, headers)).json();
  const shiftC = await (await post("/v1/shifts", { name_ar: "وردية ج ٣٠٠٤", start_time: "20:00", duration_min: 480 }, headers)).json();

  const two = await put(`/v1/sites/${created.id}/shifts`, { shift_ids: [shiftA.id, shiftB.id] }, headers);
  assert.equal(two.status, 200, `ربط ورديتين فشل: ${two.status}`);
  assert.equal((await two.json()).primary_shift_id, shiftA.id, "الأولى هي الأساسية");

  const three = await put(`/v1/sites/${created.id}/shifts`, { shift_ids: [shiftA.id, shiftB.id, shiftC.id] }, headers);
  assert.equal(three.status, 422, `تلات ورديات لازم ٤٢٢: ${three.status}`);

  const repeated = await put(`/v1/sites/${created.id}/shifts`, { shift_ids: [shiftA.id, shiftA.id] }, headers);
  assert.equal(repeated.status, 422, `وردية مكررة لازم ٤٢٢: ${repeated.status}`);

  const employeeRes = await post("/v1/employees", employee("3004", { site_id: created.id, shift_id: shiftA.id }), headers);
  assert.equal(employeeRes.status, 201, `إنشاء الموظف فشل: ${employeeRes.status}`);

  const dropUsed = await put(`/v1/sites/${created.id}/shifts`, { shift_ids: [shiftB.id] }, headers);
  assert.equal(dropUsed.status, 409, `شيل وردية عليها موظفين لازم ٤٠٩: ${dropUsed.status}`);

  const still = await get(`/v1/sites/${created.id}`, headers);
  const detail = await still.json();
  assert.equal(detail.shifts.length, 2, "الربط القديم ما اتغيرش بعد الرفض");
  assert.equal(detail.shifts[0].id, shiftA.id, "الوردية الأساسية لسه الأولانية");
  assert.equal(detail.employees.length, 1, "الموظف لسه على الموقع");
});

test("بند ٧: مشرف الموقع — لازم وظيفته «مشرف عام» ونشط", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const created = await (await post("/v1/sites", site("موقع المشرف ٣٠٠٥"), headers)).json();

  const supervisor = await (await post("/v1/employees", employee("3005", { job_id: "job-gs" }), headers)).json();
  const plain = await (await post("/v1/employees", employee("3015"), headers)).json();

  const notSupervisor = await put(`/v1/sites/${created.id}/supervisor`, { employee_id: plain.id }, headers);
  assert.equal(notSupervisor.status, 422, `موظف مش مشرف لازم ٤٢٢: ${notSupervisor.status}`);

  const bound = await put(`/v1/sites/${created.id}/supervisor`, { employee_id: supervisor.id }, headers);
  assert.equal(bound.status, 200, `ربط المشرف فشل: ${bound.status}`);

  const detail = await (await get(`/v1/sites/${created.id}`, headers)).json();
  assert.equal(detail.supervisor?.id, supervisor.id, "المشرف لازم يظهر في قراءة الموقع");

  const cleared = await put(`/v1/sites/${created.id}/supervisor`, { employee_id: null }, headers);
  assert.equal(cleared.status, 200, `إزالة المشرف فشلت: ${cleared.status}`);
  const afterClear = await (await get(`/v1/sites/${created.id}`, headers)).json();
  assert.equal(afterClear.supervisor, null, "المشرف اتشال");
});

test("بند ٩: قفل الموقع بيسيب موظفينه بدون موقع في نفس الحركة", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const created = await (await post("/v1/sites", site("موقع القفل ٣٠٠٦"), headers)).json();
  const made = await (await post("/v1/employees", employee("3006", { site_id: created.id }), headers)).json();

  const closed = await post(`/v1/sites/${created.id}/close`, { reason: "الموقع اتقفل" }, headers);
  assert.equal(closed.status, 200, `القفل فشل: ${closed.status}`);
  const body = await closed.json();
  assert.equal(body.employees_without_site, 1, `عدد الموظفين اللي بقوا بدون موقع: ${body.employees_without_site}`);

  const employeeAfter = await (await get(`/v1/employees/${made.id}`, headers)).json();
  assert.equal(employeeAfter.site_id, null, `الموظف لازم يبقى بدون موقع: ${employeeAfter.site_id}`);
});

test("بند ١٠: الصلاحيات بمفاتيح المرجع — المشرف العام بيقرا مواقعه بس ومش بيعدّل", async () => {
  const headers = { authorization: `Bearer ${await opsToken()}` };
  const mine = await (await post("/v1/sites", site("موقع نطاق ٣٠٠٧"), headers)).json();
  const other = await (await post("/v1/sites", site("موقع بره النطاق ٣٠٠٧"), headers)).json();
  const supervisor = await (await post("/v1/employees", employee("3007", { job_id: "job-gs" }), headers)).json();
  await put(`/v1/sites/${mine.id}/supervisor`, { employee_id: supervisor.id }, headers);

  await post("/v1/users", {
    mobile: "01000003007", role_code: "gs", password: PASSWORD, employee_id: supervisor.id,
  }, headers);
  const firstLogin = await post("/v1/auth/login", {
    mobile: "01000003007", password: PASSWORD, device_fingerprint: "device-gs-sites-0007",
  });
  assert.equal(firstLogin.status, 200, `دخول المشرف فشل: ${firstLogin.status}`);
  const temp = (await firstLogin.json()).token;
  const rotated = await post("/v1/auth/password",
    { current_password: PASSWORD, new_password: "Gs-Sites-2026!" }, { authorization: `Bearer ${temp}` });
  assert.equal(rotated.status, 200, `تغيير كلمة المشرف فشل: ${rotated.status}`);
  const gsToken = (await (await post("/v1/auth/login", {
    mobile: "01000003007", password: "Gs-Sites-2026!", device_fingerprint: "device-gs-sites-0007",
  })).json()).token;
  const gsHeaders = { authorization: `Bearer ${gsToken}` };

  const list = await get("/v1/sites", gsHeaders);
  assert.equal(list.status, 200, `قائمة مواقع المشرف فشلت: ${list.status}`);
  const ids = (await list.json()).sites.map((row) => row.id);
  assert.ok(ids.includes(mine.id), "المشرف لازم يشوف موقعه");
  assert.ok(!ids.includes(other.id), "المشرف مايشوفش موقع بره نطاقه");

  const outside = await get(`/v1/sites/${other.id}`, gsHeaders);
  assert.equal(outside.status, 404, `موقع بره النطاق لازم ٤٠٤: ${outside.status}`);

  const create = await post("/v1/sites", site("موقع من المشرف ٣٠٠٧"), gsHeaders);
  assert.equal(create.status, 403, `المشرف مايضيفش مواقع — لازم ٤٠٣: ${create.status}`);

  const shift = await post("/v1/shifts", { name_ar: "وردية من المشرف ٣٠٠٧", start_time: "09:00", duration_min: 480 }, gsHeaders);
  assert.equal(shift.status, 403, `المشرف مايضيفش ورديات — لازم ٤٠٣: ${shift.status}`);
});
