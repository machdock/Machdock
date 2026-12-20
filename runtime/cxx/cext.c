// C functions with locales and wide characters that libc++ and C++ programs need.
// There is one locale: UTF-8 text with the rules of "C".
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>

#define API __attribute__((visibility("default")))
typedef int wc;               // wchar_t of macOS
typedef void *loc;
typedef struct { char b[128]; } mbs;
extern void *malloc(size_t);
extern void free(void *);
extern size_t strlen(const char *);
extern int strcmp(const char *, const char *);
extern int vsnprintf(char *, size_t, const char *, va_list);
extern size_t strftime(char *, size_t, const char *, const void *);
extern int tolower(int), toupper(int), fputc(int, void *), getc(void *), ungetc(int, void *);
extern long strtol(const char *, char **, int);
extern long long strtoll(const char *, char **, int);
extern unsigned long strtoul(const char *, char **, int);
extern unsigned long long strtoull(const char *, char **, int);
extern double strtod(const char *, char **);
extern float strtof(const char *, char **);
extern long double strtold(const char *, char **);

static char the_locale[64];
API loc newlocale(int m, const char *n, loc b) { return the_locale; }
API int freelocale(loc l) { return 0; }
API loc uselocale(loc l) { return the_locale; }
API loc duplocale(loc l) { return the_locale; }

struct lconv_mac { char *s[10]; char c[14]; };
static struct lconv_mac conv = {{".", "", "", "", "", "", "", "", "", ""}, {127, 127, 127, 127, 127, 127, 127, 127, 127, 127, 127, 127, 127, 127}};
API void *localeconv(void) { return &conv; }
API void *localeconv_l(loc l) { return &conv; }

API int ___mb_cur_max(void) { return 4; }
API int ___mb_cur_max_l(loc l) { return 4; }
API int ___tolower_l(int c, loc l) { return tolower(c); }
API int ___toupper_l(int c, loc l) { return toupper(c); }

