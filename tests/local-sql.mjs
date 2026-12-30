/**
 * قراءة/زرع مباشر في ملف SQLite المحلي بتاع D1.
 *
 * السبب: `npx wrangler d1 execute --local` بيشغّل miniflare تاني جانب `wrangler dev`،
 * وده كان بيوقّف السيرفر اللي الاختبار شغّال عليه (الطلب اللي بعده بيرجع `fetch failed`
 * من غير أي كراش في لوج الـworker). القراءة/الزرع من الملف مباشرة بيمنع الفئة دي كلها.
 *
 * الشكل الراجع نفس شكل `wrangler d1 execute --json` عشان الاختبارات ما تتغيرش:
 *   [{ results: [ {..row..} ], success: true, meta: { duration: 0 } }]
 */
import { execFileSync } from "node:child_process";
import { readdirSync } from "node:fs";
import { join } from "node:path";

const DIR = ".wrangler/state/v3/d1/miniflare-D1DatabaseObject";

function databasePath() {
  let files = [];
  try {
    files = readdirSync(DIR).filter((name) => name.endsWith(".sqlite") && !name.startsWith("metadata"));
  } catch {
    throw new Error(`مجلد قاعدة D1 المحلية مش موجود: ${DIR}`);
  }
  if (files.length !== 1) {
    throw new Error(`لازم ملف قاعدة واحد في ${DIR}، اتلقى: ${files.join(", ") || "مفيش"}`);
  }
  return join(DIR, files[0]);
}

const RUNNER = `
import json, sqlite3, sys
db = sqlite3.connect(sys.argv[1], timeout=30, isolation_level=None)
cur = db.execute(sys.argv[2])
rows = []
if cur.description:
    names = [c[0] for c in cur.description]
    rows = [dict(zip(names, row)) for row in cur.fetchall()]
print(json.dumps([{"results": rows, "success": True, "meta": {"duration": 0}}], ensure_ascii=False))
db.close()
`;

export function sql(statement) {
  return execFileSync("python3", ["-c", RUNNER, databasePath(), statement], {
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  });
}
