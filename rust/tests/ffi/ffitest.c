/* The C side of tests/ffi.rs: functions of every type that a foreign word
   can have, which give back something that shows what they were given. */
#include <errno.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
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

/* pointers: read, written, given back, pointed at by pointers, after ... */
int64_t t_total(const int32_t *xs, int32_t n) {
    int64_t sum = 0;
    while (n-- > 0) sum += *xs++;
    return sum;
}
void t_fill(double *out, int32_t n, double start) {
    for (int32_t i = 0; i < n; i++) out[i] = start + i / 4.0;
}
char *t_upper(const char *s) {
    char *made = malloc(strlen(s) + 1);
    char *to = made;
    for (; *s; s++) *to++ = (*s >= 'a' && *s <= 'z') ? *s - 32 : *s;
    *to = 0;
    return made;
}
void t_swap(int16_t *a, int16_t *b) {
    int16_t was = *a;
    *a = *b;
    *b = was;
}
const char **t_words(void) {
    static const char *words[] = {"one", "two", "three", 0};
    return words;
}
void *t_same(void *p) { return p; }
int64_t t_deref(int32_t n, ...) {
    va_list rest;
    int64_t sum = 0;
    va_start(rest, n);
    while (n-- > 0) sum += *va_arg(rest, int64_t *);
    va_end(rest);
    return sum;
}

/* structs: read and written through pointers, inside one another, in a list */
struct t_point { int32_t x, y; };
struct t_shape { uint8_t kind; struct t_point at[2]; double scale; const char *name; struct t_shape *next; int16_t tail; };
int64_t t_size(void) { return sizeof(struct t_shape) * 1000 + offsetof(struct t_shape, tail); }
double t_area(const struct t_shape *s) {
    return s->scale * (s->at[1].x - s->at[0].x) * (s->at[1].y - s->at[0].y) + s->kind + s->tail;
}
void t_grow(struct t_shape *s, int32_t by) {
    s->at[1].x += by;
    s->at[1].y += by;
    s->scale /= 2;
    s->name = "grown";
    s->tail = -by;
}
int64_t t_chain(const struct t_shape *s) {
    int64_t sum = 0;
    for (; s; s = s->next) sum = sum * 10 + s->kind;
    return sum;
}

/* functions of the program that C calls: for a call, or kept */
int32_t t_apply(int32_t (*f)(int32_t, int32_t), int32_t a, int32_t b) { return f(a, b) * 2; }
double t_fold(double (*f)(double, double), const double *xs, int32_t n, double start) {
    while (n-- > 0) start = f(start, *xs++);
    return start;
}
int64_t t_twice(int64_t (*f)(int64_t), int64_t x) { return f(f(x)); }
void t_each(void (*f)(const char *, int32_t)) {
    f("one", 1);
    f("two", 2);
    f("three", 3);
}
double t_wide(double (*f)(int64_t, double, int64_t, double, int64_t, double, int64_t, double, int64_t, double, int64_t,
                          double, int64_t, double, int64_t, double, double, float, uint8_t, const char *, bool,
                          int32_t *)) {
    int32_t there = 40;
    return f(1, 0.5, 2, 0.25, 3, 0.125, 4, 1.5, 5, 2.5, 6, 3.5, 7, 4.5, 8, 5.5, 6.5, 7.5f, 200, "nine", true, &there)
           + there;
}
float t_half(float (*f)(float), float x) { return f(x) / 2; }
int32_t t_vowels(bool (*f)(uint8_t), const char *s) {
    int32_t n = 0;
    for (; *s; s++) n += f((uint8_t)*s);
    return n;
}
int32_t *t_pick(int32_t *(*f)(int32_t *, int32_t *), int32_t *a, int32_t *b) { return f(a, b); }
static int32_t (*held)(int32_t, int32_t);
static void (*held_too)(int32_t);
void t_hold(int32_t (*f)(int32_t, int32_t)) { held = f; }
void t_hold_too(void (*f)(int32_t)) { held_too = f; }
int32_t t_held(int32_t a, int32_t b) {
    if (held_too) held_too(a + b);
    return held(a, b);
}
