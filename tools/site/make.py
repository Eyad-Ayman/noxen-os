#!/usr/bin/env python3
"""Writes site/index.html. All words of the website are here, English and
Arabic side by side:  python3 tools/site/make.py"""
import html, os
HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "..", "site", "index.html")
GH = "https://github.com/Eyad-Ayman/noxen-os"
TG = "https://t.me/noxenos"
ME = "https://eyad-ayman.github.io/"


def t(tag, en, ar, cls="", more=""):
    c = f' class="{cls}"' if cls else ""
    return f'<{tag}{c}{more} data-ar="{html.escape(ar, quote=True)}">{en}</{tag}>'


def ic(n, cls=""):
    return f'<svg class="i {cls}" aria-hidden="true"><use href="assets/icons.svg#{n}"/></svg>'


def tablet(img, alt, cls=""):
    return f'<div class="tab {cls}"><img class="scr" src="img/screen/{img}.webp" alt="{alt}" width="840" height="1344" loading="lazy"><img class="frm" src="img/tablet/frame.webp" alt="" width="857" height="1399" loading="lazy"></div>'


MARK = '<svg class="mark" viewBox="0 0 128 128" aria-hidden="true"><path d="M25 92 L25 36 C25 25 38 21 46 30 L82 91 C90 103 104 98 104 85 L104 36" fill="none" stroke="currentColor" stroke-width="13" stroke-linecap="round" stroke-linejoin="round"/></svg>'

LOOKS = [("crystal", "Crystal", "كريستال", "#0a84ff"), ("colour", "Colour", "ألوان", "#14b8a6"), ("indigo", "Indigo", "نيلي", "#7d7aff"), ("paper", "Paper", "ورق", "#ff8a3d"),
         ("ember", "Ember", "جمر", "#ff6a3d"), ("rose", "Rose", "وردي", "#f472b6"), ("forest", "Forest", "غابة", "#34c759")]

# numbers: every one was measured on the tablet or counted in the source
WIDGETS = [
    ("w2 sky", "60", "fps", "swiping between home pages, never under 56 in the test. The build before did 48 to 53.", "وإنت بتقلب صفحات الهوم، ومنزلتش عن 56 في الاختبار. البيلد اللي قبله كان من 48 لـ53.", "gauge"),
    ("", "12", "x", "faster storage than the first start of this port: 21 to 251 MB a second.", "مرة أسرع في التخزين من أول تشغيل: من 21 لـ251 ميجا في الثانية.", "bolt"),
    ("", "59", "fps", "scrolling a heavy web page, up from 39.", "سكرول صفحة ويب تقيلة، بعد ما كانت 39.", "globe"),
    ("", "8", "ms", "for the video chip to open one 1080p picture.", "ملي ثانية بس عشان شريحة الفيديو تفك صورة 1080p.", "cpu"),
    ("w2 dusk", "1080p60", "", "from a Windows laptop to the tablet, with a Miracast receiver written for it.", "من لابتوب ويندوز للتابلت، بمستقبل Miracast مكتوب مخصوص له.", "cast"),
    ("", "351", "", "automatic tests pass on the newest build.", "اختبار أوتوماتيك ناجح على آخر بيلد.", "check"),
    ("", "7.3.11", "", "Linux, on a 2016 tablet.", "نسخة لينكس، على تابلت من 2016.", "linux"),
    ("", "3.7", "ms", "to prepare a video picture in an Android app. It took 90.", "ملي ثانية لتجهيز صورة فيديو في برنامج أندرويد. كانت 90.", "android"),
    ("w2 fire", "1", "ZIP", "installs the system, the kernel, the recovery and the start picture, then reads every byte back.", "ملف واحد بيثبت السيستم والكيرنال والريكافري وصورة البداية، وبعدين يقرا كل بايت تاني.", "archive"),
]

MADE = [
    ("layers", "An interface with nothing underneath it", "واجهة مفيش تحتها حاجة",
     "The NOXEN shell is one native program in Rust. It draws the lock screen, the home, the controls, the windows and the apps, and sends them straight to the display. No Android, no desktop, no web engine in the way. An app that fills the screen gets a display plane of its own, so nothing is drawn twice.",
     "واجهة NOXEN برنامج واحد مكتوب بـRust. بيرسم القفل والهوم والتحكم والنوافذ والبرامج، ويبعتهم للشاشة على طول. مفيش أندرويد ولا سطح مكتب ولا محرك ويب في النص. والبرنامج اللي بيملا الشاشة بياخد طبقة عرض لوحده، فمفيش حاجة بتترسم مرتين."),
    ("android", "Android apps, without Android", "برامج أندرويد، من غير أندرويد",
     "Telegram, NewPipe or Wikipedia open as programs of NOXEN itself. A translation layer gives each one what it expects from a phone. We rewrote its sound, its message boxes, its video path and its drawing calls, and filled in missing functions until real apps stopped falling over.",
     "تيليجرام ونيوبايب وويكيبيديا بيفتحوا كأنهم برامج NOXEN نفسه. طبقة ترجمة بتدي كل برنامج اللي هو متوقعه من الموبايل. كتبنا الصوت ورسايل البرامج وطريق الفيديو وأوامر الرسم من جديد، وكملنا الدوال الناقصة لحد ما البرامج الحقيقية بطلت تقع."),
    ("cast", "Our own wireless display", "شاشة لاسلكية من صنعنا",
     "Press Win + K on a Windows laptop and the tablet becomes its second screen, 1080p at 60. The receiver talks to the video chip directly instead of through the usual libraries, which held pictures back and stalled.",
     "دوس Win + K على لابتوب ويندوز والتابلت يبقى شاشته التانية، 1080p على 60. المستقبل بيكلم شريحة الفيديو مباشرة بدل المكتبات المعتادة اللي كانت بتأخر الصور وتعلق."),
    ("cpu", "The open graphics driver, tuned for one chip", "تعريف كارت الشاشة المفتوح، متظبط لشريحة واحدة",
     "The Mali-T830 has a single core and was never built for this. Compressed pictures between apps and shell, longer wake times, a build for exactly this processor, and a video conversion that dropped from 90 ms to 3.7 ms a frame.",
     "كارت Mali-T830 نواة واحدة ومكانش معمول لكده. صور مضغوطة بين البرامج والواجهة، ووقت صحيان أطول، وبناء للمعالج ده بالظبط، وتحويل فيديو نزل من 90 ملي ثانية لـ3.7 في الفريم."),
    ("sparkle", "Lily, who never phones home", "لي لي، اللي مبتكلمش حد",
     "The assistant understands Egyptian Arabic and English on the tablet itself. She opens apps, sets timers, reads the weather and listens through a speech model that starts when you touch the button and leaves memory with the answer.",
     "المساعدة بتفهم مصري وإنجليزي على التابلت نفسه. بتفتح برامج وتظبط مؤقت وتقول الجو، وبتسمعك بموديل بيشتغل لما تدوس الزرار ويسيب الرام مع الإجابة."),
    ("shield", "One file that installs it all", "ملف واحد بيثبت كل حاجة",
     "System, kernel, recovery and start picture come in one sealed ZIP. It checks itself, refuses any other tablet, keeps what was there before, writes, and then reads every byte back.",
     "السيستم والكيرنال والريكافري وصورة البداية في ملف ZIP واحد مختوم. بيفحص نفسه، ويرفض أي تابلت تاني، ويحتفظ باللي كان موجود، ويكتب، وبعدين يقرا كل بايت تاني."),
]

