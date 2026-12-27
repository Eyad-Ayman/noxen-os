/* NOXEN OS: charging with the tablet off.
 *
 * Plugged in while off, the bootloader starts the kernel in its charge mode
 * (androidboot.mode=charger in the device tree's bootargs). The rest of the
 * system then never starts: this program alone shows the charge.
 *
 * The N is the battery. Light rises from the horizon of the start picture
 * and fills it like a liquid; the first picture is the same as the
 * bootloader's own (lpm.jpg), so the two look like one.
 *
 *  - dark after 12 s; a press of power or two taps show it again
 *  - power held 1.5 s: the tablet starts
 *  - unplugged for 5 s: the tablet turns off
 *
 * One small file, no libraries but libc, under 40 MB while shown.
 * --picture OUT.ppm LEVEL TIME_MS   one picture (LEVEL -1: the bootloader's)
 * --bench                           time of a frame, nothing on the screen */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/fb.h>
#include <linux/input.h>
#include <math.h>
#include <poll.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/reboot.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define W 1200
#define H 1920
#define MARK 360            /* size of the N */
#define MARK_Y 690          /* its centre */
#define PAD 120             /* its glow reaches this far */
#define NX ((W - MARK) / 2 - PAD)
#define NY (MARK_Y - MARK / 2 - PAD)
#define NS (MARK + 2 * PAD)
#define HORIZON 1560
#define SHOWN_MS 12000
#define HOLD_MS 1500
#define UNPLUGGED_MS 5000
#define MOTES 34

typedef struct { int r, g, b; } Rgb;
typedef struct { int cap, online, full, temp, ma; long now, design; int paused; } Batt;

static uint32_t *base_, *out, *back;     /* static layer with text, frame, static layer without */
static uint8_t *cover, *glow, *rim;      /* the N: its shape, light around it, bright edge */
static uint8_t noise[64 * 64];
static float n_top, n_bot;

static float clampf(float v, float a, float b) { return v < a ? a : v > b ? b : v; }
static float smooth(float t) { t = clampf(t, 0, 1); return t * t * (3 - 2 * t); }
static float ease_out(float t) { t = 1 - clampf(t, 0, 1); return 1 - t * t * t; }
static int u8(float v) { return v < 0 ? 0 : v > 255 ? 255 : (int)v; }
static uint32_t px(int r, int g, int b) { return 0xff000000u | r << 16 | g << 8 | b; }
static uint32_t rnd_state = 0x4e4f5845;
static uint32_t rnd(void) { uint32_t x = rnd_state; x ^= x << 13; x ^= x >> 17; x ^= x << 5; return rnd_state = x; }
static float rndf(void) { return (rnd() >> 8) / 16777216.f; }

static long ms(void) {
	struct timespec t;
	clock_gettime(CLOCK_MONOTONIC, &t);
	return t.tv_sec * 1000L + t.tv_nsec / 1000000;
}

/* ---- letters ---- */

static const uint8_t letters[] = {
#include "offcharge-letters.inc"
};
enum { BIG, PERCENT, TEXT, SMALL };

static int rd16(const uint8_t *p) { return p[0] | p[1] << 8; }

/* one letter of a size: its record, or NULL */
static const uint8_t *letter(int size, int ch, int *h, int *up) {
	const uint8_t *p = letters, *end = letters + sizeof letters;
	for (int s = 0; p < end; s++) {
		int n = rd16(p + 6);
		*h = rd16(p + 4), *up = rd16(p + 8);
		p += 12;
		for (int i = 0; i < n; i++) {
			if (s == size && rd16(p) == ch) return p;
			p += 8 + rd16(p + 6) * *h;
		}
		if (s == size) return NULL;
	}
	return NULL;
}

static float text_width(int size, const char *s) {
	float w = 0;
	int h, up;
	for (; *s; s++) {
		const uint8_t *g = letter(size, (uint8_t)*s, &h, &up);
		if (g) w += rd16(g + 2) / 64.f;
	}
	return w;
}

/* on the base line y, into the static layer */
static void text(int size, const char *s, float x, int y, Rgb c, float a) {
	int h, up;
	for (; *s; s++) {
		const uint8_t *g = letter(size, (uint8_t)*s, &h, &up);
		if (!g) continue;
		int w = rd16(g + 6), x0 = (int)(x + .5f) + (int16_t)rd16(g + 4), y0 = y - up;
		for (int j = 0; j < h; j++) {
			for (int i = 0; i < w; i++) {
				int m = (int)(g[8 + j * w + i] * a);
				if (!m || x0 + i < 0 || x0 + i >= W || y0 + j < 0 || y0 + j >= H) continue;
				uint32_t *q = base_ + (y0 + j) * W + x0 + i, b = *q;
				int r = b >> 16 & 255, gg = b >> 8 & 255, bb = b & 255;
				*q = px(r + (c.r - r) * m / 255, gg + (c.g - gg) * m / 255, bb + (c.b - bb) * m / 255);
			}
		}
		x += rd16(g + 2) / 64.f;
	}
}

