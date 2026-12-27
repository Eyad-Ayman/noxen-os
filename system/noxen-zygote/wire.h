/* what noxen-launch tells the zygote */
#include <errno.h>
#include <stdint.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

#define ZY_MAGIC 0x31475a4e
#define ZY_MAX (1 << 20)
/* stdin, stdout, stderr, user, mount and network namespace */
#define ZY_FDS 6

/* then `len` bytes: the folder, argv, environ, each ending in a zero */
struct zy_head {
	uint32_t magic, argc, envc, len;
	int32_t pgid;
};

/* The descriptors that came (closed again when there are more or fewer than
 * asked for is not needed: the caller ends), -1 at the end or on an error */
static inline int zy_recv(int s, void *b, size_t n, int *fds, int max)
{
	union { struct cmsghdr h; char c[CMSG_SPACE(sizeof(int) * ZY_FDS)]; } u;
	struct iovec io = { b, n };
	struct msghdr m = { .msg_iov = &io, .msg_iovlen = 1, .msg_control = u.c, .msg_controllen = sizeof u.c };
	ssize_t r;
	do r = recvmsg(s, &m, MSG_CMSG_CLOEXEC | MSG_WAITALL); while (r < 0 && errno == EINTR);
	if (r != (ssize_t)n)
		return -1;
	struct cmsghdr *c = CMSG_FIRSTHDR(&m);
	if (!c || c->cmsg_type != SCM_RIGHTS)
		return 0;
	int k = (c->cmsg_len - CMSG_LEN(0)) / sizeof(int);
	if (k > max)
		return -1;
	memcpy(fds, CMSG_DATA(c), k * sizeof(int));
	return k;
}

static inline int zy_send(int s, const void *b, size_t n, const int *fds, int k)
{
	union { struct cmsghdr h; char c[CMSG_SPACE(sizeof(int) * ZY_FDS)]; } u;
	memset(&u, 0, sizeof u);
	struct iovec io = { (void *)b, n };
	struct msghdr m = { .msg_iov = &io, .msg_iovlen = 1, .msg_control = u.c, .msg_controllen = CMSG_SPACE(sizeof(int) * k) };
	struct cmsghdr *c = CMSG_FIRSTHDR(&m);
	c->cmsg_level = SOL_SOCKET;
	c->cmsg_type = SCM_RIGHTS;
	c->cmsg_len = CMSG_LEN(sizeof(int) * k);
	memcpy(CMSG_DATA(c), fds, sizeof(int) * k);
	return sendmsg(s, &m, MSG_NOSIGNAL) == (ssize_t)n ? 0 : -1;
}

static inline int zy_read(int s, char *b, size_t n)
{
	while (n) {
		ssize_t r = read(s, b, n);
		if (r < 0 && errno == EINTR)
			continue;
		if (r <= 0)
			return -1;
		b += r;
		n -= r;
	}
	return 0;
}

static inline int zy_write(int s, const char *b, size_t n)
{
	while (n) {
		ssize_t r = send(s, b, n, MSG_NOSIGNAL);
		if (r < 0 && errno == EINTR)
			continue;
		if (r <= 0)
			return -1;
		b += r;
		n -= r;
	}
	return 0;
}
