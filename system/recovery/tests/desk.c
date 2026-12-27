// The recovery's interface on a PC: a screen in memory, a finger that reads a
// script and a clock that goes on by one frame at a time. Included by walk.sh
//   script: "t x y" touch, "l x1 y1 x2 y2 ms" drag, "s ms" wait, "k code" key,
//           "p name" picture, "w" wait until no job runs
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <linux/input.h>
typedef struct { int width, height, row_bytes, pixel_bytes; unsigned char *data; unsigned format; } Surface;
static Surface s_ = {1200, 1920, 4800, 4, 0, 5};
Surface *gr_draw = &s_;
double desk_now = 100; int desk_in, desk_out; extern int *desk_job;
int _Z7gr_initv(void) { int p[2]; s_.data = calloc(4800, 1920); if (pipe(p)) return 1; desk_in = p[0], desk_out = p[1]; return 0; }
void _Z8gr_colorhhhh(unsigned char a, unsigned char b, unsigned char c, unsigned char d) { (void)a, (void)b, (void)c, (void)d; }
void _Z7gr_filliiii(int a, int b, int c, int d) { (void)a, (void)b, (void)c, (void)d; }
void _Z9gr_noclipv(void) {}
static void ev(int t, int c, int v) { struct input_event e = {0}; e.type = t, e.code = c, e.value = v; if (write(desk_out, &e, sizeof e) < 0) exit(9); }
static void at(int x, int y) { ev(EV_ABS, ABS_MT_POSITION_X, x), ev(EV_ABS, ABS_MT_POSITION_Y, y); }
void _Z7gr_flipv(void) {
	static FILE *f; static double until; static int kind, x1, y1, x2, y2, ms; static double from; static char a[64];
	if (!f && !(f = fopen(getenv("SCRIPT"), "r"))) exit(8);
	desk_now += 1 / 60.;
	if (*desk_job >= 0) usleep(4000);
	if (kind == 2) {
		double t = (desk_now - from) * 1000 / ms;
		if (t < 1) { at(x1 + (x2 - x1) * t, y1 + (y2 - y1) * t), ev(EV_SYN, 0, 0); return; }
		ev(EV_ABS, ABS_MT_TRACKING_ID, -1), ev(EV_SYN, 0, 0), kind = 0; return;
	}
	if (kind == 3 && *desk_job >= 0) return;
	kind = 0;
	if (desk_now < until) return;
	char l[128];
	if (!fgets(l, sizeof l, f)) exit(0);
	if (l[0] == 's') until = desk_now + atoi(l + 1) / 1000.;
	else if (l[0] == 'w') kind = 3;
	else if (l[0] == 'k') ev(EV_KEY, atoi(l + 1), 1), ev(EV_KEY, atoi(l + 1), 0);
	else if (l[0] == 't' || l[0] == 'l') {
		if (sscanf(l + 1, "%d %d %d %d %d", &x1, &y1, &x2, &y2, &ms) < 5) x2 = x1, y2 = y1, ms = 60;
		from = desk_now, kind = 2, ev(EV_ABS, ABS_MT_TRACKING_ID, 1), at(x1, y1), ev(EV_SYN, 0, 0);
	} else if (l[0] == 'p') {
		sscanf(l + 1, "%60s", a); char p[300]; snprintf(p, sizeof p, "%s/%s.bgra", getenv("PICS"), a);
		FILE *o = fopen(p, "wb"); fwrite(s_.data, 4800, 1920, o), fclose(o);
	}
}