FEATURES = [
    ("hand", "Everyday", "كل يوم", [
        ("Lock screen, home, widgets and app library", "شاشة قفل وهوم وويدجت ومكتبة برامج"),
        ("Two apps side by side, floating windows, desktop mode", "برنامجين جنب بعض ونوافذ عايمة ووضع كمبيوتر"),
        ("Twelve looks, with your own colours, icons and glass", "12 شكل، بألوانك وأيقوناتك ودرجة الزجاج"),
        ("Both bars hide in full screen and return with a swipe", "الشريطين بيختفوا في ملء الشاشة ويرجعوا بسحبة"),
        ("Gestures you choose for every edge", "حركات تختارها لكل حافة")]),
    ("note", "Writing and speaking", "كتابة وكلام", [
        ("Keyboard with corrections, next words and swiping", "كيبورد بيصحح ويقترح ويكتب بالسحب"),
        ("Voice typing without the internet", "كتابة بالصوت من غير نت"),
        ("English and Arabic dictionary, offline", "قاموس إنجليزي وعربي من غير نت"),
        ("Screen reader for NOXEN's own pages", "قارئ شاشة لصفحات NOXEN"),
        ("Interface in English, Arabic, Italian and Hungarian", "الواجهة إنجليزي وعربي وإيطالي ومجري")]),
    ("camera", "Pictures and video", "صور وفيديو", [
        ("Camera with QR codes, document scan and night shots", "كاميرا بتقرا QR وتصور ورق وتصور بالليل"),
        ("Find photos by what is in them, in Arabic or English", "دور على صورك باللي جواها، عربي أو إنجليزي"),
        ("A native YouTube app, up to 720p", "برنامج يوتيوب أصلي لحد 720p"),
        ("Studio: edit, draw, boards, colours, ruler", "ستوديو: تعديل ورسم ولوحات وألوان ومسطرة")]),
    ("window", "With your computer", "مع الكمبيوتر", [
        ("Wireless second screen from Windows", "شاشة تانية لاسلكية من ويندوز"),
        ("A folder that stays the same on both", "فولدر واحد متطابق على الاتنين"),
        ("Files, clipboard and music in the browser, by QR", "ملفات ونسخ ومزيكا من المتصفح بكود QR"),
        ("The tablet as trackpad and keyboard over USB", "التابلت ماوس وكيبورد بكابل USB")]),
    ("lock", "Private by build", "خصوصية من الأساس", [
        ("App lock, private files, guest and exam modes", "قفل برامج وملفات خاصة ووضع ضيف ووضع امتحان"),
        ("Camera and microphone switches, with a log", "زرار يقفل الكاميرا والمايك، ومعاه سجل"),
        ("Every Android app asks before it sees your files", "كل برنامج أندرويد بيستأذن قبل ما يشوف ملفاتك"),
        ("No account needed and no analytics", "من غير حساب ومن غير تتبع")]),
    ("flask", "Advanced Lab", "المعمل المتقدم", [
        ("CPU, memory and storage tuning, one tap to undo", "ظبط المعالج والرام والتخزين، وترجعه بدوسة"),
        ("Live processes, services and system log", "البرامج والخدمات وسجل السيستم مباشر"),
        ("A black box that survives a freeze", "صندوق أسود بيفضل بعد أي تهنيج"),
        ("Motion lab: set the feel of every animation", "معمل الحركة: ظبط إحساس كل أنيميشن")]),
]

