//! Finding an emoji by a word, English or Arabic
const NAMES: &str = "\
😀 smile happy grin ابتسامة مبسوط|😂 laugh lol tears ضحك هههه|🤣 laugh rolling ضحك|😊 happy blush مبسوط|😇 angel ملاك|😉 wink غمزة|😍 love eyes حب|🥰 love hearts حب|😘 kiss بوسة|😋 yummy tasty لذيذ|😜 crazy tongue لسان|🤪 crazy مجنون|🤨 doubt شك|🧐 look تدقيق|🤓 nerd شاطر|😎 cool glasses نضارة|🥳 party birthday حفلة عيد|😏 smirk|😒 bored زهقان|😞 sad زعلان|😔 sad sorry زعلان|🥺 please بليز|😢 cry sad عياط زعلان|😭 cry loud عياط|😤 angry غضب|😡 angry red غضب متعصب|🤬 swear شتيمة|🤯 mind blown انفجار|😳 shy مكسوف|🥵 hot حر|🥶 cold برد|😱 scared scream خوف|😰 worried قلقان|🤗 hug حضن|🤔 think تفكير|🤫 quiet secret سر هدوء|🤥 lie كداب|😐 neutral عادي|🙄 eyes roll|😮 wow واو|🥱 yawn تعبان|😴 sleep نوم|🤤 drool|🤐 zip|🤢 sick قرف|🤮 vomit|🤧 sneeze برد|😷 mask كمامة مريض|🤒 fever سخن مريض|🤑 money rich فلوس|😈 devil شيطان|👻 ghost شبح|💀 skull dead ميت جمجمة|🤡 clown مهرج|💩 poop|🤖 robot روبوت|\
👍 yes good like تمام ماشي لايك|👎 no bad لا وحش|👌 ok اوكي تمام|✌️ peace victory سلام|🤞 luck حظ|🤘 rock|👏 clap bravo تصفيق برافو|🙏 please thanks pray شكرا دعاء|🤝 deal hands اتفاق|💪 strong muscle قوة|👋 hello bye wave اهلا باي سلام|✋ stop hand ايد|👊 fist بونية|👈 left شمال|👉 right يمين|👆 up فوق|👇 down تحت|👀 eyes look عين بص|👶 baby بيبي طفل|👦 boy ولد|👧 girl بنت|👨 man راجل|👩 woman ست|👴 old grandfather جد|👵 old grandmother جدة|👮 police شرطة|👷 worker عامل|👸 princess اميرة|👰 bride عروسة|🤵 groom عريس|🤷 shrug معرفش|🤦 facepalm|🚶 walk مشي|🏃 run جري|💃 dance رقص|\
❤️ love heart red حب قلب|🧡 heart orange قلب|💛 heart yellow قلب|💚 heart green قلب|💙 heart blue قلب|💜 heart purple قلب|🖤 heart black قلب|🤍 heart white قلب|💔 broken heart قلب مكسور|💯 hundred مية|✅ done check yes تم صح|❌ no wrong cross غلط لا|❓ question سؤال|❗ important مهم|⭐ star نجمة|✨ sparkle new لمعة|⚡ fast lightning برق سريع|🔥 fire hot نار|💥 boom انفجار|🎉 party congratulations مبروك حفلة|🎈 balloon بالونة|🎁 gift present هدية|🏆 cup win كاس فوز|🥇 first medal اول ميدالية|🎵 music song موسيقى اغنية|💤 sleep نوم|💬 message chat رسالة|🕌 mosque جامع مسجد|📿 prayer سبحة|🌙 moon ramadan قمر رمضان هلال|☀️ sun شمس|🌈 rainbow قوس قزح|\
🐶 dog كلب|🐱 cat قطة|🐭 mouse فار|🐰 rabbit ارنب|🦊 fox تعلب|🐻 bear دب|🐼 panda باندا|🐯 tiger نمر|🦁 lion اسد|🐮 cow بقرة|🐸 frog ضفدع|🐵 monkey قرد|🙈 monkey shy قرد|🐔 chicken فرخة|🐧 penguin بطريق|🐦 bird عصفور|🦅 eagle نسر|🦉 owl بومة|🐴 horse حصان|🦄 unicorn|🐝 bee نحلة|🦋 butterfly فراشة|🐢 turtle سلحفة|🐍 snake تعبان|🐙 octopus اخطبوط|🐠 fish سمكة|🐬 dolphin دولفين|🐳 whale حوت|🦈 shark قرش|🐫 camel جمل|🐘 elephant فيل|🌵 cactus صبار|🌲 tree شجرة|🌴 palm نخلة|🌱 plant زرع|🍀 luck clover حظ|🌷 flower tulip وردة|🌹 rose flower وردة|🌻 sunflower وردة|🌍 earth world ارض عالم|🌊 sea wave بحر موج|❄️ snow cold تلج|☁️ cloud سحاب|🌧️ rain مطر|\
🍎 apple تفاح|🍊 orange برتقال|🍋 lemon ليمون|🍌 banana موز|🍉 watermelon بطيخ|🍇 grapes عنب|🍓 strawberry فراولة|🥭 mango مانجا|🍅 tomato طماطم|🥕 carrot جزر|🍞 bread عيش خبز|🧀 cheese جبنة|🥚 egg بيض|🍗 chicken فراخ|🍔 burger برجر|🍟 fries بطاطس|🍕 pizza بيتزا|🌭 hotdog|🥙 sandwich ساندوتش شاورما|🍝 pasta مكرونة|🍚 rice رز|🍰 cake كيك|🎂 birthday cake عيد ميلاد تورتة|🍩 donut دونات|🍪 cookie بسكوت|🍫 chocolate شوكولاتة|🍦 ice cream ايس كريم|☕ coffee tea قهوة شاي|🍵 tea شاي|🥤 drink juice عصير|\
⚽ football soccer كورة|🏀 basketball سلة|🎾 tennis تنس|🎮 game play لعبة|🎲 dice نرد|🎯 target هدف|🎸 guitar جيتار|🎤 sing mic مايك|🎧 headphones سماعة|📱 phone mobile موبايل|💻 laptop computer لابتوب كمبيوتر|📷 camera photo كاميرا صورة|📺 tv تلفزيون|⏰ alarm clock منبه ساعة|💡 idea light فكرة لمبة|🔋 battery بطارية|🔌 plug شاحن|💰 money فلوس|💵 dollar money دولار فلوس|💳 card كارت|✉️ mail letter ايميل جواب|📦 box package طرد|📚 books study كتب مذاكرة|📝 note write نوت كتابة|✏️ pencil قلم|📌 pin دبوس|✂️ cut scissors مقص|🔒 lock قفل|🔑 key مفتاح|🔨 hammer شاكوش|💊 medicine دوا|🚗 car عربية|🚕 taxi تاكسي|🚌 bus اتوبيس|🚑 ambulance اسعاف|🚲 bike عجلة|✈️ plane travel طيارة سفر|🚀 rocket صاروخ|🚢 ship مركب|🏠 home house بيت|🏫 school مدرسة|🏥 hospital مستشفى|🕋 kaaba مكة كعبة";

/// What starts with the word, whole words first
pub fn find(q: &str) -> Vec<&'static str> {
    let q = crate::predict::plain(q.trim());
    if q.is_empty() {
        return Vec::new();
    }
    let mut v: Vec<(bool, &str)> = NAMES
        .split('|')
        .filter_map(|l| {
            let mut w = l.trim().split(' ');
            let e = w.next()?;
            let mut hit = None;
            for x in w.map(crate::predict::plain) {
                if x == q {
                    hit = Some(false);
                    break;
                }
                if x.starts_with(&q) {
                    hit = Some(true);
                }
            }
            hit.map(|h| (h, e))
        })
        .collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).take(24).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn by_word_in_both_languages() {
        assert_eq!(super::find("cat"), ["🐱"]);
        assert_eq!(super::find("قطه"), ["🐱"]);
        assert!(super::find("lov").contains(&"❤️"));
        assert!(super::find("قلب").len() > 6);
        assert!(super::find("").is_empty() && super::find("zzz").is_empty());
    }
}