/* ---- shapes ---- */

static float seg(float x, float y, float ax, float ay, float bx, float by) {
	float vx = bx - ax, vy = by - ay, l = vx * vx + vy * vy;
	float t = l > 0 ? clampf(((x - ax) * vx + (y - ay) * vy) / l, 0, 1) : 0;
	return hypotf(x - ax - t * vx, y - ay - t * vy);
}

/* the NOXEN mark: "M25 92 L25 36 C25 25 38 21 46 30 L82 91 C90 103 104 98 104 85 L104 36", 15 wide */
static void make_mark(void) {
	static const float c1[8] = {25, 36, 25, 25, 38, 21, 46, 30}, c2[8] = {82, 91, 90, 103, 104, 98, 104, 85};
	float p[64][2];
	int n = 0;
	p[n][0] = 25, p[n++][1] = 92;
	for (int k = 0; k < 2; k++) {
		const float *c = k ? c2 : c1;
		for (int i = 0; i <= 20; i++) {
			float t = i / 20.f, u = 1 - t, a = u * u * u, b = 3 * u * u * t, d = 3 * u * t * t, e = t * t * t;
			p[n][0] = a * c[0] + b * c[2] + d * c[4] + e * c[6];
			p[n++][1] = a * c[1] + b * c[3] + d * c[5] + e * c[7];
		}
	}
	p[n][0] = 104, p[n++][1] = 36;
	float k = MARK / 128.f, r = 7.5f * k, q[64][4];
	n_top = 1e9, n_bot = 0;
	for (int i = 0; i < n; i++) {
		p[i][0] = p[i][0] * k + PAD, p[i][1] = p[i][1] * k + PAD;
		n_top = fminf(n_top, p[i][1] - r), n_bot = fmaxf(n_bot, p[i][1] + r);
	}
	for (int i = 0; i + 1 < n; i++) {
		float vx = p[i + 1][0] - p[i][0], vy = p[i + 1][1] - p[i][1], l = vx * vx + vy * vy;
		q[i][0] = vx, q[i][1] = vy, q[i][2] = l > 0 ? 1 / l : 0;
	}
	for (int y = 0; y < NS; y++) {
		static float row[NS];
		for (int x = 0; x < NS; x++) row[x] = 1e9;
		/* line by line of the letter: the compiler does four points at once */
		for (int i = 0; i + 1 < n; i++) {
			float ay = y + .5f - p[i][1], ax = .5f - p[i][0], vx = q[i][0], vy = q[i][1], l = q[i][2];
			for (int x = 0; x < NS; x++) {
				float dx = x + ax, t = (dx * vx + ay * vy) * l;
				t = t < 0 ? 0 : t > 1 ? 1 : t;
				float ex = dx - t * vx, ey = ay - t * vy, d = ex * ex + ey * ey;
				row[x] = d < row[x] ? d : row[x];
			}
		}
		for (int x = 0; x < NS; x++) {
			float d = sqrtf(row[x]) - r;
			int at = y * NS + x;
			cover[at] = u8(clampf(.5f - d, 0, 1) * 255);
			/* ends at nothing where the square ends */
			float edge = fminf(fminf(x, NS - 1 - x), fminf(y, NS - 1 - y));
			if (d > PAD) { cover[at] = glow[at] = rim[at] = 0; continue; }
			glow[at] = d > 0 ? u8((expf(-d / 34) * .62f + expf(-d / 8) * .38f) * smooth(edge / 50) * 255) : 255;
			float e = (d + 2.2f) / 1.7f;
			rim[at] = fabsf(e) > 4 ? 0 : u8(expf(-e * e) * 255);
		}
	}
}

/* a bolt with round corners, centre and height */
static void bolt(float cx, float cy, float h, Rgb c, float a) {
	static const float v[6][2] = {{.10f, -.50f}, {-.30f, .08f}, {-.02f, .08f}, {-.10f, .50f}, {.30f, -.10f}, {.02f, -.10f}};
	float r = h * .035f;
	for (int y = (int)(cy - h * .6f); y < cy + h * .6f; y++) {
		for (int x = (int)(cx - h * .4f); x < cx + h * .4f; x++) {
			float px_ = x + .5f - cx, py = y + .5f - cy, d = 1e9;
			int in = 0;
			for (int i = 0, j = 5; i < 6; j = i++) {
				float ax = v[i][0] * h, ay = v[i][1] * h, bx = v[j][0] * h, by = v[j][1] * h;
				d = fminf(d, seg(px_, py, ax, ay, bx, by));
				if ((ay > py) != (by > py) && px_ < (bx - ax) * (py - ay) / (by - ay) + ax) in = !in;
			}
			float m = clampf(.5f - ((in ? -d : d) - r), 0, 1) * a;
			if (m <= 0 || x < 0 || x >= W || y < 0 || y >= H) continue;
			uint32_t *q = base_ + y * W + x, b = *q;
			int R = b >> 16 & 255, G = b >> 8 & 255, B = b & 255;
			*q = px(R + (int)((c.r - R) * m), G + (int)((c.g - G) * m), B + (int)((c.b - B) * m));
		}
	}
}

