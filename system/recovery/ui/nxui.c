// NOXEN Recovery's own interface. Copyright 2026 the NOXEN OS project, GPLv3.
//
// Pages are drawn once into memory and then only moved, so that a page that
// slides or a list that is thrown costs a copy and no drawing. The screen is
// reached through the screen library this recovery already uses on the tablet.
// What the pages do is done by /sbin/nx. Leaves with 10 when the plain
// recovery should open one of its own pages (/tmp/nx/to.*).
#include <dirent.h>
#include <fcntl.h>
#include <linux/input.h>
#include <math.h>
#include <poll.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

enum { W = 1200, H = 1920, TOP = 100, TABH = 168, M = 80, ROWH = 156 };
typedef uint32_t u32;
typedef uint8_t u8;

// ---- the screen library
typedef struct { int width, height, row_bytes, pixel_bytes; u8 *data; u32 format; } Surface;
extern Surface *gr_draw;
int _Z7gr_initv(void);
void _Z7gr_flipv(void);
void _Z8gr_colorhhhh(u8, u8, u8, u8);
void _Z7gr_filliiii(int, int, int, int);
void _Z9gr_noclipv(void);
#define gr_init _Z7gr_initv
#define gr_flip _Z7gr_flipv

#define BG 0xff08090du
#define INK 0xffeceef4u
#define SOFT 0xff8a90a2u
#define MID 0xffc3c7d3u
#define GOOD 0xff8fe3b0u
#define BAD 0xffff6a60u
#define DARK 0xff0b0d14u
#define CARD 0xff12151eu
enum { F_HUGE, F_TITLE, F_STRONG, F_BODY, F_SMALL, F_TINY, F_MONO, F_NUM };

static float clampf(float v, float a, float b) { return v < a ? a : v > b ? b : v; }
static int mini(int a, int b) { return a < b ? a : b; }
static int maxi(int a, int b) { return a > b ? a : b; }
static float out3(float t) { t = 1 - clampf(t, 0, 1); return 1 - t * t * t; }
static float out5(float t) { t = 1 - clampf(t, 0, 1); return 1 - t * t * t * t * t; }
static float mix(float a, float b, float t) { return a + (b - a) * t; }
// goes a little over and comes back
static float spring(float t) { t = clampf(t, 0, 1); return 1 - expf(-7 * t) * cosf(9 * t) * (1 - t); }

static double now_s(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec * 1e-9; }
static double T;  // the time of this frame

// ---- letters, pictures, words
static u8 *A;  // the packed file
static u32 le(const u8 *p) { return p[0] | p[1] << 8 | p[2] << 16 | (u32)p[3] << 24; }
static int le2(const u8 *p) { return p[0] | p[1] << 8; }
typedef struct { u32 cp; uint16_t adv; int16_t x, y; uint16_t w, h, pad; u32 at; } __attribute__((packed)) Glyph;
static struct { int n, size, up, down; const Glyph *g; const u8 *px; } font[8];
static int n_pic, n_text, ar;
static const u8 *pics, *texts;

static int load_art(const char *path) {
	struct stat s;
	int f = open(path, O_RDONLY);
	if (f < 0 || fstat(f, &s) || !(A = malloc(s.st_size))) return 0;
	for (off_t n = 0; n < s.st_size;) { ssize_t r = read(f, A + n, s.st_size - n); if (r <= 0) return 0; n += r; }
	close(f);
	if (memcmp(A, "NXUI", 4) || le(A + 4) != 8) return 0;
	n_pic = le(A + 8), n_text = le(A + 12);
	for (int i = 0; i < 8; i++) {
		const u8 *p = A + le(A + 16 + i * 4);
		font[i].n = le2(p), font[i].size = le2(p + 2), font[i].up = le2(p + 4), font[i].down = le2(p + 6);
		font[i].g = (const Glyph *)(p + 8), font[i].px = p + 8 + font[i].n * sizeof(Glyph);
	}
	pics = A + 16 + 32, texts = pics + n_pic * 32;
	return 1;
}

static const char *word_in(const char *k, int lang) {
	for (int a = 0, b = n_text - 1; a <= b;) {
		int m = (a + b) / 2, c = strcmp(k, (const char *)texts + m * 40);
		if (!c) return (const char *)A + le(texts + m * 40 + 32 + 4 * lang);
		if (c < 0) b = m - 1; else a = m + 1;
	}
	return k;
}
static const char *word(const char *k) { return word_in(k, ar); }

static const Glyph *glyph(int f, u32 cp) {
	for (int a = 0, b = font[f].n - 1; a <= b;) {
		int m = (a + b) / 2;
		u32 c = font[f].g[m].cp;
		if (c == cp) return &font[f].g[m];
		if (cp < c) b = m - 1; else a = m + 1;
	}
	return NULL;
}

static u32 utf8(const char **s) {
	const u8 *p = (const u8 *)*s;
	u32 c = *p++;
	int n = c >= 0xf0 ? 3 : c >= 0xe0 ? 2 : c >= 0xc0 ? 1 : 0;
	if (n) c &= 0x3f >> n;
	while (n-- && (*p & 0xc0) == 0x80) c = c << 6 | (*p++ & 0x3f);
	*s = (const char *)p;
	return c;
}

static float width(int f, const char *s) {
	float w = 0;
	while (*s) { const Glyph *g = glyph(f, utf8(&s)); w += g ? g->adv / 64.f : font[f].size * .5f; }
	return w;
}

// ---- drawing into a picture of W pixels a row
typedef struct { u32 *p; int h; } Pic;
static u32 blend(u32 d, u32 c, int a) {
	u32 rb = d & 0xff00ff, g = d & 0xff00;
	rb += ((((c & 0xff00ff) - rb) * a) >> 8) & 0xff00ff, g += ((((c & 0xff00) - g) * a) >> 8) & 0xff00;
	return 0xff000000u | (rb & 0xff00ff) | (g & 0xff00);
}
static int by255(int a, int b) { int t = a * b + 128; return (t + (t >> 8)) >> 8; }

static void mask(Pic d, const u8 *m, int w, int h, int x, int y, u32 c, int a) {
	for (int j = maxi(0, -y); j < h && y + j < d.h; j++) {
		u32 *q = d.p + (y + j) * W + x;
		for (int i = maxi(0, -x); i < w && x + i < W; i++) {
			int v = m[j * w + i];
			if (v) { v = by255(v, a); q[i] = blend(q[i], c, v + (v >> 7)); }
		}
	}
}

// y is the line the letters stand on. at: 0 from x on, 1 up to x, 2 around x
static float text(Pic d, int f, const char *s, float x, int y, u32 c, int at, int a) {
	float w = width(f, s);
	x -= at == 1 ? w : at == 2 ? w / 2 : 0;
	while (*s) {
		const Glyph *g = glyph(f, utf8(&s));
		if (!g) { x += font[f].size * .5f; continue; }
		mask(d, font[f].px + g->at, g->w, g->h, (int)floorf(x + .5f) + g->x, y + g->y, c, a);
		x += g->adv / 64.f;
	}
	return w;
}

// the same, but never wider than room
static void fitted(Pic d, int f, const char *s, float x, int y, u32 c, int at, int room) {
	char b[512];
	if (width(f, s) > room) {
		float w = width(f, "…");
		const char *p = s, *q = s;
		while (*p) { utf8(&p); const Glyph *g; const char *o = q; u32 u = utf8(&o); g = glyph(f, u); w += g ? g->adv / 64.f : font[f].size * .5f; if (w > room || p - s > 480) break; q = p; }
		snprintf(b, sizeof b, "%.*s…", (int)(q - s), s);
		s = b;
	}
	text(d, f, s, x, y, c, at, 255);
}

static void rect(Pic d, int x, int y, int w, int h, u32 c, int a) {
	if (x < 0) w += x, x = 0;
	if (y < 0) h += y, y = 0;
	w = mini(w, W - x), h = mini(h, d.h - y);
	for (int j = 0; j < h; j++) {
		u32 *q = d.p + (y + j) * W + x;
		if (a >= 255) for (int i = 0; i < w; i++) q[i] = c;
		else for (int i = 0; i < w; i++) q[i] = blend(q[i], c, a);
	}
}

// round corners; line > 0: only the edge
static void rounded(Pic d, float x, float y, float w, float h, float r, u32 c, int a, float line) {
	r = fminf(r, fminf(w, h) / 2);
	int x0 = maxi(0, x), x1 = mini(W, ceilf(x + w)), y0 = maxi(0, y), y1 = mini(d.h, ceilf(y + h));
	float cx = x + w / 2, cy = y + h / 2, hx = w / 2 - r, hy = h / 2 - r;
	for (int j = y0; j < y1; j++) {
		float dy = fabsf(j + .5f - cy) - hy;
		u32 *q = d.p + j * W;
		for (int i = x0; i < x1; i++) {
			float dx = fabsf(i + .5f - cx) - hx, v;
			if (dy <= 0 && dx <= 0 && line <= 0) v = 1;
			else {
				float e = dx > 0 && dy > 0 ? sqrtf(dx * dx + dy * dy) - r : fmaxf(dx, dy) - r;
				v = clampf(.5f - e, 0, 1);
				if (line > 0) v = fminf(v, clampf(e + line + .5f, 0, 1));
			}
			int k = v * a;
			if (k > 0) q[i] = blend(q[i], c, k + (k >> 7));
		}
	}
}

static void stroke(Pic d, float ax, float ay, float bx, float by, float w, u32 c, int a) {
	float dx = bx - ax, dy = by - ay, l = dx * dx + dy * dy + 1e-6f;
	for (int j = maxi(0, fminf(ay, by) - w); j < mini(d.h, fmaxf(ay, by) + w + 1); j++)
		for (int i = maxi(0, fminf(ax, bx) - w); i < mini(W, fmaxf(ax, bx) + w + 1); i++) {
			float px = i + .5f - ax, py = j + .5f - ay, t = clampf((px * dx + py * dy) / l, 0, 1);
			float e = hypotf(px - dx * t, py - dy * t), v = clampf(w / 2 + .5f - e, 0, 1);
			if (v > 0) { u32 *q = d.p + j * W + i; int k = v * a; *q = blend(*q, c, k + (k >> 7)); }
		}
}

static void picture(Pic d, const char *n, int cx, int cy, u32 c, int a) {
	for (int k = 0; k < n_pic; k++) {
		const u8 *r = pics + k * 32;
		if (strcmp((const char *)r, n)) continue;
		int w = le2(r + 16), h = le2(r + 18);
		const u8 *p = A + le(r + 24);
		if (le(r + 20) == 1) { mask(d, p, w, h, cx - w / 2, cy - h / 2, c, a); return; }
		for (int j = 0; j < h; j++) for (int i = 0; i < w; i++) {
			int x = cx - w / 2 + i, y = cy - h / 2 + j, v = by255(p[3], a);
			if (v && x >= 0 && x < W && y >= 0 && y < d.h) { u32 *q = d.p + y * W + x; *q = blend(*q, p[2] << 16 | p[1] << 8 | p[0], v + (v >> 7)); }
			p += 4;
		}
		return;
	}
}

// ---- the horizon: the shape is kept, only the light on it moves
enum { HH = 400 };
static u8 *air, *edge;
static void make_horizon(void) {
	air = malloc(W * HH), edge = malloc(W * HH);
	float r = W * 1.55f, cy = HH * .5f + r;
	for (int y = 0; y < HH; y++) for (int x = 0; x < W; x++) {
		float d = hypotf(x - W / 2.f, y - cy) - r, f = clampf(fminf(y, HH - 1 - y) / (HH * .16f), 0, 1);
		air[y * W + x] = 255 * f * (d > 0 ? expf(-d / (HH * .17f)) : expf(d / 5));
		edge[y * W + x] = 255 * f * expf(-(d / 1.8f) * (d / 1.8f));
	}
}
static void horizon(Pic d, int y0, u32 c, float at, float power) {
	static int la[3][W], le_[3][W];
	int k[3] = {c >> 16 & 255, c >> 8 & 255, c & 255}, b[3] = {8, 9, 13};
	for (int x = 0; x < W; x++) {
		float u = x / (float)W, l = .30f * expf(-(u - .5f) * (u - .5f) / .18f), g = (u - at) / .15f;
		l = (l + .9f * expf(-g * g)) * power;
		for (int i = 0; i < 3; i++) la[i][x] = k[i] * .62f * l * 256, le_[i][x] = (k[i] * .35f + 165) * (l * 1.25f + .05f * power) * 256;
	}
	for (int y = maxi(0, -y0); y < HH && y0 + y < d.h; y++) {
		u32 *q = d.p + (y0 + y) * W;
		const u8 *a = air + y * W, *e = edge + y * W;
		for (int x = 0; x < W; x++) {
			int r = b[0] + ((la[0][x] * a[x] + le_[0][x] * e[x]) >> 16), g = b[1] + ((la[1][x] * a[x] + le_[1][x] * e[x]) >> 16), l = b[2] + ((la[2][x] * a[x] + le_[2][x] * e[x]) >> 16);
			q[x] = 0xff000000u | (r > 255 ? 255 : r) << 16 | (g > 255 ? 255 : g) << 8 | (l > 255 ? 255 : l);
		}
	}
}
#define ICE 0xff608affu
#define AMBER 0xffffaa3cu
#define EMBER 0xffff5446u
#define MINT 0xff52d894u

// ---- the system, as /sbin/nx read it
static char vals[4096], cfg_lang[4] = "";
static int cfg_off = 120, cfg_24 = 1, cfg_bright = 80, ready, dark;
static const char *DIRNX = "/tmp/nx";

