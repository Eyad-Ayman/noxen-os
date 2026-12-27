"""What the engine says, in Arabic. A * stands for a number or a name; in the
Arabic they are {1}, {2} in the order of the English line.

The message window knows neither Arabic nor right-to-left: the lines are kept
as they are drawn, with the spaces that push them to the right edge.
"""
import words

SAID = """
That file is not there any more|الملف مبقاش موجود
This place cannot be written|المكان ده مينفعش يتكتب فيه
A file with this name is there already|فيه ملف بنفس الاسم هناك
There is not enough room there|مفيش مساحة كفاية هناك
It could not be written whole. Nothing was kept there|متكتبش كامل. مفيش حاجة اتسابت هناك
Done, checked|تم واتراجع
It could not be deleted|متمسحش
Done, it is deleted|تم المسح
There is no text in it|مفيش فيه نص
Four digits or more|4 أرقام أو أكتر
Done, the recovery asks for your PIN from now on|تم. الريكافري هيطلب الرقم السري من دلوقتي
Done, it opens without a PIN|تم. بيفتح من غير رقم سري
NOXEN's data was not found on USERDATA|بيانات NOXEN مش موجودة على التابلت
The battery is at *%. Charge it to *% first|البطارية {1}% ولازم تشحنها لحد {2}% الأول
This is not a start image, nothing was written|ده مش ملف إقلاع. مفيش حاجة اتكتبت
It is larger than BOOT, nothing was written|أكبر من البوت. مفيش حاجة اتكتبت
BOOT does not read back the same. Do not restart: try again|البوت متكتبش صح. متعيدش التشغيل وجرب تاني
The system|النظام
Its start files|ملفات الإقلاع
The system: fine|النظام سليم
Its start files: fine|ملفات الإقلاع سليمة
The system: has mistakes, Repair mends them|النظام فيه أخطاء. التصليح بيحلها
Its start files: has mistakes, Repair mends them|ملفات الإقلاع فيها أخطاء. التصليح بيحلها
Battery: *|البطارية: {1}
Its temperature: * C|حرارتها: {1}
Memory: *|الرام: {1}
The storage chip: about * to *% of its life used|شريحة التخزين استهلكت من {1} لحد {2}% من عمرها
It reads: * MB in a second|سرعة القراءة: {1} MB في الثانية
Free space: *|المساحة الفاضية: {1}
Missing from the system: *|ناقص من النظام: {1}
fine|سليم
had mistakes, they are mended|كان فيه أخطاء واتصلحت
could not be mended (*)|متصلحش ({1})
There is no NOXEN OS in SYSTEM. Install it, or bring a snapshot back|مفيش نظام NOXEN OS. ثبته أو رجع نسخة محفوظة
Your data|بياناتك
in use here, left alone|مستخدمة دلوقتي وسبناها زي ما هي
The kernel in BOOT|الكيرنل اللي في البوت
the one of this system|بتاع النظام ده
not the one of this system. 'Go back' can put it there|مش بتاع النظام ده. رجعه من رجوع لورا
the system keeps no copy to compare it with|مفيش نسخة في النظام نقارنه بيها
Not everything could be mended. Bring a snapshot back, or install again|مش كل حاجة اتصلحت. رجع نسخة أو ثبت من جديد
Done|تم
It needs 200 MB free|محتاج 200 MB فاضيين
It could not be kept|متحفظش
BOOT holds no kernel worth keeping|البوت مفيهوش كيرنل ينفع يتحفظ
Kept. 'The kernel from before' brings it back|اتحفظ. ترجعه من رجوع لورا
It needs 400 MB free|محتاج 400 ميجا فاضيين
Done, checked. They are in NOXEN-copies|تم واتراجع. هتلاقيهم في NOXEN-copies
No kernel was kept|مفيش كيرنل محفوظ
The copy is damaged. Nothing was written|النسخة تالفة. مفيش حاجة اتكتبت
Done: BOOT holds the kernel you kept, checked|تم. الكيرنل المحفوظ رجع واتراجع
Done: BOOT holds the kernel from before this one, checked|تم. الكيرنل القديم رجع واتراجع
It could not be written|متكتبش
Start NOXEN OS now|شغل NOXEN OS دلوقتي
The next start is a safe one: no Android, no apps by themselves, plain drawing|التشغيل الجاي آمن: الأساسيات بس
The next start takes the interface from before the last update|التشغيل الجاي بالواجهة القديمة
The next start puts the look and the settings back as they were new. Your files, apps and screen lock stay|الإعدادات هترجع جديدة. ملفاتك والقفل باقيين
The next start forgets the Wi-Fi networks. You choose yours again|التشغيل الجاي هينسى الشبكات وتختار شبكتك
Reading the start image the system keeps...|بيقرا ملف الإقلاع من النظام...
The system keeps no start image|النظام مفيهوش ملف إقلاع
Done: BOOT holds this system's own kernel, checked|تم. كيرنل النظام رجع واتراجع
It needs up to * MB free on the tablet, there are * MB|محتاج {1} MB فاضيين والموجود {2} MB
Keeping the system. This takes some minutes, leave the tablet alone...|بيحفظ النظام. كام دقيقة وسيب التابلت...
It stopped halfway, nothing was kept|وقف في النص ومتحفظش حاجة
Checking it, byte by byte...|بيراجعها بالكامل...
The copy is not the same, it was thrown away|النسخة مش مطابقة واتمسحت
Kept: *, * MB|اتحفظت: {1} ({2} MB)
The snapshot of * was removed|اتمسحت نسخة {1}
There is no such snapshot|النسخة دي مش موجودة
The snapshot of * (NOXEN OS *)|نسخة {1} (إصدار {2})
Checking it first...|بيراجعها الأول...
It is damaged. Nothing was written|تالفة. مفيش حاجة اتكتبت
It is of another tablet. Nothing was written|بتاعة تابلت تاني. مفيش حاجة اتكتبت
Writing the system. Do not turn the tablet off...|بيكتب النظام. متقفلش التابلت...
It does not read back the same. Do not restart: do it once more|متكتبش صح. متعيدش التشغيل واعملها تاني
Done, checked byte by byte. Your files are as they were|تم واتراجع بالكامل. ملفاتك زي ما هي
There is no memory card, or it cannot be read|مفيش كارت ذاكرة أو مش بيتقري
There is no snapshot yet. Keep the system first|مفيش نسخة لسه. احفظ النظام الأول
It is larger than 4 GB, a card like this cannot hold it in one file|أكبر من 4 GB والكارت ده مش بيشيلها
The card needs * free|الكارت محتاج {1} فاضيين
Copying the snapshot of *, *...|بينقل نسخة {1} ({2})...
The card does not hold it well. Try another card|الكارت محفظهاش صح. جرب كارت تاني
Done, checked. It is in NOXEN-snapshot on the card|تم. موجودة على الكارت في NOXEN-snapshot
There is no NOXEN snapshot on the card|مفيش نسخة NOXEN على الكارت
The snapshot of * is on the tablet already|نسخة {1} موجودة على التابلت
There is not enough room on the tablet|مفيش مساحة كفاية على التابلت
Copying the snapshot of *...|بينقل نسخة {1}...
It could not be read|مش بتتقري
It is damaged. It was not kept|تالفة ومتحفظتش
Done. 'The newest snapshot' can bring it back now|تم. تقدر ترجعها من أحدث نسخة
The card cannot be written|الكارت مش بيقبل كتابة
not copied: *|متنسخش: {1}
* files copied, * were not|{1} ملف اتنسخ و {2} لأ
Done: * new files copied to NOXEN-files on the card|تم. {1} ملف جديد في NOXEN-files على الكارت
1 of 3: a report, in case it is needed|1 من 3: تقرير لو احتجناه
2 of 3: repair|2 من 3: تصليح
The repair did not work. Bring a snapshot back, or install again|التصليح منفعش. رجع نسخة أو ثبت من جديد
3 of 3: a careful next start|3 من 3: تجهيز تشغيل آمن
with the interface from before the last update|بالواجهة اللي قبل آخر تحديث
Done. Start NOXEN OS now|تم. شغل NOXEN OS دلوقتي
Look at the lines with !|بص على السطور اللي عليها علامة خطأ
All of it is fine|كله سليم
There is no snapshot to compare with|مفيش نسخة نقارن بيها
Since the snapshot of *...|من بعد نسخة {1}...
Nothing changed: the system is the snapshot|مفيش حاجة اتغيرت
* of * pieces changed, *%|{1} جزء من {2} اتغيروا ({3}%)
The system then: *, now: *|النظام كان {1} ودلوقتي {2}
Too little of it is free|الفاضي منها قليل
* MB of it, twice...|بيختبر {1} MB مرتين...
It does not give back what was written. The memory has a fault|الرام فيها عطل. بترجع غير اللي اتكتب
round * is right|الدورة {1} سليمة
This part of the memory is sound|الجزء ده من الرام سليم
What programs kept for later: *|ملفات مؤقتة: {1}
Reports, all but the newest three|التقارير القديمة ما عدا آخر 3
Done: * more is free. No file of yours was touched|تم. {1} زيادة. ملفاتك متلمستش
Nothing was kept from the last start|مفيش رسايل من التشغيل اللي فات
No start has failed|مفيش إقلاع فشل
Nothing is written down|مفيش حاجة متسجلة
There are no messages|مفيش رسايل
NOXEN OS asked for this: *|طلب من النظام
NOXEN OS asked for nothing|النظام مطلبش حاجة
The file to install is not there any more|الملف المطلوب تثبيته مبقاش موجود
Nothing to erase was found|مفيش حاجة تتمسح
Erasing your files, apps and settings in NOXEN OS...|بيمسح ملفاتك وبرامجك وإعداداتك...
Not everything could be erased|مش كل حاجة اتمسحت
Done. The first setup begins at the next start|تم. الإعداد الأول هيبدأ مع التشغيل الجاي
Kept: *|اتحفظ في {1}
And on the memory card|وعلى كارت الذاكرة كمان
The boot guard is off|حارس الإقلاع مقفول
The boot guard is on|حارس الإقلاع شغال
There is only one, or none|مفيش غير واحدة أو مفيش
"""

SIZE, WIDE = 28, 930


def table():
    out = []
    for line in SAID.strip().splitlines():
        en, ar = line.split("|")
        assert en.count("*") >= ar.count("{") , en
        out.append((en, ar))
    return out


def file(font):
    """English line, how many spaces before it, the Arabic as it is drawn"""
    from PIL import ImageFont
    f = ImageFont.truetype(font, SIZE)
    o = []
    for en, ar in table():
        d = words.drawn(ar)
        # a number is kept left to right, wherever it stands
        w = f.getlength(d.replace("{1}", "").replace("{2}", "").replace("{3}", ""))
        assert w < WIDE - 60, (en, w)
        o.append("%s|%d|%s" % (en, (WIDE - 70 - w) / f.getlength(" "), d))
    return "\n".join(o) + "\n"