# ok = works, pt = partly, no = left to fix
STATUS = [
    ("Tablet hardware", "الجهاز نفسه", "cpu", "#0a84ff", [
        ("ok", "Screen and touch", "الشاشة واللمس", "Full 1920 x 1200 at 60 Hz, with the touch keys.", "1920 × 1200 كاملة على 60 هرتز، ومعاها زراير اللمس."),
        ("ok", "Graphics on the GPU", "الرسم على كارت الشاشة", "Mali-T830 through the open panfrost driver.", "Mali-T830 بتعريف panfrost المفتوح."),
        ("ok", "Wi-Fi", "الواي فاي", "", ""),
        ("ok", "Sound", "الصوت", "Speaker and volume keys.", "السماعة وزراير الصوت."),
        ("ok", "Video chip", "شريحة الفيديو", "Decodes 1080p at 134 pictures a second when asked directly.", "بتفك 1080p بسرعة 134 صورة في الثانية لما نكلمها مباشرة."),
        ("ok", "Internal storage", "التخزين الداخلي", "HS400 mode, 251 MB a second.", "وضع HS400، 251 ميجا في الثانية."),
        ("ok", "Battery, charging and heat guard", "البطارية والشحن وحماية الحرارة", "With a charging screen while it is off.", "ومعاهم شاشة شحن وهو مقفول."),
        ("ok", "Motion and light sensors", "حساس الحركة والإضاءة", "", ""),
        ("pt", "Cameras", "الكاميرات", "Front and back take pictures. Quality is basic and the newest modes need more testing.", "القدام والورا بيصوروا. الجودة لسه أساسية، والأوضاع الجديدة محتاجة تجربة أكتر."),
        ("pt", "Bluetooth", "البلوتوث", "Classic devices only. Low Energy is not in the kernel yet.", "الأجهزة العادية بس. الـLow Energy لسه مش في الكيرنال."),
        ("pt", "Vibration", "الهزاز", "The motor is described to the kernel, not proven yet.", "متعرف للكيرنال، بس لسه متأكدناش منه."),
        ("no", "Mobile data, calls and SMS", "بيانات الموبايل والمكالمات والرسايل", "The modem has no open driver. Use Wi-Fi.", "المودم ملوش تعريف مفتوح. استخدم الواي فاي."),
    ]),
    ("Interface", "الواجهة", "layers", "#7d5cff", [
        ("ok", "Home, lock, controls and notifications", "الهوم والقفل والتحكم والإشعارات", "Page swipes measured at 56 to 60 fps.", "التقليب بين الصفحات متقاس من 56 لـ60 فريم."),
        ("ok", "Split view, floating windows, desktop", "شاشة مقسومة ونوافذ عايمة وسطح مكتب", "", ""),
        ("ok", "Themes, widgets and icons", "الثيمات والويدجت والأيقونات", "", ""),
        ("ok", "Arabic, right to left", "عربي من اليمين للشمال", "", ""),
        ("pt", "App library scrolling", "سكرول مكتبة البرامج", "56 fps on the first scroll, 45 on the second.", "56 فريم أول مرة، و45 في التانية."),
        ("pt", "Voice typing", "الكتابة بالصوت", "Works offline. Arabic still makes mistakes.", "شغالة من غير نت. العربي لسه بيغلط."),
        ("pt", "Screen recording", "تسجيل الشاشة", "Half size and 8 pictures a second: no video encoder to use.", "نص الحجم و8 صور في الثانية: مفيش شريحة تسجيل نستخدمها."),
        ("pt", "Keyboard in the browser", "الكيبورد في المتصفح", "Once it did not open after many apps. A likely fix is in, the cause is not proven.", "مرة مفتحش بعد برامج كتير. اتعمل حل متوقع، والسبب لسه مش مؤكد."),
        ("no", "Reading websites and Android apps aloud", "قراءة المواقع وبرامج أندرويد بالصوت", "", ""),
    ]),
    ("Android apps", "برامج أندرويد", "android", "#34c759", [
        ("ok", "Install and run APK, XAPK, APKS and APKM", "تثبيت وتشغيل APK وXAPK وAPKS وAPKM", "", ""),
        ("ok", "Message boxes, permissions and accounts", "رسايل البرامج والأذونات والحسابات", "Terms and permission boxes show up now; they used to be invisible.", "رسايل الشروط والأذونات بقت بتظهر، كانت مخفية."),
        ("ok", "Sound", "الصوت", "Rewritten: 12 of 12 checks right.", "اتكتب من جديد: 12 من 12 اختبار صح."),
        ("ok", "720p video", "فيديو 720p", "30 of 30 pictures reach the screen.", "30 صورة من 30 بتوصل للشاشة."),
        ("pt", "1080p60 video inside apps", "فيديو 1080p60 جوه البرامج", "About 25 pictures a second for now.", "حوالي 25 صورة في الثانية دلوقتي."),
        ("pt", "Heavy 3D games", "ألعاب 3D تقيلة", "SuperTuxKart 38 to 39 fps, Mindustry 45 to 51.", "SuperTuxKart من 38 لـ39 فريم، وMindustry من 45 لـ51."),
        ("pt", "Telegram", "تيليجرام", "Works after log-in. It died in about one start of eleven, and is opened again by itself.", "شغال بعد تسجيل الدخول. وقع مرة في حوالي 11 فتحة، وبيتفتح تاني لوحده."),
        ("pt", "TikTok Lite", "تيك توك لايت", "Opens, then its own protection closes it after about 39 seconds.", "بيفتح، وبعدين حمايته بتقفله بعد حوالي 39 ثانية."),
        ("no", "Camera and location for Android apps", "الكاميرا والموقع لبرامج أندرويد", "", ""),
        ("no", "Animations between app screens", "الأنيميشن بين شاشات البرنامج", "They change at once.", "بتتغير فجأة."),
        ("no", "Google Play services", "خدمات جوجل بلاي", "Apps that insist on them may not open.", "البرامج اللي بتشترطها ممكن متفتحش."),
        ("no", "Firefox", "فايرفوكس", "It needs several processes at once, which the layer cannot give.", "محتاج كذا عملية مع بعض، والطبقة لسه مبتقدرش."),
    ]),
    ("Casting and computers", "العرض والكمبيوتر", "cast", "#ff9f0a", [
        ("ok", "Miracast from Windows", "Miracast من ويندوز", "1080p at 60, over Wi-Fi or Wi-Fi Direct.", "1080p على 60، بالواي فاي أو Wi-Fi Direct."),
        ("pt", "Miracast from Android phones", "Miracast من موبايلات أندرويد", "Written, not tried on enough phones.", "مكتوب، ولسه متجربش على موبايلات كفاية."),
        ("pt", "AirPlay, scrcpy and browser sharing", "AirPlay وscrcpy والعرض من المتصفح", "Built in, waiting for testers.", "موجودين، ومستنيين ناس تجرب."),
        ("pt", "Shared folder, trackpad over USB", "الفولدر المشترك والماوس بالكابل", "Built in, waiting for testers.", "موجودين، ومستنيين ناس تجرب."),
        ("pt", "Windows programs", "برامج ويندوز", "Through Wine, after a separate download. Light programs only.", "عن طريق Wine بعد تحميل منفصل. البرامج الخفيفة بس."),
    ]),
    ("System and installing", "النظام والتثبيت", "gear", "#8e8e93", [
        ("ok", "Linux 7.3.11 with its drivers", "لينكس 7.3.11 بتعريفاته", "In the newest build.", "في آخر بيلد."),
        ("ok", "One ZIP that verifies itself", "ملف ZIP واحد بيتأكد من نفسه", "Checked on copies of the tablet's partitions and in an emulator.", "متجرب على نسخ من بارتشنات التابلت وعلى محاكي."),
        ("ok", "Automatic way back", "رجوع أوتوماتيك", "The old kernel is kept, and a safe mode starts after three failed starts.", "الكيرنال القديم بيتحفظ، ووضع الأمان بيشتغل بعد 3 محاولات فاشلة."),
        ("ok", "Build number and serial on every build", "رقم وسيريال لكل بيلد", "", ""),
        ("pt", "NOXEN Recovery", "ريكافري NOXEN", "The stuck buttons are fixed in the newest build, now being tried.", "الزراير اللي كانت بتعلق اتصلحت في آخر بيلد، وبتتجرب دلوقتي."),
        ("pt", "Updates over the air", "التحديثات من الهوا", "Signed and ready; the first public version has to come first.", "موقعة وجاهزة، ومستنية أول نسخة عامة."),
        ("no", "Other tablets and phones", "تابلتات وموبايلات تانية", "Planned. For now only the SM-T585.", "في الخطة. حاليًا الـSM-T585 بس."),
        ("no", "Public download", "تحميل للجميع", "The first version will be on this website.", "أول نسخة هتنزل على الويبسايت ده."),
    ]),
]

