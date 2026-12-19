/* The C side of tests/ffi.rs: functions of every type that a foreign word
   can have, which give back something that shows what they were given. */
#include <errno.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int8_t t_i8(int8_t x) { return x + 1; }
int16_t t_i16(int16_t x) { return x + 1; }
int32_t t_i32(int32_t x) { return x + 1; }
int64_t t_i64(int64_t x) { return x + 1; }
uint8_t t_u8(uint8_t x) { return x + 1; }
uint16_t t_u16(uint16_t x) { return x + 1; }
uint32_t t_u32(uint32_t x) { return x + 1; }
uint64_t t_u64(uint64_t x) { return x + 1; }
float t_f32(float x) { return x / 3; }
double t_f64(double x) { return x / 3; }
bool t_not(bool b) { return !b; }
bool t_big(int64_t x) { return x > 256; }

const char *t_str(const char *s) {
    static char made[256];
    snprintf(made, sizeof made, "<%s:%zu>", s, strlen(s));
    return made;
}
const char *t_null(void) { return 0; }
const char *t_latin(void) { return "caf\xe9"; }

static int64_t counter;
void t_count(int32_t x) { counter += x; }
int64_t t_counted(void) { return counter; }

/* every kind at once; more than the registers hold; both, by turns */
double t_mix(int32_t a, double b, int64_t c, float d, uint8_t e, const char *s, bool f) {
    return a + b + c + d + e + strlen(s) + (f ? 1000 : 0);
}
int64_t t_ten(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, int64_t f, int64_t g, int64_t h, int64_t i,
              int64_t j) {
    return a + 2 * b + 3 * c + 4 * d + 5 * e + 6 * f + 7 * g + 8 * h + 9 * i + 10 * j;
}
double t_tenf(double a, double b, double c, double d, double e, double f, double g, double h, double i, double j) {
    return a + 2 * b + 3 * c + 4 * d + 5 * e + 6 * f + 7 * g + 8 * h + 9 * i + 10 * j;
}
double t_turns(int64_t a, double p, int64_t b, double q, int64_t c, double r, int64_t d, double s, int64_t e, double t,
               int64_t f, double u, int64_t g, double v, int64_t h, double w, double x, float y) {
    return a + 2 * b + 3 * c + 4 * d + 5 * e + 6 * f + 7 * g + 8 * h + p / 2 + q / 4 + r / 8 + s / 16 + t / 32 + u / 64
           + v / 128 + w / 256 + x / 512 + y / 1024;
}
int32_t t_narrow(int8_t a, uint8_t b, int16_t c, uint16_t d, int8_t e, uint8_t f, int16_t g, uint16_t h) {
    return a + b + c + d + e + f + g + h;
}

/* C names the first parameter only */
int64_t t_sum(int32_t n, ...) {
    va_list rest;
    int64_t sum = 0;
    va_start(rest, n);
    while (n-- > 0) sum += va_arg(rest, int64_t);
    va_end(rest);
    return sum;
}
double t_sumf(int32_t n, ...) {
    va_list rest;
    double sum = 0;
    va_start(rest, n);
    while (n-- > 0) sum += va_arg(rest, double);
    va_end(rest);
    return sum;
}
const char *t_join(const char *format, ...) {
    static char made[256];
    va_list rest;
    va_start(rest, format);
    vsnprintf(made, sizeof made, format, rest);
    va_end(rest);
    return made;
}

int32_t t_fail(int32_t code) {
    errno = code;
    return -1;
}
void t_say(const char *s) { printf("C says %s\n", s); }