/* ---- colours: amber when nearly empty, indigo to cyan, silver when full ---- */

typedef struct { Rgb low, high, light; } Look;

static Look look(int cap, int full) {
	if (full) return (Look){{120, 190, 235}, {238, 246, 255}, {120, 190, 255}};
	if (cap >= 0 && cap < 15) return (Look){{214, 48, 74}, {255, 158, 84}, {255, 96, 70}};
	return (Look){{88, 80, 236}, {48, 214, 240}, {96, 120, 255}};
}

/* the night, the halo and the horizon: brighter the more is in the battery.
 * Lines y0 to y1; a new level is drawn a few lines a frame, so that the
 * liquid never stops for it */
static void make_back(int cap, int full, int y0, int y1) {
	static float hx[W], hw[W], near[2048], far[2048], in16[2048], in8[2048], e20[2048];
	if (!near[0]) for (int i = 0; i < 2048; i++) {
		float v = i;
		near[i] = expf(-v / 70), far[i] = expf(-v / 230), in16[i] = expf(-v / 16), in8[i] = expf(-v / 8), e20[i] = expf(-v / 20);
	}
	Look l = look(cap, full);
	float lv = cap < 0 ? .30f : .30f + .70f * cap / 100.f;
	for (int x = 0; x < W; x++) {
		float d = (x + .5f - W / 2) / (210 + 170 * lv), w = (x + .5f - W / 2) / (460 + 200 * lv);
		hx[x] = expf(-d * d), hw[x] = expf(-w * w);
	}
	const float RR = 2300;
	for (int y = y0; y < y1; y++) {
		for (int x = 0; x < W; x++) {
			float dx = x + .5f - W / 2, r = 8, g = 9, b = 13;
			float q = sqrtf(dx * dx + (y - MARK_Y) * (float)(y - MARK_Y));
			float a = clampf(1 - q / 620, 0, 1);
			a = a * a * .20f * (.5f + .5f * lv);
			if (y > HORIZON - 900) {
				float dy = y + .5f - (HORIZON + RR), e = sqrtf(dx * dx + dy * dy) - RR;
				float air, core;
				/* between two steps of the tables: no lines in the dark tones */
				float m = fminf(fabsf(e), 2046.9f);
				int i = (int)m;
				m -= i;
#define STEP(tab) (tab[i] + (tab[i + 1] - tab[i]) * m)
				if (e > 0) air = STEP(near) * .50f + STEP(far) * .26f, core = STEP(e20);
				else air = STEP(in16) * .32f, core = STEP(in8);
				air *= hw[x] * lv * smooth((y - HORIZON + 900) / 300.f), core *= hx[x] * .55f * lv;
				float line = fabsf(e) > 9 ? 0 : expf(-(e / 2.1f) * (e / 2.1f)) * hx[x] * (.25f + .70f * lv);
				a += air;
				r += core * l.high.r + line * 235, g += core * l.high.g + line * 245, b += core * l.high.b + line * 255;
			}
			r += a * l.light.r, g += a * l.light.g, b += a * l.light.b;
			float n = noise[(y & 63) * 64 + (x & 63)] / 255.f;   /* no steps in the dark tones */
			back[y * W + x] = px(u8(r + n), u8(g + n), u8(b + n));
		}
	}
	if (y1 < H) return;
	memcpy(base_, back, W * H * 4);
}

static void restore(int y0, int y1) { memcpy(base_ + y0 * W, back + y0 * W, (size_t)(y1 - y0) * W * 4); }

/* ---- the frame ---- */

typedef struct { float x0, x1, sway, phase, r, speed; } Mote;
static Mote motes[MOTES];

static void make_motes(void) {
	for (int i = 0; i < MOTES; i++) {
		float side = i & 1 ? 1 : -1;
		motes[i] = (Mote){W / 2 + side * (150 + 380 * rndf()), W / 2 + side * (225 + 95 * rndf()), 8 + 22 * rndf(), rndf(), 5 + 6 * rndf(), .16f + .12f * rndf()};
	}
}

static int mote_at(int i, float t, float *x, float *y, float *a) {
	Mote *m = &motes[i];
	float p = m->phase + t * m->speed;
	p -= floorf(p);
	float k = smooth(p);
	*x = m->x0 + (m->x1 - m->x0) * k + sinf(t * 1.1f + i) * m->sway * (1 - p);
	float y0 = HORIZON - 4 + (*x - W / 2) * (*x - W / 2) / 4600.f;
	*y = y0 + (MARK_Y + MARK / 2 - 110 - y0) * p * (.35f + .65f * p);
	*a = smooth(p / .15f) * smooth((1 - p) / .2f);
	return *a > .01f;
}

