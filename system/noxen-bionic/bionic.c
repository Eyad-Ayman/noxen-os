// NOXEN OS: what Android's own C library and libandroid have and the
// translation layer (bionic_translation) has not. An app's native library that
// names one function nobody has is refused as a whole, and the app ends: every
// Flutter app did, for eight of these (26/12).
//
// The layer's list of libraries (bionic.cfg) puts this one in the place of
// libc.so and libandroid.so; it brings the layer's own along.
//
// On arm64 Android's and musl's struct stat, off_t, rlimit and pollfd are the
// same; a signal set is 8 bytes there and 128 here.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <poll.h>
#include <pthread.h>
#include <resolv.h>
#include <malloc.h>
#include <sched.h>
#include <semaphore.h>
#include <signal.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/select.h>
#include <sys/sendfile.h>
#include <sys/signalfd.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/statvfs.h>
#include <sys/syscall.h>
#include <sys/timerfd.h>
#include <sys/uio.h>
#include <time.h>
#include <unistd.h>
#include <wchar.h>

#define OUT __attribute__((visibility("default")))
#define WEAK __attribute__((weak)) extern

// ---- the layer's own ----
WEAK int bionic_sigaction(int, const void *, void *);
WEAK int bionic_sem_timedwait(void *, const struct timespec *);
WEAK int bionic_sem_trywait(void *);
WEAK int bionic_pthread_mutex_trylock(void *);
WEAK int bionic_pthread_rwlock_rdlock(void *);
WEAK int bionic_pthread_rwlock_wrlock(void *);
WEAK size_t bionic_fread(void *, size_t, size_t, void *);
WEAK int bionic_getaddrinfo(const char *, const char *, const struct addrinfo *, struct addrinfo **);
OUT int __system_property_get(const char *, char *);

static _Noreturn void beyond(const char *f)
{
	fprintf(stderr, "bionic: %s: more than the buffer holds\n", f);
	abort();
}

// ---- checked forms of ordinary functions: n is the room there is ----
OUT int __openat_2(int d, const char *p, int f) { return openat(d, p, f); }
OUT int __poll_chk(struct pollfd *f, nfds_t c, int t, size_t n) { if (n / sizeof *f < c) beyond("poll"); return poll(f, c, t); }
OUT int __ppoll_chk(struct pollfd *f, nfds_t c, const struct timespec *t, const uint64_t *m, size_t n)
{
	struct timespec left;
	if (n / sizeof *f < c) beyond("ppoll");
	if (t) left = *t;
	return syscall(SYS_ppoll, f, c, t ? &left : 0, m, 8);
}
OUT int ppoll64(struct pollfd *f, nfds_t c, const struct timespec *t, const uint64_t *m) { return __ppoll_chk(f, c, t, m, (size_t)-1); }
OUT int __ppoll64_chk(struct pollfd *f, nfds_t c, const struct timespec *t, const uint64_t *m, size_t n) { return __ppoll_chk(f, c, t, m, n); }
#define IO(name, call, ...) OUT ssize_t name(__VA_ARGS__, size_t n) { if (c > n) beyond(#name); return call; }
IO(__pread_chk, pread(fd, b, c, o), int fd, void *b, size_t c, off_t o)
IO(__pread64_chk, pread(fd, b, c, o), int fd, void *b, size_t c, off_t o)
IO(__pwrite_chk, pwrite(fd, b, c, o), int fd, const void *b, size_t c, off_t o)
IO(__pwrite64_chk, pwrite(fd, b, c, o), int fd, const void *b, size_t c, off_t o)
IO(__readlink_chk, readlink(p, b, c), const char *p, char *b, size_t c)
IO(__readlinkat_chk, readlinkat(d, p, b, c), int d, const char *p, char *b, size_t c)
OUT ssize_t __send_chk(int fd, const void *b, size_t c, size_t n, int f) { if (c > n) beyond("send"); return send(fd, b, c, f); }
OUT ssize_t __sendto_chk(int fd, const void *b, size_t c, size_t n, int f, const struct sockaddr *a, socklen_t l) { if (c > n) beyond("sendto"); return sendto(fd, b, c, f, a, l); }
OUT ssize_t __recvfrom_chk(int fd, void *b, size_t c, size_t n, int f, struct sockaddr *a, socklen_t *l) { if (c > n) beyond("recvfrom"); return recvfrom(fd, b, c, f, a, l); }
OUT char *__getcwd_chk(char *b, size_t c, size_t n) { if (c > n) beyond("getcwd"); return getcwd(b, c); }
OUT int __getgroups_chk(int c, gid_t *g, size_t n) { if (c > 0 && (size_t)c > n / sizeof *g) beyond("getgroups"); return getgroups(c, g); }
OUT size_t __fread_chk(void *b, size_t s, size_t c, void *f, size_t n)
{
	size_t all;
	if (__builtin_mul_overflow(s, c, &all) || all > n) beyond("fread");
	return bionic_fread ? bionic_fread(b, s, c, f) : fread(b, s, c, f);
}
OUT void *__memchr_chk(const void *s, int c, size_t l, size_t n) { if (l > n) beyond("memchr"); return memchr(s, c, l); }
OUT void *__memrchr_chk(const void *s, int c, size_t l, size_t n) { if (l > n) beyond("memrchr"); return memrchr(s, c, l); }
OUT void *__mempcpy_chk(void *d, const void *s, size_t l, size_t n) { if (l > n) beyond("mempcpy"); return (char *)memcpy(d, s, l) + l; }
OUT wchar_t *wmempcpy(wchar_t *d, const wchar_t *s, size_t l) { return wmemcpy(d, s, l) + l; }
OUT char *__stpcpy_chk(char *d, const char *s, size_t n) { if (strlen(s) >= n) beyond("stpcpy"); return stpcpy(d, s); }
OUT size_t __strlcpy_chk(char *d, const char *s, size_t l, size_t n) { if (l > n) beyond("strlcpy"); return strlcpy(d, s, l); }
OUT size_t __strlcat_chk(char *d, const char *s, size_t l, size_t n) { if (l > n) beyond("strlcat"); return strlcat(d, s, l); }
OUT char *__strncat_chk(char *d, const char *s, size_t l, size_t n) { size_t a = strnlen(d, n), b = strnlen(s, l); if (a + b >= n) beyond("strncat"); return strncat(d, s, l); }
OUT _Noreturn void __fdelt_chk(void) { beyond("FD_SET"); }