SUPPORT = [
    ("Devices", "الأجهزة", "For now: Samsung Galaxy Tab A 10.1 (2016) LTE, <b>SM-T585</b>, code name gtaxllte. Other devices come later.", "حاليًا: Samsung Galaxy Tab A 10.1 (2016) LTE، موديل <b>SM-T585</b>، اسمه الكودي gtaxllte. وأجهزة تانية بعدين."),
    ("App types", "أنواع البرامج", "NOXEN apps, Linux packages from Alpine and postmarketOS, Android files (APK, XAPK, APKS, APKM), websites as apps, Windows programs through Wine", "برامج NOXEN، وبرامج لينكس من Alpine وpostmarketOS، وملفات أندرويد (APK وXAPK وAPKS وAPKM)، ومواقع كبرامج، وبرامج ويندوز بـWine"),
    ("App sources", "مصادر البرامج", "NOXEN Store, F-Droid, Alpine and postmarketOS repositories, or your own file", "متجر NOXEN، وF-Droid، ومخازن Alpine وpostmarketOS، أو ملف من عندك"),
    ("Screens it can show", "شاشات بيعرضها", "Windows (Miracast), iPhone, iPad and Mac (AirPlay), Android (scrcpy), any computer with Chrome or Edge", "ويندوز (Miracast)، وآيفون وآيباد وماك (AirPlay)، وأندرويد (scrcpy)، وأي كمبيوتر عليه كروم أو إيدج"),
    ("Interface languages", "لغات الواجهة", "English, Arabic, Italian, Hungarian", "إنجليزي وعربي وإيطالي ومجري"),
    ("Keyboard languages", "لغات الكيبورد", "English, Arabic, French, German, Spanish, Italian, Portuguese, Turkish, Russian, Persian", "إنجليزي وعربي وفرنساوي وألماني وإسباني وإيطالي وبرتغالي وتركي وروسي وفارسي"),
    ("Accessories", "ملحقات", "USB and Bluetooth keyboards, mice and game controllers", "كيبورد وماوس ودراع ألعاب، USB أو بلوتوث"),
    ("Assistant", "المساعدة", "Lily, in Egyptian Arabic and English, without the internet", "لي لي، بالمصري والإنجليزي، من غير نت"),
]

APPS = [("globe", "Browser", "المتصفح"), ("store", "Store", "المتجر"), ("folder", "Files", "الملفات"), ("camera", "Camera", "الكاميرا"), ("layers", "Photos", "الصور"), ("music", "Music", "المزيكا"),
        ("note", "Notes", "الملاحظات"), ("calendar", "Calendar", "التقويم"), ("clock", "Clock", "الساعة"), ("calc", "Calculator", "الحاسبة"), ("mail", "Mail", "الإيميل"), ("cloud", "Weather", "الجو"),
        ("map", "Maps", "الخرايط"), ("contrast", "Studio", "ستوديو"), ("code", "Code", "الكود"), ("terminal", "Terminal", "الترمينال"), ("cast", "Screen Cast", "عرض الشاشة"), ("window", "Windows Apps", "برامج ويندوز"),
        ("sparkle", "Lily", "لي لي"), ("gear", "Settings", "الإعدادات")]

OPEN = [("Via Browser", 1.5), ("Jellyfin", 1.8), ("Fossify Calendar", 2.2), ("NewPipe", 2.5), ("Wikipedia", 2.8), ("LibreTube", 3.4), ("TikTok Lite", 4.2), ("Signal", 4.3), ("Telegram", 4.5), ("APKPure", 4.5), ("Facebook", 9.2)]