static void add_mote(float cx, float cy, float r, Rgb c, float a) {
	for (int y = (int)(cy - r); y <= cy + r; y++) {
		if (y < 0 || y >= H) continue;
		for (int x = (int)(cx - r); x <= cx + r; x++) {
			if (x < 0 || x >= W) continue;
			float d = ((x - cx) * (x - cx) + (y - cy) * (y - cy)) / (r * r);
			if (d >= 1) continue;
			d = 1 - d;
			float k = d * d * d * d * a, w = k * k;
			uint32_t *q = out + y * W + x, b = *q;
			int R = (b >> 16 & 255) + (int)(k * c.r + w * 120), G = (b >> 8 & 255) + (int)(k * c.g + w * 120), B = (b & 255) + (int)(k * c.b + w * 120);
			*q = px(R > 255 ? 255 : R, G > 255 ? 255 : G, B > 255 ? 255 : B);
		}
	}
}

/* level 0..1, t seconds, power 0..1 (how alive), hold 0..1 (power button) */
static void draw_mark(float level, float t, float power, float hold, Look l) {
	static int wave[NS];
	float span = n_bot - n_top, surface = n_bot - span * level;
	float amp = level <= 0 ? 0 : 7 * power * (level >= 1 ? 0 : 1);
	for (int x = 0; x < NS; x++)
		wave[x] = (int)((level >= 1 ? -1000 : surface + amp * (sinf(x * .021f + t * 2.3f) + .55f * sinf(x * .037f - t * 1.7f))) * 256);
	float breath = (.80f + .20f * sinf(t * 1.9f)) * (.35f + .65f * power) + hold * .7f;
	for (int y = 0; y < NS; y++) {
		/* light comes from the filled part */
		float lit = smooth((y - surface + 90) / 180);
		if (level >= 1) lit = 1;
		lit = fmaxf(lit * (level > 0 ? 1 : 0), hold) * .62f * breath;
		int gr = (int)(l.light.r * lit), gg = (int)(l.light.g * lit), gb = (int)(l.light.b * lit);
		float up = clampf((n_bot - y) / span, 0, 1);
		int lr = l.low.r + (int)((l.high.r - l.low.r) * up), lg = l.low.g + (int)((l.high.g - l.low.g) * up), lb = l.low.b + (int)((l.high.b - l.low.b) * up);
		lr += (int)((255 - lr) * hold * .8f), lg += (int)((255 - lg) * hold * .8f), lb += (int)((255 - lb) * hold * .8f);
		const uint32_t *s = base_ + (NY + y) * W + NX;
		uint32_t *d = out + (NY + y) * W + NX;
		const uint8_t *cv = cover + y * NS, *gl = glow + y * NS, *rm = rim + y * NS, *nz = noise + (y & 63) * 64;
		int Y = y * 256 + 128;
		for (int x = 0; x < NS; x++) {
			int g = gl[x], n = nz[x & 63];
			uint32_t b = s[x];
			int r = (b >> 16 & 255) + ((g * gr + n) >> 8), G = (b >> 8 & 255) + ((g * gg + n) >> 8), B = (b & 255) + ((g * gb + n) >> 8);
			int a = cv[x];
			if (a) {
				int deep = Y - wave[x], e = rm[x];       /* 256 = one pixel under the surface */
				int f = deep <= 0 ? 0 : deep >= 256 ? 256 : deep;
				/* glass: dark, a thin silver edge */
				int er = 22 + (e * 92 >> 8), eg = 24 + (e * 96 >> 8), eb = 38 + (e * 122 >> 8);
				/* light: brighter at its surface and at the edge */
				int top = deep > 0 && deep < 14 * 256 ? 150 - deep * 150 / (14 * 256) : 0;
				int hi = top + (e * 70 >> 8);
				int fr = lr + ((255 - lr) * hi >> 8), fg = lg + ((255 - lg) * hi >> 8), fb = lb + ((255 - lb) * hi >> 8);
				er += (fr - er) * f >> 8, eg += (fg - eg) * f >> 8, eb += (fb - eb) * f >> 8;
				r += (er - r) * a / 255, G += (eg - G) * a / 255, B += (eb - B) * a / 255;
			}
			d[x] = px(r > 255 ? 255 : r, G > 255 ? 255 : G, B > 255 ? 255 : B);
		}
	}
}

/* ---- words ---- */

static void minutes_text(char *s, size_t n, int m) {
	m = m < 10 ? m : (m + 2) / 5 * 5;
	if (m < 60) snprintf(s, n, "About %d min to full", m < 1 ? 1 : m);
	else if (m % 60) snprintf(s, n, "About %d h %d min to full", m / 60, m % 60);
	else snprintf(s, n, "About %d h to full", m / 60);
}