// ---- the same function under the name for 64 bit sizes ----
OUT int openat64(int d, const char *p, int f, ...) { va_list a; va_start(a, f); mode_t m = va_arg(a, int); va_end(a); return openat(d, p, f, m); }
OUT int creat64(const char *p, mode_t m) { return creat(p, m); }
OUT int fallocate64(int f, int m, off_t o, off_t l) { return fallocate(f, m, o, l); }
OUT int posix_fadvise64(int f, off_t o, off_t l, int a) { return posix_fadvise(f, o, l, a); }
OUT int fstatat64(int d, const char *p, struct stat *s, int f) { return fstatat(d, p, s, f); }
OUT int fstatfs64(int f, struct statfs *s) { return fstatfs(f, s); }
OUT int fstatvfs64(int f, struct statvfs *s) { return fstatvfs(f, s); }
OUT ssize_t sendfile64(int o, int i, off_t *at, size_t n) { return sendfile(o, i, at, n); }
OUT ssize_t preadv64(int f, const struct iovec *v, int c, off_t o) { return preadv(f, v, c, o); }
OUT ssize_t pwritev64(int f, const struct iovec *v, int c, off_t o) { return pwritev(f, v, c, o); }
OUT int prlimit64(pid_t p, int w, const struct rlimit *n, struct rlimit *o) { return syscall(SYS_prlimit64, p, w, n, o); }
OUT int lockf64(int f, int c, off_t l) { return lockf(f, c, l); }
OUT int mkstemp64(char *t) { return mkstemp(t); }
OUT int mkostemp64(char *t, int f) { return mkostemp(t, f); }
OUT int mkstemps64(char *t, int n) { return mkstemps(t, n); }
OUT int mkostemps64(char *t, int n, int f) { return mkostemps(t, n, f); }
OUT time_t timegm64(struct tm *t) { return timegm(t); }
OUT time_t timelocal(struct tm *t) { return mktime(t); }

// ---- numbers from text in a locale ----
#define NUM(r, name, call, ch) OUT r name(const ch *s, ch **e, int b, void *l) { (void)l; return call(s, e, b); }
NUM(long, strtol_l, strtol, char)
NUM(unsigned long, strtoul_l, strtoul, char)
NUM(long, wcstol_l, wcstol, wchar_t)
NUM(unsigned long, wcstoul_l, wcstoul, wchar_t)
NUM(long long, wcstoll_l, wcstoll, wchar_t)
NUM(unsigned long long, wcstoull_l, wcstoull, wchar_t)
OUT double wcstod_l(const wchar_t *s, wchar_t **e, void *l) { (void)l; return wcstod(s, e); }
OUT float wcstof_l(const wchar_t *s, wchar_t **e, void *l) { (void)l; return wcstof(s, e); }
OUT long double wcstold_l(const wchar_t *s, wchar_t **e, void *l) { (void)l; return wcstold(s, e); }
OUT long long strtoq(const char *s, char **e, int b) { return strtoll(s, e, b); }
OUT unsigned long long strtouq(const char *s, char **e, int b) { return strtoull(s, e, b); }

// ---- signal sets of 8 bytes ----
// (32 to 34 are the C library's own here: never blocked)
#define OWN (7ull << 31)
OUT int sigemptyset64(uint64_t *s) { *s = 0; return 0; }
OUT int sigfillset64(uint64_t *s) { *s = ~0ull; return 0; }
static int sig(int n) { if (n < 1 || n > 64) { errno = EINVAL; return 0; } return 1; }
OUT int sigaddset64(uint64_t *s, int n) { if (!sig(n)) return -1; *s |= 1ull << (n - 1); return 0; }
OUT int sigdelset64(uint64_t *s, int n) { if (!sig(n)) return -1; *s &= ~(1ull << (n - 1)); return 0; }
OUT int sigismember64(const uint64_t *s, int n) { return sig(n) ? *s >> (n - 1) & 1 : -1; }
OUT int sigprocmask64(int how, const uint64_t *s, uint64_t *o) { uint64_t v = s ? *s & ~OWN : 0; return syscall(SYS_rt_sigprocmask, how, s ? &v : 0, o, 8); }
OUT int pthread_sigmask64(int how, const uint64_t *s, uint64_t *o) { int e = errno, r = sigprocmask64(how, s, o) ? errno : 0; errno = e; return r; }
OUT int sigpending64(uint64_t *s) { return syscall(SYS_rt_sigpending, s, 8); }
OUT int sigsuspend64(const uint64_t *s) { uint64_t v = *s & ~OWN; return syscall(SYS_rt_sigsuspend, &v, 8); }
OUT int sigtimedwait64(const uint64_t *s, siginfo_t *i, const struct timespec *t) { return syscall(SYS_rt_sigtimedwait, s, i, t, 8); }
OUT int sigwaitinfo64(const uint64_t *s, siginfo_t *i) { return sigtimedwait64(s, i, 0); }
OUT int sigwait64(const uint64_t *s, int *n) { int r; while ((r = sigtimedwait64(s, 0, 0)) < 0 && errno == EINTR) {} if (r < 0) return errno; *n = r; return 0; }
OUT int signalfd64(int f, const uint64_t *s, int fl) { return syscall(SYS_signalfd4, f, s, 8, fl); }
OUT int sigaction64(int n, const void *a, void *o) { return bionic_sigaction ? bionic_sigaction(n, a, o) : (errno = ENOSYS, -1); }
OUT int epoll_pwait64(int f, struct epoll_event *e, int n, int t, const uint64_t *m) { return syscall(SYS_epoll_pwait, f, e, n, t, m, 8); }
OUT int epoll_pwait2(int f, struct epoll_event *e, int n, const struct timespec *t, const uint64_t *m) { return syscall(441, f, e, n, t, m, 8); }
OUT int pselect64(int n, fd_set *r, fd_set *w, fd_set *x, const struct timespec *t, const uint64_t *m)
{
	struct timespec left; struct { const void *p; size_t n; } d = { m, 8 };
	if (t) left = *t;
	return syscall(SYS_pselect6, n, r, w, x, t ? &left : 0, m ? &d : 0);
}

