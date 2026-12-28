# ملحق مراجعة الجزء ١ — ما طلبه المراجع

## تعريف جداول الأمان (من 0002 و0028)
```sql
CREATE TABLE IF NOT EXISTS devices (
  id            TEXT PRIMARY KEY CHECK (length(id) = 36),
  user_id       TEXT NOT NULL REFERENCES users(id),
  fingerprint   TEXT NOT NULL CHECK (length(fingerprint) BETWEEN 16 AND 128),
  name          TEXT,
  platform      TEXT CHECK (platform IS NULL OR platform IN ('android','ios','web','desktop')),
  approved      INTEGER NOT NULL DEFAULT 1 CHECK (approved IN (0,1)),
  blocked       INTEGER NOT NULL DEFAULT 0 CHECK (blocked IN (0,1)),
  first_seen_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  last_seen_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  approved_at   TEXT,
  approved_by_user_id TEXT REFERENCES users(id),
  UNIQUE (user_id, fingerprint)
);
CREATE TABLE IF NOT EXISTS sessions (
  id            TEXT PRIMARY KEY CHECK (length(id) = 36),
  user_id       TEXT NOT NULL REFERENCES users(id),
  token_hash    TEXT NOT NULL UNIQUE CHECK (length(token_hash) = 64),
  device_id     TEXT REFERENCES devices(id),
  created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  last_seen_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  expires_at    TEXT NOT NULL,
  revoked_at    TEXT,
  revoked_reason TEXT,
  ip            TEXT,
  user_agent    TEXT
);
CREATE TABLE IF NOT EXISTS login_attempts (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  at           TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  mobile       TEXT NOT NULL,
  user_id      TEXT REFERENCES users(id),
  ip           TEXT,
  fingerprint  TEXT,
  success      INTEGER NOT NULL CHECK (success IN (0,1)),
  reason       TEXT
);
CREATE TABLE IF NOT EXISTS password_resets (
  id            TEXT PRIMARY KEY CHECK (length(id) = 36),
  user_id       TEXT NOT NULL REFERENCES users(id),
  code_hash     TEXT NOT NULL CHECK (length(code_hash) = 64),
  created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  expires_at    TEXT NOT NULL,
  used_at       TEXT,
  attempts      INTEGER NOT NULL DEFAULT 0,
  created_by_user_id TEXT REFERENCES users(id)
);
```

## secure::ct_eq
```rust
//! مقارنات الأسرار بزمن ثابت. ممنوع `==` على أي سر.

/// مقارنة نصين في زمن ثابت بالنسبة للطول الأطول.
pub fn ct_eq(left: &str, right: &str) -> bool {
    let a = left.as_bytes();
    let b = right.as_bytes();
    let mut diff = (a.len() ^ b.len()) as u8;
    let len = a.len().max(b.len());
    for index in 0..len {
        let x = *a.get(index).unwrap_or(&0);
        let y = *b.get(index).unwrap_or(&0);
        diff |= x ^ y;
    }
    diff == 0
}
```

## توزيع role_permissions (من القاعدة المحلية بعد الترحيلات)
```
        "code": "ops",	        "n": 55
        "code": "gs",	        "n": 18
        "code": "deputy",	        "n": 17
        "code": "employee",	        "n": 3
```