// UTF-8: length of the sequence, 0 for an incomplete one, -1 for a wrong one
static int dec(const unsigned char *s, size_t n, wc *out) {
    if (n == 0) return 0;
    unsigned c = s[0];
    if (c < 0x80) { *out = c; return 1; }
    int k = c >= 0xF0 ? 4 : c >= 0xE0 ? 3 : 2;
    if (c < 0xC2 || c > 0xF4) return -1;
    unsigned v = c & (0x7F >> k);
    for (int i = 1; i < k; i++) {
        if ((size_t)i >= n) return 0;
        if ((s[i] & 0xC0) != 0x80) return -1;
        v = v << 6 | (s[i] & 0x3F);
    }
    *out = v;
    return k;
}
static int enc(char *s, unsigned c) {
    if (c < 0x80) { s[0] = c; return 1; }
    if (c < 0x800) { s[0] = 0xC0 | c >> 6; s[1] = 0x80 | (c & 63); return 2; }
    if (c < 0x10000) { s[0] = 0xE0 | c >> 12; s[1] = 0x80 | (c >> 6 & 63); s[2] = 0x80 | (c & 63); return 3; }
    if (c > 0x10FFFF) return -1;
    s[0] = 0xF0 | c >> 18; s[1] = 0x80 | (c >> 12 & 63); s[2] = 0x80 | (c >> 6 & 63); s[3] = 0x80 | (c & 63);
    return 4;
}
API int mbtowc(wc *p, const char *s, size_t n) {
    wc t;
    if (!s) return 0;
    int k = dec((const unsigned char *)s, n, &t);
    if (k <= 0) return -1;
    if (p) *p = t;
    return t == 0 ? 0 : k;
}
API int mbtowc_l(wc *p, const char *s, size_t n, loc l) { return mbtowc(p, s, n); }
API size_t mbrtowc(wc *p, const char *s, size_t n, mbs *st) {
    wc t;
    if (!s) return 0;
    int k = dec((const unsigned char *)s, n, &t);
    if (k == 0) return (size_t)-2;
    if (k < 0) return (size_t)-1;
    if (p) *p = t;
    return t == 0 ? 0 : k;
}
API size_t mbrtowc_l(wc *p, const char *s, size_t n, mbs *st, loc l) { return mbrtowc(p, s, n, st); }
API size_t mbrlen(const char *s, size_t n, mbs *st) { return mbrtowc(0, s, n, st); }
API size_t mbrlen_l(const char *s, size_t n, mbs *st, loc l) { return mbrtowc(0, s, n, st); }
API size_t wcrtomb(char *s, wc c, mbs *st) {
    char t[4];
    if (!s) return 1;
    int k = enc(t, c);
    for (int i = 0; i < k; i++) s[i] = t[i];
    return (size_t)k;
}
API size_t wcrtomb_l(char *s, wc c, mbs *st, loc l) { return wcrtomb(s, c, st); }
API size_t mbsnrtowcs(wc *d, const char **src, size_t nb, size_t len, mbs *st) {
    const char *s = *src;
    size_t i = 0;
    for (; !d || i < len; i++) {
        wc t;
        int k = dec((const unsigned char *)s, nb, &t);
        if (k < 0) { if (d) *src = s; return (size_t)-1; }
        if (k == 0) break;
        if (d) d[i] = t;
        if (t == 0) { if (d) *src = 0; return i; }
        s += k; nb -= k;
    }
    if (d) *src = s;
    return i;
}
API size_t mbsnrtowcs_l(wc *d, const char **s, size_t nb, size_t n, mbs *st, loc l) { return mbsnrtowcs(d, s, nb, n, st); }
API size_t mbsrtowcs(wc *d, const char **s, size_t n, mbs *st) { return mbsnrtowcs(d, s, (size_t)-1, n, st); }
API size_t mbsrtowcs_l(wc *d, const char **s, size_t n, mbs *st, loc l) { return mbsnrtowcs(d, s, (size_t)-1, n, st); }
API size_t mbstowcs(wc *d, const char *s, size_t n) { return mbsnrtowcs(d, &s, (size_t)-1, n, 0); }
API size_t wcsnrtombs(char *d, const wc **src, size_t nw, size_t len, mbs *st) {
    const wc *s = *src;
    size_t n = 0;
    for (; nw; s++, nw--) {
        char t[4];
        int k = enc(t, *s);
        if (k < 0) { if (d) *src = s; return (size_t)-1; }
        if (d && n + k > len) break;
        if (d) for (int i = 0; i < k; i++) d[n + i] = t[i];
        if (*s == 0) { if (d) *src = 0; return n; }
        n += k;
    }
    if (d) *src = s;
    return n;
}
API size_t wcsnrtombs_l(char *d, const wc **s, size_t nw, size_t n, mbs *st, loc l) { return wcsnrtombs(d, s, nw, n, st); }
API size_t wcsrtombs(char *d, const wc **s, size_t n, mbs *st) { return wcsnrtombs(d, s, (size_t)-1, n, st); }
API size_t wcstombs(char *d, const wc *s, size_t n) { return wcsnrtombs(d, &s, (size_t)-1, n, 0); }
API int btowc(int c) { return c >= 0 && c < 0x80 ? c : -1; }
API int btowc_l(int c, loc l) { return btowc(c); }
API int wctob(int c) { return c >= 0 && c < 0x80 ? c : -1; }
API int wctob_l(int c, loc l) { return wctob(c); }

API size_t wcslen(const wc *s) { size_t n = 0; while (s[n]) n++; return n; }
API wc *wmemchr(const wc *s, wc c, size_t n) { for (; n; n--, s++) if (*s == c) return (wc *)s; return 0; }
API int wmemcmp(const wc *a, const wc *b, size_t n) { for (; n; n--, a++, b++) if (*a != *b) return *a < *b ? -1 : 1; return 0; }
API wc *wmemcpy(wc *d, const wc *s, size_t n) { for (size_t i = 0; i < n; i++) d[i] = s[i]; return d; }
API wc *wmemset(wc *d, wc c, size_t n) { for (size_t i = 0; i < n; i++) d[i] = c; return d; }
API int wcscmp(const wc *a, const wc *b) { while (*a && *a == *b) a++, b++; return *a < *b ? -1 : *a > *b; }
API wc *wcscpy(wc *d, const wc *s) { wc *r = d; while ((*d++ = *s++)) {} return r; }
API wc *wcschr(const wc *s, wc c) { for (;; s++) { if (*s == c) return (wc *)s; if (!*s) return 0; } }
API int wcscoll_l(const wc *a, const wc *b, loc l) { return wcscmp(a, b); }
API size_t wcsxfrm_l(wc *d, const wc *s, size_t n, loc l) {
    size_t k = wcslen(s);
    if (k < n) wcscpy(d, s);
    return k;
}
API int strcoll_l(const char *a, const char *b, loc l) { return strcmp(a, b); }
API size_t strxfrm_l(char *d, const char *s, size_t n, loc l) {
    size_t k = strlen(s);
    if (k < n) for (size_t i = 0; i <= k; i++) d[i] = s[i];
    return k;
}
API size_t strftime_l(char *d, size_t n, const char *f, const void *t, loc l) { return strftime(d, n, f, t); }

