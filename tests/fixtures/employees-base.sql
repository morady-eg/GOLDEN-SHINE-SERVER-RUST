-- بيانات أساسية لاختبار إنشاء الموظف: وظيفة ووردية وموقع.
INSERT OR IGNORE INTO job_titles (id, name_ar, department) VALUES ('11111111-1111-4111-8111-111111111111', 'فرد أمن', 'الأمن');
INSERT OR IGNORE INTO shifts (id, name_ar, start_time, duration_min) VALUES ('33333333-3333-4333-8333-333333333333', 'صباحي', '08:00', 480);
INSERT OR IGNORE INTO sites (id, name_ar, lat, lng, radius_m) VALUES ('22222222-2222-4222-8222-222222222222', 'موقع ١', 31.2, 29.9, 150);