// ---- threads and waiting ----
struct last { void (*f)(void *); void *o; struct last *next; };
static pthread_key_t lasts; static pthread_once_t lasts_once = PTHREAD_ONCE_INIT;
static void run_lasts(void *p)
{
	for (struct last *l = p; l;) { struct last *n = l->next; l->f(l->o); free(l); l = n; }
}
static void make_lasts(void) { pthread_key_create(&lasts, run_lasts); }
OUT int __cxa_thread_atexit_impl(void (*f)(void *), void *o, void *lib)
{
	(void)lib;
	struct last *l = malloc(sizeof *l);
	if (!l) return -1;
	pthread_once(&lasts_once, make_lasts);
	*l = (struct last){ f, o, pthread_getspecific(lasts) };
	return pthread_setspecific(lasts, l) ? -1 : 0;
}
OUT int __register_atfork(void (*a)(void), void (*b)(void), void (*c)(void), void *lib) { (void)lib; return pthread_atfork(a, b, c); }
/* the number of a thread lies in musl's own description of it; asked only when that is so for this thread */
OUT pid_t pthread_gettid_np(pthread_t t)
{
	const char *me = (const char *)pthread_self();
	if (!t) return -1;
	if (pthread_equal(t, pthread_self())) return gettid();
	return *(const int *)(me + 0x20) == gettid() ? *(const int *)((const char *)t + 0x20) : -1;
}
/* "no thread" is an answer on Android, and the end of the program with musl */
OUT int bionic_pthread_setname_np(pthread_t t, const char *n) { return !t ? ENOENT : strlen(n) > 15 ? ERANGE : pthread_setname_np(t, n); }
OUT int bionic_pthread_getname_np(pthread_t t, char *n, size_t l) { return !t ? ENOENT : l < 16 ? ERANGE : pthread_getname_np(t, n, l); }
OUT int bionic_pthread_kill(pthread_t t, int sig) { return t ? pthread_kill(t, sig) : ESRCH; }
OUT int bionic_pthread_join(pthread_t t, void **r) { return t ? pthread_join(t, r) : ESRCH; }
OUT int bionic_pthread_detach(pthread_t t) { return t ? pthread_detach(t) : ESRCH; }
OUT int bionic_pthread_getschedparam(pthread_t t, int *p, struct sched_param *s) { return t ? pthread_getschedparam(t, p, s) : ESRCH; }
OUT int bionic_pthread_setschedparam(pthread_t t, int p, const struct sched_param *s) { return t ? pthread_setschedparam(t, p, s) : ESRCH; }

static int64_t ns(const struct timespec *t) { return t->tv_sec * 1000000000ll + t->tv_nsec; }
static int64_t now(int c) { struct timespec t; clock_gettime(c, &t); return ns(&t); }
static struct timespec at(int64_t n) { return (struct timespec){ n / 1000000000, n % 1000000000 }; }
OUT int sem_clockwait(void *s, int c, const struct timespec *t)
{
	struct timespec r = c == CLOCK_REALTIME ? *t : at(ns(t) - now(c) + now(CLOCK_REALTIME));
	if (r.tv_sec < 0) r = (struct timespec){ 0, 0 };
	return bionic_sem_timedwait(s, &r);
}
OUT int sem_timedwait_monotonic_np(void *s, const struct timespec *t) { return sem_clockwait(s, CLOCK_MONOTONIC, t); }

/* The layer keeps a pointer to the real object in the first word of Android's smaller one. The functions it forgot
 * went to musl with Android's object and read the pointer itself: SDL's games took a number out of it for "how often
 * was I told to pause" and waited for ever. */
