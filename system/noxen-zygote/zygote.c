/* NOXEN zygote: Android apps open without linking their libraries again.
 *
 * android-translation-layer needs 193 libraries (GTK, WebKit, Mesa, LLVM,
 * ART). Finding their symbols takes the dynamic linker 1.1 s of CPU on a
 * Cortex-A53, at every start of every app. Android has the same problem and
 * solves it with a process that has everything linked and forks: zygote.
 *
 * This library is preloaded into android-translation-layer. It stands in for
 * __libc_start_main, which runs when linking is done and before anything
 * else (no constructor, no thread, no file open yet), so a fork here is
 * clean. With NOXEN_ZYGOTE_FD set it waits there for apps to start; without
 * it the program starts as always.
 *
 * No app is started ahead of time and no app's code is in here.
 *
 * NOXEN_ZYGOTE_FD: a unix seqpacket socket only the shell has the other end
 * of. Each message brings one descriptor: a stream to noxen-launch, which
 * runs inside the app's sandbox and hands over its namespaces, its outputs,
 * its arguments and its environment. The forked process enters that sandbox
 * and gives up every capability before the app's code runs.
 *
 * And one repair: Android's libraries wake a thread that waits on a closed
 * connection with signal 34. musl keeps 34 for itself and refuses a handler
 * for it, but delivers it: the whole app died ("ended by signal 34", NewPipe
 * 26/12). Here both ends of it use a signal that is free.
 */
#define _GNU_SOURCE
#include <linux/sockios.h>
#include <sys/ioctl.h>
#include <sys/wait.h>
#include <stdio.h>
#include <errno.h>
#include <alloca.h>
#include <dlfcn.h>
#include <fcntl.h>
#include <linux/capability.h>
#include <sched.h>
#include <signal.h>
#include <pthread.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>
#include "wire.h"

#define TAKEN 34
#define FREE_ONE 50

int sigaction(int sig, const struct sigaction *restrict new, struct sigaction *restrict old)
{
	static int (*next)(int, const struct sigaction *, struct sigaction *);
	if (!next)
		next = (int (*)(int, const struct sigaction *, struct sigaction *))dlsym(RTLD_NEXT, "sigaction");
	return next(sig == TAKEN ? FREE_ONE : sig, new, old);
}

int pthread_kill(pthread_t t, int sig)
{
	static int (*next)(pthread_t, int);
	if (!next)
		next = (int (*)(pthread_t, int))dlsym(RTLD_NEXT, "pthread_kill");
	return next(t, sig == TAKEN ? FREE_ONE : sig);
}

typedef int (*start_t)(int (*)(int, char **, char **), int, char **, void (*)(void), void (*)(void), void (*)(void));

static int same(int fd, const char *own)
{
	struct stat a, b;
	return !fstat(fd, &a) && !stat(own, &b) && a.st_ino == b.st_ino && a.st_dev == b.st_dev;
}

static int enter(int fd, const char *own, int kind)
{
	return same(fd, own) ? 0 : setns(fd, kind);
}

/* In the new process: become what noxen-launch describes. 0: well */
static int become(int c, char ***argv_out, int *argc_out, size_t *words, char **auxv, size_t auxn)
{
	struct zy_head h;
	int fds[ZY_FDS];
	if (zy_recv(c, &h, sizeof h, fds, ZY_FDS) != ZY_FDS || h.magic != ZY_MAGIC)
		return -1;
	if (h.argc < 1 || h.argc > 256 || h.envc > 4096 || h.len < 1 || h.len > ZY_MAX)
		return -1;
	char *s = malloc(h.len + 1);
	char **v = calloc(h.argc + 1 + h.envc + 1 + auxn, sizeof *v);
	if (!s || !v || zy_read(c, s, h.len))
		return -1;
	s[h.len] = 0;
	char *p = s, *end = s + h.len;
	const char *cwd = p;
	p += strlen(p) + 1;
	size_t n = 0;
	for (uint32_t i = 0; i < h.argc + h.envc; i++) {
		if (p >= end)
			return -1;
		if (i == h.argc)
			v[n++] = 0;
		v[n++] = p;
		p += strlen(p) + 1;
	}
	if (!h.envc)
		v[n++] = 0;
	v[n++] = 0;
	memcpy(v + n, auxv, auxn * sizeof *v);

	/* the group the shell pauses and closes */
	if (setpgid(0, h.pgid))
		return -1;
	if (enter(fds[3], "/proc/self/ns/user", CLONE_NEWUSER) ||
	    enter(fds[5], "/proc/self/ns/net", CLONE_NEWNET) ||
	    enter(fds[4], "/proc/self/ns/mnt", CLONE_NEWNS))
		return -1;
	if (chdir(cwd) && chdir("/"))
		return -1;
	struct __user_cap_header_struct ch = { _LINUX_CAPABILITY_VERSION_3, 0 };
	struct __user_cap_data_struct cd[2] = { { 0 } };
	if (syscall(SYS_capset, &ch, cd) || prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0))
		return -1;
	/* another user namespace makes /proc/self root's */
	prctl(PR_SET_DUMPABLE, 1, 0, 0, 0);
	for (int i = 0; i < 3; i++)
		if (dup2(fds[i], i) < 0)
			return -1;
	for (int i = 0; i < ZY_FDS; i++)
		if (fds[i] > 2)
			close(fds[i]);
	*argv_out = v;
	*words = n + auxn;
	*argc_out = h.argc;
	return 0;
}

