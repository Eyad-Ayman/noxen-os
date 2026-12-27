# 300 more ideas

The list of 2026-12-22, in the words it was given. State: "Built on the PC" means the code compiles and the shell's tests pass there; it was not tried on the tablet. "In the code" was there before this list.

| # | Idea | State | Note |
| --- | --- | --- | --- |
| | **سرعة الفتح واللمس** | | |
| 1 | قياس تلقائي لوقت فتح كل برنامج | Built on the PC | until the interface answers; not the first picture of Android and Linux apps |
| 2 | تجهيز أكتر 3 برامج بتستخدمها قبل ما تفتحها | Built on the PC | the likely app's files are read ahead (warm.rs) |
| 3 | رسم هيكل البرنامج فورا والمحتوى بعده | In the code | grey shapes of a page while the window grows |
| 4 | حفظ آخر شكل للبرنامج وعرضه لحظة الفتح | In the code | the last picture shows while an app loads |
| 5 | رفع سرعة المعالج لحظة اللمس بس | In the code | turbo keeps the top speed; in the other modes the interface's own threads ask for it only while they work |
| 6 | تأجيل أي شغل خلفي وقت اللمس | Built on the PC | work waits while a finger is on the glass (hand.rs) |
| 7 | توقع حركة الصباع عشان السحب يلزق فيه | Built on the PC | Meet the finger |
| 8 | قراءة اللمس قبل رسم الكادر مباشرة | In the code | the touches that come while a frame waits go into that frame |
| 9 | تحميل الأيقونات كلها في صورة واحدة | Partly | each icon is kept drawn, not all in one picture |
| 10 | تجهيز الـshaders وقت التثبيت | In the code | kept on the storage after the first use, and an install keeps them |
| 11 | فتح الكيبورد من الذاكرة على طول | In the code | the keyboard is always made, only moved out of sight |
| 12 | إلغاء أي أنيميشن لو لمست في نصه | In the code | every motion turns back from where it is, it never has to end first |
| 13 | تحميل القوايم الطويلة بالجزء الظاهر بس | In the code | Wi-Fi, app, Store, photo, file, music and mail lists |
| 14 | تجهيز Settings في الخلفية بعد الإقلاع | Not needed | the program is locked in memory whole; the page is built behind its shape |
| 15 | تنبيه داخلي لو كادر اتأخر، مع السبب | Built on the PC | Smoothness page |
| | **الرام** | | |
| 16 | تجميد البرامج في الخلفية بدل قفلها | In the code | background apps are paused |
| 17 | حد رام لكل برنامج | Built on the PC | a limit you choose; the app closes past it |
| 18 | ترتيب القفل حسب استخدامك | Built on the PC | memory short: the app opened least goes first |
| 19 | ضغط صور البرامج الأخيرة | Built on the PC |  |
| 20 | مسح الصور الكبيرة من الذاكرة بعد الخروج | In the code | pictures leave with the viewer, wallpapers one at a time |
| 21 | ضبط zram لوحده حسب الضغط | In the code | follows the pressure the kernel measures |
| 22 | اختيار خوارزمية الضغط الأسرع بالتجربة | In the code | lz4, lzo-rle and zstd tried on the tablet itself, once for each kernel; the quickest is used from the next start |
| 23 | إنذار بدري قبل ما الرام تخلص | Built on the PC | a notice before it runs out |
| 24 | كشف البرامج اللي بتسرّب رام | Built on the PC | an app that only grows is named |
| 25 | تنويم تابات المتصفح القديمة | In the code |  |
| 26 | حد لعدد التابات المفتوحة | In the code | 3 live pages at most |
| 27 | حفظ مكانك في البرنامج قبل قفله | In the code | films, PDFs, music; outside apps are paused, not closed |
| 28 | مشاركة الخطوط بين البرامج | In the code | fonts are read from one copy by the kernel |
| 29 | وضع "برنامج واحد بس" للألعاب | Built on the PC | Free memory first, for each app |
| 30 | تقرير أسبوعي بأكتر برامج بتاكل رام | Built on the PC |  |
| | **الجرافيك** | | |
| 31 | رسم الجزء اللي اتغير بس من الشاشة | In the code | only what changed is redrawn |
| 32 | تقليل الـblur لوحده لما الكادرات تنزل | Built on the PC |  |
| 33 | تجهيز الخلفية المموهة مرة واحدة | In the code |  |
| 34 | نزول لـ30 كادر في الشاشات الثابتة | In the code | a still screen draws nothing at all |
| 35 | وقف الرسم تماما لما مفيش حركة | In the code | nothing moves, nothing is drawn |
| 36 | عرض الفيديو مباشرة من غير دمج | Not possible now | needs a screen driver change tried on the tablet itself |
| 37 | دقة أقل للألعاب التقيلة | Built on the PC | for each app: a quarter of the points |
| 38 | تقليل الطبقات الشفافة فوق بعض | In the code | Ultra Lite and the motion budget leave them out |
| 39 | ظلال جاهزة كصور | In the code | the drawing engine keeps each shadow as a picture |
| 40 | خلفيات بمقاس الشاشة بالظبط | In the code | yours are cut to the screen when chosen |
| 41 | حركة أبسط لما الجهاز يسخن | In the code | lighter effects when hot |
| 42 | تثبيت معدل الكادرات بدل ما يتذبذب | In the code | frames drawn ahead with even steps |
| 43 | رسم النص مرة واحدة وإعادة استخدامه | In the code | the drawing library keeps the letters |
| 44 | كشف أي عنصر بيرسم من غير لازمة | Built on the PC | Smoothness, Does it rest? |
| 45 | اختبار سلاسة قبل كل تحديث | Built on the PC | Smoothness test, compared with the version before |
| | **التخزين والإقلاع** | | |
| 46 | تشغيل الخدمات مع بعض وقت الإقلاع | Not needed | measured 25 December: the interface starts 7 s after the first service; at most 1 or 2 s are left, with an experimental setting that can hang a start |
| 47 | تأجيل الخدمات اللي مش محتاجها فورا | In the code | only the network, sound and memory come before the interface |
| 48 | رسم زمني لكل خطوة إقلاع | Built on the PC | The start of the tablet |
| 49 | قراءة ملفات الإقلاع بترتيب جاهز | In the code | the interface's files are read ahead, from the list of the last start |
| 50 | تقليل الكتابة على الذاكرة الداخلية | In the code | no write for a read, small changes gathered for 15 s |
| 51 | اللوجات في الرام مع حفظ المهم | In the code | the system's log is in memory; the kernel's and the interface's are kept, with a limit |
| 52 | تنظيف مواعيده وقت الشحن | Partly | the chores that wait for the charger; fstrim left out on purpose |
| 53 | ضغط البرامج اللي مش بتستخدمها | Built on the PC | the freezer (rest.rs) |
| 54 | كشف الملفات المكررة | Built on the PC | lists them, deletes nothing |
| 55 | كشف الصور المتشابهة | Built on the PC |  |
| 56 | نقل الملفات الكبيرة للكارت باقتراح | Built on the PC | moves the big ones to the card |
| 57 | فحص صحة الذاكرة الداخلية | Built on the PC |  |
| 58 | فحص سرعة كارت الـSD | Built on the PC |  |
| 59 | توقع امتى المساحة هتخلص | Built on the PC |  |
| 60 | تحديثات بالفرق بس بدل الملف كله | Not possible now | the package tool has no difference updates |
| | **البطارية والحرارة** | | |
| 61 | نوم أعمق والشاشة مطفية | Built on the PC | noxen-sleep |
| 62 | قايمة باللي بيصحّي الجهاز | In the code |  |
| 63 | تجميع مزامنة البرامج في وقت واحد | In the code | mail and Drive, in the first minutes of each half hour with the screen dark |
| 64 | قفل الواي فاي بالليل بعد فترة | Built on the PC | a rule at an hour |
| 65 | وقف الشحن عند 80% | Built on the PC | stops at 80, goes on at 75 (charge.rs) |
| 66 | شحن هادي بالليل | Built on the PC | at night it goes in slowly (charge.rs) |
| 67 | عمر البطارية الفعلي مع الوقت | In the code |  |
| 68 | توقع الوقت الباقي من استخدامك | Built on the PC | while the screen is on |
| 69 | مقارنة استهلاك النهارده بامبارح | Built on the PC | seven days; while the screen is on |
| 70 | تنبيه لو برنامج بيستهلك بشكل غريب | Built on the PC |  |
| 71 | وضع "وصّلني لحد الساعة كذا" | Built on the PC |  |
| 72 | سطوع أقل تلقائي للفيديو الطويل | Built on the PC |  |
| 73 | خلفية سودا لما البطارية تقل | In the code | a switch: black at 15% until it charges |
| 74 | رسم بياني للحرارة | Built on the PC | numbers, no graph |
| 75 | حد حرارة أثناء الشحن | Built on the PC |  |
| 76 | تنبيه إن الشاحن بطيء | Built on the PC |  |
| 77 | معايرة نسبة البطارية | Built on the PC | measured while charging (bat_learn.rs) |
| 78 | حفظ الشغل المفتوح قبل ما الجهاز يفصل | Built on the PC |  |
| 79 | وضع مكتبي للجهاز الموصول دايما | Built on the PC |  |
| 80 | استهلاك كل برنامج بالساعة | Built on the PC |  |
| | **الشبكة** | | |
| 81 | اختبار سرعة النت | Built on the PC | 10 MB from Cloudflare, when asked |
| 82 | إعادة اتصال أسرع بعد النوم | Built on the PC |  |
| 83 | اختيار أقوى شبكة لوحده | Built on the PC |  |
| 84 | DNS سريع مع ذاكرة محلية | Built on the PC | dnsmasq cache |
| 85 | حد استهلاك لكل برنامج | In the code | half of the processor, on the page of each app |
| 86 | تنزيل يكمل بعد القطع | Built on the PC |  |
| 87 | تنزيلات مجدولة بالليل | Built on the PC |  |
| 88 | تنبيه لشبكات تسجيل الدخول | Built on the PC |  |
| 89 | مشاركة الواي فاي بـQR | Built on the PC |  |
| 90 | خريطة الأجهزة على شبكتك | Built on the PC |  |
| | **الشاشة الرئيسية** | | |
| 91 | بحث واحد لكل حاجة بالسحب لتحت | In the code | pull the middle of the home down: apps, files and settings |
| 92 | تعديل مقاس الـwidgets بالسحب | In the code | the arrange view of the home |
| 93 | مجموعة widgets فوق بعض | Built on the PC | Stack: three in one, a tap turns it |
| 94 | شاشة رئيسية مختلفة للشغل وللبيت | In the code | Spaces have their own widgets, and a rule changes them by place, network or time |
| 95 | حفظ نسخة من ترتيب الشاشة | Built on the PC |  |
| 96 | ترتيب الأيقونات بالألوان | Built on the PC |  |
| 97 | قفل الترتيب ضد اللخبطة | Built on the PC |  |
| 98 | نقل كذا أيقونة مع بعض | In the code | tick icons while arranging, hold one of them and all go along |
| 99 | اقتراح مسح البرامج المهجورة | Built on the PC |  |
| 100 | widget لآخر ملفات | Built on the PC |  |
| 101 | widget للمهام | Built on the PC |  |
| 102 | widget لمواعيد الصلاة | Built on the PC | widget added |
| 103 | widget للعد التنازلي | Built on the PC | widget added |
| 104 | widget لصورة أو ألبوم | Built on the PC | one picture |
| 105 | فولدر يفتح أول برنامج بلمسة | Built on the PC |  |
| | **شاشة القفل** | | |
| 106 | اختيار أكتر من شاشة قفل | Built on the PC | three looks: wallpaper and clock |
| 107 | ملاحظة سريعة من غير فتح | Built on the PC |  |
| 108 | موعدك الجاي تحت الساعة | In the code |  |
| 109 | رسالة للي يلاقي الجهاز | Built on the PC | emergency info on the lock screen |
| 110 | تحكم كامل في الموسيقى | In the code |  |
| 111 | وقت الشحن الباقي | Built on the PC |  |
| 112 | خلفية تتغير كل يوم | In the code | a wallpaper every day |
| 113 | ساعة تتحرك عن الصورة | Built on the PC |  |
| 114 | فتح بضغطتين على الشاشة | In the code | only while the tablet is awake; whether the glass answers in the dark is not tried yet |
| 115 | تأخير بعد كام PIN غلط | Built on the PC |  |
| 116 | صورة للي حاول يفتح | Built on the PC | after three wrong codes, off by default |
| 117 | ترتيب أرقام عشوائي للـPIN | Built on the PC |  |
| 118 | قفل فوري بإيماءة | Built on the PC | "Turn the screen off" on a gesture |
| 119 | وضع ضيف من شاشة القفل | Built on the PC |  |
| 120 | إخفاء محتوى إشعارات برامج معينة | Built on the PC |  |
| | **الإشعارات** | | |
| 121 | تلخيص الإشعارات في مواعيد | Built on the PC |  |
| 122 | طي إشعارات البرنامج في كارت واحد | In the code | one card for three or more, with the number behind it |
| 123 | إشعارات مهمة تفضل فوق | Built on the PC |  |
| 124 | كتم برنامج لساعة | Built on the PC | NOXEN apps |
| 125 | كتم محادثة واحدة | Built on the PC |  |
| 126 | تذكير بإشعار قديم | Built on the PC | snooze |
| 127 | فلتر بالكلمات | Built on the PC | by words, sound and banner only |
| 128 | نسخ كود التحقق بلمسة | Built on the PC | copied by itself, with a switch |
| 129 | إشعارات صامتة وقت الفيديو | Built on the PC |  |
| 130 | لون لكل برنامج | Built on the PC | an icon's own colours |
| 131 | إحصائية أكتر برامج إزعاجا | Built on the PC | until a restart |
| 132 | رد سريع بجمل جاهزة | Built on the PC |  |
| 133 | ملخص الصبح | Built on the PC |  |
| 134 | صوت أهدى بالليل | Built on the PC |  |
| 135 | بحث في الإشعارات القديمة بالتاريخ | In the code | kept by day, 200 of them, in memory only |
| | **تعدد المهام** | | |
| 136 | حفظ مجموعة نوافذ وفتحها بلمسة | Built on the PC |  |
| 137 | تلات برامج جنب بعض | Built on the PC | three windows, desktop mode |
| 138 | تغيير نسبة التقسيم بنقط ثابتة | In the code |  |
| 139 | تبديل النصين بضغطتين | Built on the PC |  |
| 140 | سحب نص بين برنامجين | Built on the PC | a copied text on a piece of glass |
| 141 | نافذة صغيرة فوق الكل | In the code |  |
| 142 | فيديو عائم | Built on the PC | videos of Files |
| 143 | قفل برنامج في البرامج الأخيرة | Built on the PC |  |
| 144 | بحث جوه البرامج الأخيرة | Built on the PC |  |
| 145 | قفل البرامج المتشابهة مع بعض | Built on the PC |  |
| 146 | نافذة تلزق في أركان الشاشة | In the code | to the halves of the screen |
| 147 | معاينة النافذة من الـDock | Built on the PC |  |
| 148 | اسم لكل ديسكتوب | Built on the PC |  |
| 149 | نقل نافذة لديسكتوب تاني بالسحب | Built on the PC |  |
| 150 | إخفاء الـDock لوحده | Built on the PC |  |
| | **الكيبورد والكتابة** | | |
| 151 | تصحيح عربي أحسن | Built on the PC | more words, letters said alike |
| 152 | توقع الكلمة الجاية | Built on the PC | from the words you write |
| 153 | تعلم كلماتك على الجهاز بس | Built on the PC | kept on the tablet |
| 154 | كتابة بالسحب | Built on the PC |  |
| 155 | كيبورد مقسوم لليدين | Built on the PC |  |
| 156 | كيبورد عائم | Built on the PC | small, in a corner |
| 157 | تغيير ارتفاع الكيبورد | Built on the PC |  |
| 158 | صف أرقام ثابت | Built on the PC |  |
| 159 | اختصارات نصية | Built on the PC | on-screen keyboard |
| 160 | تثبيت نصوص في الحافظة | Built on the PC | the shelf of the command search |
| 161 | بحث في الإيموجي | Built on the PC |  |
| 162 | تحريك المؤشر من المسافة | Built on the PC |  |
| 163 | تراجع في الكتابة | Built on the PC |  |
| 164 | كتابة بالصوت من غير نت | Built on the PC | the microphone key of the keyboard; whisper on the tablet itself, nothing is sent |
| 165 | تشكيل عربي بضغطة مطولة | Built on the PC |  |
| | **Files** | | |
| 166 | بحث جوه النصوص والـPDF | Built on the PC |  |
| 167 | تابات للفولدرات | Built on the PC |  |
| 168 | فولدرين جنب بعض | Built on the PC |  |
| 169 | وسوم بالألوان | Built on the PC |  |
| 170 | إعادة تسمية جماعية | Built on the PC |  |
| 171 | ضغط وفك بكلمة سر | Built on the PC | 7-Zip with a password |
| 172 | فولدرات مفضلة | Built on the PC |  |
| 173 | رسم للمساحة حسب الفولدر | Built on the PC |  |
| 174 | اتصال بملفات الكمبيوتر | Built on the PC | a page the computer opens |
| 175 | مزامنة فولدر مع الكمبيوتر | In the code | 'Computer' in Files and a folder on Windows stay the same while its program runs there |
| 176 | إرسال للموبايل بـQR | Built on the PC |  |
| 177 | معاينة من غير فتح | Built on the PC |  |
| 178 | قواعد ترتيب للـDownloads | Built on the PC |  |
| 179 | وقف وإكمال النسخ | In the code | Files shows how far it is, with a pause |
| 180 | التأكد إن النسخ سليم | Built on the PC | moves to another disk are read back before the original goes |
| | **الصور والفيديو** | | |
| 181 | معرض مستقل بالتاريخ | Built on the PC | the Photos app |
| 182 | ألبومات | Built on the PC | folders and favourites |
| 183 | بحث في الصور بالنص | Built on the PC | by name, day, album, favourites, colour, shape and what is in the picture (Arabic and English); looked at on the tablet while it charges |
| 184 | قص وتدوير سريع | In the code | Studio, crop and turn |
| 185 | مسح بيانات المكان قبل المشاركة | Built on the PC |  |
| 186 | قص الفيديو | Built on the PC |  |
| 187 | ضغط الفيديو | Built on the PC |  |
| 188 | تكبير وسرعة بالإيماءات | Built on the PC |  |
| 189 | إكمال الفيديو من مكانه | Built on the PC |  |
| 190 | تحميل ترجمة من ملف | Built on the PC |  |
| 191 | عرض صور تلقائي | Built on the PC |  |
| 192 | تحويل فيديو لـGIF | Built on the PC |  |
| 193 | دمج صور | Built on the PC |  |
| 194 | مسح مستند بحواف تلقائية | Built on the PC |  |
| 195 | تصوير صفحة طويلة | In the code | NOXEN Web: a picture of the whole page |
| | **الصوت** | | |
| 196 | equalizer | Built on the PC |  |
| 197 | إعداد صوت لكل سماعة | Built on the PC | volume for each output |
| 198 | صوت مستقل لكل برنامج | Not possible yet |  |
| 199 | رفع صوت الكلام | Built on the PC |  |
| 200 | مؤقت نوم للموسيقى | Built on the PC |  |
| 201 | كلمات الأغاني من ملف | Built on the PC | .lrc files beside the song |
| 202 | تشغيل من غير فواصل | In the code | Music, when both songs have the same kind of sound |
| 203 | توحيد مستوى الصوت | Built on the PC |  |
| 204 | مسجل صوت بعلامات | Built on the PC |  |
| 205 | حد أقصى للسماعات | Built on the PC |  |
| | **الدراسة والشغل** | | |
| 206 | ملاحظات بخط اليد | In the code | Studio, a page with lines |
| 207 | رسم أشكال مظبوطة لوحدها | In the code | Studio, Straight shapes |
| 208 | كتابة فوق الـPDF | Built on the PC | in Studio |
| 209 | تسجيل صوت مربوط بالملاحظة | Built on the PC |  |
| 210 | كروت مراجعة | Built on the PC |  |
| 211 | جدول محاضرات | Built on the PC |  |
| 212 | قايمة مهام مع التقويم | Built on the PC |  |
| 213 | مؤقت مذاكرة بإحصائيات | Built on the PC | minutes of the day only |
| 214 | قاموس من غير نت | Built on the PC | 136,390 words, English and Arabic both ways, from the search of the home |
| 215 | ترجمة النص المحدد | Built on the PC | needs the internet |
| 216 | قراءة النص بصوت | Built on the PC | espeak-ng, if it is installed |
| 217 | وضع سبورة كاملة | In the code | pen, colours, thickness, rubber and undo on the boards of Studio |
| 218 | وضع امتحان بيقفل الباقي | Built on the PC |  |
| 219 | حفظ مقال للقراءة بعدين | Built on the PC | Read later |
| 220 | قارئ كتب بمكانك وملاحظاتك | Built on the PC | PDF: opens at your page |
| | **المتصفح** | | |
| 221 | حفظ الصفحة أوفلاين | Built on the PC |  |
| 222 | وضع قراءة بخطوط عربية | Built on the PC |  |
| 223 | مجموعات تابات | In the code | NOXEN Web, Groups of tabs |
| 224 | وضع توفير بيانات | Built on the PC |  |
| 225 | منع تشغيل الفيديو لوحده | In the code | with Lite |
| 226 | لون غامق لكل المواقع | Built on the PC |  |
| 227 | ملاحظات على الصفحة | In the code | NOXEN Web, Your note |
| 228 | ترجمة الصفحة | Built on the PC |  |
| 229 | مسح بيانات موقع لوحده | Built on the PC |  |
| 230 | فتح موقع كبرنامج مستقل | In the code | its own window, icon and logins, without an address bar |
| | **الخصوصية والأمان** | | |
| 231 | إذن لمرة واحدة | Built on the PC |  |
| 232 | سحب أذونات البرامج المهجورة | Built on the PC | camera and microphone of Linux apps, after a month |
| 233 | نقطة ظاهرة وقت الكاميرا والمايك | Built on the PC | the microphone only |
| 234 | منع النت عن برنامج معين | Built on the PC | Android apps |
| 235 | تقرير شهري للأذونات | In the code | this month and the one before, per app |
| 236 | PIN وهمي يفتح مساحة فاضية | Built on the PC |  |
| 237 | تشفير النسخة الاحتياطية | Built on the PC |  |
| 238 | مولد كلمات سر | Built on the PC |  |
| 239 | أكواد تحقق بخطوتين | Built on the PC |  |
| 240 | تنبيه لشبكة مش آمنة | Built on the PC |  |
| 241 | مسح آمن للملفات | Not possible now | flash storage cannot be overwritten reliably |
| 242 | قفل USB والشاشة مقفولة | Built on the PC |  |
| 243 | التأكد من سلامة ملفات النظام | Built on the PC |  |
| 244 | سجل محاولات الفتح | Built on the PC |  |
| 245 | منع تصوير برامج معينة | Built on the PC |  |
| | **أندرويد** | | |
| 246 | نسخة أندرويد أخف | Not needed | there is no Android image any more: apps run on ART |
| 247 | تجميد أندرويد بدل قفله | In the code | Android is frozen, then closed |
| 248 | رام محددة لأندرويد | Built on the PC | a memory limit for each app |
| 249 | وقف خدمات أندرويد الزيادة | In the code | the heavy ones are off |
| 250 | فتح برنامج أندرويد من غير شاشة انتظار | In the code | native start through the waiting process |
| 251 | إشعارات أندرويد جوه NOXEN | In the code | text, updates and taking back; a tap opens the app, no buttons yet |
| 252 | حافظة مشتركة | In the code | text copied anywhere, into the app in front only |
| 253 | ملفات مشتركة | In the code | Pictures, Downloads and the rest are shared |
| 254 | إعدادات لكل برنامج أندرويد | Built on the PC |  |
| 255 | تحذير قبل فتح برنامج تقيل | Built on the PC |  |
| | **الألعاب** | | |
| 256 | وضع ألعاب بيفضي الرام | Built on the PC |  |
| 257 | منع الإشعارات وقت اللعب | Built on the PC |  |
| 258 | عداد كادرات وحرارة | Built on the PC | the performance meter |
| 259 | قفل السطوع | Built on the PC |  |
| 260 | منع الإيماءات بالغلط | Built on the PC |  |
| 261 | دعم يد التحكم | Built on the PC |  |
| 262 | توزيع أزرار اللمس | Built on the PC |  |
| 263 | تسجيل الشاشة | Built on the PC | half size, eight pictures a second |
| 264 | إعدادات محفوظة لكل لعبة | Built on the PC |  |
| 265 | وقت لعب يومي | Built on the PC |  |
| | **سهولة الاستخدام** | | |
| 266 | تكبير جزء من الشاشة | Built on the PC |  |
| 267 | قارئ شاشة | Partly | reads our own pages: a tap speaks, two taps use it, two fingers scroll; websites and Android apps are pictures to it |
| 268 | وضع مبسط لكبار السن | Built on the PC |  |
| 269 | خط أوضح للقراءة | In the code | bold text everywhere, with the same font |
| 270 | وضع يد واحدة | Built on the PC | brings the top closer |
| | **الثبات والتحديثات** | | |
| 271 | رجوع تلقائي للنسخة القديمة لو التحديث فشل | Partly | the interface goes back by itself after three failed starts, the recovery opens after five; one system partition only |
| 272 | الواجهة ترجع لوحدها بعد أي توقف | In the code |  |
| 273 | تقرير أعطال مفهوم | Built on the PC | the black box explains itself |
| 274 | وضع آمن من الإقلاع | In the code | safe mode |
| 275 | نسخة احتياطية قبل التحديث | Built on the PC |  |
| 276 | تحديث في الخلفية | In the code | Update page |
| 277 | قناة تجريبية وقناة مستقرة | In the code | stable and test, on the Update page |
| 278 | شرح الجديد بالصور | In the code | drawn cards, each opens what it shows |
| 279 | فحص شامل بضغطة | In the code |  |
| 280 | إصلاح إعدادات تالفة | Built on the PC | a second copy takes over |
| 281 | استرجاع إعداد واحد | Built on the PC |  |
| 282 | اختبار الشاشة واللمس | Built on the PC |  |
| 283 | اختبار الصوت والأزرار | Built on the PC |  |
| 284 | تحديث برنامج لوحده | Not possible now | all the apps are one package |
| 285 | منع التحديث والبطارية قليلة | Built on the PC |  |
| | **أتمتة وربط** | | |
| 286 | قواعد بكذا شرط | Built on the PC |  |
| 287 | تشغيل قاعدة عند شبكة معينة | Built on the PC |  |
| 288 | قاعدة عند فتح برنامج | Built on the PC | rules |
| 289 | زرار ينفذ كذا خطوة | Built on the PC | five steps |
| 290 | مشاركة القواعد كملف | Built on the PC |  |
| 291 | التحكم في الجهاز من الكمبيوتر | Built on the PC | a page, not the whole screen |
| 292 | التابلت كشاشة تانية | Partly | shows a computer's screen or one of its windows; a second desktop needs a driver on the computer |
| 293 | التابلت كماوس وكيبورد | Built on the PC | over the cable |
| 294 | حافظة مشتركة مع الكمبيوتر | Built on the PC |  |
| 295 | إيجاد الجهاز بصوت عالي | Built on the PC |  |
| 296 | لوحة تحكم للبيت الذكي | Built on the PC | your own addresses |
| 297 | إطار صور وقت الشحن | Built on the PC |  |
| 298 | نقل الإعدادات لجهاز جديد | Built on the PC | a page with the steps, the encrypted backup |
| 299 | إضافات خارجية للـControl Center | Built on the PC | a program puts a file in ~/.config/noxen/controls |
| 300 | صفحة أوامر للمطورين | Built on the PC |  |
