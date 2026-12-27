/* What is in a picture: a small CLIP (TinyCLIP ViT-8M/16, MIT licence) without
 * any library. Started when photos are looked at or searched, gone after:
 * nothing of the model stays in memory.
 *   noxen-look MODEL pics [threads] < pictures   224 x 224 x 3 bytes each
 *   noxen-look MODEL words          < text       one line each
 * Out: 512 signed bytes for each, a direction (its length means nothing).
 * After the words come the directions of the everyday things a word is
 * weighed against. pack.py writes MODEL. */
#include <math.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { D = 256, H = 4, HD = 64, F = 1024, OUT = 512, SIDE = 224, P = 16, N = 197, VL = 10, TL = 3, MOST = 77, PIC = SIDE * SIDE * 3 };

static void die(int n) { exit(n); }
static FILE *f;
static void need(void *p, size_t n) { if (fread(p, 1, n, f) != n) die(5); }
static void *mem(size_t n) { void *p = NULL; if (posix_memalign(&p, 64, n + 64)) die(6); return p; }

typedef struct { int r, c; float *w, *b; } Mat;
typedef struct { float w[D], b[D]; } Norm;
typedef struct { Norm n1, n2; Mat q, k, v, o, f1, f2; } Layer;

/* rows of signed bytes, each with its own scale */
static Mat mat(int r, int c, int bias) {
	Mat m = {r, c, mem((size_t) r * c * 4), NULL};
	float *s = mem(r * 4); int8_t *q = mem((size_t) r * c);
	need(s, r * 4); need(q, (size_t) r * c);
	for (int i = 0; i < r; i++) for (int j = 0; j < c; j++) m.w[i * c + j] = q[i * c + j] * s[i];
	free(s); free(q);
	if (bias) { m.b = mem(r * 4); need(m.b, r * 4); }
	return m;
}
static void norm(Norm *n) { need(n->w, D * 4); need(n->b, D * 4); }
static void layers(Layer *l, int n) {
	for (; n--; l++) {
		norm(&l->n1); norm(&l->n2);
		l->q = mat(D, D, 1); l->k = mat(D, D, 1); l->v = mat(D, D, 1); l->o = mat(D, D, 1);
		l->f1 = mat(F, D, 1); l->f2 = mat(D, F, 1);
	}
}

/* y (n x m.r) = x (n x m.c) times m, four rows of x at once */
static void mul(const float *restrict x, int n, const Mat *m, float *restrict y) {
	int c = m->c, r = m->r, i = 0;
	for (; i + 4 <= n; i += 4) {
		const float *a = x + i * c, *b = a + c, *d = b + c, *e = d + c;
		for (int j = 0; j < r; j++) {
			const float *w = m->w + (size_t) j * c;
			float s = 0, t = 0, u = 0, v = 0;
			for (int k = 0; k < c; k++) { s += a[k] * w[k]; t += b[k] * w[k]; u += d[k] * w[k]; v += e[k] * w[k]; }
			float z = m->b ? m->b[j] : 0;
			y[i * r + j] = s + z; y[(i + 1) * r + j] = t + z; y[(i + 2) * r + j] = u + z; y[(i + 3) * r + j] = v + z;
		}
	}
	for (; i < n; i++) for (int j = 0; j < r; j++) {
		const float *a = x + i * c, *w = m->w + (size_t) j * c; float s = 0;
		for (int k = 0; k < c; k++) s += a[k] * w[k];
		y[i * r + j] = s + (m->b ? m->b[j] : 0);
	}
}
static void even(const float *x, int n, const Norm *m, float *y) {
	for (; n--; x += D, y += D) {
		float a = 0, v = 0;
		for (int i = 0; i < D; i++) a += x[i];
		a /= D;
		for (int i = 0; i < D; i++) v += (x[i] - a) * (x[i] - a);
		v = 1 / sqrtf(v / D + 1e-5f);
		for (int i = 0; i < D; i++) y[i] = (x[i] - a) * v * m->w[i] + m->b[i];
	}
}
/* gelu from a table: the exact one costs more than all the rest of a layer */
static float G[4098];
static void gelu(float *x, int n) {
	for (int i = 0; i < n; i++) {
		float v = x[i];
		if (v >= 6) continue;
		if (v <= -6) { x[i] = 0; continue; }
		float p = (v + 6) * (4096 / 12.0f); int k = (int) p;
		x[i] = v * (G[k] + (G[k + 1] - G[k]) * (p - k));
	}
}

