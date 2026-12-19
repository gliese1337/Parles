/* What tests/ffi/ffi.par should print: the same calls, made by C. */
#include <errno.h>
#include <inttypes.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

int8_t t_i8(int8_t);
int16_t t_i16(int16_t);
int32_t t_i32(int32_t);
int64_t t_i64(int64_t);
uint8_t t_u8(uint8_t);
uint16_t t_u16(uint16_t);
uint32_t t_u32(uint32_t);
uint64_t t_u64(uint64_t);
float t_f32(float);
double t_f64(double);
bool t_not(bool);
bool t_big(int64_t);
const char *t_str(const char *);
void t_count(int32_t);
int64_t t_counted(void);
double t_mix(int32_t, double, int64_t, float, uint8_t, const char *, bool);
int64_t t_ten(int64_t, int64_t, int64_t, int64_t, int64_t, int64_t, int64_t, int64_t, int64_t, int64_t);
double t_tenf(double, double, double, double, double, double, double, double, double, double);
double t_turns(int64_t, double, int64_t, double, int64_t, double, int64_t, double, int64_t, double, int64_t, double,
               int64_t, double, int64_t, double, double, float);
int32_t t_narrow(int8_t, uint8_t, int16_t, uint16_t, int8_t, uint8_t, int16_t, uint16_t);
int64_t t_sum(int32_t, ...);
double t_sumf(int32_t, ...);
const char *t_join(const char *, ...);
int32_t t_fail(int32_t);
void t_say(const char *);
int64_t t_total(const int32_t *, int32_t);
void t_fill(double *, int32_t, double);
char *t_upper(const char *);
void t_swap(int16_t *, int16_t *);
const char **t_words(void);
void *t_same(void *);
int64_t t_deref(int32_t, ...);
struct t_point { int32_t x, y; };
struct t_shape { uint8_t kind; struct t_point at[2]; double scale; const char *name; struct t_shape *next; int16_t tail; };
int64_t t_size(void);
double t_area(const struct t_shape *);
void t_grow(struct t_shape *, int32_t);
int64_t t_chain(const struct t_shape *);

int main(void) {
    printf("%d %d %d %d\n", t_i8(5), t_i8(127), t_i8(-128), t_i8(-1));
    printf("%d %d %d\n", t_i16(32767), t_i16(-32768), t_i16(-2));
    printf("%d %d %d\n", t_i32(2147483647), t_i32(-2147483647 - 1), t_i32(-2));
    printf("%" PRId64 " %" PRId64 "\n", t_i64(INT64_MAX - 1), t_i64(INT64_MIN));
    printf("%d %d %d\n", t_u8(0), t_u8(254), t_u8(255));
    printf("%d %d %u %u\n", t_u16(65534), t_u16(65535), t_u32(4294967294u), t_u32(4294967295u));
    printf("%" PRIu64 " %" PRIu64 "\n", t_u64(UINT64_MAX - 1), t_u64(UINT64_MAX));
    printf("%.9g %.9g %.17g %.17g\n", t_f32(1), t_f32(-1e30f), t_f64(1), t_f64(-1e300));
    printf("%d %d %d %d\n", t_not(true), t_not(false), t_big(256), t_big(257));
    printf("%s ", t_str(""));
    printf("%s\n", t_str("h\xc3\xa9llo"));
    t_count(5);
    t_count(-2);
    printf("%" PRId64 "\n", t_counted());
    printf("%.17g\n", t_mix(-7, 0.25, 1000000000000, 1.5f, 200, "four", true));
    printf("%" PRId64 "\n", t_ten(1, 2, 3, 4, 5, 6, 7, 8, 9, 10));
    printf("%.17g\n", t_tenf(1.5, 2.5, 3.5, 4.5, 5.5, 6.5, 7.5, 8.5, 9.5, 10.5));
    printf("%.17g\n", t_turns(1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 10));
    printf("%d\n", t_narrow(-128, 255, -32768, 65535, -1, 1, -2, 2));
    printf("%" PRId64 " %" PRId64 " %" PRId64 "\n", t_sum(0), t_sum(3, (int64_t)10, (int64_t)-20, (int64_t)1 << 40),
           t_sum(8, (int64_t)1, (int64_t)2, (int64_t)3, (int64_t)4, (int64_t)5, (int64_t)6, (int64_t)7, (int64_t)8));
    printf("%.17g %.17g\n", t_sumf(2, 0.5, 0.25),
           t_sumf(10, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.5));
    printf("%s\n", t_join("%d-%s-%.2f-%u", 7, "x", 2.5, 4000000000u));
    int failed = t_fail(34);
    printf("%d %d\n", failed, errno);
    printf("before\n");
    t_say("hello");
    printf("after\n");
    int32_t *xs = calloc(5, sizeof *xs);
    for (int i = 0; i < 5; i++) xs[i] = (i + 1) * -1000000;
    printf("%" PRId64 " %" PRId64 "\n", t_total(xs, 5), t_total(xs + 3, 2));
    double *ds = calloc(4, sizeof *ds);
    t_fill(ds, 4, 0.5);
    printf("%g %g %g %g\n", ds[0], ds[1], ds[2], ds[3]);
    char *shout = t_upper("made by c");
    printf("%s %c\n", shout, shout[1]);
    free(shout);
    int16_t *pair = calloc(2, sizeof *pair);
    pair[0] = -3;
    pair[1] = 30000;
    t_swap(pair, pair + 1);
    printf("%d %d\n", pair[0], pair[1]);
    const char **words = t_words();
    printf("%s %s %s %d\n", words[0], words[1], words[2], words[3] == 0);
    printf("%d %d\n", t_same(0) == 0, t_same(xs) == (void *)xs);
    int64_t *wide = calloc(2, sizeof *wide);
    wide[0] = INT64_MAX;
    wide[1] = -7;
    printf("%" PRId64 " %" PRId64 "\n", t_deref(0), t_deref(2, wide, wide + 1));
    struct t_shape *shapes = calloc(3, sizeof *shapes);
    printf("%" PRId64 " %zu %zu\n", t_size(), sizeof *shapes, (size_t)((char *)&shapes[0].tail - (char *)shapes));
    for (int i = 0; i < 3; i++) {
        shapes[i].kind = i + 1;
        shapes[i].at[0].x = -i;
        shapes[i].at[1].x = 10 * (i + 1);
        shapes[i].at[1].y = 3;
        shapes[i].scale = 1.5;
        shapes[i].tail = 7;
        shapes[i].next = i < 2 ? &shapes[i + 1] : 0;
    }
    printf("%g %g %" PRId64 "\n", t_area(shapes), t_area(shapes + 2), t_chain(shapes));
    t_grow(shapes + 1, 5);
    printf("%d %d %g %s %d %g\n", shapes[1].at[1].x, shapes[1].at[1].y, shapes[1].scale, shapes[1].name, shapes[1].tail,
           t_area(shapes + 1));
    free(shapes);
    free(xs);
    free(ds);
    free(pair);
    free(wide);
    return 3;
}