/* minutes left: the last part goes in at about half the current. -1: unknown */
static int minutes_left(const Batt *b) {
	if (b->full || b->ma < 100 || b->design <= 0 || b->now <= 0 || b->now >= b->design) return -1;
	double full = b->design / 1000., now = b->now / 1000., knee = full * .85;
	double h = now < knee ? (knee - now) / b->ma + (full - knee) / (b->ma * .5) : (full - now) / b->ma;
	return h > 24 ? -1 : (int)(h * 60 + .5);
}

static void number(int cap, float a) {
	char s[8];
	restore(960, 1140);
	snprintf(s, sizeof s, "%d", cap);
	float w = text_width(BIG, s), p = text_width(PERCENT, "%"), x = (W - w - p - 12) / 2;
	text(BIG, s, x, 1115, (Rgb){238, 240, 246}, a);
	text(PERCENT, "%", x + w + 12, 1115, (Rgb){150, 156, 176}, a);
}

static void words(const Batt *b, int minutes, float hold) {
	const char *s = "Charging";
	char line[64] = "";
	Look l = look(b->cap, b->full);
	Rgb c = {214, 218, 230};
	int sign = 0;
	if (!b->online) s = "Unplugged", snprintf(line, sizeof line, "Turning off");
	else if (b->full) s = "Fully charged", snprintf(line, sizeof line, "You can unplug it");
	else if (b->temp >= 450 && b->paused) s = "Too warm to charge", snprintf(line, sizeof line, "It goes on when the tablet cools down"), c = (Rgb){255, 158, 84};
	else if (b->paused) s = "Not charging", snprintf(line, sizeof line, "Try another cable or charger"), c = (Rgb){255, 158, 84};
	else {
		sign = 1;
		if (b->ma > 0 && b->ma < 450 && b->cap < 85) s = "Charging slowly";
		if (minutes > 0) minutes_text(line, sizeof line, minutes);
	}
	restore(1160, 1340);
	restore(1810, 1880);
	float w = text_width(TEXT, s), x = (W - w) / 2;
	if (sign) x += 16, bolt(x - 26, 1197, 40, l.high, 1);
	text(TEXT, s, x, 1210, c, 1);
	text(SMALL, line, (W - text_width(SMALL, line)) / 2, 1264, (Rgb){140, 146, 164}, 1);
	const char *h = hold > 0 ? "Keep holding" : "Hold the power button to start";
	text(SMALL, h, (W - text_width(SMALL, h)) / 2, 1852, (Rgb){112, 118, 138}, 1);
}

static void setup(void) {
	size_t n = W * H * 4, m = NS * NS;
	base_ = malloc(n), out = malloc(n), back = malloc(n), cover = malloc(m), glow = malloc(m), rim = malloc(m);
	if (!base_ || !out || !back || !cover || !glow || !rim) exit(1);
	for (size_t i = 0; i < sizeof noise; i++) noise[i] = rnd() >> 24;
	make_mark();
	make_motes();
}

/* ---- the screen ---- */

static uint8_t *fb;
static int fb_fd = -1, stride = W * 4;

static void show(int x, int y, int w, int h);

/* these lines of the static layer changed: on the screen at once */
static void fresh(int y0, int y1) {
	memcpy(out + y0 * W, base_ + y0 * W, (size_t)(y1 - y0) * W * 4);
	show(200, y0, 800, y1 - y0);
}

static void show(int x, int y, int w, int h) {
	if (!fb) return;
	if (x < 0) w += x, x = 0;
	if (y < 0) h += y, y = 0;
	if (x + w > W) w = W - x;
	if (y + h > H) h = H - y;
	for (int j = y; j < y + h && w > 0; j++) memcpy(fb + (size_t)j * stride + x * 4, out + j * W + x, w * 4);
}

/* A frame after the first: the N, and the motes where they were and are */
static void frame(float level, float t, float power, float hold, Look l, int all) {
	static int box[MOTES][3];
	int was[MOTES][3];
	memcpy(was, box, sizeof box);
	if (all) memcpy(out, base_, W * H * 4);
	else for (int i = 0; i < MOTES; i++)
		for (int y = box[i][1]; box[i][2] && y < box[i][1] + box[i][2]; y++)
			memcpy(out + y * W + box[i][0], base_ + y * W + box[i][0], box[i][2] * 4);
	draw_mark(level, t, power, hold, l);
	for (int i = 0; i < MOTES; i++) {
		float x, y, a;
		box[i][2] = 0;
		if (power <= 0 || !mote_at(i, t, &x, &y, &a)) continue;
		int r = (int)motes[i].r + 2;
		if (x - r < 0 || x + r + 2 >= W || y - r < 0 || y + r + 2 >= H) continue;
		add_mote(x, y, motes[i].r, l.high, a * power * .85f);
		box[i][0] = (int)x - r, box[i][1] = (int)y - r, box[i][2] = 2 * r + 2;
	}
	if (fb_fd >= 0) {
		uint32_t zero = 0;
		ioctl(fb_fd, FBIO_WAITFORVSYNC, &zero);
	}
	if (all) { show(0, 0, W, H); return; }
	show(NX, NY, NS, NS);
	for (int i = 0; i < MOTES; i++) {
		if (was[i][2]) show(was[i][0], was[i][1], was[i][2], was[i][2]);
		if (box[i][2]) show(box[i][0], box[i][1], box[i][2], box[i][2]);
	}
}