SPECS = [
    ("Processor", "المعالج", "Exynos 7870, 8 x Cortex-A53"), ("Graphics", "كارت الشاشة", "Mali-T830, panfrost, OpenGL ES"), ("Memory", "الرام", "2 GB + zram"), ("Storage", "التخزين", "32 GB eMMC, HS400"),
    ("Screen", "الشاشة", "10.1 in, 1920 x 1200, 60 Hz"), ("Kernel", "الكيرنال", "Linux 7.3.11"), ("Base", "الأساس", "postmarketOS, Alpine, OpenRC, musl"), ("Interface", "الواجهة", "Rust, Slint, Skia"),
    ("Android layer", "طبقة أندرويد", "Android Translation Layer, ART, API 27"), ("Licence", "الرخصة", "GPL-3.0-or-later")]

RECOVERY = [
    ("home", "home", "Fix it for me", "تصليح تلقائي", "One touch writes a report, repairs the system and makes a careful start.", "دوسة واحدة بتكتب تقرير وتصلح النظام وتشغله تشغيل آمن."),
    ("loop", "shield", "When it will not start", "لما ميرضاش يفتح", "After three failed starts in a row the boot guard steps in. The recovery says so in amber, with the ways out below.", "لو فشل 3 مرات ورا بعض، حارس الإقلاع بيتدخل. والريكافري بيقولك بالبرتقالي، والحلول تحتها."),
    ("backup", "copy", "Snapshots", "نسخ محفوظة", "The whole system in one copy, without your files. The newest two stay, one can go to a memory card, and a damaged copy is never written back.", "النظام كله في نسخة واحدة، من غير ملفاتك. بيفضل أحدث نسختين، وممكن واحدة على الكارت، والنسخة التالفة عمرها ما بترجع."),
    ("care", "heart", "Health and tests", "فحص واختبارات", "Battery, storage chip and system files in one check. Then memory, screen and touch tests.", "البطارية والتخزين وملفات النظام في فحص واحد. وبعده اختبار الرام والشاشة واللمس."),
    ("install", "download", "Install", "تثبيت", "From the tablet, a memory card or a computer. A NOXEN file for another tablet, or one that changed by a byte, is refused.", "من التابلت أو كارت ميموري أو الكمبيوتر. ولو ملف NOXEN لتابلت تاني أو اتغير فيه بايت، بيترفض."),
    ("tools", "terminal", "Tools and a lock", "أدوات وقفل", "Files, a terminal, copies of partitions, and a code so nobody else can use it.", "ملفات وترمينال ونسخ للبارتشنات، وكود عشان محدش غيرك يستخدمه."),
]
FAQ = [
    ("Can I install it today?", "أقدر أثبته النهارده؟", 'Not yet. The first version will be on this page, in the <a href="#get">Download</a> section. The source is open, so you can also build it yourself.', 'لسه. أول نسخة هتنزل هنا في الصفحة، في قسم <a href="#get">التحميل</a>. والسورس مفتوح، فممكن تبنيه بنفسك.'),
    ("Will it run on my other tablet or phone?", "هيشتغل على تابلت أو موبايل تاني؟", "Not yet. NOXEN OS is meant for every device, but for now the kernel and the installer are for the SM-T585 only. Do not install this version on anything else, not even the Wi-Fi model, SM-T580. The installer refuses it.", "لسه. NOXEN OS معمول لكل الأجهزة، بس حاليًا الكيرنال والتثبيت للـSM-T585 بس. متثبتش النسخة دي على أي جهاز تاني، حتى موديل الواي فاي SM-T580. المثبت هيرفضه."),
    ("Does it erase my tablet?", "هيمسح التابلت؟", "Coming from Android, yes: back up first. Moving from one NOXEN build to the next keeps your files.", "لو جاي من أندرويد، أيوه: خد نسخة احتياطية الأول. لكن من بيلد NOXEN للي بعده ملفاتك بتفضل."),
    ("Do WhatsApp, Instagram and banking apps work?", "واتساب وإنستجرام وبرامج البنوك شغالة؟", "WhatsApp, Instagram and others are there as website apps. Banking apps check for a certified Android device, and this is not one.", "واتساب وإنستجرام وغيرهم موجودين كبرامج ويب. برامج البنوك بتشترط جهاز أندرويد معتمد، وده مش جهاز معتمد."),
    ("Are the pictures real?", "الصور حقيقية؟", "The tablet is a photograph of a real Galaxy Tab A 10.1 (2016). The screens in it are drawn by NOXEN's own interface code, with sample content.", "التابلت صورة فوتوغرافية لجهاز Galaxy Tab A 10.1 (2016) حقيقي. والشاشات اللي جواه مرسومة بكود واجهة NOXEN نفسه، بمحتوى تجريبي."),
]

DOCK = [("top", "home", "Home", "الهوم"), ("made", "bolt", "What we made", "عملنا إيه"), ("features", "apps", "Features", "المميزات"), ("status", "check", "Works and left to fix", "الشغال والباقي"), ("support", "layers", "Supported", "المدعوم"), ("maker", "face", "The maker", "صاحب المشروع"), ("get", "download", "Download", "التحميل")]
WORD = {"ok": ("Works", "شغال"), "pt": ("Partly", "جزئي"), "no": ("Left to fix", "باقي")}

p = []
a = p.append
a(f'''<!DOCTYPE html>
<html lang="en" dir="ltr" data-look="crystal">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>NOXEN OS: a system for every device, first on the Galaxy Tab A 10.1</title>
<meta name="description" content="NOXEN OS is a Linux system meant for every device, for now on the Samsung Galaxy Tab A 10.1 (SM-T585): its own 60 fps interface, Android apps without Android, a wireless display, and Lily. By Eyad Ayman.">
<meta name="author" content="Eyad Ayman">
<meta name="theme-color" content="#05060b">
<meta property="og:type" content="website">
<meta property="og:title" content="NOXEN OS. Beyond ordinary.">
<meta property="og:description" content="A system for every device. First, a tablet from 2016.">
<meta property="og:url" content="https://eyad-ayman.github.io/noxen-os/">
<meta property="og:image" content="https://eyad-ayman.github.io/noxen-os/img/share.jpg">
<meta name="twitter:card" content="summary_large_image">
<link rel="icon" href="favicon.svg" type="image/svg+xml">
<link rel="preconnect" href="https://fonts.googleapis.com">
<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
<link href="https://fonts.googleapis.com/css2?family=Inter:opsz,wght@14..32,200..700&family=IBM+Plex+Sans+Arabic:wght@300;400;500;600;700&display=swap" rel="stylesheet">
<link rel="stylesheet" href="style.css?v=16">
</head>
<body>
''')
a('<a class="skip" href="#made" data-ar="للمحتوى">Skip to content</a>')
a(f'''<header class="bar"><span class="bar-l"><time id="clock">NOXEN OS</time><span id="day"></span></span>
<a class="bar-m" href="#top" aria-label="NOXEN OS">{MARK}<span>NOXEN OS</span></a>
<span class="bar-r"><a href="{GH}" aria-label="GitHub">{ic("github")}</a><button id="lang" type="button">العربية</button></span></header>''')

