// Lily's hearing: one sentence from the microphone (or a file), written out.
// Started when her button is held and gone after the answer: nothing of the
// model stays in memory. 16 kHz, one channel, 16 bit, on the standard input.
//   noxen-ears MODEL auto|ar|en [threads] < sound
// The first line is the language, the second the words.
#include "whisper.h"
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>

int main(int argc, char ** argv) {
    if (argc < 3) return 2;
    std::vector<float> a;
    short b[4096];
    size_t n;
    // twenty seconds at most
    while ((n = fread(b, 2, 4096, stdin)) > 0 && a.size() < 16000 * 20)
        for (size_t i = 0; i < n; i++) a.push_back(b[i] / 32768.0f);
    if (a.size() < 4800) return 3;
    // silence makes the model invent words: nothing is said for it
    double e = 0;
    for (float x : a) e += x * x;
    if (std::sqrt(e / a.size()) < 0.002) return 4;
    whisper_log_set([](enum ggml_log_level, const char *, void *) {}, nullptr);
    auto cp = whisper_context_default_params();
    cp.use_gpu = false;
    whisper_context * c = whisper_init_from_file_with_params(argv[1], cp);
    if (!c) return 5;
    auto p = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
    p.n_threads = argc > 3 ? atoi(argv[3]) : 4;
    p.print_progress = p.print_realtime = p.print_timestamps = p.print_special = false;
    p.no_timestamps = true;
    p.single_segment = true;
    p.no_context = true;
    p.suppress_blank = true;
    p.greedy.best_of = 1;
    p.temperature_inc = 0;
    p.max_tokens = 48;
    p.language = argv[2];
    // only as much of the thirty seconds the model looks at as was said
    int need = (int) (a.size() / 320) + 64;
    p.audio_ctx = getenv("EARS_FULL") ? 0 : std::min(1500, std::max(256, need));
    // the words she waits for
    if (!strcmp(argv[2], "ar")) p.initial_prompt = "افتح الكاميرا. افتح يوتيوب. شغل الواي فاي. اقفل البلوتوث. تايمر خمس دقايق. صحيني الساعة سبعة الصبح. علي الصوت. البطارية كام؟";
    if (!strcmp(argv[2], "en")) p.initial_prompt = "Open the camera. Open YouTube. Turn off the Wi-Fi. Set a timer for five minutes. Wake me at 6:30 am. How is the battery?";
    int r = whisper_full(c, p, a.data(), (int) a.size());
    if (r) return 6;
    printf("%s\n", whisper_lang_str(whisper_full_lang_id(c)));
    for (int i = 0; i < whisper_full_n_segments(c); i++) printf("%s", whisper_full_get_segment_text(c, i));
    printf("\n");
    // the system takes the memory back faster than the library gives it
    fflush(stdout);
    _Exit(0);
}
