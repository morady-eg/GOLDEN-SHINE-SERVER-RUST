/**
 * بند ٤٩: الحارس الذري على الشهر المقفول (ترحيل 0075).
 *
 * الفحص المسبق (`ensure_month_open`) بيقرا الحالة قبل الكتابة، فبينهم سباق: طلب بيقرا
 * «مفتوح»، طلب تاني يقفل الشهر، وبعدين الأول بيكتب. الاختبار ده بيثبت إن الرفض جوه
 * المعاملة نفسها (تريجر) — يعني حتى لو الفحص المسبق عدّى، الكتابة بترفض.
 *
 * بيشتغل على شهور مستقبلية (2099-04 مقفول / 2099-05 مفتوح) عشان ما يلمسش بيانات أي اختبار تاني.
 */
import test from "node:test";
import assert from "node:assert/strict";

import { sql } from "./local-sql.mjs";

const one = (out, key = "c") => Number((out.match(new RegExp(`"${key}":\\s*(-?\\d+)`)) || [])[1] ?? -1);
const CLOSED = "2099-04";
const OPEN = "2099-05";

const employeeId = () => {
  const raw = sql("SELECT id FROM employees LIMIT 1");
  const parsed = JSON.parse(raw);
  const block = Array.isArray(parsed) ? parsed[0] : parsed;
  return block.results[0]?.id;
};

const insertPunch = (id, workDate) =>
  sql(`INSERT INTO attendance (id, employee_id, work_date, check_in_at, captured_at, lat, lng, accuracy_m, status)
       VALUES ('${id}', '${employeeId()}', '${workDate}', '${workDate}T08:00:00.000Z', '${workDate}T08:00:00.000Z', 31.2, 29.9, 10, 'present')`);

test("بند ٤٩: التريجر بيرفض الكتابة في شهر مقفول حتى لو الفحص المسبق عدّى", () => {
  assert.ok(employeeId(), "لازم يكون فيه موظف في القاعدة");
  // الحارس بيشتغل لما استثناء الصيانة مقفول (الافتراضي في الإنتاج).
  sql("DELETE FROM month_guard_bypass");
  sql(`INSERT INTO payroll_months (month, status) VALUES ('${CLOSED}', 'locked')
       ON CONFLICT(month) DO UPDATE SET status = 'locked'`);
  sql(`DELETE FROM attendance WHERE id IN ('guard-closed-1', 'guard-open-1', 'guard-moved-1')`);

  // ١) شهر مقفول: الإدراج بيترفض من التريجر نفسه.
  assert.throws(
    () => insertPunch("guard-closed-1", `${CLOSED}-15`),
    /month_closed/,
    "الإدراج في شهر مقفول لازم يترفض بـmonth_closed",
  );
  assert.equal(one(sql(`SELECT count(*) AS c FROM attendance WHERE id = 'guard-closed-1'`)), 0, "مفيش صف اتكتب");

  // ٢) شهر مفتوح (مالوش صف في payroll_months): الإدراج بيمشي عادي.
  insertPunch("guard-open-1", `${OPEN}-15`);
  assert.equal(one(sql(`SELECT count(*) AS c FROM attendance WHERE id = 'guard-open-1'`)), 1, "الشهر المفتوح بيتكتب فيه");

  // ٣) نقل صف من شهر مفتوح لشهر مقفول: التريجر بيرفض التعديل كمان.
  assert.throws(
    () => sql(`UPDATE attendance SET work_date = '${CLOSED}-15' WHERE id = 'guard-open-1'`),
    /month_closed/,
    "التعديل اللي بينقل الصف لشهر مقفول لازم يترفض",
  );
  assert.equal(one(sql(`SELECT count(*) AS c FROM attendance WHERE id = 'guard-open-1' AND work_date = '${OPEN}-15'`)), 1, "الصف ما اتحركش");

  // ٤) وبعد ما الشهر يرجع مفتوح، نفس الكتابة بتمشي — يعني الحارس على الحالة مش على الجدول.
  sql(`UPDATE payroll_months SET status = 'open' WHERE month = '${CLOSED}'`);
  sql(`UPDATE attendance SET work_date = '${CLOSED}-15' WHERE id = 'guard-open-1'`);
  assert.equal(one(sql(`SELECT count(*) AS c FROM attendance WHERE id = 'guard-open-1' AND work_date = '${CLOSED}-15'`)), 1, "بعد الفتح الكتابة مشيت");

  // تنظيف كامل.
  sql(`DELETE FROM attendance WHERE id IN ('guard-closed-1', 'guard-open-1', 'guard-moved-1')`);
  sql(`DELETE FROM payroll_months WHERE month IN ('${CLOSED}', '${OPEN}')`);
});