a('<main>')
a('<section class="hero" id="top"><div class="walls" aria-hidden="true"><i id="wa"></i><i id="wb"></i></div><div class="wrap hero-in"><div class="hero-t">')
a(t("h1", "A system for<br>every device.<br>First, this tablet.", "نظام لكل الأجهزة.<br>والبداية بالتابلت ده."))
a(t("p", "NOXEN OS replaces Android with a new Linux system and an interface of its own. For now it runs on one device, the Samsung Galaxy Tab A 10.1 from 2016. More come after it.", "نظام NOXEN OS بيشيل أندرويد ويحط مكانه نظام لينكس جديد وواجهة خاصة بيه. حاليًا شغال على جهاز واحد: تابلت سامسونج Galaxy Tab A 10.1 من 2016. والباقي بعده.", "lead"))
a(f'<div class="cta"><a class="btn main" href="#get">{ic("download")}' + t("span", "Download", "تحميل") + f'</a><a class="btn" href="{TG}">{ic("plane")}<span dir="ltr">@noxenos</span></a><a class="btn" href="{GH}">{ic("github")}' + t("span", "Source code", "السورس كود") + '</a></div>')
a('<div class="looks" role="group" aria-label="Looks">')
for k, en, ar, c in LOOKS:
    a(f'<button type="button" data-look="{k}" data-c="{c}" aria-pressed="{"true" if k == "crystal" else "false"}"><i style="background-image:url(img/wall/{k}.webp)"></i>' + t("span", en, ar) + '</button>')
a('</div></div>')
a('''<div class="stage"><div class="tab live" id="live">
<div class="glass" id="glass"><img class="scr" id="home" src="img/look/crystal.webp" alt="The NOXEN OS home screen" width="840" height="1344">
<div class="spots" id="spots"></div>
<img class="scr app" id="app" alt="" width="840" height="1344">
<img class="scr lock" id="lock" src="img/screen/lock.webp" alt="The NOXEN OS lock screen" width="840" height="1344" draggable="false"></div>
<img class="frm" src="img/tablet/frame.webp" alt="" width="857" height="1399" draggable="false">
<button class="homekey" id="homekey" type="button" aria-label="Home button"></button></div>''')
a('<p class="hint" id="hint" aria-live="polite"></p></div></div></section>')

a('<section class="wrap nums" aria-label="Numbers"><div class="widgets">')
for cls, n, u, en, ar, i in WIDGETS:
    a(f'<div class="wd {cls}">{ic(i)}<b>{n}<small>{u}</small></b>' + t("p", en, ar) + '</div>')
a('</div></section>')

a('<section class="wrap sec" id="made"><div class="head">')
a(t("h2", "What we made", "عملنا إيه"))
a(t("p", "A kernel, a graphics driver, a recovery, an installer, an Android layer and an interface, all working together on the first device. The repository holds about 113,000 lines of code, and it started as a fork of Cheip OS.", "كيرنال وتعريف كارت شاشة وريكافري ومثبت وطبقة أندرويد وواجهة، كلهم شغالين مع بعض على أول جهاز. المستودع فيه حوالي 113 ألف سطر كود، وبدأ كنسخة من Cheip OS.", "sub"))
a('</div><div class="made">')
for i, h, har, b, bar in MADE:
    a(f'<article>{ic(i)}' + t("h3", h, har) + t("p", b, bar) + '</article>')
a('</div></section>')

a('<section class="desk"><div class="wrap desk-in"><div>')
a(t("h2", "Turn it sideways, get a computer", "لفه بالعرض، يبقى كمبيوتر"))
a(t("p", "Desktop mode has real windows you move, resize and snap, a launcher, and up to four desktops. Add a keyboard and a mouse and the ten-year-old tablet does office work.", "وضع سطح المكتب فيه نوافذ حقيقية تحركها وتكبرها وتلزقها، وقايمة برامج، ولحد 4 أسطح مكتب. وصل كيبورد وماوس، والتابلت القديم يشتغل شغل مكتب.", "sub"))
a('</div><img src="img/tablet/desktop.webp" alt="NOXEN OS desktop mode on the tablet, with Settings and Calendar windows" width="1500" height="919" loading="lazy"></div></section>')
a('<section class="wrap sec" id="recovery"><div class="reco"><div>')
a(t("h2", "NOXEN Recovery", "ريكافري NOXEN"))
a(t("p", "The small system beside NOXEN OS that repairs it, copies it and brings it back. Its interface is our own, drawn straight to the screen, in English and Arabic. Choose a job to see its page.", "النظام الصغير اللي جنب NOXEN OS: بيصلحه وينسخه ويرجعه. واجهته من عملنا، بتترسم على الشاشة على طول، بالعربي والإنجليزي. اختار حاجة وشوف صفحتها.", "sub"))
a('<div class="jobs" role="group" aria-label="Recovery pages">')
for n, (k, i, en, ar, x, xa) in enumerate(RECOVERY):
    a(f'<button type="button" data-rec="{k}" aria-pressed="{"false" if n else "true"}">{ic(i)}' + t("b", en, ar) + t("span", x, xa) + '</button>')