WEAK int bionic_pthread_rwlock_unlock(void *);
#define REAL(o) (*(void **)(o))
static void *lock_of(void *l)
{
	if (!__atomic_load_n((void **)l, __ATOMIC_ACQUIRE)) { // PTHREAD_RWLOCK_INITIALIZER, never used yet
		bionic_pthread_rwlock_rdlock(l);
		bionic_pthread_rwlock_unlock(l);
	}
	return REAL(l);
}
OUT int bionic_sem_getvalue(void *s, int *v) { return sem_getvalue(REAL(s), v); }
OUT int bionic_pthread_rwlock_tryrdlock(void *l) { return pthread_rwlock_tryrdlock(lock_of(l)); }
OUT int bionic_pthread_rwlock_trywrlock(void *l) { return pthread_rwlock_trywrlock(lock_of(l)); }
OUT int bionic_pthread_rwlock_timedrdlock(void *l, const struct timespec *t) { return pthread_rwlock_timedrdlock(lock_of(l), t); }
OUT int bionic_pthread_rwlock_timedwrlock(void *l, const struct timespec *t) { return pthread_rwlock_timedwrlock(lock_of(l), t); }
OUT int bionic_pthread_mutex_timedlock(void *m, const struct timespec *t)
{
	const int e = bionic_pthread_mutex_trylock(m); // (this also makes the real one)
	return e == EBUSY ? pthread_mutex_timedlock(REAL(m), t) : e;
}
OUT int bionic_pthread_mutexattr_gettype(void *a, int *v) { return pthread_mutexattr_gettype(REAL(a), v); }
OUT int bionic_pthread_mutexattr_getpshared(void *a, int *v) { return pthread_mutexattr_getpshared(REAL(a), v); }
OUT int bionic_pthread_mutexattr_setpshared(void *a, int v) { return pthread_mutexattr_setpshared(REAL(a), v); }
OUT int bionic_pthread_mutexattr_getprotocol(void *a, int *v) { return pthread_mutexattr_getprotocol(REAL(a), v); }
OUT int bionic_pthread_mutexattr_setprotocol(void *a, int v) { return pthread_mutexattr_setprotocol(REAL(a), v); }
OUT int bionic_pthread_condattr_getclock(void *a, clockid_t *v) { return pthread_condattr_getclock(REAL(a), v); }
OUT int bionic_pthread_condattr_getpshared(void *a, int *v) { return pthread_condattr_getpshared(REAL(a), v); }
OUT int bionic_pthread_condattr_setpshared(void *a, int v) { return pthread_condattr_setpshared(REAL(a), v); }
OUT int bionic_pthread_attr_getguardsize(void *a, size_t *v) { return pthread_attr_getguardsize(REAL(a), v); }
OUT int bionic_pthread_attr_setguardsize(void *a, size_t v) { return pthread_attr_setguardsize(REAL(a), v); }
OUT int bionic_pthread_attr_getinheritsched(void *a, int *v) { return pthread_attr_getinheritsched(REAL(a), v); }
OUT int bionic_pthread_attr_setinheritsched(void *a, int v) { return pthread_attr_setinheritsched(REAL(a), v); }
OUT int bionic_pthread_attr_getscope(void *a, int *v) { (void)a; *v = PTHREAD_SCOPE_SYSTEM; return 0; }
OUT int bionic_pthread_attr_setscope(void *a, int v) { (void)a; return v == PTHREAD_SCOPE_SYSTEM ? 0 : ENOTSUP; }
OUT int bionic_pthread_attr_setstack(void *a, void *at, size_t size) { return pthread_attr_setstack(REAL(a), at, size); }
OUT int bionic_pthread_attr_setstackaddr(void *a, void *at) { (void)a; (void)at; return ENOSYS; }

OUT int pthread_mutex_clocklock(void *m, int c, const struct timespec *t)
{
	int64_t nap = 50000;
	for (;;) {
		int r = bionic_pthread_mutex_trylock(m);
		if (r != EBUSY) return r;
		int64_t left = ns(t) - now(c);
		if (left <= 0) return ETIMEDOUT;
		struct timespec z = at(left < nap ? left : nap);
		nanosleep(&z, 0);
		if (nap < 1000000) nap *= 2;
	}
}
OUT int pthread_mutex_timedlock_monotonic_np(void *m, const struct timespec *t) { return pthread_mutex_clocklock(m, CLOCK_MONOTONIC, t); }
OUT int pthread_mutex_lock_timeout_np(void *m, unsigned ms) { struct timespec t = at(now(CLOCK_MONOTONIC) + ms * 1000000ll); int r = pthread_mutex_clocklock(m, CLOCK_MONOTONIC, &t); return r == ETIMEDOUT ? EBUSY : r; }
// (the layer has no way to give up on these: they wait)
OUT int pthread_rwlock_clockrdlock(void *l, int c, const struct timespec *t) { (void)c; (void)t; return bionic_pthread_rwlock_rdlock(l); }
OUT int pthread_rwlock_clockwrlock(void *l, int c, const struct timespec *t) { (void)c; (void)t; return bionic_pthread_rwlock_wrlock(l); }
OUT int pthread_rwlock_timedrdlock_monotonic_np(void *l, const struct timespec *t) { (void)t; return bionic_pthread_rwlock_rdlock(l); }
OUT int pthread_rwlock_timedwrlock_monotonic_np(void *l, const struct timespec *t) { (void)t; return bionic_pthread_rwlock_wrlock(l); }