/* ---- the machine ---- */

static int get(const char *path, char *s, size_t n) {
	int f = open(path, O_RDONLY | O_CLOEXEC);
	ssize_t r = f < 0 ? -1 : read(f, s, n - 1);
	if (f >= 0) close(f);
	s[r > 0 ? r : 0] = 0;
	if (r > 0 && s[r - 1] == '\n') s[r - 1] = 0;
	return r > 0;
}

static void put(const char *path, const char *v) {
	int f = open(path, O_WRONLY | O_CLOEXEC);
	if (f < 0) return;
	if (write(f, v, strlen(v)) < 0) { /* not on this tablet */ }
	close(f);
}

/* every entry of a folder, but those starting with a dot */
static void each(const char *dir, void (*f)(const char *path, const char *name, void *), void *arg) {
	DIR *d = opendir(dir);
	struct dirent *e;
	char p[512];
	while (d && (e = readdir(d))) {
		if (e->d_name[0] == '.') continue;
		snprintf(p, sizeof p, "%s/%s", dir, e->d_name);
		f(p, e->d_name, arg);
	}
	if (d) closedir(d);
}

static long num(const char *dir, const char *name) {
	char p[640], s[64];
	snprintf(p, sizeof p, "%s/%s", dir, name);
	return get(p, s, sizeof s) ? atol(s) : 0;
}

static void supply(const char *dir, const char *name, void *arg) {
	(void)name;
	Batt *b = arg;
	char p[640], s[64];
	snprintf(p, sizeof p, "%s/type", dir);
	if (!get(p, s, sizeof s)) return;
	if (!strcmp(s, "Battery")) {
		b->cap = (int)clampf(num(dir, "capacity"), 0, 100);
		b->temp = (int)num(dir, "temp");
		long c = num(dir, "current_avg");
		b->ma = (int)((c < 0 ? -c : c) / 1000);
		b->now = num(dir, "charge_now"), b->design = num(dir, "charge_full_design");
		snprintf(p, sizeof p, "%s/status", dir);
		get(p, s, sizeof s);
		b->full |= !strcmp(s, "Full");
		b->paused = !strcmp(s, "Not charging") || !strcmp(s, "Discharging");
	} else if (num(dir, "online") == 1) {
		b->online = 1;
	}
}

static Batt battery(void) {
	Batt b = {.cap = -1};
	each("/sys/class/power_supply", supply, &b);
	if (b.cap >= 100) b.full = 1;
	return b;
}

static void light_one(const char *dir, const char *name, void *arg) {
	(void)name;
	char p[640], s[32];
	int v = *(int *)arg;
	long max = num(dir, "max_brightness");
	snprintf(p, sizeof p, "%s/brightness", dir);
	snprintf(s, sizeof s, "%ld", max * v / 255);
	put(p, s);
	snprintf(p, sizeof p, "%s/bl_power", dir);
	if ((num(dir, "bl_power") == 0) != (v > 0)) put(p, v > 0 ? "0" : "4");
}
static void light(int v) { each("/sys/class/backlight", light_one, &v); }

static void governor(const char *dir, const char *name, void *arg) {
	(void)name;
	char p[640];
	snprintf(p, sizeof p, "%s/scaling_governor", dir);
	put(p, arg);
}

/* shown: two processors that speed up when asked. Dark: one, slow and cool */
static void frugal(int dark) {
	char p[80];
	for (int i = 1; i < 8; i++) {
		snprintf(p, sizeof p, "/sys/devices/system/cpu/cpu%d/online", i);
		put(p, !dark && i < 2 ? "1" : "0");
	}
	each("/sys/devices/system/cpu/cpufreq", governor, dark ? "powersave" : "schedutil");
}

static void console_off(const char *dir, const char *name, void *arg) {
	(void)name, (void)arg;
	char p[640], s[64];
	snprintf(p, sizeof p, "%s/name", dir);
	if (!get(p, s, sizeof s) || !strstr(s, "frame buffer")) return;
	snprintf(p, sizeof p, "%s/bind", dir);
	put(p, "0");
}

static struct pollfd in[16];
static int n_in, touch_fd = -1, touch_w = W, touch_h = H;