typedef struct { float y[N * D], q[N * D], k[N * D], v[N * D], z[N * D], h[N * F], a[N], x[N * D]; } Room;

static void tower(Room *o, int n, const Layer *l, int count, int mask) {
	const float by = 1 / sqrtf(HD);
	for (; count--; l++) {
		even(o->x, n, &l->n1, o->y);
		mul(o->y, n, &l->q, o->q); mul(o->y, n, &l->k, o->k); mul(o->y, n, &l->v, o->v);
		memset(o->z, 0, n * D * 4);
		for (int h = 0; h < H; h++) for (int i = 0; i < n; i++) {
			const float *q = o->q + i * D + h * HD; float *z = o->z + i * D + h * HD, top = -1e30f, sum = 0;
			int m = mask ? i + 1 : n;
			for (int j = 0; j < m; j++) {
				const float *k = o->k + j * D + h * HD; float s = 0;
				for (int e = 0; e < HD; e++) s += q[e] * k[e];
				o->a[j] = s * by; if (o->a[j] > top) top = o->a[j];
			}
			for (int j = 0; j < m; j++) sum += o->a[j] = expf(o->a[j] - top);
			for (int j = 0; j < m; j++) {
				const float *v = o->v + j * D + h * HD; float s = o->a[j] / sum;
				for (int e = 0; e < HD; e++) z[e] += s * v[e];
			}
		}
		mul(o->z, n, &l->o, o->y);
		for (int i = 0; i < n * D; i++) o->x[i] += o->y[i];
		even(o->x, n, &l->n2, o->y);
		mul(o->y, n, &l->f1, o->h); gelu(o->h, n * F); mul(o->h, n, &l->f2, o->y);
		for (int i = 0; i < n * D; i++) o->x[i] += o->y[i];
	}
}

static Norm first, last; static Mat proj, patch; static Layer L[VL];
static float cls[D], place[N * D];

static void bytes(const float *x, int8_t *out) {
	float v[OUT], top = 1e-9f;
	mul(x, 1, &proj, v);
	for (int i = 0; i < OUT; i++) if (fabsf(v[i]) > top) top = fabsf(v[i]);
	for (int i = 0; i < OUT; i++) out[i] = (int8_t) lrintf(v[i] * 127 / top);
}

static pthread_mutex_t in = PTHREAD_MUTEX_INITIALIZER, turn = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t went = PTHREAD_COND_INITIALIZER;
static long taken, told;

static void *pics(void *u) {
	static const float mean[3] = {0.48145466f, 0.4578275f, 0.40821073f}, dev[3] = {0.26862954f, 0.26130258f, 0.27577711f};
	Room *o = mem(sizeof *o); uint8_t *b = mem(PIC); float *t = mem((N - 1) * 768 * 4); int8_t out[OUT];
	for (;;) {
		pthread_mutex_lock(&in);
		int ok = fread(b, 1, PIC, stdin) == PIC; long me = ok ? taken++ : 0;
		pthread_mutex_unlock(&in);
		if (!ok) return u;
		for (int i = 0; i < N - 1; i++) for (int c = 0; c < 3; c++) for (int y = 0; y < P; y++) for (int x = 0; x < P; x++)
			t[i * 768 + c * 256 + y * P + x] = (b[((i / 14 * P + y) * SIDE + i % 14 * P + x) * 3 + c] / 255.0f - mean[c]) / dev[c];
		mul(t, N - 1, &patch, o->q); memcpy(o->q + (N - 1) * D, cls, sizeof cls);
		for (int i = 0; i < D; i++) o->y[i] = cls[i] + place[i];
		for (int i = 0; i < (N - 1) * D; i++) o->y[D + i] = o->q[i] + place[D + i];
		even(o->y, N, &first, o->x);
		tower(o, N, L, VL, 0);
		even(o->x, 1, &last, o->y); bytes(o->y, out);
		pthread_mutex_lock(&turn);
		while (told != me) pthread_cond_wait(&went, &turn);
		fwrite(out, 1, OUT, stdout); fflush(stdout); told++;
		pthread_cond_broadcast(&went); pthread_mutex_unlock(&turn);
	}
}