static int there(const char *n) { char p[256]; snprintf(p, sizeof p, "%s/%s", DIRNX, n); return !access(p, F_OK); }
static int slurp(const char *p, char *b, int n) {
	int f = open(p, O_RDONLY), k = 0, r;
	b[0] = 0;
	if (f < 0) return -1;
	while (k < n - 1 && (r = read(f, b + k, n - 1 - k)) > 0) k += r;
	b[k] = 0; close(f);
	return k;
}
static void spill(const char *p, const char *s) { int f = open(p, O_WRONLY | O_CREAT | O_TRUNC, 0644); if (f >= 0) { if (write(f, s, strlen(s)) < 0) {} close(f); } }
static const char *val(const char *k) {
	static char b[4][64]; static int i;
	char t[48], *o = b[i++ & 3], *p;
	snprintf(t, sizeof t, "nx_v_%s\" value=\"", k);
	strcpy(o, "-");
	if ((p = strstr(vals, t))) { p += strlen(t); int n = 0; while (p[n] && p[n] != '"' && n < 63) n++; snprintf(o, 64, "%.*s", n, p); }
	return o;
}
static char own_name[64] = "NOXEN Recovery";
static void read_values(void) {
	char p[128];
	snprintf(p, sizeof p, "%s/live.xml", DIRNX);
	slurp(p, vals, sizeof vals);
	char z[64]; snprintf(z, sizeof z, "%s", val("tz"));
	if (z[0] != '-') { char *s = strchr(z, ';'); if (s) memmove(s, s + 1, strlen(s)); setenv("TZ", z, 1); tzset(); }
	if (!cfg_lang[0]) ar = there("is.arabic");
}
#define CFG "/data/noxen-recovery/interface"
static void read_cfg(void) {
	char b[256], *p;
	if (slurp(CFG, b, sizeof b) <= 0) return;
	if ((p = strstr(b, "lang="))) { snprintf(cfg_lang, 3, "%s", p + 5); ar = !strncmp(cfg_lang, "ar", 2); }
	if ((p = strstr(b, "off="))) cfg_off = atoi(p + 4);
	if ((p = strstr(b, "h24="))) cfg_24 = atoi(p + 4);
	if ((p = strstr(b, "bright="))) cfg_bright = maxi(5, mini(100, atoi(p + 7)));
}
static void write_cfg(void) {
	char b[128];
	if (access("/data/noxen-recovery", F_OK)) return;
	snprintf(b, sizeof b, "lang=%s\noff=%d\nh24=%d\nbright=%d\n", ar ? "ar" : "en", cfg_off, cfg_24, cfg_bright);
	spill(CFG, b);
}
static void light(int pct) {
	static const char *at[] = {"/sys/devices/14800000.dsim/backlight/panel", "/sys/class/backlight/panel", "/sys/class/leds/lcd-backlight"};
	char p[128], b[16];
	for (int i = 0; i < 3; i++) {
		snprintf(p, sizeof p, "%s/max_brightness", at[i]);
		if (slurp(p, b, sizeof b) <= 0) continue;
		int m = atoi(b);
		snprintf(b, sizeof b, "%d", pct ? maxi(1, m * pct / 100) : 0);
		snprintf(p, sizeof p, "%s/brightness", at[i]);
		spill(p, b);
		return;
	}
}

// ---- pages
enum { P_NONE, P_HOME, P_SNAPS, P_CARE, P_TOOLS, P_POWER, P_BACK, P_LOGS, P_RESETS, P_INSTALL, P_ADV, P_FILES, P_ABOUT, P_LIC, P_SET, P_PIN, P_PINS, P_PINNEW, P_PARTS, P_SIDE, P_USB, P_TERM, P_RUN, P_COLOR, P_TOUCH };
enum { A_NONE, A_GO, A_ASK, A_LOOK, A_START, A_OFF, A_TYPE, A_LAMP, A_TAB, A_LANG, A_FILE, A_PLACE, A_RUN, A_CLOSE, A_BACK, A_FDO, A_PASTE, A_NOPASTE, A_BRIGHT, A_TIMEOUT, A_H24, A_KEY, A_FIX, A_WRITE, A_PART };
enum { C_ALL, C_SNAP, C_NOSNAP, C_GUARD, C_NOGUARD, C_LOCK, C_NOLOCK, C_LAMP };
typedef struct { const char *icon, *name, *hint; int act; const char *arg; int c, danger; } Row;
typedef struct { int page; const char *title, *sub; Row row[11]; } List;

#define GO(p) A_GO, (const char *)(intptr_t)(p)
static const List lists[] = {
	{P_SNAPS, "nx_snap", "nx_snap_s", {
		{"i_snap", "nx_n_new", "nx_n_new2", A_ASK, "snapshot"}, {"i_back", "nx_b_new", "%snap", A_ASK, "bring newest", C_SNAP, 1}, {"i_snap", "nx_b_no", "nx_b_no2", A_ASK, "snapshot", C_NOSNAP},
		{"i_back", "nx_b_old", "nx_b_old2", A_ASK, "bring before", C_ALL, 1}, {"i_chip", "nx_k_keep", "nx_k_keep2", A_ASK, "boot-keep"}, {"i_card", "nx_c_to", "nx_c_to2", A_ASK, "to-card"},
		{"i_install", "nx_c_from", "nx_c_from2", A_ASK, "from-card"}, {"i_files", "nx_c_files", "nx_c_files2", A_ASK, "files-to-card"}, {"i_space", "nx_diff", "nx_diff2", A_LOOK, "changed"}, {"i_erase", "nx_n_drop", "nx_n_drop2", A_ASK, "drop", C_ALL, 1}}},
	{P_CARE, "nx_care", "nx_care_s", {
		{"i_health", "nx_health", "nx_health3", A_LOOK, "health"}, {"i_repair", "nx_repair", "nx_repair2", A_ASK, "repair"}, {"i_space", "nx_space", "nx_space2", A_ASK, "space"}, {"i_report", "nx_msgs", "nx_msgs2", GO(P_LOGS)},
		{"i_files", "nx_report", "nx_report2", A_ASK, "report"}, {"i_chip", "nx_ram", "nx_ram2", A_LOOK, "memory"}, {"i_screen", "nx_x_col", "nx_x_col2", GO(P_COLOR)}, {"i_touch", "nx_x_tap", "nx_x_tap2", GO(P_TOUCH)}, {"i_reset", "nx_reset", "nx_reset2", GO(P_RESETS)}}},
	{P_TOOLS, "nx_more", "nx_more2", {
		{"i_files", "nx_m_files", "nx_m_files2", GO(P_FILES)}, {"i_usb", "nx_m_usb", "nx_m_usb2", GO(P_USB)}, {"i_snap", "nx_m_parts", "nx_m_parts2", GO(P_PARTS)}, {"i_report", "nx_m_term", "nx_m_term2", GO(P_TERM)}, {"i_lamp", "nx_lamp", "nx_lamp2", A_LAMP, "", C_LAMP},
		{"i_key", "nx_lock", "nx_lock2", GO(P_PINS)}, {"i_safe", "nx_g_on", "nx_g_on2", A_ASK, "guard-off", C_GUARD, 1}, {"i_safe", "nx_g_no", "nx_g_no2", A_LOOK, "guard-on", C_NOGUARD}, {"i_more", "nx_a_set", "nx_a_set2", GO(P_SET)}, {"i_info", "nx_about", "nx_about2", GO(P_ABOUT)}}},
	{P_POWER, "nx_power", "", {{"i_safe", "nx_start", "nx_p_start2", A_START, ""}, {"i_reset", "nx_p_rec", "nx_p_rec2", A_OFF, "reboot,recovery"}, {"i_usb", "nx_p_down", "nx_p_down2", A_OFF, "reboot,download"}, {"i_power", "nx_off", "nx_off2", A_OFF, "shutdown"}}},
	{P_BACK, "nx_goback", "nx_goback_s", {{"i_screen", "nx_b_ui", "nx_b_ui2", A_ASK, "old-interface"}, {"i_back", "nx_b_new", "%snap", A_ASK, "bring newest", C_SNAP, 1}, {"i_snap", "nx_b_no", "nx_b_no2", A_ASK, "snapshot", C_NOSNAP}, {"i_chip", "nx_k_back", "nx_k_back2", A_ASK, "boot-kept", C_ALL, 1}, {"i_chip", "nx_b_boot", "nx_b_boot2", A_ASK, "boot", C_ALL, 1}}},
	{P_LOGS, "nx_msgs", "nx_msgs2", {{"i_screen", "nx_l_ui", "nx_l_ui2", A_LOOK, "messages shell"}, {"i_chip", "nx_l_ker", "nx_l_ker2", A_LOOK, "messages kernel"}, {"i_safe", "nx_l_boot", "nx_l_boot2", A_LOOK, "messages guard"}, {"i_install", "nx_l_new", "nx_l_new2", A_LOOK, "messages changes"}, {"i_report", "nx_a_log", "nx_a_log2", A_LOOK, "messages recovery"}}},
	{P_RESETS, "nx_reset", "nx_reset_s", {{"i_screen", "nx_r_look", "nx_r_look2", A_ASK, "reset-look"}, {"i_wifi", "nx_r_wifi", "nx_r_wifi2", A_ASK, "forget-wifi"}, {"i_erase", "nx_r_all", "nx_r_all2", A_ASK, "erase", C_ALL, 1}}},
	{P_INSTALL, "nx_inst", "nx_inst_s", {{"i_files", "nx_i_file", "nx_i_file2", GO(P_FILES)}, {"i_usb", "nx_i_pc", "u_pc2", GO(P_SIDE)}, {"i_snap", "nx_n_new", "nx_i_first", A_ASK, "snapshot"}}},
	{P_PINS, "nx_lock", "nx_l_sub", {{"i_key", "nx_l_set", "nx_l_set2", GO(P_PINNEW), C_NOLOCK}, {"i_key", "nx_l_drop", "nx_l_drop2", A_LOOK, "pin-off", C_LOCK}}},
	{P_PARTS, "nx_m_parts", "nx_m_parts2", {{"i_snap", "u_copyall", "u_copyall2", A_ASK, "parts-keep"}, {"i_back", "u_copyold", "u_copyold2", GO(P_FILES)}}},
	{P_HOME, "", "", {{"i_install", "nx_inst", "nx_inst2", GO(P_INSTALL)}, {"i_magic", "nx_fix", "nx_fix2", A_ASK, "fix"}, {"i_back", "nx_goback", "nx_goback2", GO(P_BACK)}, {"i_safe", "nx_safe", "nx_safe2", A_ASK, "safe"}, {"i_snap", "nx_n_new", "nx_n_new2", A_ASK, "snapshot"}}},
};
static const char *lamp_file(void) {
	static const char *l[] = {"/sys/class/camera/flash/rear_flash", "/sys/devices/virtual/camera/flash/rear_flash", "/sys/class/leds/torch-sec1/brightness", "/sys/class/leds/flashlight/brightness"};
	for (int i = 0; i < 4; i++) if (!access(l[i], W_OK)) return l[i];
	return NULL;
}
static int allowed(int c) {
	switch (c) {
	case C_LAMP: return lamp_file() != NULL;  // no button that does nothing
	case C_SNAP: return there("is.snapshot");
	case C_NOSNAP: return !there("is.snapshot");
	case C_GUARD: return !there("is.unguarded");
	case C_NOGUARD: return there("is.unguarded");
	case C_LOCK: return there("is.locked");
	case C_NOLOCK: return !there("is.locked");
	}
	return 1;
}

typedef struct { int x, y, w, h, r, act, danger; const char *arg, *name; } Hit;
typedef struct { int page, n, h, first; Pic pic; float scroll, vel; Hit hit[512]; } View;
static View tab[4], push_, sheet;       // a pushed page is drawn into one view
static int stack[16], depth;            // pages over the tabs
static float kept[16];                  // and how far each was scrolled
static float tab_at, tab_to;            // which tab is seen, between two while it moves
static Pic scr, from, to;               // the frame, and two whole screens to slide
static const int tab_page[4] = {P_HOME, P_SNAPS, P_CARE, P_TOOLS};
static const char *tab_word[4] = {"nx_t_home", "nx_t_keep", "nx_t_care", "nx_t_tool"};

static int sealed(const char *path);
static void draw_term(View *v);
static Hit *hit(View *v, int x, int y, int w, int h, int r, int act, const char *arg) {
	if (v->n == 512) return &v->hit[511];
	Hit *o = &v->hit[v->n++];
	*o = (Hit){x, y, w, h, r, act, 0, arg, NULL};
	return o;
}
// words from the side the language is read from
static void side(Pic d, int f, const char *s, int x, int y, u32 c, int room) { fitted(d, f, s, ar ? W - x : x, y, c, ar, room); }
static int flip(int x) { return ar ? W - x : x; }

static void row(View *v, int y, const Row *r) {
	const char *h = r->hint[0] == '%' ? val(r->hint + 1) : word(r->hint);
	picture(v->pic, r->icon, flip(M + 34), y + ROWH / 2, r->danger ? 0xffd89a94 : 0xffd6dae4, 255);
	side(v->pic, F_STRONG, word(r->name), 196, y + 68, INK, 850);
	side(v->pic, F_SMALL, h, 196, y + 116, SOFT, 850);
	picture(v->pic, ar ? "og" : "go", flip(W - M - 12), y + ROWH / 2, SOFT, 255);
	rect(v->pic, ar ? M : 196, y + ROWH - 1, W - M - 196, 1, 0xffffffff, 26);
	Hit *o = hit(v, 24, y + 4, W - 48, ROWH - 8, 34, r->act, r->arg);
	o->danger = r->danger, o->name = r->name;
}

static void big_button(View *v, int y, const char *s, u32 back, u32 ink, int act, const char *arg) {
	if (back) rounded(v->pic, M, y, W - 2 * M, 144, 40, back, 255, 0);
	else rounded(v->pic, M, y, W - 2 * M, 144, 40, 0xffffffff, 60, 2);
	text(v->pic, F_STRONG, s, W / 2, y + 88, ink, 2, 255);
	hit(v, M, y, W - 2 * M, 144, 40, act, arg);
}

static int title(View *v, const char *t, const char *sub, int room) {
	if (v->page > P_TOOLS) picture(v->pic, ar ? "go" : "og", flip(36), 172, SOFT, 255), hit(v, ar ? W - 420 : 0, 100, 420, 180, 0, A_BACK, "");
	side(v->pic, F_TITLE, t, M, 190, INK, room);
	if (sub && sub[0]) side(v->pic, F_SMALL, sub, M, 252, SOFT, room);
	return 320;
}

