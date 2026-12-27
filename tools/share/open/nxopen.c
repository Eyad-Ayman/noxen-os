// NOXEN OS, GPLv3. Opens the parts of an install ZIP that was locked for one
// tablet: AES-256, with a key made of that tablet's own number (NX_ID). The
// number is in no file of the ZIP: whoever has only the ZIP has nothing.
//   nxopen < part.nx > part          part.nx: "NXE1", 16 bytes salt, the rest
#include <stddef.h>
#include <string.h>
typedef unsigned char u8;
long read(int, void *, size_t), write(int, const void *, size_t);
char *getenv(const char *);
void *EVP_CIPHER_CTX_new(void);
const void *EVP_aes_256_ctr(void), *EVP_sha256(void);
int EVP_EncryptInit_ex(void *, const void *, void *, const u8 *, const u8 *), EVP_EncryptUpdate(void *, u8 *, int *, const u8 *, int);
#ifdef __ANDROID__  // the recovery's library counts in other types
int PKCS5_PBKDF2_HMAC(const char *, size_t, const u8 *, size_t, unsigned, const void *, size_t, u8 *);
#else
int PKCS5_PBKDF2_HMAC(const char *, int, const u8 *, int, int, const void *, int, u8 *);
#endif
static u8 in[1 << 18], out[1 << 18];

int main(void) {
	u8 h[20], k[48];
	const char *id = getenv("NX_ID");
	size_t n = 0;
	long r;
	int l;
	while (n < sizeof h && (r = read(0, h + n, sizeof h - n)) > 0) n += r;
	if (n < sizeof h || memcmp(h, "NXE1", 4) || !id || !*id) return 2;
	if (!PKCS5_PBKDF2_HMAC(id, strlen(id), h + 4, 16, 60000, EVP_sha256(), sizeof k, k)) return 3;
	void *c = EVP_CIPHER_CTX_new();
	if (!c || !EVP_EncryptInit_ex(c, EVP_aes_256_ctr(), 0, k, k + 32)) return 3;
	while ((r = read(0, in, sizeof in)) > 0) {
		if (!EVP_EncryptUpdate(c, out, &l, in, r)) return 3;
		for (int at = 0; at < l;) { long w = write(1, out + at, l - at); if (w <= 0) return 4; at += w; }
	}
	return r < 0 ? 5 : 0;
}