// ---- the system ----
OUT int close_range(unsigned a, unsigned b, int f) { return syscall(436, a, b, f); }
OUT int pidfd_open(pid_t p, unsigned f) { return syscall(434, p, f); }
OUT int pidfd_send_signal(int f, int s, siginfo_t *i, unsigned fl) { return syscall(424, f, s, i, fl); }
OUT ssize_t process_madvise(int f, const struct iovec *v, size_t n, int a, unsigned fl) { return syscall(440, f, v, n, a, fl); }
OUT cpu_set_t *__sched_cpualloc(size_t n) { return calloc((n + 63) / 64, 8); }
OUT void __sched_cpufree(cpu_set_t *s) { free(s); }
OUT void *pvalloc(size_t n) { size_t p = 4096; return memalign(p, (n + p - 1) & ~(p - 1)); }
struct info { size_t v[10]; };
OUT struct info mallinfo(void) { return (struct info){ { 0 } }; }
OUT struct info mallinfo2(void) { return (struct info){ { 0 } }; }
OUT int malloc_info(int o, FILE *f) { (void)o; (void)f; errno = ENOTSUP; return -1; }
OUT int mallopt(int a, int b) { (void)a; (void)b; return 1; }
OUT int android_mallopt(int a, void *b, size_t n) { (void)a; (void)b; (void)n; errno = ENOTSUP; return 0; }
OUT int backtrace(void **b, int n) { (void)b; (void)n; return 0; }
OUT char **backtrace_symbols(void *const *b, int n) { (void)b; (void)n; return calloc(1, sizeof(char *)); }
OUT void backtrace_symbols_fd(void *const *b, int n, int f) { (void)b; (void)n; (void)f; }
OUT int __res_init(void) { return res_init(); }
OUT int __dn_expand(const unsigned char *m, const unsigned char *e, const unsigned char *s, char *d, int n) { return dn_expand(m, e, s, d, n); }

// who owns a file number: not kept here
OUT uint64_t android_fdsan_create_owner_tag(int kind, uint64_t t) { return (uint64_t)kind << 56 | (t & 0xffffffffffffffull); }
OUT void android_fdsan_exchange_owner_tag(int f, uint64_t a, uint64_t b) { (void)f; (void)a; (void)b; }
OUT int android_fdsan_close_with_tag(int f, uint64_t t) { (void)t; return close(f); }
OUT uint64_t android_fdsan_get_owner_tag(int f) { (void)f; return 0; }
OUT const char *android_fdsan_get_tag_type(uint64_t t) { (void)t; return "native object of unknown type"; }
OUT uint64_t android_fdsan_get_tag_value(uint64_t t) { return t & 0xffffffffffffffull; }
OUT int android_fdsan_get_error_level(void) { return 0; }
OUT int android_fdsan_set_error_level(int l) { (void)l; return 0; }
OUT int android_fdsan_set_error_level_from_property(int l) { (void)l; return 0; }
OUT _Bool android_fdtrack_get_enabled(void) { return 0; }
OUT _Bool android_fdtrack_set_enabled(_Bool b) { (void)b; return 0; }

// what Java's Build says (it sets NOXEN_SDK): Facebook ends itself when the
// native side says another version than its own least one
static int level(void) { const char *e = getenv("NOXEN_SDK"); int n = e ? atoi(e) : 0; return n > 0 ? n : 30; }
struct prop { const char *k, *v; };
static char sdk_text[12];
static const struct prop props[] = {
	{"ro.build.version.sdk", sdk_text}, {"ro.build.version.codename", "REL"}, {"ro.build.version.preview_sdk", "0"},
	{"ro.build.type", "user"}, {"ro.build.tags", "release-keys"}, {"ro.product.cpu.abi", "arm64-v8a"},
	{"ro.product.cpu.abilist", "arm64-v8a"}, {"ro.product.cpu.abilist64", "arm64-v8a"}, {"ro.arch", "arm64"},
	{"ro.product.brand", "google"}, {"ro.zygote", "zygote64"}, {"ro.dalvik.vm.native.bridge", "0"},
};
static const struct prop *own_prop(const char *k)
{
	for (size_t i = 0; i < sizeof props / sizeof *props; i++)
		if (!strcmp(props[i].k, k)) {
			snprintf(sdk_text, sizeof sdk_text, "%d", level());
			return &props[i];
		}
	return NULL;
}
static _Bool is_own(const void *p) { return (uintptr_t)p >= (uintptr_t)props && (uintptr_t)p < (uintptr_t)(props + sizeof props / sizeof *props); }
WEAK void *dlsym(void *, const char *);
#define NEXT(n) (dlsym ? dlsym((void *)-1 /* RTLD_NEXT */, n) : NULL)
static const void *old_find(const char *k) { static const void *(*f)(const char *); if (!f) f = (const void *(*)(const char *))NEXT("bionic___system_property_find"); return f ? f(k) : NULL; }
static int old_read(const void *p, char *k, char *v) { static int (*f)(const void *, char *, char *); if (!f) f = (int (*)(const void *, char *, char *))NEXT("bionic___system_property_read"); return f ? f(p, k, v) : 0; }
OUT const void *__system_property_find(const char *k) { const struct prop *p = own_prop(k); return p ? p : old_find(k); }
OUT const void *bionic___system_property_find(const char *k) { return __system_property_find(k); }
OUT int __system_property_read(const void *p, char *k, char *v)
{
	if (is_own(p)) {
		const struct prop *o = p;
		if (k) strcpy(k, o->k);
		return sprintf(v, "%s", o->v);
	}
	return p ? old_read(p, k, v) : 0;
}
OUT int bionic___system_property_read(const void *p, char *k, char *v) { return __system_property_read(p, k, v); }
OUT int __system_property_get(const char *k, char *v)
{
	const struct prop *p = own_prop(k);
	static int (*next)(const char *, char *);
	if (p) return sprintf(v, "%s", p->v);
	if (!next) next = (int (*)(const char *, char *))NEXT("__system_property_get");
	*v = 0;
	return next ? next(k, v) : 0;
}
// the linker asks for a name with this in front of it first
OUT int bionic___system_property_get(const char *k, char *v) { return __system_property_get(k, v); }
OUT int android_get_device_api_level(void) { return level(); }
OUT int android_get_application_target_sdk_version(void) { return level(); }
OUT void __system_property_read_callback(const void *p, void (*f)(void *, const char *, const char *, uint32_t), void *c)
{
	char n[256] = "", v[92] = "";
	__system_property_read(p, n, v);
	f(c, n, v, 0);
}
OUT int __system_property_foreach(void (*f)(const void *, void *), void *c) { (void)f; (void)c; return 0; }
OUT int __system_property_set(const char *k, const char *v) { (void)k; (void)v; return 0; }
OUT uint32_t __system_property_serial(const void *p) { (void)p; return 0; }
OUT uint32_t __system_property_area_serial(void) { return 0; }
OUT _Bool __system_property_wait(const void *p, uint32_t o, uint32_t *n, const struct timespec *t) { (void)p; (void)o; (void)n; if (t) nanosleep(t, 0); else pause(); return 0; }