// ---- files
typedef struct { char name[208]; long long size; int dir; } File;
enum { MANY = 170 };
static File *files;
static int n_more;
static int n_file;
static char cwd[1024] = "/sdcard", file_path[1280];
static const char *place[4] = {"/data/noxen-root/home/user", "/sdcard", "/external_sd", "/"};
static int by_name(const void *a, const void *b) { const File *x = a, *y = b; return x->dir != y->dir ? y->dir - x->dir : strcasecmp(x->name, y->name); }
static void read_folder(void) {
	n_file = n_more = 0;
	if (!files) files = malloc(MANY * sizeof(File));
	DIR *d = opendir(cwd);
	struct dirent *e;
	while (d && (e = readdir(d))) {
		if (e->d_name[0] == '.' || strlen(e->d_name) > 200) continue;
		char p[1280]; struct stat s;
		snprintf(p, sizeof p, "%s/%s", cwd, e->d_name);
		if (stat(p, &s)) continue;
		if (n_file == MANY) { n_more++; continue; }
		File *f = &files[n_file++];
		strcpy(f->name, e->d_name), f->size = s.st_size, f->dir = S_ISDIR(s.st_mode);
	}
	if (d) closedir(d);
	qsort(files, n_file, sizeof(File), by_name);
}
static void size_text(char *o, int n, long long b) {
	if (b < 1024 * 1024) snprintf(o, n, "%lld KB", (b + 1023) / 1024);
	else if (b < 1 << 30) snprintf(o, n, "%.1f MB", b / 1048576.);
	else snprintf(o, n, "%.2f GB", b / 1073741824.);
}

// Arabic names of files: joined, and in the order they are drawn
static const char *joined(const char *s) {
	static char o[1024];
	static const u8 forms[] = {1, 2, 2, 2, 2, 4, 2, 4, 2, 4, 4, 4, 4, 4, 2, 2, 2, 2, 4, 4, 4, 4, 4, 4, 4, 4, 0, 0, 0, 0, 0, 0, 4, 4, 4, 4, 4, 4, 4, 2, 2, 4};  // from U+0621
	u32 c[260], r[260];
	int n = 0, k = 0, any = 0;
	const char *p = s;
	while (*p && n < 256) { c[n] = utf8(&p); any |= c[n] >= 0x621 && c[n] <= 0x64a; n++; }
	if (!any) return s;
#define KIND(x) ((x) >= 0x621 && (x) <= 0x64a ? forms[(x) - 0x621] : 0)
	for (int i = 0; i < n;) {
		int f = KIND(c[i]);
		if (!f) {  // Latin and numbers stay as they are, the signs around them turn with the line
			int j = i, a, b;
			while (j < n && !KIND(c[j])) j++;
#define SIGN(x) ((x) < 0x80 && !((x) >= '0' && (x) <= '9') && !(((x) | 32) >= 'a' && ((x) | 32) <= 'z'))
			for (a = i; a < j && SIGN(c[a]); a++) r[k++] = c[a];
			for (b = j; b > a && SIGN(c[b - 1]);) b--;
			for (int q = b; q-- > a;) r[k++] = c[q];
			for (; b < j; b++) r[k++] = c[b];
			i = j;
			continue;
		}
		int before = i > 0 && KIND(c[i - 1]) == 4, after = i + 1 < n && KIND(c[i + 1]) > 1;
		u32 b = 0xfe80;
		for (u32 q = 0x621; q < c[i]; q++) b += forms[q - 0x621];
		if (c[i] == 0x644 && i + 1 < n && (c[i + 1] == 0x622 || c[i + 1] == 0x623 || c[i + 1] == 0x625 || c[i + 1] == 0x627)) {
			r[k++] = (c[i + 1] == 0x622 ? 0xfef5 : c[i + 1] == 0x623 ? 0xfef7 : c[i + 1] == 0x625 ? 0xfef9 : 0xfefb) + before;
			i += 2;
			continue;
		}
		r[k++] = b + (f == 1 ? 0 : f == 2 ? before : before && after ? 3 : after ? 2 : before);
		i++;
	}
	int m = 0;
	while (k-- && m < 1000) {
		u32 u = r[k];
		if (u < 0x80) o[m++] = u;
		else if (u < 0x800) o[m++] = 0xc0 | u >> 6, o[m++] = 0x80 | (u & 63);
		else o[m++] = 0xe0 | u >> 12, o[m++] = 0x80 | (u >> 6 & 63), o[m++] = 0x80 | (u & 63);
	}
	o[m] = 0;
	return o;
}

// ---- drawing a page into its picture
static char pin[20];
static int page_height(int p) {
	int n = 0;
	if (p == P_FILES) return maxi(H, 640 + maxi(n_file + 1, 3) * 132 + (there("is.clip") ? 460 : 120));
	for (unsigned i = 0; i < sizeof lists / sizeof *lists; i++)
		if (lists[i].page == p) while (n < 11 && lists[i].row[n].name) n++;
	return maxi(H, (p == P_HOME ? 1070 : 340) + n * ROWH + TABH + 100);
}

static void slider(View *v, int y) {
	int x = M, w = W - 2 * M;
	rounded(v->pic, x, y, w, 100, 50, CARD, 255, 0);
	rounded(v->pic, ar ? x + w - w * cfg_bright / 100 : x, y, maxi(100, w * cfg_bright / 100), 100, 50, INK, 255, 0);
	char b[8]; snprintf(b, sizeof b, "%d%%", cfg_bright);
	text(v->pic, F_SMALL, b, flip(x + 46), y + 62, DARK, ar, 255);
}

static void draw(View *v, int page) {
	int h = page_height(page), y;
	if (h > v->h) { free(v->pic.p); v->pic.p = malloc((size_t)h * W * 4); v->h = h; }
	v->pic.h = h, v->page = page, v->n = 0, v->first = 0;
	for (int i = 0; i < h * W; i++) v->pic.p[i] = BG;
	Pic d = v->pic;
	if (page == P_HOME) {
		int loop = there("is.loop"), none = there("is.nosystem");
		picture(d, "mark", flip(M + 44), 170, 0, 255);
		picture(d, "i_power", flip(W - M - 34), 170, INK, 255);
		hit(v, flip(W - M - 34) - 64, 110, 128, 120, 60, GO(P_POWER));
		text(d, F_BODY, word("nx_other_name"), flip(W - M - 170), 184, INK, 2, 255);
		hit(v, flip(W - M - 170) - 64, 110, 128, 120, 60, A_LANG, "");
		side(d, ready ? F_HUGE : F_TITLE, word(!ready ? "nx_look" : loop ? "nx_s_loop" : none ? "nx_s_none" : "nx_s_ok"), M, 400, loop ? 0xffffc98a : none ? 0xffffa49c : INK, 1040);
		side(d, F_BODY, ready ? word(loop ? "nx_s_loop2" : none ? "nx_s_none2" : there("is.other") ? "u_other" : "nx_s_ok2") : "", M + 4, 470, SOFT, 1040);
		big_button(v, 740, word("nx_start"), INK, DARK, A_START, "");
		if (ready) {
			char b[200]; snprintf(b, sizeof b, "%s   /   %s   /   %s", val("ver"), val("kernel"), val("free"));
			text(d, F_TINY, b, W / 2, 938, SOFT, 2, 255);
		}
		y = 972;
	} else y = 320;
	for (unsigned i = 0; i < sizeof lists / sizeof *lists; i++) {
		if (lists[i].page != page) continue;
		if (page != P_HOME) title(v, word(lists[i].title), lists[i].sub[0] ? word(lists[i].sub) : "", 1040);
		v->first = y;
		int rh = ROWH;
		for (int k = 0; k < 11 && lists[i].row[k].name; k++) {
			if (!allowed(lists[i].row[k].c)) continue;
			row(v, y, &lists[i].row[k]);
			y += rh;
		}
		if (page == P_HOME) {
			const char *o = val("owner");
			if (o[0] && o[0] != '-') { char b[256]; snprintf(b, sizeof b, ar ? "%2$s %1$s" : "%1$s %2$s", word("nx_found"), o); text(d, F_TINY, b, W / 2, y + 46, SOFT, 2, 255); y += 70; }
		}
		if (page <= P_TOOLS) v->pic.h = maxi(H, mini(h, y + TABH + 40));
		else v->pic.h = maxi(H, mini(h, y + 60));
		return;
	}
	if (page == P_FILES) {
		title(v, word("nx_m_files"), "", 1040);
		fitted(d, F_SMALL, joined(cwd), flip(M), 252, SOFT, ar, 1040);
		static const char *nm[4] = {"nx_f_tab", "u_int", "nx_f_sd", "nx_f_all"};
		for (int i = 0; i < 4; i++) {
			int on = !strcmp(cwd, place[i]), x = M + i * 262, X = ar ? W - x - 250 : x;
			rounded(d, X, 300, 250, 100, 50, on ? INK : CARD, 255, 0);
			text(d, F_SMALL, word(nm[i]), X + 125, 362, on ? DARK : INK, 2, 255);
			hit(v, X, 300, 250, 100, 50, A_PLACE, place[i]);
		}
		y = v->first = 440;
		if (strcmp(cwd, "/")) {
			picture(d, "i_back", flip(M + 34), y + 66, SOFT, 255);
			side(d, F_BODY, word("u_up"), 196, y + 80, SOFT, 800);
			hit(v, 24, y + 4, W - 48, 124, 30, A_FILE, "..");
			y += 132;
		}
		for (int i = 0; i < n_file; i++, y += 132) {
			File *f = &files[i];
			char b[32] = "";
			if (!f->dir) size_text(b, sizeof b, f->size);
			int z = strlen(f->name) > 4 && !strcasecmp(f->name + strlen(f->name) - 4, ".zip");
			picture(d, f->dir ? "i_files" : z ? "i_install" : "i_report", flip(M + 34), y + 66, f->dir ? 0xff9db4ff : z ? 0xff8fe3b0 : SOFT, 255);
			fitted(d, F_BODY, joined(f->name), flip(196), y + (b[0] ? 60 : 80), INK, ar, 900);
			if (b[0]) text(d, F_TINY, b, flip(196), y + 104, SOFT, ar, 255);
			rect(d, ar ? M : 196, y + 131, W - M - 196, 1, 0xffffffff, 20);
			hit(v, 24, y + 4, W - 48, 124, 30, A_FILE, f->name);
		}
		if (n_more) { char b[24]; snprintf(b, sizeof b, "+ %d", n_more); text(d, F_BODY, b, W / 2, y + 70, SOFT, 2, 255), y += 110; }
		if (!n_file) text(d, F_BODY, word("u_empty"), W / 2, y + 160, SOFT, 2, 255);
		if (there("is.clip")) { y = maxi(y + 40, 1500); big_button(v, y, word("nx_f_put"), INK, DARK, A_PASTE, ""); big_button(v, y + 164, word("nx_f_noput"), 0, INK, A_NOPASTE, ""); y += 320; }
		v->pic.h = maxi(H, mini(h, y + 60));
	} else if (page == P_ABOUT) {
		title(v, word("nx_about"), "", 1040);
		picture(d, "logo", W / 2, 560, 0, 255);
		char b[6][128]; const char *se = val("serial"); int bn = se[0] && se[0] != '-' ? 6 : 5;
		snprintf(b[5], 128, "%s", val("serial"));
		snprintf(b[4], 128, "NOXEN number  %s", val("number"));
		snprintf(b[0], 128, "Samsung Galaxy Tab A 10.1  SM-T585"), snprintf(b[1], 128, "NOXEN OS %s%s%s%s%s", val("ver"), bn == 6 ? "  (build " : "", bn == 6 ? val("build") : "", bn == 6 ? ")" : "", there("is.other") ? "  /  other build" : ""), snprintf(b[2], 128, "Linux %s", val("kernel")), snprintf(b[3], 128, "eyad-ayman.github.io/noxen-os");
		text(d, F_TITLE, own_name, W / 2, 880, INK, 2, 255);
		for (int i = 0; i < bn; i++) text(d, F_BODY, b[i], W / 2, 970 + i * (bn == 6 ? 58 : 70), SOFT, 2, 255);
		text(d, F_TINY, "Created by", W / 2, 1330, SOFT, 2, 255), text(d, F_STRONG, "Eyad Ayman", W / 2, 1390, INK, 2, 255);
		big_button(v, 1640, word("nx_lic"), 0, INK, GO(P_LIC));
	} else if (page == P_LIC) {
		title(v, word("nx_lic"), "", 1040);
		// the notices of everyone whose code is here stay whole in that file (GPLv3)
		static const char *t[] = {"NOXEN Recovery is free software under the", "GNU General Public License, version 3.", "You may use, study, share and change it.", "It comes with no warranty.", "", "Based on TWRP, by the", "TeamWin Recovery Project", "", "Every notice and every source:", "/twres/licences.txt", "gnu.org/licenses/gpl-3.0", "github.com/eyad-ayman/noxen-os"};
		for (int i = 0; i < 12; i++) text(d, F_BODY, t[i], M, 380 + i * 70, i == 5 || i == 6 ? INK : SOFT, 0, 255);
	} else if (page == P_SET) {
		title(v, word("nx_a_set"), "", 1040);
		side(d, F_STRONG, word("nx_s_light"), M, 370, INK, 900);
		slider(v, 420);
		hit(v, M, 420, W - 2 * M, 100, 0, A_BRIGHT, "");
		static char off[64];
		if (cfg_off) snprintf(off, sizeof off, ar ? "%2$s %1$d" : "%1$d %2$s", cfg_off / 60, word("u_min")); else snprintf(off, sizeof off, "%s", word("nx_s_never"));
		const struct { const char *i, *n, *h; int a; const char *g; } s[] = {{"i_info", "u_lang", word("u_lang2"), A_LANG, ""}, {"i_screen", "nx_s_off", off, A_TIMEOUT, ""}, {"i_reset", "nx_s_24", word(cfg_24 ? "nx_s_yes" : "nx_s_no"), A_H24, ""}, {"i_key", "nx_lock", word("nx_lock2"), GO(P_PINS)}};
		y = v->first = 580;
		for (int i = 0; i < 4; i++, y += ROWH) {
			Row r = {s[i].i, s[i].n, "nx_none", s[i].a, s[i].g, 0, 0};
			row(v, y, &r);
			side(d, F_SMALL, s[i].h, 196, y + 116, SOFT, 800);
			if (i == 2) {
				int x = ar ? M : W - M - 116;
				rect(d, x - 10, y + 20, 140, 110, BG, 255);
				rounded(d, x, y + 44, 116, 68, 34, cfg_24 ? 0xff5b84ff : 0xff2a2e3a, 255, 0);
				rounded(d, (cfg_24 != ar) ? x + 54 : x + 6, y + 50, 56, 56, 28, 0xffffffff, 255, 0);
			}
		}
	} else if (page == P_PIN || page == P_PINNEW) {
		text(d, F_TITLE, word(page == P_PIN ? "nx_l_enter" : "nx_l_set"), W / 2, 330, INK, 2, 255);
		text(d, F_SMALL, word("nx_l_four"), W / 2, 400, SOFT, 2, 255);
		static const char *k[12] = {"1", "2", "3", "4", "5", "6", "7", "8", "9", "<", "0", ">"};
		for (int i = 0; i < 12; i++) {
			int cx = W / 2 + (i % 3 - 1) * 270, cy = 760 + i / 3 * 250;
			if (i != 9) rounded(d, cx - 104, cy - 104, 208, 208, 104, i == 11 ? INK : CARD, 255, 0);
			text(d, i == 9 ? F_STRONG : F_TITLE, i == 9 ? "⌫" : i == 11 ? "✓" : k[i], W / 2 + (i % 3 - 1) * 270, cy + 24, i == 11 ? DARK : i == 9 ? SOFT : INK, 2, 255);
			hit(v, cx - 104, cy - 104, 208, 208, 104, A_KEY, k[i]);
		}
	} else if (page == P_SIDE) {
		title(v, word("nx_i_pc"), "", 1040);
		side(d, F_BODY, word("u_push1"), M, 380, MID, 1040);
		rounded(d, M, 430, W - 2 * M, 130, 30, CARD, 255, 0);
		text(d, F_MONO, "adb push NOXEN.zip /sdcard/install.zip", W / 2, 505, INK, 2, 255);
		text(d, F_STRONG, word("u_push2"), W / 2, 1240, INK, 2, 255);
		text(d, F_SMALL, word("u_push3"), W / 2, 1300, SOFT, 2, 255);
	} else if (page == P_USB) {
		static const char *w[3] = {"u_usb_get", "u_usb_put", "u_usb_sh"}, *c[3] = {"adb pull /sdcard/DCIM", "adb push FILE /sdcard/", "adb shell"};
		title(v, word("nx_m_usb"), word("u_usb1"), 1040);
		for (int i = 0; i < 3; i++) {
			int q = 390 + i * 270;
			side(d, F_STRONG, word(w[i]), M, q, INK, 1040);
			rounded(d, M, q + 40, W - 2 * M, 130, 30, CARD, 255, 0);
			text(d, F_MONO, c[i], W / 2, q + 115, INK, 2, 255);
		}
	} else if (page == P_TERM) {
		title(v, word("nx_m_term"), "", 1040);
		draw_term(v);
	}
}

