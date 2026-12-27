/* noxen-launch FD PROGRAM ARGS...: runs in an app's sandbox and has the
 * zygote (see zygote.c) start PROGRAM there. It stays until the app ends.
 * Anything wrong before that: PROGRAM is started the usual way */
#define _GNU_SOURCE
#include <fcntl.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/time.h>
#include "wire.h"

extern char **environ;

static size_t put(char *b, size_t at, const char *s)
{
	size_t n = strlen(s) + 1;
	if (at + n > ZY_MAX)
		return at + ZY_MAX;
	memcpy(b + at, s, n);
	return at + n;
}

static int ask(int s, char **argv)
{
	static char b[ZY_MAX];
	char cwd[4096];
	struct zy_head h = { ZY_MAGIC, 0, 0, 0, getpgrp() };
	size_t at = put(b, 0, getcwd(cwd, sizeof cwd) ? cwd : "/");
	for (char **a = argv; *a; a++, h.argc++)
		if ((at = put(b, at, *a)) > ZY_MAX)
			return -1;
	for (char **e = environ; *e; e++, h.envc++)
		if ((at = put(b, at, *e)) > ZY_MAX)
			return -1;
	h.len = at;
	int fds[ZY_FDS] = { 0, 1, 2, open("/proc/self/ns/user", O_RDONLY | O_CLOEXEC), open("/proc/self/ns/mnt", O_RDONLY | O_CLOEXEC), open("/proc/self/ns/net", O_RDONLY | O_CLOEXEC) };
	for (int i = 0; i < ZY_FDS; i++)
		if (fds[i] < 0)
			return -1;
	if (zy_send(s, &h, sizeof h, fds, ZY_FDS) || zy_write(s, b, h.len))
		return -1;
	/* a zygote that does not answer is not waited for */
	struct pollfd p = { s, POLLIN, 0 };
	char k;
	return poll(&p, 1, 1500) == 1 && read(s, &k, 1) == 1 && k == 'k' ? 0 : -1;
}

int main(int argc, char **argv)
{
	if (argc < 3)
		return 2;
	int s = atoi(argv[1]);
	fcntl(s, F_SETFD, FD_CLOEXEC);
	if (ask(s, argv + 2)) {
		fprintf(stderr, "noxen-launch: no zygote, starting the usual way\n");
		/* too late an answer finds nobody */
		shutdown(s, SHUT_RDWR);
		execv(argv[2], argv + 2);
		return 127;
	}
	char x;
	while (read(s, &x, 1) > 0 || errno == EINTR)
		errno = 0;
	return 0;
}
