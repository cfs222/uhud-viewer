# UHUD Viewer

عارض مشاهد ثلاثية الأبعاد لملفات `uhud`، بلغة Rust دون أي مكتبات خارجية (Win32 + OpenGL 3.3).

## التنزيل
من صفحة **Releases**: `portable-x64.zip` (بلا تثبيت) أو `setup-x64.exe` (مثبّت). كل دفعة إلى `main` تبني وتختبر وتنشر إصدارًا.

## إضافة Blender 3.6
نزّل `uhud-blender-*.zip` من Releases (لا تفك ضغطه)، ثم Edit › Preferences › Add-ons › Install، وفعّلها، ثم File › Import › UHUD scene. كودها في `blender/`.

## المجموعات
اختيارية. العارض: قائمة «المجموعات» تميّز مجموعة أو عنصرًا، و`Esc` يلغي. Blender: كل مجموعة Collection متداخلة.

## البنية
| الملف | وظيفته |
|---|---|
| `src/zip.rs` `json.rs` `scene.rs` | قراءة الملف والتحقق منه |
| `src/camera.rs` `geometry.rs` | الكاميرا والأوجه |
| `src/gl.rs` `render.rs` | الرسم |
| `src/win32.rs` | النافذة والتحكم |
| `format.json` | امتداد الملف (المكان الوحيد لتغييره؛ غيّر أيضًا اسم ملف العينة) |

## الاختبار
`cargo test` ثم `python tests/damaged.py <exe>`. أوامر إضافية: `uhud-viewer --check FILE` و`--screenshot FILE OUT.ppm [W H]` (الأخير يعمل على Linux أيضًا للاختبار).