// ---- commands by hand: a shell for each line, its own keys, nothing else
enum { TW = 60, TH = 21, KEYS = 1236 };
static char term[TH][TW + 1], cmd[400], term_dir[512] = "/";
static int term_col, term_fd = -1, term_pid, layer;
static void term_put(const char *s, int n) {
	static int esc;
	for (int i = 0; i < n; i++) {
		u8 c = s[i];
		if (esc) { if (esc == 1 ? c != '[' : c >= 64) esc = 0; else esc = 2; continue; }  // colours of programs
		if (c == 27) { esc = 1; continue; }
		if (c == '\r') { term_col = 0; continue; }
		if (c == '\t') c = ' ';
		if (c == '\n' || term_col == TW) { memmove(term[0], term[1], sizeof term - sizeof term[0]), memset(term[TH - 1], 0, TW + 1), term_col = 0; if (c == '\n') continue; }
		if (c < 32 || c > 126) c = '?';
		term[TH - 1][term_col++] = c;
	}
}
static const char *const keys[3][4] = {{"1234567890", "qwertyuiop", "asdfghjkl/", "zxcvbnm.-_"}, {"!@#$%^&*()", "QWERTYUIOP", "ASDFGHJKL|", "ZXCVBNM,:~"}, {"'\"`\\{}[]<>", "=+-*/%&|!?", "$#@^~_;:,.", "0123456789"}};
static void draw_term(View *v) {
	Pic d = v->pic;
	rounded(d, 40, 250, W - 80, KEYS - 270, 30, CARD, 255, 0);
	for (int i = 0; i < TH; i++) text(d, F_MONO, term[i], 70, 296 + i * 38, MID, 0, 255);
	char b[600]; int n = strlen(cmd), from_ = maxi(0, n - TW + 4);
	snprintf(b, sizeof b, term_pid ? "..." : "# %s_", cmd + from_);
	text(d, F_MONO, b, 70, 296 + TH * 38 + 20, INK, 0, 255);
	static char one[3][40][2];
	for (int r = 0; r < 4; r++) for (int i = 0; i < 10; i++) {
		char *k = one[layer][r * 10 + i]; k[0] = keys[layer][r][i];
		int x = 10 + i * 118, y = KEYS + r * 132;
		rounded(d, x + 5, y + 5, 108, 122, 22, CARD, 255, 0);
		text(d, F_MONO, k, x + 59, y + 76, INK, 2, 255);
		hit(v, x, y, 118, 132, 22, A_TYPE, k);
	}
	static const struct { int x, w; const char *s, *a; } last[5] = {{0, 2, "Aa #", "LAYER"}, {2, 4, "space", " "}, {6, 1, "<", "BACK"}, {7, 1, "^", "UP"}, {8, 2, "enter", "ENTER"}};
	for (int i = 0; i < 5; i++) {
		int x = 10 + last[i].x * 118, y = KEYS + 4 * 132, stop = i == 4 && term_pid;
		rounded(d, x + 5, y + 5, last[i].w * 118 - 10, 122, 22, i == 4 ? INK : CARD, 255, 0);
		text(d, F_MONO, stop ? "stop" : last[i].s, x + last[i].w * 59, y + 76, i == 4 ? DARK : INK, 2, 255);
		hit(v, x, y, last[i].w * 118, 132, 22, A_TYPE, last[i].a);
	}
}
static void term_end(void) {
	int st;
	if (!term_pid) return;
	kill(-term_pid, SIGKILL), kill(term_pid, SIGKILL), waitpid(term_pid, &st, 0);
	close(term_fd), term_fd = -1, term_pid = 0;
}
static void term_run(void) {
	int p[2]; char b[480];
	snprintf(b, sizeof b, "%s# %s\n", term_col ? "\n" : "", cmd), term_put(b, strlen(b));
	if (!strcmp(cmd, "clear")) { memset(term, 0, sizeof term), term_col = 0; return; }
	if (!cmd[0] || pipe(p)) return;
	if (!(term_pid = fork())) {
		setsid();
		int nul = open("/dev/null", O_RDONLY);
		dup2(nul, 0), dup2(p[1], 1), dup2(p[1], 2), close(p[0]);
		setenv("NXC", cmd, 1);
		if (chdir(term_dir)) {}
		execl("/sbin/sh", "sh", "-c", "eval \"$NXC\"; r=$?; pwd > /tmp/nx/term.dir; exit $r", (char *)NULL);
		_exit(127);
	}
	close(p[1]), term_fd = p[0], fcntl(term_fd, F_SETFL, O_NONBLOCK);
}
static int term_tick(void) {  // 1: there is something new
	char b[2048]; int st, new = 0, r;
	if (!term_pid) return 0;
	for (int i = 0; i < 16 && (r = read(term_fd, b, sizeof b)) > 0; i++) term_put(b, r), new = 1;
	if (waitpid(term_pid, &st, WNOHANG) == term_pid) {
		while ((r = read(term_fd, b, sizeof b)) > 0) term_put(b, r);
		close(term_fd), term_fd = -1, term_pid = 0, new = 1;
		if (slurp("/tmp/nx/term.dir", b, sizeof b) > 0) b[strcspn(b, "\n")] = 0, snprintf(term_dir, sizeof term_dir, "%.500s", b);
	}
	return new;
}
static void typed(const char *k) {
	static char before[400];
	int n = strlen(cmd);
	if (!strcmp(k, "LAYER")) layer = (layer + 1) % 3;
	else if (term_pid) { if (!strcmp(k, "ENTER")) term_end(), term_put("stopped\n", 8); }
	else if (!strcmp(k, "BACK")) { if (n) cmd[n - 1] = 0; }
	else if (!strcmp(k, "UP")) strcpy(cmd, before);
	else if (!strcmp(k, "ENTER")) { if (n) strcpy(before, cmd); term_run(), cmd[0] = 0; }
	else if (n < 390) cmd[n] = k[0], cmd[n + 1] = 0;
	draw(&push_, P_TERM);
}

// ---- work: a job of /sbin/nx, or an installer
enum { LINES = 400 };
typedef struct { char s[400]; double at; } Line;
static Line line[LINES];
static int job_look;  // it only reads: it can be left at any time
static int n_line, job_pid, job_fd = -1, job_zip, job_done, job_ok, job_todo;
static float job_part = -1, job_seen, prog_from, prog_span, prog_secs;
static double job_t0, job_t1, prog_t;
static char job_title[256], job_buf[4096];
static int job_len;
static float log_at;
static void add_line(const char *s) {
	if (n_line == LINES) memmove(line, line + 1, (--n_line) * sizeof(Line)), log_at -= 1;
	snprintf(line[n_line].s, sizeof line->s, "%s", s);
	line[n_line++].at = T;
}
static void said(char *s) {
	int n = strlen(s);
	while (n && (s[n - 1] == '\r' || s[n - 1] == ' ')) s[--n] = 0;
	if (job_zip) {
		if (!strncmp(s, "ui_print", 8)) {  // alone it ends the line before it; twice it is an empty one
			static int ended;
			if (s[8] && s[9]) add_line(s + 9), ended = 0;
			else if (ended++ && n_line) add_line("");
		}
		else if (!strncmp(s, "progress ", 9)) { char *e; if (prog_t) prog_from += prog_span; prog_span = strtof(s + 9, &e), prog_secs = strtof(e, NULL), prog_t = T; if (prog_from + prog_span > 1) prog_from = 0; }
		else if (!strncmp(s, "set_progress ", 13)) job_part = prog_from + prog_span * strtof(s + 13, NULL);
		return;
	}
	while (*s == ' ') s++;
	if (!*s) return;
	char *p = strchr(s, '%');
	if (p && (strstr(s, "■") || strstr(s, "□") || p - s < 5)) { while (p > s && p[-1] >= '0' && p[-1] <= '9') p--; job_part = atoi(p) / 100.f; return; }
	add_line(s);
}
static int shell(const char *s) {
	pid_t p = fork();
	if (!p) { execl("/sbin/sh", "sh", "-c", s, (char *)NULL); _exit(127); }
	int r = -1; waitpid(p, &r, 0);
	return r;
}
// ---- the seal at the end of a ZIP: "NOXENSIG", then the RSA signature of all
// bytes before the ZIP's comment. The key is the one of the system's packages
int SHA256_Init(void *), SHA256_Update(void *, const void *, size_t), SHA256_Final(u8 *, void *);
void *d2i_RSA_PUBKEY(void **, const u8 **, long);
int RSA_verify(int, const u8 *, size_t, const u8 *, size_t, void *);
static int sealed(const char *path) {  // the length of the signature, 0 when there is none
	u8 b[560]; struct stat s;
	int f = open(path, O_RDONLY), n = 0;
	if (f < 0) return 0;
	if (!fstat(f, &s) && s.st_size > (off_t)sizeof b && pread(f, b, sizeof b, s.st_size - sizeof b) == sizeof b)
		for (int k = 256; k <= 512; k += 128) if (!memcmp(b + sizeof b - k - 8, "NOXENSIG", 8) && le2(b + sizeof b - k - 10) == k + 8) n = k;
	close(f);
	return n;
}
static int sealed_whole(const char *path) {  // 1: every byte is as it was made
	int n = sealed(path), f = open(path, O_RDONLY), k = open("/sbin/nxd/noxen.der", O_RDONLY);
	static u8 b[1 << 20], key[2048], sig[512], sum[32]; static u32 c[64];
	const u8 *q = key; struct stat s;
	if (!n || f < 0 || k < 0 || fstat(f, &s)) return 0;
	void *r = d2i_RSA_PUBKEY(NULL, &q, read(k, key, sizeof key));
	long long left = s.st_size - n - 10;
	SHA256_Init(c);
	while (left > 0) { ssize_t g = read(f, b, left < (long long)sizeof b ? left : (long long)sizeof b); if (g <= 0) return 0; SHA256_Update(c, b, g), left -= g; }
	SHA256_Final(sum, c);
	int ok = pread(f, sig, n, s.st_size - n) == n && r && RSA_verify(672, sum, 32, sig, n, r) == 1;
	close(f), close(k);
	return ok;
}
static void stop_job(void) {
	int st;
	if (job_fd < 0) return;
	kill(-job_pid, SIGKILL), kill(job_pid, SIGKILL), waitpid(job_pid, &st, 0);
	close(job_fd), job_fd = -1, job_todo = 0;
}
static void start_job(const char *what, const char *name, int zip) {
	int p[2];
	n_line = 0, log_at = 0, job_part = -1, job_seen = 0, job_done = 0, job_zip = zip, job_len = 0, prog_from = prog_span = prog_secs = 0, prog_t = 0;
	job_t0 = T;
	snprintf(job_title, sizeof job_title, "%s", word(name));
	if (pipe(p)) return;
	if (!(job_pid = fork())) {
		int nul = open("/dev/null", O_RDWR);
		setsid();
		setenv("NX_LANG", ar ? "ar" : "en", 1);
		if (nul >= 0) dup2(nul, 0);
		if (zip) {
			int log = open("/tmp/recovery.log", O_WRONLY | O_CREAT | O_APPEND, 0644);
			dup2(log >= 0 ? log : nul, 1), dup2(log >= 0 ? log : nul, 2);
			char b[1400], fd[12];
			mkdir("/tmp/nxzip", 0700);
			setenv("NXF", file_path, 1);
			if (sealed(file_path) > 0) {
				if (write(p[1], "ui_print Checking the seal...\nprogress 0.05 25\n", 47) < 0) {}
				if (sealed_whole(file_path) != 1) {
					if (write(p[1], "ui_print This file is damaged, or was changed\nui_print Nothing was written\n", 75) < 0) {}
					_exit(1);
				}
			}
			if (shell("rm -f /tmp/nxzip/update-binary; /sbin/unzip -p \"$NXF\" META-INF/com/google/android/update-binary > /tmp/nxzip/update-binary && [ -s /tmp/nxzip/update-binary ] && chmod 755 /tmp/nxzip/update-binary")) {
				if (write(p[1], "ui_print This is not a file to install\n", 40) < 0) {}
				_exit(1);
			}
			snprintf(fd, sizeof fd, "%d", p[1]), snprintf(b, sizeof b, "%s", file_path);
			execl("/tmp/nxzip/update-binary", "update-binary", "3", fd, b, (char *)NULL);
			if (write(p[1], "ui_print Its installer does not run here\n", 41) < 0) {}
			_exit(127);
		}
		close(p[0]), dup2(p[1], 1), dup2(p[1], 2);
		if (p[1] > 2) close(p[1]);
		// the arguments are ours and hold no quotes; a file goes through nx's own note
		char b[64], *a[5] = {"/sbin/nx", 0}; int n = 1;
		snprintf(b, sizeof b, "%s", what);
		for (char *s = strtok(b, " "); s && n < 4; s = strtok(NULL, " ")) a[n++] = s;
		if (!strcmp(what, "file-put")) a[n++] = cwd;
		a[n] = NULL;
		execv(a[0], a);
		_exit(127);
	}
	close(p[1]), job_fd = p[0];
	fcntl(job_fd, F_SETFL, O_NONBLOCK);
}
static int calm(const char *a, const char *b, const char *c) {  // short things, waited for, but never for long
	pid_t p = fork();
	if (!p) { setsid(); execl("/sbin/nx", "/sbin/nx", a, b, c, (char *)NULL); _exit(127); }
	int r = -1;
	for (int i = 0; waitpid(p, &r, WNOHANG) != p; i++) {
		if (i == 800) { kill(-p, SIGKILL), kill(p, SIGKILL), waitpid(p, &r, 0); return -1; }
		usleep(10000);
	}
	return WIFEXITED(r) ? WEXITSTATUS(r) : -1;
}