// ---- libandroid ----
OUT void ATrace_beginSection(const char *n) { (void)n; }
OUT void ATrace_endSection(void) {}
OUT void ATrace_beginAsyncSection(const char *n, int32_t c) { (void)n; (void)c; }
OUT void ATrace_endAsyncSection(const char *n, int32_t c) { (void)n; (void)c; }
OUT void ATrace_setCounter(const char *n, int64_t v) { (void)n; (void)v; }
OUT int android_setsocknetwork(uint64_t n, int f) { (void)n; (void)f; return 0; }
OUT int android_setprocnetwork(uint64_t n) { (void)n; return 0; }
OUT int android_getaddrinfofornetwork(uint64_t n, const char *h, const char *s, const struct addrinfo *q, struct addrinfo **r) { (void)n; return bionic_getaddrinfo ? bionic_getaddrinfo(h, s, q, r) : getaddrinfo(h, s, q, r); }
OUT int ASharedMemory_create(const char *n, size_t l)
{
	int f = memfd_create(n ? n : "shared", MFD_CLOEXEC);
	if (f >= 0 && ftruncate(f, l)) { close(f); return -1; }
	return f;
}
OUT size_t ASharedMemory_getSize(int f) { struct stat s; return fstat(f, &s) ? 0 : (size_t)s.st_size; }
OUT int ASharedMemory_setProt(int f, int p) { (void)f; (void)p; return 0; }

// The screen's beat for native code (games, Flutter): 60 a second, on the
// looper of the thread that asks
WEAK void *ALooper_forThread(void);
WEAK int ALooper_addFd(void *, int, int, int, int (*)(int, int, void *), void *);
#define BEAT 16666667ll
struct frame { int64_t now; };
struct call { void *f, *data; int kind; int64_t when; struct call *next; };
struct choreo { int fd; struct call *calls; };
static _Thread_local struct choreo *mine;

static void arm(struct choreo *c)
{
	int64_t first = INT64_MAX, n = now(CLOCK_MONOTONIC);
	for (struct call *k = c->calls; k; k = k->next) if (k->when < first) first = k->when;
	if (!c->calls) return;
	if (first < n) first = n;
	struct itimerspec t = { .it_value = at((first / BEAT + 1) * BEAT) };
	timerfd_settime(c->fd, TFD_TIMER_ABSTIME, &t, 0);
}
static int beat(int fd, int ev, void *p)
{
	(void)ev;
	struct choreo *c = p; uint64_t n;
	if (read(fd, &n, 8) != 8) return 1;
	struct frame f = { now(CLOCK_MONOTONIC) / BEAT * BEAT };
	struct call *due = 0, **last = &due, **k = &c->calls;
	while (*k) {
		if ((*k)->when <= f.now) { *last = *k; *k = (*k)->next; last = &(*last)->next; *last = 0; }
		else k = &(*k)->next;
	}
	while (due) {
		struct call *d = due; due = d->next;
		if (d->kind == 2) ((void (*)(const void *, void *))d->f)(&f, d->data);
		else ((void (*)(int64_t, void *))d->f)(f.now, d->data);
		free(d);
	}
	arm(c);
	return 1;
}
OUT void *AChoreographer_getInstance(void)
{
	if (mine) return mine;
	void *l = ALooper_forThread ? ALooper_forThread() : 0;
	if (!l) return 0;
	struct choreo *c = calloc(1, sizeof *c);
	if (!c) return 0;
	c->fd = timerfd_create(CLOCK_MONOTONIC, TFD_CLOEXEC | TFD_NONBLOCK);
	// -2: a function is called for it; 1: there is something to read
	if (c->fd < 0 || ALooper_addFd(l, c->fd, -2, 1, beat, c) != 1) { if (c->fd >= 0) close(c->fd); free(c); return 0; }
	return mine = c;
}
static void ask(struct choreo *c, void *f, void *data, int kind, int64_t ms)
{
	struct call *k = malloc(sizeof *k), **e = &c->calls;
	if (!k) return;
	*k = (struct call){ f, data, kind, ms > 0 ? now(CLOCK_MONOTONIC) + ms * 1000000 : 0, 0 };
	while (*e) e = &(*e)->next;
	*e = k;
	arm(c);
}
OUT void AChoreographer_postFrameCallback(void *c, void *f, void *d) { ask(c, f, d, 0, 0); }
OUT void AChoreographer_postFrameCallback64(void *c, void *f, void *d) { ask(c, f, d, 0, 0); }
OUT void AChoreographer_postFrameCallbackDelayed(void *c, void *f, void *d, long ms) { ask(c, f, d, 0, ms); }
OUT void AChoreographer_postFrameCallbackDelayed64(void *c, void *f, void *d, uint32_t ms) { ask(c, f, d, 0, ms); }
OUT void AChoreographer_postVsyncCallback(void *c, void *f, void *d) { ask(c, f, d, 2, 0); }
OUT void AChoreographer_registerRefreshRateCallback(void *c, void (*f)(int64_t, void *), void *d) { (void)c; f(BEAT, d); }
OUT void AChoreographer_unregisterRefreshRateCallback(void *c, void *f, void *d) { (void)c; (void)f; (void)d; }
OUT int64_t AChoreographerFrameCallbackData_getFrameTimeNanos(const struct frame *f) { return f->now; }
OUT size_t AChoreographerFrameCallbackData_getFrameTimelinesLength(const struct frame *f) { (void)f; return 1; }
OUT size_t AChoreographerFrameCallbackData_getPreferredFrameTimelineIndex(const struct frame *f) { (void)f; return 0; }
OUT int64_t AChoreographerFrameCallbackData_getFrameTimelineVsyncId(const struct frame *f, size_t i) { (void)i; return f->now / BEAT; }
OUT int64_t AChoreographerFrameCallbackData_getFrameTimelineExpectedPresentationTimeNanos(const struct frame *f, size_t i) { (void)i; return f->now + 2 * BEAT; }
OUT int64_t AChoreographerFrameCallbackData_getFrameTimelineDeadlineNanos(const struct frame *f, size_t i) { (void)i; return f->now + BEAT; }