/* an app ended: the shell's log says how (a signal, an exit code) */
static void ended(int sig)
{
	(void)sig;
	int e = errno, st;
	pid_t p;
	while ((p = waitpid(-1, &st, WNOHANG)) > 0) {
		char b[96];
		int n = WIFSIGNALED(st) ? snprintf(b, sizeof b, "zygote: app process %d ended by signal %d\n", p, WTERMSIG(st))
					: snprintf(b, sizeof b, "zygote: app process %d ended with code %d\n", p, WEXITSTATUS(st));
		if (write(2, b, n) != n)
			break;
	}
	errno = e;
}

int __libc_start_main(int (*mainf)(int, char **, char **), int argc, char **argv, void (*a)(void), void (*b)(void), void (*c)(void))
{
	start_t real = (start_t)dlsym(RTLD_NEXT, "__libc_start_main");
	char **env = argv + argc + 1, *num = 0;
	for (char **e = env; *e; e++)
		if (!strncmp(*e, "NOXEN_ZYGOTE_FD=", 16))
			num = *e + 16;
	if (!num)
		return real(mainf, argc, argv, a, b, c);
	int ctl = atoi(num);
	if (ctl < 3)
		_exit(127);
	/* what the shell had open without close-on-exec (its GPU, 24/12) is not
	 * for the apps: only the three outputs and the socket stay */
	if (ctl > 3)
		syscall(SYS_close_range, 3u, (unsigned)ctl - 1, 0u);
	syscall(SYS_close_range, (unsigned)ctl + 1, ~0u, 0u);
	fcntl(ctl, F_SETFD, FD_CLOEXEC);
	char **auxv = env;
	while (*auxv)
		auxv++;
	auxv++;
	size_t auxn = 0;
	while (auxv[auxn])
		auxn += 2;
	auxn += 2;
	/* (PR_SET_PDEATHSIG would fire when the thread that started this ends:
	 * the closed socket says that the shell is gone) */
	struct sigaction sa = { .sa_handler = ended, .sa_flags = SA_RESTART | SA_NOCLDSTOP };
	sigaction(SIGCHLD, &sa, 0);
	for (;;) {
		char x;
		int fd;
		int r = zy_recv(ctl, &x, 1, &fd, 1);
		if (r < 0)
			_exit(0);
		if (r != 1)
			continue;
		pid_t p = fork();
		if (p) {
			close(fd);
			continue;
		}
		close(ctl);
		signal(SIGCHLD, SIG_DFL);
		char **av;
		int ac;
		size_t words;
		if (become(fd, &av, &ac, &words, auxv, auxn) || write(fd, "k", 1) != 1)
			_exit(127);
		/* open until the app ends: noxen-launch waits for that. The other
		 * way round, noxen-launch gone (the sandbox closed) ends the app:
		 * it writes nothing more, so all that can come is the hang-up */
		int hi = fcntl(fd, F_DUPFD_CLOEXEC, 200);
		if (hi < 0)
			_exit(127);
		close(fd);
		/* noxen-launch taking the "k" is news on this socket too, and news
		 * ends the app: on a busy tablet it read later than the lines below
		 * ran, and one start in three ended at once (26/12). First it has
		 * read, then the socket is watched */
		int left = 1;
		for (int i = 0; i < 3000 && !ioctl(hi, SIOCOUTQ, &left) && left > 0; i++)
			usleep(500);
		if (fcntl(hi, F_SETOWN, getpid()) || fcntl(hi, F_SETSIG, SIGKILL) ||
		    fcntl(hi, F_SETFL, O_RDWR | O_ASYNC))
			_exit(127);
		/* on the stack: musl takes the place of this list for the top of the
		 * main thread's stack, and ART asks it where that is */
		char **st = alloca(words * sizeof *st);
		memcpy(st, av, words * sizeof *st);
		free(av);
		return real(mainf, ac, st, a, b, c);
	}
}