// ---- moving between pages
enum { MV_NONE, MV_PUSH, MV_POP, MV_FADE, MV_DRAG };
static int move;
static double move_t;
static float drag_x;
static Hit *pressed; static View *pressed_in; static double press_t, release_t;
static int down;
static double enter_t = -10; static View *enter_v;
static int sheet_kind;  // 0 none, 1 question, 2 what to do with a file, 3 where to
static double sheet_t; static int sheet_out; static float sheet_drag;
static char ask_job[64]; static const char *ask_name; static int ask_danger;
static int top_page(void) { return depth ? stack[depth - 1] : tab_page[(int)(tab_to + .5f)]; }
static View *top_view(void) { return depth ? &push_ : &tab[(int)(tab_to + .5f)]; }

static void put_view(Pic d, View *v, int x) {
	int s = (int)v->scroll, a = maxi(0, x), b = mini(W, x + W);
	if (a >= b) return;
	double e = enter_v == v ? T - enter_t : 9;
	for (int y = 0; y < H; y++) {
		int q = y + s;
		u32 *o = d.p + y * W + a;
		if (e < 1.0 && q >= v->first && v->first) {  // the rows come up one after the other
			int k = (q - v->first) / ROWH; if (k > 11) k = 11;
			float t = out5((e - k * .035f) / .5f);
			q += (int)((1 - t) * 90);
			if (t < .999f) {
				int al = t * 256;
				if (q < 0 || q >= v->pic.h) { for (int i = 0; i < b - a; i++) o[i] = BG; continue; }
				const u32 *r = v->pic.p + q * W + a - x;
				for (int i = 0; i < b - a; i++) o[i] = blend(BG, r[i], al);
				continue;
			}
		}
		if (q < 0 || q >= v->pic.h) for (int i = 0; i < b - a; i++) o[i] = BG;
		else memcpy(o, v->pic.p + q * W + a - x, (b - a) * 4);
	}
	if (v->page == P_HOME && x > -W && x < W) {
		// the light over the first page never rests
		static Pic band; if (!band.p) band.p = malloc(W * HH * 4), band.h = HH;
		static double drawn = -9;
		int still = !move && !down && tab_at == tab_to && !sheet_kind && !v->vel;
		int hot = there("is.loop") ? 1 : ready && there("is.nosystem") ? 2 : 0;
		if (still || T - drawn > .5) drawn = T, horizon(band, 0, hot == 1 ? AMBER : hot == 2 ? EMBER : ICE, .5f - .55f * cosf(T * .55f), ready ? 1 : 1.25f);
		for (int y = 0; y < HH; y++) {
			int Y = 390 + y - s;
			if (Y < 0 || Y >= H || Y + s < 0) continue;
			u32 *o = d.p + Y * W;
			const u32 *r = band.p + y * W - x, *under = Y + s < v->pic.h ? v->pic.p + (Y + s) * W - x : NULL;
			for (int i = a; i < b; i++) if (under && (under[i] & 0xffffff) == (BG & 0xffffff)) o[i] = r[i];
		}
	}
}

static int battery(void) { char b[8]; return slurp("/sys/class/power_supply/battery/capacity", b, sizeof b) > 0 ? atoi(b) : -1; }
static int charging(void) { char b[16]; return slurp("/sys/class/power_supply/battery/status", b, sizeof b) > 0 && b[0] == 'C'; }
static void status_line(Pic d) {
	static int bat = -2, chg; static double at = -99; static char hour[16];
	if (T - at > 5) {
		at = T, bat = battery(), chg = charging();
		time_t t = time(NULL); struct tm m; localtime_r(&t, &m);
		strftime(hour, sizeof hour, cfg_24 ? "%H:%M" : "%I:%M", &m);
	}
	rect(d, 0, 0, W, TOP, BG, 235);
	text(d, F_NUM, hour, M, 66, SOFT, 0, 255);
	if (bat < 0) return;
	char b[8]; snprintf(b, sizeof b, "%d%%", bat);
	rounded(d, W - M - 58, 39, 54, 30, 9, SOFT, 255, 2.5f), rounded(d, W - M - 2, 48, 5, 12, 2, SOFT, 255, 0);
	rounded(d, W - M - 53, 44, maxi(6, 44 * bat / 100), 20, 5, chg ? GOOD : bat < 15 ? BAD : SOFT, 255, 0);
	text(d, F_NUM, b, W - M - 74, 66, SOFT, 1, 255);
}
static void tab_bar(Pic d) {
	rect(d, 0, H - TABH, W, TABH, BG, 255), rect(d, 0, H - TABH, W, 1, 0xffffffff, 28);
	float at = tab_at + .5f; if (ar) at = 4 - at;
	rounded(d, at * 300 - 60, H - TABH - 2, 120, 6, 3, INK, 255, 0);
	for (int i = 0; i < 4; i++) {
		float n = 1 - clampf(fabsf(tab_at - i), 0, 1);
		text(d, F_SMALL, word(tab_word[i]), (ar ? 3 - i : i) * 300 + 150, H - TABH / 2 + 12, blend(SOFT, INK, n * 256), 2, 255);
	}
}

static void put_run(Pic d) {
	for (int i = 0; i < W * H; i++) d.p[i] = BG;
	float up = job_done ? out5((T - job_t1) / .7f) : 0;
	u32 c = !job_done ? ICE : job_ok ? MINT : EMBER;
	fitted(d, F_TITLE, job_title, flip(M), 190, INK, ar, 1040);
	side(d, F_SMALL, word(!job_done ? (job_look ? "nx_busy2" : "nx_busy") : job_look ? "nx_looked" : job_ok ? "nx_good" : "nx_bad"), M, 252, !job_done || job_look ? SOFT : job_ok ? GOOD : BAD, 1040);
	horizon(d, 270, c, job_done ? .5f : .5f - .6f * cosf((T - job_t0) * 1.3f), job_done ? 1.35f - .35f * up : 1);
	if (job_done) {
		float a = clampf((T - job_t1 - .15) / .25, 0, 1), b = clampf((T - job_t1 - .4) / .35, 0, 1), s = spring(clampf((T - job_t1) / .8, 0, 1)), x = W / 2, y = 390;
		u32 k = job_ok ? GOOD : BAD;
		rounded(d, x - 70 * s, y - 70 * s, 140 * s, 140 * s, 70 * s, k, 255, 6);
		if (job_ok) { if (a > 0) stroke(d, x - 30, y + 2, x - 30 + 22 * a, y + 2 + 22 * a, 10, k, 255); if (b > 0) stroke(d, x - 8, y + 24, x - 8 + 42 * b, y + 24 - 46 * b, 10, k, 255); }
		else { if (a > 0) stroke(d, x - 24, y - 24, x - 24 + 48 * a, y - 24 + 48 * a, 10, k, 255); if (b > 0) stroke(d, x + 24, y - 24, x + 24 - 48 * b, y - 24 + 48 * b, 10, k, 255); }
	} else {
		char b[16];
		float p = job_part;
		if (job_zip && prog_t) p = fmaxf(p, prog_from + prog_span * (prog_secs > 0 ? clampf((T - prog_t) / prog_secs, 0, 1) : 0));
		if (p >= 0) {
			job_seen += (clampf(p, 0, 1) - job_seen) * .08f;
			snprintf(b, sizeof b, "%d%%", (int)(job_seen * 100 + .5f));
			text(d, F_HUGE, b, W / 2, 430, INK, 2, 255);
		} else for (int i = 0; i < 3; i++) {
			float k = .5f + .5f * sinf(T * 5 - i * .9f), r = 9 + 5 * k;
			rounded(d, W / 2 + (i - 1) * 50 - r, 400 - r, 2 * r, 2 * r, r, INK, 90 + 165 * k, 0);
		}
	}
	// what it says: the newest line in the light, the older ones above it
	int f = job_zip ? F_MONO : F_BODY, lh = job_zip ? 38 : 76, y0 = 700, y1 = job_done ? H - (int)(400 * up) - 20 : H - (job_zip ? 110 : 60);
	int fits = (y1 - y0) / lh;
	float want = maxi(0, n_line - fits);
	log_at += (want - log_at) * .18f;
	for (int i = maxi(0, (int)log_at - 1); i < n_line; i++) {
		float y = y0 + (i - log_at) * lh + lh * .7f, in = out3((T - line[i].at) / .35);
		if (y < y0 - 4 || y > y1) continue;
		int a = 255 * in * clampf((y - y0) / 60, 0, 1);
		if (i < (int)log_at + 1 && want == 0) a = 255 * in;
		char *s = line[i].s; u32 col = job_zip || i == n_line - 1 ? INK : MID;
		int arabic = strstr(s, "\xef\xba") || strstr(s, "\xef\xbb");
		if (strstr(s, "✓")) col = GOOD; else if (strstr(s, "✕") || s[0] == '!') col = BAD;
		if (f == F_BODY && width(f, s) > 1040) f = F_SMALL;
		text(d, f, s, job_zip ? (W - 50 * 17) / 2 - 20 : arabic ? W - M : M, (int)(y + (1 - in) * 26), col, arabic && !job_zip, a);
		if (!job_zip) f = F_BODY;
	}
	if (job_zip && !job_done) {
		rounded(d, M, H - 66, W - 2 * M, 12, 6, 0xffffffff, 30, 0);
		if (job_seen > 0) rounded(d, M, H - 66, maxi(12, (W - 2 * M) * job_seen), 12, 6, INK, 255, 0);
	}
	if (!job_done) {
		push_.n = 0;
		if (job_look) picture(d, ar ? "go" : "og", flip(36), 172, SOFT, 255), hit(&push_, ar ? W - 420 : 0, 100, 420, 180, 0, A_BACK, "");
	}
	if (job_done) {
		static View b; b.pic = d, b.n = 0;
		int y = H - (int)(400 * up);
		rect(d, 0, y - 20, W, H, BG, 255);
		if (job_look && job_ok) big_button(&b, y, word("nx_again"), INK, DARK, A_BACK, ""), b.hit[b.n++] = (Hit){0};
		else {
			big_button(&b, y, word(job_ok ? "nx_start" : "nx_fix"), INK, DARK, job_ok ? A_START : A_FIX, "");
			big_button(&b, y + 170, word("nx_again"), 0, INK, A_BACK, "");
		}
		push_.n = 2, push_.hit[0] = b.hit[0], push_.hit[1] = b.hit[1], push_.scroll = 0;
		push_.hit[0].y = H - 400, push_.hit[1].y = H - 230;
	}
}