/* Android gives a thread 1 MB of stack, musl 128 KB: Flutter's own thread ran
 * out of it 587 calls deep, building its first page */
__attribute__((constructor)) static void stacks(void)
{
	pthread_attr_t a;

	if (pthread_attr_init(&a))
		return;
	if (!pthread_attr_setstacksize(&a, 1024 * 1024))
		pthread_setattr_default_np(&a);
	pthread_attr_destroy(&a);
}

// ---- the log, as Android 11 has it (Facebook's libraries ask for it) ----
WEAK int __android_log_write(int, const char *, const char *);
struct log_message { size_t size; int32_t buffer, priority; const char *tag, *file; uint32_t line; const char *message; };
static void log_plain(const struct log_message *m)
{
	if (__android_log_write)
		__android_log_write(m->priority, m->tag ? m->tag : "", m->message ? m->message : "");
	else
		fprintf(stderr, "%s: %s\n", m->tag ? m->tag : "", m->message ? m->message : "");
}
static void (*log_to)(const struct log_message *) = log_plain;
static void (*log_abort)(const char *);
static int log_least = 2; // ANDROID_LOG_VERBOSE; "default" (1) shows as INFO there
OUT void __android_log_write_log_message(struct log_message *m) { if (m->priority >= log_least) log_to(m); }
OUT void __android_log_logd_logger(const struct log_message *m) { log_plain(m); }
OUT void __android_log_stderr_logger(const struct log_message *m) { fprintf(stderr, "%s: %s\n", m->tag ? m->tag : "", m->message ? m->message : ""); }
OUT void __android_log_set_logger(void (*f)(const struct log_message *)) { log_to = f ? f : log_plain; }
OUT void __android_log_set_aborter(void (*f)(const char *)) { log_abort = f; }
OUT void __android_log_call_aborter(const char *why)
{
	if (log_abort)
		log_abort(why);
	fprintf(stderr, "abort: %s\n", why ? why : "");
	abort();
}
OUT int __android_log_set_minimum_priority(int p) { int old = log_least; log_least = p; return old; }
OUT int __android_log_get_minimum_priority(void) { return log_least; }
OUT void __android_log_set_default_tag(const char *t) { (void)t; }

// ---- small things of Android's libc ----
OUT void arc4random_buf(void *to, size_t n)
{
	uint8_t *p = to;
	while (n) {
		size_t k = n > 256 ? 256 : n;
		if (getentropy(p, k))
			abort();
		p += k;
		n -= k;
	}
}
OUT uint32_t arc4random(void) { uint32_t n; arc4random_buf(&n, sizeof n); return n; }
OUT uint32_t arc4random_uniform(uint32_t top)
{
	uint32_t n, least = top < 2 ? 0 : -top % top;
	if (top < 2)
		return 0;
	do n = arc4random(); while (n < least);
	return n % top;
}
OUT const char *getprogname(void) { return program_invocation_short_name; }
OUT void setprogname(const char *n) { (void)n; }
struct fun { void *c; int (*r)(void *, char *, int); int (*w)(void *, const char *, int); off_t (*s)(void *, off_t, int); int (*x)(void *); };
static ssize_t fun_r(void *p, char *b, size_t n) { struct fun *f = p; return f->r ? f->r(f->c, b, n > INT32_MAX ? INT32_MAX : (int)n) : -1; }
static ssize_t fun_w(void *p, const char *b, size_t n) { struct fun *f = p; int k = f->w ? f->w(f->c, b, n > INT32_MAX ? INT32_MAX : (int)n) : -1; return k < 0 ? 0 : k; }
static int fun_s(void *p, off_t *at, int how) { struct fun *f = p; off_t k = f->s ? f->s(f->c, *at, how) : -1; if (k < 0) return -1; *at = k; return 0; }
static int fun_x(void *p) { struct fun *f = p; int k = f->x ? f->x(f->c) : 0; free(f); return k; }
OUT FILE *funopen(void *c, int (*r)(void *, char *, int), int (*w)(void *, const char *, int), off_t (*s)(void *, off_t, int), int (*x)(void *))
{
	struct fun *f = malloc(sizeof *f);
	FILE *o;
	if (!f)
		return NULL;
	*f = (struct fun){c, r, w, s, x};
	o = fopencookie(f, r && w ? "r+" : w ? "w" : "r", (cookie_io_functions_t){fun_r, fun_w, fun_s, fun_x});
	if (!o)
		free(f);
	return o;
}
/* a walk through folders: said to be not there, and the app goes on without */
OUT void *fts_open(char *const *p, int how, void *cmp) { (void)p; (void)how; (void)cmp; errno = ENOSYS; return NULL; }
OUT void *fts_read(void *f) { (void)f; errno = 0; return NULL; }
OUT int fts_close(void *f) { (void)f; return 0; }
OUT int sync_merge(const char *n, int a, int b) { (void)n; (void)a; (void)b; errno = ENOSYS; return -1; }
OUT void ANativeActivity_finish(void *a) { (void)a; }