static void input(const char *path, const char *name, void *arg) {
	(void)arg;
	unsigned long keys[KEY_MAX / (8 * sizeof(long)) + 1] = {0};
	if (strncmp(name, "event", 5) || n_in == 16) return;
	int f = open(path, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
	if (f < 0) return;
	ioctl(f, EVIOCGBIT(EV_KEY, sizeof keys), keys);
#define HAS(k) (keys[(k) / (8 * sizeof(long))] >> ((k) % (8 * sizeof(long))) & 1)
	if (!HAS(KEY_POWER) && !HAS(BTN_TOUCH)) { close(f); return; }
	if (HAS(BTN_TOUCH)) {
		struct input_absinfo a;
		touch_fd = f;
		if (!ioctl(f, EVIOCGABS(ABS_MT_POSITION_X), &a) && a.maximum > 0) touch_w = a.maximum;
		if (!ioctl(f, EVIOCGABS(ABS_MT_POSITION_Y), &a) && a.maximum > 0) touch_h = a.maximum;
	}
	in[n_in++] = (struct pollfd){f, POLLIN, 0};
}

/* the start animation holds the screen: it goes first */
static void end_splash(void) {
	pid_t p = fork();
	if (p == 0) {
		execlp("plymouth", "plymouth", "quit", "--retain-splash", (char *)NULL);
		_exit(0);
	}
	for (int i = 0; p > 0 && i < 40; i++) {
		if (waitpid(p, NULL, WNOHANG) == p) return;
		usleep(50000);
	}
	if (p > 0) kill(p, SIGKILL), waitpid(p, NULL, 0);
}

static void open_screen(void) {
	struct fb_var_screeninfo v;
	struct fb_fix_screeninfo f;
	int fd = open("/dev/fb0", O_RDWR | O_CLOEXEC);
	if (fd < 0) return;
	if (ioctl(fd, FBIOGET_VSCREENINFO, &v) || ioctl(fd, FBIOGET_FSCREENINFO, &f) || v.xres != W || v.yres != H || v.bits_per_pixel != 32) { close(fd); return; }
	void *m = mmap(NULL, (size_t)f.line_length * H, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
	if (m == MAP_FAILED) { close(fd); return; }
	fb = m, stride = f.line_length, fb_fd = fd;
	v.xoffset = v.yoffset = 0;
	ioctl(fd, FBIOPAN_DISPLAY, &v);
}

static void leave(int how) {
	sync();
	reboot(how);
	sleep(10);
}

static int charge_mode(void) {
	char s[8192];
	int f = open("/proc/device-tree/chosen/bootargs", O_RDONLY | O_CLOEXEC);
	ssize_t n = f < 0 ? 0 : read(f, s, sizeof s);
	if (f >= 0) close(f);
	return n > 0 && memmem(s, n, "androidboot.mode=charger", 24) != NULL;
}

static void run(void) {
	Batt b = battery();
	put("/proc/sys/kernel/printk", "1");
	/* the display and battery drivers are modules: up to 30 s for them */
	for (int i = 0; i < 300 && (access("/dev/fb0", R_OK | W_OK) || b.cap < 0); i++) usleep(100000), b = battery();
	end_splash();
	each("/sys/class/vtconsole", console_off, NULL);
	setup();
	open_screen();
	each("/dev/input", input, NULL);

	long born = ms(), start = born, until = born + SHOWN_MS, read_at = 0, words_at = -99999, down = 0, gone = 0, tap = 0;
	int seen_cable = 0, dark = 1, all = 0, drawn_cap = -2, drawn_full = -1, drawn_number = -1, lit = -1, line = H, tx = 0, ty = 0;
	float avg = 0;
	char said = 0;
	for (;;) {
		long now = ms();
		if (now - read_at >= (dark ? 0 : 1000)) {
			b = battery(), read_at = now;
			if (b.online) seen_cable = 1, gone = 0;
			/* a driver that comes late is no pulled cable */
			else if (!gone && (seen_cable || now - born > 30000)) gone = now, until = now + UNPLUGGED_MS + 1000;
			avg = avg <= 0 ? b.ma : avg + (b.ma - avg) * .1f;
		}
		if (gone && now - gone > UNPLUGGED_MS) light(0), leave(RB_POWER_OFF);
		if (down && now - down >= HOLD_MS) leave(RB_AUTOBOOT);

		if (now < until && dark) {                   /* wake */
			dark = 0, start = now, drawn_cap = -2, all = 1, lit = -1;
			frugal(0);
		} else if (now >= until + 400 && !dark) {    /* sleep */
			dark = 1;
			light(0);
			frugal(1);
		}
		if (!dark) {
			float t = (now - start) / 1000.f, in_ = ease_out((t - .25f) / 1.3f), hold = down ? clampf((now - down) / (float)HOLD_MS, 0, 1) : 0;
			int cap = b.cap < 0 ? 0 : b.cap;
			char say = (char)((b.online ? 1 : 0) | (b.full ? 2 : 0) | (b.paused ? 4 : 0) | (hold > 0 ? 8 : 0) | (b.temp >= 450 ? 16 : 0));
			Look l = look(cap, b.full);
			if (cap != drawn_cap || b.full != drawn_full) line = 0, drawn_cap = cap, drawn_full = b.full;
			if (line < H) {
				int to = all || line + 12 > H ? H : line + 12;
				make_back(drawn_cap, drawn_full, line, to), line = to;
				if (line == H) drawn_number = -1, words_at = -99999, all = 1;
			}
			int n = (int)(cap * in_ + .5f);
			if (n != drawn_number) {
				number(n, 1), drawn_number = n;
				if (!all) fresh(960, 1140);
			}
			if (say != said || now - words_at > 15000) {
				Batt q = b;
				q.ma = (int)avg;
				words(&q, minutes_left(&q), hold), said = say, words_at = now;
				if (!all) fresh(1160, 1340), fresh(1810, 1880);
			}
			float alive = b.online && !b.paused ? smooth(t / .8f) * (b.full ? .45f : 1) : 0;
			frame(b.full ? in_ : fminf(cap / 100.f, .985f) * in_, t, alive, hold, l, all);
			all = 0;
			/* in and out with the light of the screen */
			float k = smooth(t / .5f) * (1 - smooth((now - until) / 400.f));
			int v = (int)(k * (90 + 110 * hold));
			if (v < 1 && now < until) v = 1;
			if (v != lit) light(v), lit = v;
		}
		/* without vertical sync the wait keeps it at 60 a second */
		long spent = ms() - now;
		if (poll(in, n_in, dark ? 3000 : spent < 14 ? 14 - (int)spent : 0) <= 0) continue;
		for (int i = 0; i < n_in; i++) {
			struct input_event e[32];
			ssize_t r;
			if (in[i].revents & (POLLERR | POLLHUP | POLLNVAL)) { in[i].fd = -1; continue; }
			while ((r = read(in[i].fd, e, sizeof e)) >= (ssize_t)sizeof e[0]) {
				for (size_t j = 0; j < r / sizeof e[0]; j++) {
					if (e[j].type == EV_KEY && e[j].code == KEY_POWER && e[j].value < 2) {
						down = e[j].value ? ms() : 0;
						until = ms() + SHOWN_MS;
					} else if (in[i].fd == touch_fd && e[j].type == EV_ABS && e[j].code == ABS_MT_POSITION_X) tx = e[j].value;
					else if (in[i].fd == touch_fd && e[j].type == EV_ABS && e[j].code == ABS_MT_POSITION_Y) ty = e[j].value;
					else if (in[i].fd == touch_fd && e[j].type == EV_KEY && e[j].code == BTN_TOUCH && !e[j].value) {
						/* two taps, not at the edges: a hand that holds it is no wish */
						long at = ms();
						if (tx < touch_w / 8 || tx > touch_w * 7 / 8 || ty < touch_h / 12 || ty > touch_h * 11 / 12) continue;
						if (!dark || at - tap < 450) until = at + SHOWN_MS;
						tap = at;
					}
				}
			}
		}
	}
}

int main(int argc, char **argv) {
	if (argc == 5 && !strcmp(argv[1], "--picture")) {
		int cap = atoi(argv[3]), boot = cap < 0;
		float t = atoi(argv[4]) / 1000.f, k = ease_out((t - .25f) / 1.3f);
		Batt b = {.cap = cap, .online = 1, .full = cap >= 100, .temp = 310, .ma = 1500, .design = 7300000, .now = 73000L * cap};
		const char *env = getenv("CASE");
		if (env && !strcmp(env, "warm")) b.paused = 1, b.temp = 470;
		if (env && !strcmp(env, "gone")) b.online = 0;
		setup();
		if (boot) memset(noise, 128, sizeof noise);   /* a small file for the bootloader */
		make_back(cap, b.full, 0, H);
		if (boot) bolt(W / 2, 1060, 120, (Rgb){150, 160, 215}, 1);
		else number((int)(cap * k + .5f), 1), words(&b, minutes_left(&b), 0);
		frame(boot ? 0 : (b.full ? 1 : fminf(cap / 100.f, .985f)) * k, t, boot || b.paused || !b.online ? 0 : smooth(t / .8f) * (b.full ? .45f : 1), 0, look(cap, b.full), 1);
		FILE *f = fopen(argv[2], "wb");
		if (!f) return 1;
		fprintf(f, "P6 %d %d 255\n", W, H);
		for (int i = 0; i < W * H; i++) fputc(out[i] >> 16 & 255, f), fputc(out[i] >> 8 & 255, f), fputc(out[i] & 255, f);
		return fclose(f) ? 1 : 0;
	}
	if (argc == 2 && !strcmp(argv[1], "--bench")) {
		long a = ms();
		setup();
		long b = ms();
		make_back(57, 0, 0, H);
		number(57, 1);
		long c = ms();
		frame(.57f, 0, 1, 0, look(57, 0), 1);
		long d = ms();
		for (int i = 0; i < 300; i++) frame(.57f, i / 60.f, 1, 0, look(57, 0), 0);
		printf("shapes %ld ms, background %ld ms, a frame %.2f ms\n", b - a, c - b, (ms() - d) / 300.);
		return 0;
	}
	if (!charge_mode()) return 0;
	run();
	return 0;
}