static int color_i; static u8 cell[60];
static double pin_shake_t = -9;
static void put_page(Pic d) {  // everything under a sheet, at rest
	if (!depth) {
		for (int i = 0; i < 4; i++) { float o = (i - tab_at) * (ar ? -1 : 1); if (fabsf(o) < 1) put_view(d, &tab[i], (int)roundf(o * W)); }
		status_line(d), tab_bar(d);
		return;
	}
	int p = stack[depth - 1];
	if (p == P_RUN) { put_run(d); status_line(d); return; }
	if (p == P_COLOR) {
		static const u32 c[6] = {0xffff0000, 0xff00ff00, 0xff0000ff, 0xffffffff, 0xff000000, 0xff808080};
		rect(d, 0, 0, W, H, c[color_i], 255);
		if (!color_i) text(d, F_BODY, word("nx_x_hint"), W / 2, 960, 0xffffffff, 2, 255);
		return;
	}
	if (p == P_TOUCH) {
		rect(d, 0, 0, W, H, BG, 255);
		for (int i = 0; i < 54; i++) rounded(d, i % 6 * 200 + 4, i / 6 * 200 + 4, 192, 192, 24, cell[i] ? INK : 0xff15171f, 255, 0);
		text(d, F_BODY, word("nx_x_end"), W / 2, 1875, SOFT, 2, 255);
		return;
	}
	put_view(d, &push_, 0);
	if (p == P_PIN || p == P_PINNEW) {
		int n = strlen(pin);
		float s = T - pin_shake_t < .5 ? sinf((T - pin_shake_t) * 45) * 26 * (1 - (T - pin_shake_t) * 2) : 0;
		// a new one is shown: a slip would lock its owner out
		if (p == P_PINNEW && n) text(d, F_TITLE, pin, W / 2 + s, 540, INK, 2, 255);
		else for (int i = 0; i < maxi(4, n); i++) { float x = W / 2 + (i - (maxi(4, n) - 1) / 2.f) * 56 + s; if (i < n) rounded(d, x - 14, 500, 28, 28, 14, T - pin_shake_t < .5 ? BAD : INK, 255, 0); else rounded(d, x - 12, 502, 24, 24, 12, SOFT, 255, 2.5f); }
	}
	if (p == P_SIDE) horizon(d, 720, ICE, .5f - .6f * cosf(T * 1.1f), 1);
	status_line(d);
}

static void draw_sheet(void) {
	View *v = &sheet;
	if (!v->pic.p) v->pic.p = malloc((size_t)W * 1500 * 4), v->pic.h = 1500;
	v->n = 0, v->scroll = 0;
	Pic d = v->pic;
	for (int i = 0; i < W * 1500; i++) d.p[i] = 0xff10131b;
	rounded(d, W / 2 - 50, 24, 100, 8, 4, 0xffffffff, 60, 0);
	int y;
	const char *base_ = strrchr(file_path, '/'); base_ = base_ ? base_ + 1 : file_path;
	if (sheet_kind == 1) {
		char k[64];
		const char *n = ask_name, *a = !strncmp(ask_job, "bring", 5) ? "nx_b" : !strcmp(ask_job, "guard-off") ? "nx_g_off" : !strcmp(ask_job, "zip") ? "nx_z" : !strncmp(ask_job, "img-", 4) ? "u_w" : n;
		if (!strcmp(ask_job, "guard-off")) n = "nx_g_off";
		side(d, F_TITLE, word(n), M, 140, INK, 1040);
		y = 210;
		if (!strcmp(ask_job, "zip") || !strncmp(ask_job, "img-", 4) || !strcmp(ask_job, "file-rm")) { fitted(d, F_BODY, joined(base_), flip(M), y + 10, INK, ar, 1040); y += 74; }
		if (!strcmp(ask_job, "zip")) { int ok = sealed(file_path) > 0; picture(d, ok ? "i_safe" : "i_info", flip(M + 28), y - 6, ok ? GOOD : 0xffffc98a, 255); side(d, F_SMALL, word(ok ? "u_signed" : "u_unsigned"), M + 80, y + 6, ok ? GOOD : 0xffffc98a, 900); y += 74; }
		snprintf(k, sizeof k, "%s_a", a), side(d, F_BODY, word(k), M, y, MID, 1040);
		snprintf(k, sizeof k, "%s_b", a), side(d, F_BODY, word(k), M, y + 62, MID, 1040);
		y += 140;
		big_button(v, y, word("nx_do_it"), ask_danger ? 0xffe03c34 : INK, ask_danger ? 0xffffffff : DARK, A_RUN, "");
		big_button(v, y + 164, word("nx_no"), 0, INK, A_CLOSE, "");
		v->h = y + 164 + 144 + 70;
	} else {
		static const Row z = {"i_install", "nx_z_go", "nx_z_go2", A_FDO, "zip"}, im = {"i_chip", "nx_w_go", "nx_w_go2", A_WRITE, ""}, rd = {"i_eye", "nx_f_read", "nx_f_read2", A_FDO, "file-read"},
			rest[] = {{"i_snap", "nx_f_copy", "nx_f_copy2", A_FDO, "copy"}, {"i_back", "nx_f_move", "nx_f_move2", A_FDO, "move"}, {"i_health", "nx_f_sum", "nx_f_sum2", A_FDO, "file-sum"}, {"i_erase", "nx_f_rm", "nx_f_rm2", A_FDO, "file-rm", 0, 1}},
			where[] = {{"i_chip", "u_toboot", "nx_none", A_PART, "img-boot", 0, 1}, {"i_reset", "u_torec", "nx_none", A_PART, "img-recovery", 0, 1}};
		fitted(d, F_STRONG, joined(base_), flip(M), 120, INK, ar, 1040);
		y = 170;
		if (sheet_kind == 2) {
			row(v, y, there("is.fzip") ? &z : there("is.fimg") ? &im : &rd), y += ROWH;
			for (int i = 0; i < 4; i++, y += ROWH) row(v, y, &rest[i]);
		} else for (int i = 0; i < 2; i++, y += ROWH) row(v, y, &where[i]);
		v->h = y + 60;
	}
}

static void darker(u32 *p, int n, int k) { for (int i = 0; i < n; i++) p[i] = 0xff000000u | (((p[i] & 0xff00ff) * k >> 8) & 0xff00ff) | (((p[i] & 0xff00) * k >> 8) & 0xff00); }

static void press_light(Pic d, View *v, int x, int y) {
	if (!pressed || pressed_in != v || !pressed->r) return;
	float a = release_t ? 1 - clampf((T - release_t) / .3, 0, 1) : clampf((T - press_t) / .12, 0, 1);
	if (a <= 0) { if (release_t) pressed = NULL; return; }
	float g = 1 - .012f * a;
	int px = pressed->x + x, py = pressed->y - (int)v->scroll + y;
	rounded(d, px + pressed->w * (1 - g) / 2, py + pressed->h * (1 - g) / 2, pressed->w * g, pressed->h * g, pressed->r, 0xffffffff, 26 * a, 0);
}

static int frame(void) {  // 1: something still moves
	int busy = 0;
	if (move == MV_PUSH || move == MV_POP || move == MV_DRAG) {
		float t = move == MV_DRAG ? clampf(drag_x / W, 0, 1) : out5((T - move_t) / .42);
		if (move == MV_POP) t = drag_x / W + (1 - drag_x / W) * t;
		int dir = ar ? -1 : 1, back = move != MV_PUSH;
		float a = back ? -.28f * (1 - t) : -.28f * t, b = back ? t : 1 - t;  // the page under, the page over
		Pic under = back ? to : from, over = back ? from : to;
		int xa = roundf(a * W) * dir, xb = roundf(b * W) * dir, dim = 256 - 130 * (1 - b);
		for (int y = 0; y < H; y++) {
			u32 *o = scr.p + y * W;
			int l = maxi(0, xb), r = mini(W, xb + W);  // where the upper one is
			int ua = dir > 0 ? 0 : r, ub = dir > 0 ? l : W;
			for (int i = ua; i < ub; i++) { int q = i - xa; o[i] = q >= 0 && q < W ? under.p[y * W + q] : BG; }
			darker(o + ua, ub - ua, dim);
			if (r > l) memcpy(o + l, over.p + y * W + l - xb, (r - l) * 4);
		}
		// a soft shadow at its edge
		int e = dir > 0 ? xb : xb + W;
		for (int i = 1; i < 40; i++) { int q = dir > 0 ? e - i : e + i - 1, k = 256 - 90 * (40 - i) / 40; if (q >= 0 && q < W) for (int y = 0; y < H; y++) darker(scr.p + y * W + q, 1, k); }
		if (move != MV_DRAG && T - move_t >= .42) move = MV_NONE;
		return 1;
	}
	put_page(scr);
	if (move == MV_FADE) {
		float t = out3((T - move_t) / .35);
		int k = t * 256;
		for (int i = 0; i < W * H; i++) scr.p[i] = blend(from.p[i], scr.p[i], k);
		if (t >= 1) move = MV_NONE;
		busy = 1;
	}
	if (!sheet_kind) press_light(scr, depth ? &push_ : &tab[(int)(tab_to + .5f)], 0, 0);
	if (sheet_kind) {
		float t = sheet_out ? 1 - out3((T - sheet_t) / .26) : out5((T - sheet_t) / .45);
		int y = H - (int)(sheet.h * t) + (int)sheet_drag;
		if (sheet_out && t <= 0) { sheet_kind = 0; sheet_drag = 0; return 1; }
		darker(scr.p, W * H, 256 - (int)(150 * t * clampf(1 - sheet_drag / sheet.h, 0, 1)));
		for (int j = maxi(0, y); j < H; j++) {
			int q = j - y;
			int in = q < 48 ? 48 - (int)sqrtf(48 * 48 - (48 - q) * (48 - q)) : 0;
			if (q < 1500) memcpy(scr.p + j * W + in, sheet.pic.p + q * W + in, (W - 2 * in) * 4);
		}
		press_light(scr, &sheet, 0, y);
		if (T - sheet_t < .5) busy = 1;
	}
	if (pressed) busy = 1;
	if (T - enter_t < 1.1) busy = 1;
	if (T - pin_shake_t < .6) busy = 1;
	return busy;
}

static int swap;  // the screen wants red first
static void present(void) {
	u8 *o = gr_draw->data;
	for (int y = 0; y < H && y < gr_draw->height; y++, o += gr_draw->row_bytes) {
		const u32 *s = scr.p + y * W;
		if (!swap) memcpy(o, s, W * 4);
		else { u32 *q = (u32 *)o; for (int x = 0; x < W; x++) q[x] = (s[x] & 0xff00ff00) | (s[x] >> 16 & 255) | (s[x] & 255) << 16; }
	}
	gr_flip();
}

// ---- the opening: the light draws the N, passes over the edge of the world,
// and the N flies to its place on the first page while that page comes up
#define OPENING 2.3f
static const u8 *logo_px; static int logo_w, logo_h;
static void logo_at(Pic d, float cx, float cy, float scale, float drawn, float shine, int alpha) {
	int w = logo_w * scale, h = logo_h * scale, x0 = cx - w / 2.f, y0 = cy - h / 2.f;
	for (int j = maxi(0, -y0); j < h && y0 + j < d.h; j++) for (int i = maxi(0, -x0); i < w && x0 + i < W; i++) {
		float sx = i / scale, sy = j / scale;
		int ix = sx, iy = sy, fx_ = (sx - ix) * 256, fy_ = (sy - iy) * 256;
		if (ix >= logo_w - 1 || iy >= logo_h - 1) continue;
		const u8 *p = logo_px + (iy * logo_w + ix) * 4, *q = p + logo_w * 4;
		int v[4];
		for (int k = 0; k < 4; k++) v[k] = ((p[k] * (256 - fx_) + p[4 + k] * fx_) * (256 - fy_) + (q[k] * (256 - fx_) + q[4 + k] * fx_) * fy_) >> 16;
		if (!v[3]) continue;
		// the light goes a little aslant, bright where it is now
		float u = (sx + sy * .35f) / (logo_w + logo_h * .35f), on = clampf((drawn - u) / .07f, 0, 1), g = (u - shine) / .10f, l = expf(-g * g);
		int al = by255(v[3], alpha) * on;
		if (al <= 0) continue;
		int r = v[2] + (255 - v[2]) * l, gr = v[1] + (255 - v[1]) * l, b = v[0] + (255 - v[0]) * l;
		u32 *o = d.p + (y0 + j) * W + x0 + i;
		*o = blend(*o, r << 16 | gr << 8 | b, al + (al >> 7));
	}
}
// a soft round light, added to what is there
static void glow(Pic d, float cx, float cy, float r, u32 c, float power) {
	int R = c >> 16 & 255, G = c >> 8 & 255, B = c & 255;
	for (int j = maxi(0, cy - r); j < mini(d.h, cy + r); j++) for (int i = maxi(0, cx - r); i < mini(W, cx + r); i++) {
		float e = ((i - cx) * (i - cx) + (j - cy) * (j - cy)) / (r * r);
		if (e >= 1) continue;
		int k = (1 - e) * (1 - e) * power * 256;
		u32 *o = d.p + j * W + i;
		int r2 = (*o >> 16 & 255) + (R * k >> 8), g2 = (*o >> 8 & 255) + (G * k >> 8), b2 = (*o & 255) + (B * k >> 8);
		*o = 0xff000000u | mini(255, r2) << 16 | mini(255, g2) << 8 | mini(255, b2);
	}
}
static void opening(float t) {
	if (!logo_px) for (int k = 0; k < n_pic; k++) if (!strcmp((const char *)pics + k * 32, "logo")) logo_px = A + le(pics + k * 32 + 24), logo_w = le2(pics + k * 32 + 16), logo_h = le2(pics + k * 32 + 18);
	float s = clampf((t - .15f) / .85f, 0, 1), go = clampf((t - 1.55f) / .7f, 0, 1), f = go * go * (3 - 2 * go);
	s = s * s * (3 - 2 * s);
	float page = clampf((t - 1.7f) / .55f, 0, 1), pulse = expf(-(t - 1.15f) * (t - 1.15f) / .035f);
	for (int i = 0; i < W * H; i++) scr.p[i] = BG;
	// the world comes up, the light runs along its edge and flares when the N stands
	horizon(scr, 860 + (1 - out5(t / 1.2f)) * 220, ICE, s < 1 ? -.1f + s * 1.0f : .9f - .4f * out3((t - 1) / .6f), clampf(t / .4f, 0, 1) * (1 + pulse * .8f));
	int home = !depth;
	float x = home ? mix(W / 2.f, flip(M + 44), f) : W / 2.f, y = home ? mix(760, 170, f) : 760 - 60 * f, z = home ? mix(1, 90.f / logo_w, f) : 1;
	z *= mix(.94f, 1, out3(t / 1.1f)) * (1 + .03f * pulse);
	if (s < 1 && t > .15f) glow(scr, W / 2.f + (s - .5f) * logo_w * 1.1f, 760, 190, ICE, .55f * sinf(s * 3.1416f));
	glow(scr, W / 2.f, 760, 330, ICE, .30f * pulse);
	if (page > 0) { put_page(to); int k = page * 256; for (int i = 0; i < W * H; i++) scr.p[i] = blend(scr.p[i], to.p[i], k); }
	logo_at(scr, x, y, z, s * 1.15f, t < 1.2f ? s * 1.05f : -1 + (t - 1.2f) * 3, home ? 255 * (1 - clampf((go - .9f) / .1f, 0, 1)) : 255 * (1 - page));
}