// ---- more of EGL and GLES, which Android's libraries name directly ----
WEAK void *eglGetProcAddress(const char *);
#define GL(n) ({ static void *f; if (!f && eglGetProcAddress) f = eglGetProcAddress(n); f; })
OUT unsigned eglDestroySyncKHR(void *d, void *s) { unsigned (*f)(void *, void *) = GL("eglDestroySyncKHR"); return f ? f(d, s) : 0; }
OUT int eglClientWaitSyncKHR(void *d, void *s, int how, uint64_t ns_) { int (*f)(void *, void *, int, uint64_t) = GL("eglClientWaitSyncKHR"); return f ? f(d, s, how, ns_) : 0; }
OUT void glEGLImageTargetTexture2DOES(unsigned t, void *i) { void (*f)(unsigned, void *) = GL("glEGLImageTargetTexture2DOES"); if (f) f(t, i); }

// ---- not here: protected video and pictures from a camera's queue. The app
// is told so, and has its own way without them ----
#define GONE(n) OUT long n(void) { return -10000; } /* AMEDIA_ERROR_UNKNOWN */
#define NONE(n) OUT void *n(void) { return NULL; }
GONE(AImageReader_acquireNextImageAsync) GONE(AImageReader_acquireLatestImage) GONE(AImageReader_getWindow) GONE(AImageReader_new)
GONE(AImageReader_newWithUsage) GONE(AImageReader_setImageListener) GONE(AImage_getHardwareBuffer)
NONE(AImageReader_delete) NONE(AImage_delete) NONE(AImage_deleteAsync) NONE(ANativeWindow_toSurface)
NONE(AMediaCrypto_new) NONE(AMediaCrypto_delete) NONE(AMediaCrypto_isCryptoSchemeSupported)
NONE(AMediaDrm_createByUUID) NONE(AMediaDrm_isCryptoSchemeSupported) NONE(AMediaDrm_release)
GONE(AMediaDrm_closeSession) GONE(AMediaDrm_getKeyRequest) GONE(AMediaDrm_getKeyRequestWithDefaultUrlAndType) GONE(AMediaDrm_getProvisionRequest)
GONE(AMediaDrm_openSession) GONE(AMediaDrm_provideKeyResponse) GONE(AMediaDrm_provideProvisionResponse) GONE(AMediaDrm_setOnEventListener)
GONE(AMediaDrm_setOnExpirationUpdateListener) GONE(AMediaDrm_setOnKeysChangeListener) GONE(AMediaDrm_setPropertyByteArray) GONE(AMediaDrm_setPropertyString)
OUT int AHardwareBuffer_recvHandleFromUnixSocket(int s, void **b) { (void)s; *b = NULL; return -ENOSYS; }
OUT int AHardwareBuffer_sendHandleToUnixSocket(const void *b, int s) { (void)b; (void)s; return -ENOSYS; }

// ---- the names under which Android's linker has its own functions in libdl ----
WEAK void *bionic_dlopen(const char *, int);
WEAK void *bionic_dlsym(void *, const char *);
WEAK int bionic_dlclose(void *);
WEAK char *bionic_dlerror(void);
WEAK int bionic_dladdr(const void *, void *);
WEAK void *bionic_android_dlopen_ext(const char *, int, const void *);
OUT void *__loader_dlopen(const char *f, int how, const void *who) { (void)who; return bionic_dlopen ? bionic_dlopen(f, how) : NULL; }
OUT void *__loader_android_dlopen_ext(const char *f, int how, const void *x, const void *who) { (void)who; return bionic_android_dlopen_ext ? bionic_android_dlopen_ext(f, how, x) : NULL; }
OUT void *__loader_dlsym(void *h, const char *n, const void *who) { (void)who; return bionic_dlsym ? bionic_dlsym(h, n) : NULL; }
OUT int __loader_dlclose(void *h) { return bionic_dlclose ? bionic_dlclose(h) : -1; }
OUT char *__loader_dlerror(void) { return bionic_dlerror ? bionic_dlerror() : NULL; }
OUT int __loader_dladdr(const void *a, void *i, const void *who) { (void)who; return bionic_dladdr ? bionic_dladdr(a, i) : 0; }

/* EGL functions that libEGL.so has on Android itself; here they are asked for.
 * Without them a whole library does not load (Facebook's libscrollmerged.so) */
OUT void *eglCreateSyncKHR(void *d, unsigned type, const int32_t *a) {
	void *(*f)(void *, unsigned, const int32_t *) = GL("eglCreateSyncKHR");
	return f ? f(d, type, a) : NULL;
}
OUT unsigned eglGetSyncAttribKHR(void *d, void *sync, int32_t what, int32_t *v) {
	unsigned (*f)(void *, void *, int32_t, int32_t *) = GL("eglGetSyncAttribKHR");
	return f ? f(d, sync, what, v) : 0;
}
OUT unsigned eglSignalSyncKHR(void *d, void *sync, unsigned mode) {
	unsigned (*f)(void *, void *, unsigned) = GL("eglSignalSyncKHR");
	return f ? f(d, sync, mode) : 0;
}
/* no hardware buffers here (AHardwareBuffer_allocate says so too) */
OUT void *eglGetNativeClientBufferANDROID(const void *b) { (void)b; return NULL; }
