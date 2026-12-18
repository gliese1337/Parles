#include <stdint.h>
int neg32(int x){ return -x; }
unsigned char low8(long x){ return (unsigned char)x; }
short neg16(short x){ return -x; }
long sum8(long a,long b,long c,long d,long e,long f,long g,long h){ return a+2*b+3*c+4*d+5*e+6*f+7*g+8*h; }
int takes_int(int x){ return x == 5; }
_Bool isodd(int x){ return x & 1; }
