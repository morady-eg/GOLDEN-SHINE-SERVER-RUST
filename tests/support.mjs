/** أدوات مشتركة للاختبارات: تأسيس أول حساب بكلمة سر مؤقتة ثم تغييرها. */
const BASE = process.env.BASE_URL ?? "http://127.0.0.1:8787";
const BOOTSTRAP = process.env.BOOTSTRAP_TOKEN ?? "local-dev-bootstrap-token";

export const TEMP_PASSWORD = "Temp-Pass-2026!";
export const FINAL_PASSWORD = "Staging-Pass-1";

const __clientIp = () => `10.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}.${Math.floor(Math.random() * 250) + 1}`;
const post = (path, body, headers = {}) =>
  fetch(`${BASE}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", "cf-connecting-ip": __clientIp(), ...headers },
    body: JSON.stringify(body),
  });

/**
 * بيعمل التأسيس بكلمة سر مؤقتة، ويدخل بيها، ويغيّرها للحقيقية.
 * السيرفر بيرفض أي طلب تاني قبل التغيير، فكل الاختبارات بتستخدم كلمة السر النهائية.
 */
export async function bootstrapAndRotate(mobile) {
  const res = await post("/v1/bootstrap", { mobile, password: TEMP_PASSWORD }, { "x-bootstrap-token": BOOTSTRAP });
  // 409 = متأسس قبل كده وكلمته اتغيرت — مفيش محاولة دخول (الغلط بيقفل الحساب).
  if (res.status !== 201) {
    return;
  }
  const login = await post("/v1/auth/login", {
    mobile, password: TEMP_PASSWORD, device_fingerprint: "device-ops-0000000000",
  });
  if (login.status !== 200) {
    return;
  }
  const token = (await login.json()).token;
  const change = await post("/v1/auth/password",
    { current_password: TEMP_PASSWORD, new_password: FINAL_PASSWORD },
    { authorization: `Bearer ${token}` });
  if (change.status !== 200) {
    throw new Error(`rotate ${mobile} failed: ${change.status}`);
  }
}