a('</div></div><div class="tab" id="rec"><img class="scr" src="img/rec/home.webp" alt="NOXEN Recovery on the tablet" width="840" height="1344" loading="lazy"><img class="frm" src="img/tablet/frame.webp" alt="" width="857" height="1399" loading="lazy"></div></div></section>')

a('<section class="wrap sec" id="features"><div class="head">' + t("h2", "What you can do with it", "تقدر تعمل بيه إيه") + '</div><div class="feat">')
for i, h, har, rows in FEATURES:
    a(f'<div class="card"><h3>{ic(i)}' + t("span", h, har) + '</h3><ul>' + "".join(t("li", e, r) for e, r in rows) + '</ul></div>')
a('</div>')
a('<div class="lib">' + t("h3", "Built in from the first start", "موجودين من أول تشغيل") + '<ul class="icons">')
for i, en, ar in APPS:
    a(f'<li><i>{ic(i)}</i>' + t("span", en, ar) + '</li>')
a('</ul></div></section>')

a('<section class="rail" aria-label="Screens"><div class="rail-in">')
for n, alt in (("lily", "Lily answering in Arabic"), ("widgets", "Widgets on the home screen"), ("video", "The YouTube app"), ("scan", "The camera scanning a page"), ("library", "The app library"), ("storeapps", "The Store"), ("themes", "Themes in Settings"), ("battery", "Battery in Settings"), ("recents", "Open apps")):
    a(tablet(n, alt))
a('</div></section>')

cnt = {k: sum(r[0] == k for g in STATUS for r in g[4]) for k in WORD}
a('<section class="wrap sec" id="status"><div class="head">')
a(t("h2", "What works, and what is left to fix", "إيه الشغال، وإيه الباقي يتصلح"))
a(t("p", "The honest list, as of 27 December 2026.", "القايمة بصراحة، لحد 27 ديسمبر 2026.", "sub"))
a('</div><div class="set"><nav class="side" aria-label="Groups">')
for n, (en, ar, i, c, rows) in enumerate(STATUS):
    left = sum(r[0] != "ok" for r in rows)
    a(f'<button type="button" data-g="{n}"><i style="background:{c}">{ic(i)}</i>' + t("span", en, ar) + f'<em>{len(rows)-left}/{len(rows)}</em></button>')
a('</nav><div class="pane"><div class="seg" role="group" aria-label="Filter">')
a(f'<button type="button" data-f="all" aria-pressed="true">' + t("span", "All", "الكل") + f'<em>{sum(cnt.values())}</em></button>')
for k, (en, ar) in WORD.items():
    a(f'<button type="button" data-f="{k}" aria-pressed="false" class="{k}">' + t("span", en, ar) + f'<em>{cnt[k]}</em></button>')
a('</div>')
for n, (en, ar, i, c, rows) in enumerate(STATUS):
    a(f'<div class="grp" data-g="{n}">' + t("h3", en, ar) + '<ul>')
    for k, e, r, d, dr in rows:
        a(f'<li class="{k}"><div>' + t("b", e, r) + (t("p", d, dr) if d else "") + '</div>' + t("span", *WORD[k], "st") + '</li>')
    a('</ul></div>')
a(t("p", "Nothing here with that filter.", "مفيش حاجة هنا بالفلتر ده.", "none", " hidden"))
a('</div></div></section>')

a('<section class="wrap sec" id="support"><div class="head">' + t("h2", "Everything it supports", "كل اللي بيدعمه") + '</div><dl class="sup">')
for en, ar, b, bar in SUPPORT:
    a('<div>' + t("dt", en, ar) + t("dd", b, bar) + '</div>')
a('</dl><div class="two"><div class="card open">')
a('<h3>' + ic("android") + t("span", "Android apps we opened", "برامج أندرويد فتحناها") + '</h3>' + t("p", "Seconds from the tap to the app on the screen, first opening, on the tablet.", "الثواني من الدوسة لحد ما البرنامج يظهر، أول فتحة، على التابلت نفسه.") + '<ul>')
for n, s in OPEN:
    a(f'<li><span>{n}</span><i><u style="width:{s/9.2*100:.0f}%"></u></i><b>{s}</b></li>')
a('</ul></div><div class="card spec"><img src="img/tablet/back.webp" alt="The back of the Galaxy Tab A 10.1 (2016)" width="720" height="1176" loading="lazy"><dl>')
for en, ar, v in SPECS:
    a('<div>' + t("dt", en, ar) + f'<dd dir="ltr">{v}</dd></div>')
a('</dl></div></div></section>')

a('<section class="wrap sec" id="maker"><div class="mk"><div>')
a(t("p", "Created, designed and engineered by", "فكرة وتصميم وهندسة", "by"))
a(t("h2", "Eyad Ayman", "إياد أيمن"))
a(t("p", "Designer and developer from Cairo, Egypt, working across interfaces, apps, games and 3D. NOXEN OS is made, used and tested on one real tablet: Eyad's own.", "مصمم ومطور من القاهرة، مصر. شغله واجهات وبرامج وألعاب و3D. وNOXEN OS معمول ومستخدم ومتجرب على تابلت واحد حقيقي: تابلت إياد نفسه.", "sub"))
a('</div><ul class="ways">')
for i, en, ar, v, u in (("face", "Portfolio", "أعماله", "eyad-ayman.github.io", ME), ("github", "GitHub", "جيت هاب", "Eyad-Ayman", "https://github.com/Eyad-Ayman"), ("plane", "Telegram channel", "قناة تيليجرام", "@noxenos", TG)):
    a(f'<li><a href="{u}">{ic(i)}<span>' + t("b", en, ar) + f'<small dir="ltr">{v}</small></span>{ic("chevron","go")}</a></li>')
a('</ul></div></section>')