/* the pieces words are made of: for each letter its number, then the pairs
 * that grow together, the most usual first */
typedef struct { int32_t a, b, to; } Pair;
static Pair *pairs; static int npairs; static int32_t single[256][2];

static int cut(const char *s, int32_t *id) {
	int n = 0; id[n++] = 49406;
	while (*s && n < MOST - 1) {
		unsigned char c = *s;
		if (c <= ' ') { s++; continue; }
		int kind = (c >= 'a' && c <= 'z') || c > 127 ? 1 : c >= '0' && c <= '9' ? 2 : 3;
		int32_t w[64]; int k = 0;
		do { w[k++] = single[(unsigned char) *s++][0]; c = *s; }
		while (k < 63 && kind != 2 && c > ' ' && ((c >= 'a' && c <= 'z') || c > 127 ? 1 : c >= '0' && c <= '9' ? 2 : 3) == kind);
		w[k - 1] = single[(unsigned char) s[-1]][1];
		while (k > 1) {
			int best = npairs, at = 0;
			for (int i = 0; i + 1 < k; i++) for (int j = 0; j < best; j++) if (pairs[j].a == w[i] && pairs[j].b == w[i + 1]) { best = j; at = i; }
			if (best == npairs) break;
			w[at] = pairs[best].to; memmove(w + at + 1, w + at + 2, (--k - at - 1) * 4);
		}
		for (int i = 0; i < k && n < MOST - 1; i++) id[n++] = w[i];
	}
	id[n++] = 49407;
	return n;
}

int main(int c, char **v) {
	if (c < 3 || !(f = fopen(v[1], "rb"))) return 2;
	char magic[8]; int32_t at[3];
	need(magic, 8); if (memcmp(magic, "NXLOOK1\n", 8)) return 3;
	need(at, sizeof at);
	for (int i = 0; i < 4098; i++) { double x = i * 12.0 / 4096 - 6; G[i] = 0.5 * (1 + erf(x / sqrt(2))); }
	if (!strcmp(v[2], "pics")) {
		int n = c > 3 ? atoi(v[3]) : 2; pthread_t t[8];
		if (n < 1) n = 1;
		if (n > 8) n = 8;
		need(cls, sizeof cls); need(place, sizeof place); patch = mat(D, 768, 0);
		norm(&first); norm(&last); layers(L, VL); proj = mat(OUT, D, 0); fclose(f);
		for (int i = 1; i < n; i++) if (pthread_create(&t[i], NULL, pics, NULL)) return 7;
		pics(NULL);
		for (int i = 1; i < n; i++) pthread_join(t[i], NULL);
		return 0;
	}
	/* text: only the rows of the words said are read */
	fseek(f, at[0], SEEK_SET);
	need(single, sizeof single); need(&npairs, 4); pairs = mem(npairs * sizeof(Pair)); need(pairs, npairs * sizeof(Pair));
	need(place, MOST * D * 4); norm(&last); layers(L, TL); proj = mat(OUT, D, 0);
	Room *o = mem(sizeof *o); char line[400]; int8_t out[OUT], row[D];
	while (fgets(line, sizeof line, stdin)) {
		int32_t id[MOST]; int n = cut(line, id);
		for (int i = 0; i < n; i++) {
			float s; fseek(f, at[1] + (long) id[i] * (D + 4), SEEK_SET); need(&s, 4); need(row, D);
			for (int j = 0; j < D; j++) o->x[i * D + j] = row[j] * s + place[i * D + j];
		}
		tower(o, n, L, TL, 1);
		even(o->x + (n - 1) * D, 1, &last, o->y); bytes(o->y, out); fwrite(out, 1, OUT, stdout);
	}
	fseek(f, at[2], SEEK_SET);
	while (fread(out, 1, OUT, f) == OUT) fwrite(out, 1, OUT, stdout);
	return 0;
}