// numbers: only plain characters belong to one
static const wc *narrow(const wc *s, char *b, size_t n) {
    size_t i = 0;
    while (i + 1 < n && s[i] > 0 && s[i] < 0x80) { b[i] = s[i]; i++; }
    b[i] = 0;
    return s;
}
#define NUM(T, N, F) API T N(const wc *s, wc **e, int base) { char b[256], *p; narrow(s, b, 256); T r = F(b, &p, base); if (e) *e = (wc *)s + (p - b); return r; }
NUM(long, wcstol, strtol) NUM(long long, wcstoll, strtoll) NUM(unsigned long, wcstoul, strtoul) NUM(unsigned long long, wcstoull, strtoull)
#define FLT(T, N, F) API T N(const wc *s, wc **e) { char b[256], *p; narrow(s, b, 256); T r = F(b, &p); if (e) *e = (wc *)s + (p - b); return r; }
FLT(double, wcstod, strtod) FLT(float, wcstof, strtof) FLT(long double, wcstold, strtold)

API int vsnprintf_l(char *d, size_t n, loc l, const char *f, va_list a) { return vsnprintf(d, n, f, a); }
API int snprintf_l(char *d, size_t n, loc l, const char *f, ...) {
    va_list a; va_start(a, f); int r = vsnprintf(d, n, f, a); va_end(a); return r;
}
API int asprintf_l(char **d, loc l, const char *f, ...) {
    va_list a, b; va_start(a, f); va_copy(b, a);
    int n = vsnprintf(0, 0, f, a); va_end(a);
    if (n < 0 || !(*d = malloc(n + 1))) { va_end(b); return -1; }
    vsnprintf(*d, n + 1, f, b); va_end(b);
    return n;
}
API int swprintf(wc *d, size_t n, const wc *f, ...) {
    char fb[512], out[2048];
    const wc *p = f;
    size_t k = wcsnrtombs(fb, &p, (size_t)-1, 511, 0);
    if (k == (size_t)-1) return -1;
    fb[k] = 0;
    va_list a; va_start(a, f); int r = vsnprintf(out, sizeof out, fb, a); va_end(a);
    if (r < 0 || r >= (int)sizeof out) return -1;
    size_t m = mbstowcs(d, out, n);
    if (m == (size_t)-1 || m >= n) return -1;
    d[m] = 0;
    return (int)m;
}
API int fputwc(wc c, void *f) {
    char t[4];
    int k = enc(t, c);
    for (int i = 0; i < k; i++) if (fputc(t[i], f) < 0) return -1;
    return k < 0 ? -1 : c;
}
API int getwc(void *f) {
    unsigned char b[4];
    for (int i = 0; i < 4; i++) {
        int c = getc(f);
        wc t;
        if (c < 0) return -1;
        b[i] = c;
        int k = dec(b, i + 1, &t);
        if (k < 0) return -1;
        if (k > 0) return t;
    }
    return -1;
}
API int ungetwc(int c, void *f) {
    char t[4];
    int k = enc(t, c);
    for (int i = k; i-- > 0;) if (ungetc((unsigned char)t[i], f) < 0) return -1;
    return c;
}
API void *catopen(const char *n, int f) { return (void *)-1; }
API char *catgets(void *c, int s, int m, const char *d) { return (char *)d; }
API int catclose(void *c) { return 0; }
API const char *nl_langinfo(int i) { return i == 0 ? "UTF-8" : ""; }
API const char *nl_langinfo_l(int i, loc l) { return nl_langinfo(i); }