// ---- going places
static void open_page(int p, float scroll) {
	if (p == P_FILES) read_folder();
	push_.scroll = scroll, push_.vel = 0;
	if (p < P_RUN) draw(&push_, p);
	else push_.n = 0, push_.page = p, push_.pic.h = H;
}
static void redraw_all(void) { for (int i = 0; i < 4; i++) { float s = tab[i].scroll; draw(&tab[i], tab_page[i]); tab[i].scroll = clampf(s, 0, tab[i].pic.h - H); } if (depth && stack[depth - 1] < P_RUN) { float s = push_.scroll; draw(&push_, stack[depth - 1]); push_.scroll = s; } }
static void push(int p) {
	if (depth == 15) return;
	pressed = NULL;
	put_page(from);
	if (depth) kept[depth - 1] = push_.scroll;
	stack[depth++] = p;
	open_page(p, 0);
	put_page(to);
	move = MV_PUSH, move_t = now_s(), drag_x = 0;
}
static float under_scroll;  // where the page that leaves was, should it stay
static void under_ready(void) {  // the page before this one, drawn whole into 'to'
	put_page(from), under_scroll = push_.scroll;
	depth--;
	if (depth) open_page(stack[depth - 1], kept[depth - 1]);
	put_page(to);
}
static void pop(void) {
	if (!depth || stack[depth - 1] == P_PIN) return;
	if (stack[depth - 1] == P_RUN && !job_done) { if (!job_look) return; stop_job(); }
	pressed = NULL;
	under_ready();
	move = MV_POP, move_t = now_s(), drag_x = 0;
}
static void close_sheet(void) { if (sheet_kind && !sheet_out) sheet_out = 1, sheet_t = now_s(), pressed = NULL; }
static void open_sheet(int k) { sheet_kind = k, sheet_out = 0, sheet_drag = 0, sheet_t = now_s(), pressed = NULL; draw_sheet(); }
static void fade(void) { put_page(from); move = MV_FADE, move_t = now_s(); }
static void run_page(const char *what, const char *name, int zip) {
	job_look = !strncmp(what, "messages", 8) || !strcmp(what, "health") || !strcmp(what, "memory") || !strcmp(what, "changed") || !strcmp(what, "file-sum") || !strcmp(what, "file-read");
	put_page(from);
	if (sheet_kind) memcpy(from.p, scr.p, W * H * 4);
	sheet_kind = 0, pressed = NULL;
	if (!depth || stack[depth - 1] != P_RUN) { if (depth) kept[depth - 1] = push_.scroll; stack[depth++] = P_RUN; }
	open_page(P_RUN, 0);
	start_job(what, name, zip);
	move = MV_FADE, move_t = now_s();
}
// the system asked for a ZIP to be installed: only one with a whole seal goes
// by itself. Its words are kept for the system's Settings
static int asked_zip(void) {
	char p[sizeof file_path]; int f = open("/tmp/nx/todo.zip", O_RDONLY);
	if (f < 0) return 0;
	ssize_t n = read(f, p, sizeof p - 1); close(f);
	if (n <= 0) return 0;
	p[n] = 0, strcpy(file_path, p);
	calm("asked", NULL, NULL);
	if (sealed(file_path) <= 0) {  // the user is asked, as for any other file
		calm("kind", file_path, NULL), strcpy(ask_job, "zip"), ask_name = "nx_z_go", ask_danger = 1, open_sheet(1);
		return 1;
	}
	job_todo = 1, run_page("", "nx_z_now", 1);
	return 1;
}
static void leave_to(const char *how) {
	for (int i = 0; i <= 12; i++) { put_page(scr); darker(scr.p, W * H, 256 - i * 21); present(); usleep(12000); }
	sync();
	pid_t p = fork();
	if (!p) { execl("/sbin/setprop", "setprop", "sys.powerctl", how, (char *)NULL); _exit(1); }
	waitpid(p, NULL, 0);
	sleep(4);
	if (!(p = fork())) {
		const char *a = strchr(how, ',');
		if (!strncmp(how, "shutdown", 8)) execl("/sbin/reboot", "reboot", "-p", (char *)NULL);
		else execl("/sbin/reboot", "reboot", a ? a + 1 : (char *)NULL, (char *)NULL);
		_exit(1);
	}
	sleep(20);
	_exit(1);
}

static int first_again;  // the lock was opened: what the system asked for may begin
static void do_act(Hit h) {
	switch (h.act) {
	case A_GO: {
		int p = (int)(intptr_t)h.arg;
		if (p == P_COLOR) color_i = 0;
		if (p == P_TOUCH) memset(cell, 0, sizeof cell);
		if (p == P_PINNEW) pin[0] = 0;
		if (p == P_FILES && !depth) snprintf(cwd, sizeof cwd, "%s", access(place[0], R_OK) ? place[1] : place[0]);
		push(p);
		break; }
	case A_ASK: snprintf(ask_job, sizeof ask_job, "%s", h.arg), ask_name = h.name, ask_danger = h.danger, open_sheet(1); break;
	case A_LOOK: run_page(h.arg, h.name, 0); break;
	case A_START: leave_to("reboot"); break;
	case A_OFF: leave_to(h.arg); break;
	case A_TYPE: typed(h.arg); break;
	case A_LAMP: { static int lit; const char *l = lamp_file(); if (l) spill(l, (lit = !lit) ? "1" : "0"); break; }
	case A_LANG: ar = !ar, strcpy(cfg_lang, ar ? "ar" : "en"), write_cfg(), ar = !ar, put_page(from), ar = !ar, redraw_all(), move = MV_FADE, move_t = now_s(); break;
	case A_PLACE: snprintf(cwd, sizeof cwd, "%s", h.arg); if (!strcmp(cwd, "/external_sd")) calm("card", NULL, NULL); fade(); open_page(P_FILES, 0); enter_v = &push_, enter_t = now_s(); break;
	case A_FILE: {
		char p[1280]; struct stat s;
		if (!strcmp(h.arg, "..")) { char *e = strrchr(cwd, '/'); if (e == cwd) e[1] = 0; else if (e) *e = 0; fade(), open_page(P_FILES, 0); break; }
		snprintf(p, sizeof p, "%s/%s", strcmp(cwd, "/") ? cwd : "", h.arg);
		if (stat(p, &s)) break;
		if (S_ISDIR(s.st_mode)) { if (strlen(p) < sizeof cwd) strcpy(cwd, p); fade(), open_page(P_FILES, 0), enter_v = &push_, enter_t = now_s(); break; }
		snprintf(file_path, sizeof file_path, "%s", p), calm("kind", file_path, NULL), open_sheet(2);
		break; }
	case A_WRITE: open_sheet(3); break;
	case A_PART: snprintf(ask_job, sizeof ask_job, "%s", h.arg), ask_name = "nx_w_go", ask_danger = 1, open_sheet(1); break;
	case A_FDO:
		if (!strcmp(h.arg, "copy") || !strcmp(h.arg, "move")) { calm("file-mark", h.arg, NULL); close_sheet(); float s = push_.scroll; draw(&push_, P_FILES), push_.scroll = clampf(s, 0, push_.pic.h - H); }
		else if (!strcmp(h.arg, "zip")) { strcpy(ask_job, "zip"), ask_name = "nx_z_go", ask_danger = 0, open_sheet(1); }
		else if (!strcmp(h.arg, "file-rm")) strcpy(ask_job, "file-rm"), ask_name = "nx_f_rm", ask_danger = 1, open_sheet(1);
		else run_page(h.arg, h.name, 0);
		break;
	case A_RUN: if (!strcmp(ask_job, "zip")) run_page("", "nx_z_now", 1); else run_page(ask_job, ask_name, 0); break;
	case A_FIX: strcpy(ask_job, "fix"), ask_name = "nx_fix", ask_danger = 0, open_sheet(1); break;
	case A_CLOSE: close_sheet(); break;
	case A_BACK: pop(); break;
	case A_PASTE: run_page("file-put", "nx_f_put", 0); break;
	case A_NOPASTE: unlink("/tmp/nx/is.clip"), open_page(P_FILES, push_.scroll); push_.scroll = clampf(push_.scroll, 0, push_.pic.h - H); break;
	case A_TIMEOUT: cfg_off = cfg_off == 60 ? 120 : cfg_off == 120 ? 300 : cfg_off == 300 ? 0 : 60, write_cfg(), draw(&push_, P_SET); break;
	case A_H24: cfg_24 = !cfg_24, write_cfg(), draw(&push_, P_SET); break;
	case A_KEY: {
		int n = strlen(pin);
		if (h.arg[0] == '<') { if (n) pin[n - 1] = 0; }
		else if (h.arg[0] != '>') { if (n < 16) pin[n] = h.arg[0], pin[n + 1] = 0; }
		else if (stack[depth - 1] == P_PIN) {
			calm("pin-try", pin, NULL); pin[0] = 0;
			if (there("is.unlocked")) { spill("/tmp/nx/open", "1"); put_page(from); depth = 0, move = MV_FADE, move_t = now_s(), enter_v = &tab[0], enter_t = now_s(); pid_t p = fork(); if (!p) { execl("/sbin/setprop", "setprop", "sys.usb.config", "adb", (char *)NULL); _exit(1); } waitpid(p, NULL, 0); }
			else pin_shake_t = now_s();
			first_again = there("is.unlocked");
		} else if (n >= 4) { char b[40]; snprintf(b, sizeof b, "pin-set %s", pin); pin[0] = 0; depth--; run_page(b, "nx_l_set", 0); }
		else pin_shake_t = now_s();
		break; }
	}
}

// ---- fingers and keys
static int axis, sx, sy, lx, ly, fx, fy, taken; static double lt; static float vx, vy, s0, tab0;
static View *hold; static int hold_y;
static double last_touch;
static void set_bright(int x) { int p = (x - M) * 100 / (W - 2 * M); if (ar) p = 100 - p; p = maxi(5, mini(100, p)); if (p != cfg_bright) { cfg_bright = p, light(p); slider(&push_, 420); } }

static int drag_back;  // a dragged page that was let go too early goes over again
static void settle(void) {
	if (drag_back) { drag_back = 0, depth++; open_page(stack[depth - 1], under_scroll); }
	if (move != MV_NONE) { move = MV_NONE; put_page(scr); }
	enter_t = -10;
}

static void finger_down(int x, int y) {
	down = 1, axis = 0, taken = 0, sx = lx = x, sy = ly = y, lt = T, vx = vy = 0, hold = NULL;
	// a finger is faster than a sliding page: the page is there at once, the tap counts
	settle();
	View *v = sheet_kind ? &sheet : top_view();
	int oy = sheet_kind ? H - sheet.h : 0;
	if (sheet_kind && y < oy) { close_sheet(); taken = 1; return; }
	if (!sheet_kind && !depth && y >= H - TABH) { int i = x / 300; if (ar) i = 3 - i; tab_to = i; taken = 1; return; }
	if (depth && !sheet_kind && top_page() == P_COLOR) { if (++color_i > 5) color_i = 5, pop(); taken = 1; return; }
	if (depth && !sheet_kind && top_page() == P_TOUCH) { if (y > 1810) { pop(); taken = 1; } return; }
	int still = fabsf(v->vel) < 60;
	hold = v, hold_y = oy, s0 = v->scroll, tab0 = tab_at, v->vel = 0;
	if (y < TOP && !sheet_kind) return;
	if (still) for (int i = 0; i < v->n; i++) {
		Hit *h = &v->hit[i]; int Y = y - oy + (int)v->scroll;
		if (x >= h->x && x < h->x + h->w && Y >= h->y && Y < h->y + h->h) { pressed = h, pressed_in = v, press_t = T, release_t = 0; if (h->act == A_BRIGHT) axis = 3, set_bright(x); break; }
	}
}
static void finger_move(int x, int y) {
	if (!down || taken) return;
	double dt = T - lt; if (dt > .002) { vx = mix(vx, (x - lx) / dt, .5f), vy = mix(vy, (y - ly) / dt, .5f); lt = T, lx = x, ly = y; }
	if (depth && !sheet_kind && top_page() == P_TOUCH) { int i = y / 200 * 6 + x / 200; if (i >= 0 && i < 54) cell[i] = 1; return; }
	if (!hold) return;
	if (!axis && abs(x - sx) + abs(y - sy) > 36) {
		axis = abs(x - sx) > abs(y - sy) ? 1 : 2, sx = x, sy = y, s0 = hold->scroll;
		if (pressed && !release_t) release_t = T;
		int back = ar ? x < W && vx < 0 : vx > 0;
		if (axis == 1 && depth && !sheet_kind) {
			if (back && stack[depth - 1] != P_PIN && (stack[depth - 1] != P_RUN || job_done || job_look)) { under_ready(); move = MV_DRAG, drag_x = 0; }
			else taken = 1;
		}
	}
	if (axis == 3) set_bright(x);
	else if (axis == 1 && move == MV_DRAG) drag_x = maxi(0, (x - sx) * (ar ? -1 : 1));
	else if (axis == 1 && !depth && !sheet_kind) { float t = tab0 - (x - sx) * (ar ? -1.f : 1.f) / W; tab_at = t < 0 ? t * .3f : t > 3 ? 3 + (t - 3) * .3f : t; tab_to = (int)(clampf(tab_at, 0, 3) + .5f); }
	else if (axis == 2 && sheet_kind) sheet_drag = maxi(0, y - sy);
	else if (axis == 2) { float s = s0 - (y - sy), m = hold->pic.h - H; hold->scroll = s < 0 ? s * .4f : s > m ? m + (s - m) * .4f : s; }
}
static void finger_up(void) {
	if (!down) return;
	down = 0;
	if (taken) return;
	if (move == MV_DRAG) {
		float v = vx * (ar ? -1 : 1);
		if (drag_x > W * .35f || v > 900) stop_job(), move = MV_POP, move_t = now_s();
		else drag_back = 1;
		return;
	}
	if (axis == 3) { write_cfg(); pressed = NULL; return; }
	if (axis == 1 && !depth) { float v = vx * (ar ? -1 : 1); if (v < -700) tab_to = ceilf(tab_at); else if (v > 700) tab_to = floorf(tab_at); tab_to = clampf(tab_to, 0, 3); return; }
	if (axis == 2) { if (sheet_kind) { if (sheet_drag > 160 || vy > 1200) close_sheet(); } else if (hold) hold->vel = T - lt < .08 ? -vy : 0; return; }
	if (!axis && pressed && !release_t && !sheet_out) { Hit h = *pressed; release_t = T; do_act(h); }
}