a('<section class="get" id="get"><div class="sky" aria-hidden="true"></div><div class="wrap get-in">' + MARK)
a(t("h2", "Download NOXEN OS", "حمّل NOXEN OS"))
a(t("p", "One ZIP for the SM-T585 with the system, the kernel, the recovery and the start picture. It is downloaded here, on this website.", "ملف ZIP واحد للـSM-T585 فيه السيستم والكيرنال والريكافري وصورة البداية. والتحميل من هنا، من الويبسايت.", "sub"))
a(f'<div class="cta"><span class="btn soon" id="soon">{ic("download")}' + t("span", "First version coming soon", "أول نسخة قريب") + f'</span><a class="btn main" id="dl" href="{GH}/releases/latest" hidden>{ic("download")}' + t("span", "Download", "تحميل") + f' <b dir="ltr"></b></a><a class="btn" href="{TG}">{ic("plane")}' + t("span", "News on Telegram", "الأخبار على تيليجرام") + '</a></div>')
a('<div class="steps"><details>' + t("summary", "How to install it", "إزاي تثبته") + '<ol>')
for en, ar in (("Unlock the bootloader and put a custom recovery on the SM-T585.", "افتح البوتلودر وحط ريكافري معدل على الـSM-T585."), ("Back up everything. Coming from Android, the tablet is erased.", "خد نسخة من كل حاجة. لو جاي من أندرويد التابلت بيتمسح."), ("Download the ZIP from this page and copy it to the tablet or an SD card.", "حمّل ملف الـZIP من الصفحة دي وانقله على التابلت أو كارت ميموري."), ("Install it from the recovery. It checks the tablet's model and itself before it writes.", "ثبته من الريكافري. بيتأكد من موديل التابلت ومن نفسه قبل ما يكتب حاجة."), ("Restart. The first start takes longer than the later ones.", "اعمل ريستارت. أول تشغيل بياخد وقت أطول من اللي بعده.")):
    a(t("li", en, ar))
a('</ol></details><details>' + t("summary", "Build it from the source", "ابنيه من السورس") + f'''<pre dir="ltr"><code>git clone {GH}
cd noxen-os
./build.sh --share</code></pre>''' + t("p", "The recovery and start picture need Samsung parts that cannot be in the repository. The script says which, and where they go.", "الريكافري وصورة البداية محتاجين أجزاء من سامسونج مينفعش تبقى في المستودع. السكربت بيقولك إيه هي وتحطها فين.") + '</details></div></div></section>')

a('<section class="wrap sec faq"><div class="head">' + t("h2", "Questions", "أسئلة") + '</div>')
for q, qa, r, ra in FAQ:
    a('<details>' + t("summary", q, qa) + t("p", r, ra) + '</details>')
a('</section></main>')

a('<footer class="wrap"><div>')
a(t("p", "© 2026 Eyad Ayman. Free software under the GNU GPL 3.", "© 2026 إياد أيمن. برنامج حر برخصة GNU GPL 3."))
a(t("p", f'Built on <a href="https://postmarketos.org">postmarketOS</a> and Alpine Linux. Kernel tree from <a href="https://github.com/alessandro-fontana/linux-exynos7870">linux-exynos7870</a>. The interface began as a fork of <a href="https://github.com/cheipstudio-cmyk/cheip-os">Cheip OS</a>. All credits are in the <a href="{GH}/blob/main/NOTICE">NOTICE</a>.',
     f'مبني على <a href="https://postmarketos.org">postmarketOS</a> وAlpine Linux. الكيرنال من <a href="https://github.com/alessandro-fontana/linux-exynos7870">linux-exynos7870</a>. والواجهة بدأت كنسخة من <a href="https://github.com/cheipstudio-cmyk/cheip-os">Cheip OS</a>. كل الحقوق في ملف <a href="{GH}/blob/main/NOTICE">NOTICE</a>.'))
FR, BK = "https://commons.wikimedia.org/?curid=103336318", "https://commons.wikimedia.org/?curid=103336301"
CC = "https://creativecommons.org/licenses/by-sa/4.0/"
a(t("p", f'Tablet photographs: <a href="{FR}">front</a> and <a href="{BK}">back</a> by Alekc2m, <a href="{CC}">CC BY-SA 4.0</a>, cut out, straightened and given NOXEN screens. The edited pictures carry the same licence.',
     f'صور التابلت: <a href="{FR}">الوش</a> و<a href="{BK}">الضهر</a> تصوير Alekc2m، برخصة <a href="{CC}">CC BY-SA 4.0</a>، اتقصت واتعدلت واتحط فيها شاشات NOXEN. والصور المعدلة بنفس الرخصة.'))
a(t("p", "Not made by or linked to Samsung or Google. Their names and logos are theirs.", "المشروع مش تبع سامسونج ولا جوجل. الأسماء والعلامات ملك أصحابها."))
a('</div></footer>')
a('<nav class="dock" aria-label="Sections">')
for k, i, en, ar in DOCK:
    a(f'<a href="#{k}">{ic(i)}' + t("span", en, ar) + '</a>')
a(f'<hr><a class="tg" href="{TG}">{ic("plane")}' + t("span", "Telegram", "تيليجرام") + '</a></nav>')
a('<script src="app.js?v=16"></script>\n</body>\n</html>')
open(OUT, "w", encoding="utf-8", newline="\n").write("\n".join(p) + "\n")
print("written", cnt)

# the same list in the README, so the two never disagree
README = os.path.join(os.path.dirname(OUT), "..", "README.md")
WORD = {"ok": "Works", "pt": "Partly", "no": "Left to fix"}
rows = []
for name, _, _, _, items in STATUS:
    rows += [f"### {name}", "", "| | State | Notes |", "|---|---|---|"]
    rows += [f"| {en} | {WORD[k]} | {note} |" for k, en, _, note, _ in items] + [""]
txt = open(README, encoding="utf-8").read()
head, rest = txt.split("<!-- status -->")
tail = rest.split("<!-- /status -->")[1]
open(README, "w", encoding="utf-8", newline="\n").write(head + "<!-- status -->\n" + "\n".join(rows) + "<!-- /status -->" + tail)