static void motion(float dt) {  // what goes on moving by itself
	if (!(down && axis == 1 && !depth)) { tab_at += (tab_to - tab_at) * (1 - expf(-dt * 15)); if (fabsf(tab_to - tab_at) < .0015f) tab_at = tab_to; }
	if (sheet_kind && !down && !sheet_out && sheet_drag > 0) { sheet_drag *= expf(-dt * 16); if (sheet_drag < 1) sheet_drag = 0; }
	if (drag_back) { drag_x *= expf(-dt * 16); if (drag_x < 3) settle(); }
	View *all[] = {&tab[0], &tab[1], &tab[2], &tab[3], &push_};
	for (int i = 0; i < 5; i++) {
		View *v = all[i]; float m = v->pic.h - H;
		if (down && hold == v && axis == 2) continue;
		if (v->vel) { v->scroll += v->vel * dt; v->vel *= expf(-dt * ((v->scroll < 0 || v->scroll > m) ? 14 : 2.1f)); if (fabsf(v->vel) < 12) v->vel = 0; }
		if (v->scroll < 0) { v->scroll *= expf(-dt * 13); if (v->scroll > -.8f) v->scroll = 0; }
		if (v->scroll > m) { v->scroll = m + (v->scroll - m) * expf(-dt * 13); if (v->scroll - m < .8f) v->scroll = m; }
	}
}
static int moving(void) {
	View *v = top_view();
	return down || drag_back || tab_at != tab_to || (depth ? push_.vel != 0 || v->scroll < 0 || v->scroll > v->pic.h - H : v->vel != 0 || v->scroll < 0 || v->scroll > v->pic.h - H) || (sheet_kind && sheet_drag > 0);
}

static int in[16], n_in, tx = 1199, ty = 1919;
static void find_input(void) {
	for (int i = 0; i < 16 && n_in < 16; i++) {
		char p[40]; snprintf(p, sizeof p, "/dev/input/event%d", i);
		int f = open(p, O_RDONLY | O_NONBLOCK);
		if (f < 0) continue;
		unsigned long k[KEY_MAX / 64 + 1] = {0}, a[ABS_MAX / 64 + 1] = {0};
		ioctl(f, EVIOCGBIT(EV_KEY, sizeof k), k), ioctl(f, EVIOCGBIT(EV_ABS, sizeof a), a);
#define HAS(m, c) (m[(c) / 64] >> ((c) % 64) & 1)
		if (HAS(a, ABS_MT_POSITION_X)) {
			struct input_absinfo q;
			if (!ioctl(f, EVIOCGABS(ABS_MT_POSITION_X), &q) && q.maximum > 0) tx = q.maximum;
			if (!ioctl(f, EVIOCGABS(ABS_MT_POSITION_Y), &q) && q.maximum > 0) ty = q.maximum;
		} else if (!HAS(k, KEY_POWER) && !HAS(k, KEY_HOMEPAGE) && !HAS(k, KEY_BACK) && !HAS(k, KEY_VOLUMEUP)) { close(f); continue; }
		in[n_in++] = f;
	}
}
static void set_dark(int on) { if (dark == on) return; dark = on; light(on ? 0 : cfg_bright); if (!on) enter_v = top_view(), enter_t = now_s(); }
static void events(void) {
	static int slot, touch = -1, up = 1, woke, nx_, ny_;
	struct input_event e[64];
	for (int i = 0; i < n_in; i++) for (ssize_t n; (n = read(in[i], e, sizeof e)) >= (ssize_t)sizeof *e;) for (int j = 0; j < n / (int)sizeof *e; j++) {
		int t = e[j].type, c = e[j].code, v = e[j].value;
		if (t == EV_ABS) {
			if (c == ABS_MT_SLOT) slot = v;
			else if (slot) continue;
			else if (c == ABS_MT_TRACKING_ID) touch = v;
			else if (c == ABS_MT_POSITION_X) nx_ = v * (W - 1) / tx;
			else if (c == ABS_MT_POSITION_Y) ny_ = v * (H - 1) / ty;
		} else if (t == EV_SYN && c == SYN_REPORT) {
			if (touch >= 0) {
				last_touch = T;
				if (dark) { set_dark(0), woke = 1; continue; }
				if (woke) continue;
				fx = nx_, fy = ny_;
				if (up) up = 0, finger_down(fx, fy); else finger_move(fx, fy);
			} else { woke = 0; if (!up) up = 1, finger_up(); }
		} else if (t == EV_KEY) {
			last_touch = T;
			// held for some seconds: the plain interface, should this one be unreadable
			if (c == KEY_VOLUMEUP) { static double since; if (v == 1) since = T; else if (T - since > 4 && job_fd < 0) _exit(4); }
			if (c == KEY_POWER && v == 1) set_dark(!dark);
			else if (dark) { if ((c == KEY_HOMEPAGE) && v == 1) set_dark(0); }
			else if (v == 1) {
				settle();
				if (c == KEY_BACK) { if (sheet_kind) close_sheet(); else if (depth) pop(); else tab_to = 0; }
				else if (c == KEY_HOMEPAGE) { if (sheet_kind) close_sheet(); else if (depth && !(stack[depth - 1] == P_RUN && !job_done && !job_look) && stack[depth - 1] != P_PIN) { stop_job(); depth = 1; pop(); } tab_to = 0; }
				else if (c == KEY_VOLUMEDOWN || c == KEY_VOLUMEUP) { View *w = top_view(); w->vel = c == KEY_VOLUMEDOWN ? 1600 : -1600; if (c == KEY_VOLUMEUP && w->scroll <= 0) w->vel = 0; if (c == KEY_VOLUMEDOWN && w->scroll >= w->pic.h - H) w->vel = 0; }
			}
		}
	}
}

static void job_tick(void) {
	if (job_fd < 0) return;
	for (ssize_t r; (r = read(job_fd, job_buf + job_len, sizeof job_buf - 1 - job_len)) > 0;) {
		job_len += r, job_buf[job_len] = 0;
		char *s = job_buf, *e;
		while ((e = strchr(s, '\n'))) { *e = 0; said(s); s = e + 1; }
		job_len -= s - job_buf;
		memmove(job_buf, s, job_len + 1);
		if (job_len >= (int)sizeof job_buf - 1) job_len = 0;
	}
	int st;
	if (!job_done && waitpid(job_pid, &st, WNOHANG) == job_pid) {
		if (job_len) { job_buf[job_len] = 0; said(job_buf); job_len = 0; }
		close(job_fd), job_fd = -1;
		job_done = 1, job_ok = WIFEXITED(st) && !WEXITSTATUS(st), job_t1 = T;
		if (job_todo && job_zip) {
			FILE *o = fopen("/tmp/nxzip/said", "w");
			for (int i = 0; o && i < n_line; i++) fprintf(o, "%s\n", line[i].s);
			if (o) fclose(o);
			calm("asked-done", job_ok ? "ok" : "failed", NULL);
		}
		if (job_todo && job_ok) leave_to("reboot");
		job_todo = 0;
		if (!job_look) unlink("/tmp/nx/live.ok"), ready = 0;  // read again below
		set_dark(0);
	}
}

static int look_pid, look_n; static double look_t;
static void look_again(void) {
	if (look_pid || T < look_t) return;
	if (look_n == 4) { ready = 1; redraw_all(); return; }  // it cannot be read: the page is there all the same
	look_n++, look_t = T + 60;
	if ((look_pid = fork())) return;
	setsid();
	int n = open("/dev/null", O_RDWR); dup2(n, 1), dup2(n, 2);
	execl("/sbin/nx", "/sbin/nx", "status", (char *)NULL);
	_exit(1);
}

int main(int argc, char **argv) {
	if (argc == 3 && !strcmp(argv[1], "--seal")) { int r = !sealed(argv[2]) ? 2 : sealed_whole(argv[2]) != 1; puts(r == 2 ? "no seal" : r ? "changed" : "whole"); return r; }
	signal(SIGPIPE, SIG_IGN);
	if (!load_art("/sbin/nxd/ui.bin")) return 2;
	scr.p = malloc(W * H * 4), from.p = malloc(W * H * 4), to.p = malloc(W * H * 4), scr.h = from.h = to.h = H;
	if (gr_init() || !gr_draw || !gr_draw->data || gr_draw->width != W || gr_draw->height != H) return 3;
	// the library knows the order of the colours on this screen: ask it for red
	_Z9gr_noclipv(), _Z8gr_colorhhhh(255, 0, 0, 255), _Z7gr_filliiii(0, 0, 8, 8);
	swap = gr_draw->data[0] > 128;
	find_input();
	make_horizon();
	T = now_s();
	if (there("live.ok")) ready = 1;
	{ char v[32]; if (slurp("/sbin/nxd/version", v, sizeof v) > 0) { v[strcspn(v, "\n")] = 0; snprintf(own_name, sizeof own_name, "NOXEN Recovery %s", v); } }
	read_values(), read_cfg(), light(cfg_bright);
	redraw_all();
	double t0 = T, last = T, second = T;
	last_touch = T;
	int first = 1, idle = 0;
	// known before the system is read: nothing can be touched without the PIN
	struct stat ps;
	if (!stat("/data/noxen-recovery/pin", &ps) && ps.st_size && !there("open") && !there("is.unlocked")) stack[depth++] = P_PIN, open_page(P_PIN, 0);
	if (!ready) look_again();
	for (;;) {
		struct pollfd p[18]; int n = 0;
		for (int i = 0; i < n_in; i++) p[n++] = (struct pollfd){in[i], POLLIN, 0};
		if (job_fd >= 0) p[n++] = (struct pollfd){job_fd, POLLIN, 0};
		// the home light needs few frames, a finger needs all of them
		int rest = dark ? 1000 : idle ? (!depth && tab_at < 1 && !sheet_kind ? 40 : 500) : 0;
		if (depth && !dark && (stack[depth - 1] == P_RUN || stack[depth - 1] == P_SIDE || (stack[depth - 1] == P_TERM && term_pid))) rest = 16;
		poll(p, n, rest);
		T = now_s();
		float dt = clampf(T - last, .001f, .05f);
		last = T;
		events(), job_tick(), motion(dt);
		if (term_tick() && depth && stack[depth - 1] == P_TERM && move == MV_NONE) draw(&push_, P_TERM), idle = 0;
		if (look_pid && T > look_t) kill(-look_pid, SIGKILL), kill(look_pid, SIGKILL);
		if (look_pid && waitpid(look_pid, NULL, WNOHANG) == look_pid) {
			look_pid = 0, look_t = T + 2;
			if (there("live.ok")) {
				look_n = 0, look_t = 0;
				int was = ar;
				ready = 1, read_values(), read_cfg(), light(dark ? 0 : cfg_bright);
				put_page(from), move = move ? move : MV_FADE, move_t = move == MV_FADE ? T : move_t;
				redraw_all();
				(void)was;
			}
		}
		if (!ready && !look_pid && job_fd < 0) look_again();
		if (first_again) first_again = 0, first = 1;
		if (ready && first && T - t0 > OPENING) {
			first = 0;
			if (there("is.todo") && !(depth && stack[0] == P_PIN) && asked_zip()) {}
			else if (there("is.todo") && !(depth && stack[0] == P_PIN)) job_todo = 1, run_page("todo", "nx_auto", 0);
			else if (!depth) enter_v = &tab[0], enter_t = T;
		}
		static int told;
		if (!told && T - t0 > OPENING) told = 1, spill("/tmp/nx/ui.fails", "0");
		if (T - second > 1) {
			second = T;
			if (cfg_off && T - last_touch > cfg_off && job_fd < 0) set_dark(1);
			if (depth && stack[depth - 1] == P_SIDE && !sheet_kind) {  // all of it came when it stops growing
				static long long was; static int same; struct stat s;
				if (!stat("/sdcard/install.zip", &s) && s.st_size > 1000) {
					last_touch = T;
					if (s.st_size == was) same++; else same = 0, was = s.st_size;
					if (same == 3) strcpy(file_path, "/sdcard/install.zip"), calm("kind", file_path, NULL), strcpy(ask_job, "zip"), ask_name = "nx_z_go", ask_danger = 0, open_sheet(1);
				}
			}
		}
		if (dark) continue;
		if (T - t0 < OPENING) { opening(T - t0); present(), idle = 0; continue; }
		idle = !frame() && !moving();
		present();
		double left = .0155 - (now_s() - T);
		if (left > 0 && !idle) usleep(left * 1e6);
	}
}
